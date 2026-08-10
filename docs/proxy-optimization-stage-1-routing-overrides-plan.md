# clashT 代理优化阶段 1：结构化覆写与可视化规则计划

> 文档版本：0.1
>
> 日期：2026-08-10
>
> 上级规划：[`proxy-capability-optimization-master-plan.md`](./proxy-capability-optimization-master-plan.md)
>
> 后续阶段：[`proxy-optimization-stage-2-composite-profiles-plan.md`](./proxy-optimization-stage-2-composite-profiles-plan.md)
>
> 状态：待实施

## 1. 目标

建立独立于订阅正文的结构化路由覆写层，让用户通过可视化界面维护规则和策略组。订阅刷新、Profile 切换、普通/TUN 核心切换后，覆写仍按同一优先级生效，并在任何验证或 reload 失败时恢复原状态。

## 2. 当前状态

`RuntimeMaterializer` 当前负责安全字段、RoutingPolicy、Smart 规则、DNS 和 TUN 配置；用户只能编辑系统代理 bypass，不能持久化自定义路由规则或策略组。Profile 更新会重新生成来源配置，因此直接修改 YAML 不具备稳定性。

## 3. 范围与非目标

### 3.1 必须完成

- 版本化 `RoutingOverrideSet` 持久化和 v1 加载。
- 域名、域名后缀、IP/CIDR、GeoSite、GeoIP、进程名、进程路径匹配器。
- DIRECT、REJECT、自定义策略组和活动配置已有出口引用。
- Select、URL-Test、Fallback、Load-Balance 策略组。
- 规则/策略组增删改、排序、启停、复制、验证和预览。
- 运行配置事务应用、核心热加载/重启和失败回滚。
- 新增 `/routing` 页面及中英文 UI。

### 3.2 不实现

- JavaScript、Lua、WASM 或任意脚本。
- 原始 YAML Merge、文本模板或第三方规则 DSL。
- 在线规则商店和未签名规则资产。
- 阶段 2 的多订阅组合和阶段 3 的 DNS 详细编辑。

## 4. 领域模型

```rust
pub struct RoutingOverrideSet {
    pub schema_version: u16,
    pub revision: u64,
    pub rules: Vec<RuleOverride>,
    pub groups: Vec<CustomProxyGroup>,
}

pub struct RuleOverride {
    pub id: Uuid,
    pub name: String,
    pub enabled: bool,
    pub matcher: RuleMatcher,
    pub outbound: OutboundReference,
}

pub enum RuleMatcher {
    Domain(String),
    DomainSuffix(String),
    IpCidr(String),
    GeoSite(String),
    GeoIp(String),
    ProcessName(String),
    ProcessPath(String),
}

pub enum CustomGroupKind {
    Select,
    UrlTest,
    Fallback,
    LoadBalance,
}
```

具体 DTO 使用 `snake_case`。内部 ID 使用 UUID；名称只用于展示和生成 mihomo 名称，引用以稳定 ID 为主。策略组成员使用结构化选择器：显式节点、节点类型、来源 ID、名称正则或其他自定义组。正则长度、编译时间、组数、规则数和展开节点数必须有上限。

建议上限：规则 512、策略组 64、单组选择器 32、名称 128 字符、规则值 512 字符。进程路径不允许控制字符和通配路径穿越语义。

## 5. 持久化与迁移

- 新增 `routing-overrides.json`，schema v1，路径由 `AppPaths` 提供。
- repository 在加载时验证 schema、唯一 ID、名称、引用图和所有上限。
- 损坏文件备份为 `.corrupt` 并返回 `routing_overrides_corrupt`，不得静默生成空文件覆盖。
- v1 没有历史迁移；首次加载不存在时生成空集合。未来迁移必须逐版本执行。
- 保存要求客户端提供当前 `revision`；版本不一致返回 `routing_overrides_conflict`，防止两个窗口覆盖。

## 6. 实施架构：规则与策略组物化

固定规则顺序：

1. 系统代理 bypass。
2. 阶段 6 进程直连规则；本阶段预留插入点，不创建数据。
3. 启用的用户结构化规则，严格保持 UI 顺序。
4. 普通 Profile 原有规则。
5. Smart 受管规则。
6. 唯一终结规则。

物化前先解析所有可用节点、Provider 和已有策略组，构建 `OutboundCatalog`。验证要求：

