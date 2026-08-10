# clashT 代理优化阶段 2：组合 Profile 与多订阅计划

> 文档版本：0.1
>
> 日期：2026-08-10
>
> 上级规划：[`proxy-capability-optimization-master-plan.md`](./proxy-capability-optimization-master-plan.md)
>
> 前置阶段：[`proxy-optimization-stage-1-routing-overrides-plan.md`](./proxy-optimization-stage-1-routing-overrides-plan.md)
>
> 后续阶段：[`proxy-optimization-stage-3-dns-control-plan.md`](./proxy-optimization-stage-3-dns-control-plan.md)
>
> 状态：待实施

## 1. 目标

允许用户显式创建“组合 Profile”，把多个订阅或本地 Profile 的节点和 Proxy Provider 汇入一个运行配置，同时保持每个成员独立更新、独立报错和可回滚。组合 Profile 使用统一的结构化策略组、规则和 DNS，不混合成员之间不可解释的路由语义。

## 2. 当前状态

Profile 目前只有 `Subscription` 和 `Local`，索引只允许一个活动 Profile。每个来源都能保存当前/上一可运行配置，但没有成员引用、来源命名空间或合成事务。

## 3. 范围与非目标

### 3.1 必须完成

- `ProfileSourceKind::Composite` 与 Profile schema 迁移。
- 组合成员、来源别名、排序和启停设置。
- 节点、Provider、相关引用的稳定命名空间和冲突处理。
- 成员最后可运行版本、组合 degraded 状态和刷新编排。
- 组合预览、创建、编辑、激活、刷新、删除和回滚。
- 组合与阶段 1 策略组/规则的集成。

### 3.2 不实现

- 组合 Profile 嵌套、自动把所有 Profile 加入全局池。
- 合并成员的规则、DNS、TUN、端口、Controller 或脚本。
- 跨设备实时同步和远程协同编辑。
- 自动删除、自动替换失效成员。

## 4. 模型与持久化

```rust
pub enum ProfileSourceKind {
    Subscription,
    Local,
    Composite,
}

pub struct CompositeDefinition {
    pub schema_version: u16,
    pub profile_id: ProfileId,
    pub revision: u64,
    pub members: Vec<CompositeMember>,
}

pub struct CompositeMember {
    pub profile_id: ProfileId,
    pub alias: String,
    pub enabled: bool,
    pub order: u16,
}
```

约束：成员数 2–32；只能引用 Subscription/Local；同一成员不可重复；别名在组合内按 Unicode 大小写折叠后唯一；别名 1–48 字符且不含控制字符和 `]`。

定义保存在组合 Profile 私有目录，公共索引只暴露成员数量、健康摘要和配置版本，不暴露订阅 URL。Profile index 从 schema v1 迁移到 v2 时，既有记录逐项保持原值，不改变活动 Profile。

## 5. 实施架构与数据流

### 5.1 来源输入

- 每个成员必须已有已提交的 `generated.yaml`。
- 刷新失败继续使用该成员最后可运行版本；从未成功的成员不能启用。
- 组合只读取 `proxies` 和 `proxy-providers`，忽略成员 `rules`、`dns`、`proxy-groups`、端口、Controller 和 TUN。
- 成员原始正文不复制到组合公共状态。

### 5.2 稳定命名

- 内联节点统一生成为 `[别名] 原节点名`，不只在冲突时加前缀，确保后续新增成员不会改变已有名称。
- Provider 名生成稳定内部标识 `source_<member-id-prefix>_<sanitized-name>`，展示名仍使用别名。
- 重写 Provider 的 path、health-check 引用和策略组 `use` 引用；拒绝无法安全重写的未知路径引用。
- 同一成员更新后相同原名保持相同生成名；重复原名在成员内部使用稳定序号并报告警告。

### 5.3 输出配置

- 合成结果包含命名后的节点和 Provider。
- 策略组由阶段 1 的结构化定义生成；没有用户组时创建受管 `GLOBAL` Select 组。
- 规则和 DNS由 RoutingPolicy、结构化覆写和阶段 3 设置生成。
- 至少有一个有效代理节点或 Provider；否则拒绝激活。

## 6. 状态与刷新

组合公开状态：

- `ready`：所有启用成员使用最新成功版本。
- `degraded`：至少一个成员刷新失败，但全部仍有最后可运行版本。
- `invalid`：定义或引用无效。
- `failed`：至少一个启用成员没有可运行版本，无法生成候选。
- `updating`：串行刷新或重新合成中。