- 规则出口存在且不会引用被禁用组。
- 策略组至少展开一个有效节点。
- 组引用无自引用或环路，最大深度 8。
- 自定义组名不与受管 `GLOBAL`、`DIRECT`、`REJECT` 或来源名称冲突。
- URL-Test/Fallback 的 URL、interval、timeout 使用应用固定安全默认值，首版不由用户输入。
- 生成名称稳定，同一输入产生字节稳定的 YAML。

## 7. 接口与数据流

Tauri commands：

- `get_routing_overrides`：返回公开 DTO、revision 和当前验证摘要。
- `validate_routing_overrides`：只验证输入并返回有界问题列表，不写磁盘。
- `apply_routing_overrides`：执行完整事务。
- `preview_routing_rule`：复用现有规则检测器，对未提交候选执行受控预测。
- `get_outbound_catalog`：返回可引用出口的稳定 ID、显示名、种类和可用状态。

事务：

```text
校验 revision 和输入
  → 写 candidate overrides
  → 使用当前 Profile/设置物化 candidate active.yaml
  → mihomo -t
  → 核心停止：提交两个文件
  → 核心运行：reload/restart → health check
  → 原子提交 overrides 与 active config
  → 发 routing://overrides-changed
```

任一步失败恢复旧覆写、旧运行配置和核心状态。回滚也失败时返回现有恢复语义，TUN 路径进入 `RecoveryRequired`。

## 8. 前端设计

新增 `/routing` 一级工作区：

- 顶部显示 RoutingPolicy、捕获模式、活动 Profile 和覆写 revision。
- “规则”区域使用紧凑表格/列表，支持拖动或键盘排序、启停和复制。
- “策略组”区域展示类型、选择器、展开节点数量和引用状态。
- 右侧或对话框提供结构化编辑表单，不提供 YAML 文本框。
- 保存前显示验证摘要；保存中、验证中、回滚中分别使用真实状态。
- 悬空引用、空组、冲突和不可用出口必须显示文本原因。

页面遵循 `design/FRONTEND_DESIGN_PROMPT.md`，覆盖窄窗口、200% 缩放、键盘操作和 reduced motion。

## 9. 错误、诊断与隐私

新增稳定错误建议：

- `routing_overrides_invalid`
- `routing_overrides_conflict`
- `routing_outbound_missing`
- `routing_group_cycle`
- `routing_group_empty`
- `routing_candidate_rejected`
- `routing_apply_rollback_failed`

诊断包只记录 schema、revision、规则/组数量、最近验证结果和稳定错误码。不记录域名、CIDR、进程路径、正则内容或完整组成员。

## 10. 测试计划

### 10.1 自动化

- 所有 matcher 的合法、非法、大小写和规范化测试。
- 唯一 ID、名称冲突、空组、深度、环路和悬空引用测试。
- 固定规则顺序及四种 RoutingPolicy 快照测试。
- repository 原子写入、revision 冲突、损坏文件和中断恢复测试。
- `mihomo -t` 成功、拒绝、reload 失败、健康检查失败和回滚失败测试。
- command DTO、错误码、事件仅在提交后发送的契约测试。
- 前端表单、排序、验证、保存、错误、回滚和无出口状态测试。

### 10.2 Windows 人工验证

- 系统代理与 TUN 各验证域名、CIDR、GeoSite、GeoIP 和进程规则。
- 核心运行/停止时保存，切换 Profile 和刷新订阅后复验。
- 保存过程中结束应用、强杀普通核心和服务核心。
- 中英文、键盘、720/960/1440 宽度和 200% 缩放。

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

- [ ] 用户规则和策略组在订阅刷新与 Profile 切换后保持稳定。
- [ ] 固定规则优先级在普通模式和 TUN 中一致。
- [ ] 所有引用、环路和上限在写盘前被验证。
- [ ] 候选验证或核心应用失败不改变当前有效状态。
- [ ] UI 不暴露脚本或任意 YAML 输入。
- [ ] 自动化和 Windows 人工矩阵通过并形成阶段验证记录。

## 13. 风险与应对

| 风险 | 影响 | 应对 |
| --- | --- | --- |
| 规则顺序与 Smart 冲突 | 用户规则不生效 | 固定流水线、快照矩阵 |
| 名称引用随订阅变化 | 出口悬空 | 稳定 ID、每次物化重新解析 |
| 正则展开消耗过高 | UI 或生成卡顿 | 长度/数量/时间上限 |
| reload 成功但状态未提交 | 重启后行为回退 | journal、最后提交、启动恢复 |