手动刷新组合时按成员顺序有界并发下载，成员各自原子提交；完成后只执行一次组合生成和核心应用。取消只阻止未开始成员及最终激活，不回退已独立成功更新的普通 Profile。

## 7. 接口与事务

Tauri commands：

- `preview_composite_profile`
- `create_composite_profile`
- `update_composite_profile`
- `refresh_composite_profile`
- `get_composite_health`
- 复用现有 `switch_profile`、`delete_profile`

预览返回成员状态、节点/Provider 数量、命名冲突、无效引用和候选策略组摘要，不返回节点凭据。

创建/更新事务：定义校验 → 读取成员已提交版本 → 合成候选 → 应用阶段 1 覆写 → RuntimeMaterializer → `mihomo -t` → 原子提交定义和生成配置。活动组合的更新继续执行 reload/restart 与健康检查，失败恢复旧定义和旧运行配置。

删除成员普通 Profile 时，若仍被组合引用则默认拒绝并列出组合名称；用户必须先编辑组合，不提供级联删除。

## 8. 前端设计

Profiles 页面新增：

- “新建组合”入口和成员选择对话框。
- 成员列表、别名、顺序、启用状态和最近成功时间。
- ready/degraded/failed 文本状态及具体成员原因。
- 预览节点数、Provider 数、命名结果和结构化组展开结果。
- 普通 Profile 卡片显示“被 N 个组合引用”。

Proxies 页面增加来源筛选和来源标签。名称前缀属于真实核心名称，不在 UI 中隐藏或伪造另一个选择值。

## 9. 错误、诊断与隐私

建议错误码：`composite_invalid`、`composite_member_missing`、`composite_member_unready`、`composite_cycle`、`composite_name_conflict`、`composite_generation_failed`、`composite_degraded`。

诊断包只记录组合 ID 哈希前缀、成员数量、各状态计数、生成节点/Provider 数和稳定错误码，不记录成员名称、别名、节点名或订阅信息。

## 10. 测试计划

### 10.1 自动化

- v1 → v2 Profile 索引迁移保持活动 Profile 和所有字段。
- 成员重复、缺失、自引用、组合嵌套、别名冲突和数量上限测试。
- 节点/Provider 稳定命名、引用重写、重复名称和未知字段测试。
- 成员规则/DNS/端口绝不进入组合输出的快照测试。
- 全部 ready、degraded、从未成功成员、取消和部分刷新失败测试。
- 活动组合 reload、健康失败、多文件提交中断和启动恢复测试。
- 删除被引用成员拒绝、删除组合不影响成员测试。
- 前端创建、编辑、预览、降级、空成员和删除约束测试。

### 10.2 Windows 人工验证

- 至少三个不同格式订阅组合，验证系统代理和 TUN。
- 一个来源断网、鉴权失败、返回空配置和恢复后重新刷新。
- 组合运行中切换成员、强杀核心/应用、睡眠和网络切换。
- 大量节点下搜索、来源筛选、策略组展开和选择恢复。

## 11. 必跑验证

```powershell
cargo fmt --manifest-path src-tauri/Cargo.toml -- --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets --all-features --target x86_64-pc-windows-msvc -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml --target x86_64-pc-windows-msvc
cargo test --manifest-path src-tauri/Cargo.toml --test mihomo_sidecar
npm run check
npm run release:version
npm run release:test
powershell.exe -NoProfile -ExecutionPolicy Bypass -File scripts/tun/prepare-assets.ps1 -ValidateLockedAssetsOnly
pwsh -NoProfile -File .agents/skills/pre-commit-ci/scripts/verify-ci.ps1
git diff --check
```

## 12. 验收标准

- [ ] 组合显式引用成员，不存在隐式全局节点池。
- [ ] 成员规则和 DNS 不进入组合运行配置。
- [ ] 节点和 Provider 名称跨刷新稳定且无冲突。
- [ ] 单成员更新失败时使用最后可运行版本并准确显示 degraded。
- [ ] 组合生成或激活失败完整恢复旧状态。
- [ ] 普通 Profile 升级后行为不变。

## 13. 风险与应对

| 风险 | 影响 | 应对 |
| --- | --- | --- |
| 成员命名变化 | 选择和规则引用失效 | 永久来源前缀、稳定 ID |
| Provider 引用复杂 | 生成无效配置 | 白名单重写、真实核心验证 |
| 部分刷新语义不清 | 用户误判最新状态 | ready/degraded/failed 明确区分 |
| 多来源节点过多 | 生成和 UI 变慢 | 成员/节点上限、后台物化、压力测试 |
