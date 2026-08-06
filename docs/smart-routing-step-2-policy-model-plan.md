# clashT 智能分流步骤 2：捕获方式与路由策略解耦计划

> 文档版本：0.1
>
> 日期：2026-08-06
>
> 前置步骤：`docs/smart-routing-step-1-cn-direct-plan.md`
>
> 后续步骤：`docs/smart-routing-step-3-ruleset-dns-observability-plan.md`
>
> 前端规范：`design/FRONTEND_DESIGN_PROMPT.md`
>
> 状态：开发完成，Windows 人工矩阵待验收

## 1. 目标

把“流量如何进入 clashT”和“进入后采用什么路由策略”建模为两个独立维度，并向用户提供四种行为明确、可迁移、可诊断的路由策略。

```text
捕获方式 CaptureMode             路由策略 RoutingPolicy
├─ SystemProxy                  ├─ Smart
└─ Tun                          ├─ FollowProfile
                                ├─ GlobalProxy
                                └─ Direct
```

完成后，开启 TUN 不再无条件覆盖用户选择的全局代理或全局直连；同一套路由策略也可以一致地应用于系统代理和 TUN。

## 2. 产品语义

| 路由策略                  | Mihomo mode | 应用管理规则                 | 订阅规则         | 兜底行为               |
| ------------------------- | ----------- | ---------------------------- | ---------------- | ---------------------- |
| `smart` 智能分流          | `rule`      | 局域网、中国域名/IP 直连     | 保留并优先       | `MATCH,GLOBAL`         |
| `follow_profile` 跟随订阅 | `rule`      | 仅保留必要的安全/bypass 规则 | 原样保留         | 不擅自改变订阅终结语义 |
| `global_proxy` 全局代理   | `global`    | 仅保留防回环和必要控制面例外 | 不参与数据面选择 | 当前 `GLOBAL` 选择     |
| `direct` 全局直连         | `direct`    | 仅保留控制面安全配置         | 不参与数据面选择 | 全部直连               |

默认策略：

- 新安装默认 `smart`。
- 已有 `NetworkSettings` 必须按旧值迁移，不能因为升级而静默改变现有用户流量路径。

## 3. 数据模型与迁移

### 3.1 新模型

在 `src-tauri/src/runtime/model.rs` 新增：

```rust
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum RoutingPolicy {
    #[default]
    Smart,
    FollowProfile,
    GlobalProxy,
    Direct,
}
```

`NetworkSettings` 升级为 schema v2：

```rust
pub(crate) struct NetworkSettings {
    pub(crate) schema_version: u16,
    pub(crate) routing_policy: RoutingPolicy,
    pub(crate) allow_lan: bool,
    pub(crate) bypass: Vec<String>,
}
```

`TunSettings.capture_mode` 继续作为唯一捕获方式事实来源，不把 routing policy 复制到 TUN 设置。

### 3.2 v1 到 v2 迁移

| v1 `mode` | v2 `routing_policy` | 原因                     |
| --------- | ------------------- | ------------------------ |
| `rule`    | `follow_profile`    | 保留升级前的订阅规则行为 |
| `global`  | `global_proxy`      | 保留全局节点意图         |
| `direct`  | `direct`            | 保留全局直连意图         |

迁移约束：

- 新安装通过 `Default` 得到 `smart`；旧文件必须通过显式 v1 DTO 迁移，不能依赖 `#[serde(default)]` 把缺失字段变成 `smart`。
- 使用候选文件、flush、rename 原子提交；解析、校验或写入失败时保留旧文件。
- 成功迁移后只写 v2，不保留同时可写的 `mode` 与 `routing_policy` 双事实来源。
- 未知 schema 继续拒绝加载并显示稳定错误，不能重置用户设置。

## 4. 运行时物化

### 4.1 移除 TUN 强制 rule

删除 `RuntimeMaterializer::materialize` 中“只要 TUN 开启就强制 `mode: rule`”的行为，改为：

```rust
fn mihomo_mode(policy: RoutingPolicy) -> RuntimeMode {
    match policy {
        RoutingPolicy::Smart | RoutingPolicy::FollowProfile => RuntimeMode::Rule,
        RoutingPolicy::GlobalProxy => RuntimeMode::Global,
        RoutingPolicy::Direct => RuntimeMode::Direct,
    }
}
```

TUN 只负责 `tun`、DNS 劫持和特权运行字段；routing policy 决定 Mihomo mode 与路由规则。

### 4.2 各策略的配置契约

#### Smart

- 系统代理和 TUN 都应用步骤 1 的国内直连规则。
- 订阅非终结规则优先于应用国内默认规则。
- 删除或替换订阅终结 `MATCH`，统一在最后使用 `MATCH,GLOBAL`。
- 若 `GLOBAL` 当前选择无效，配置切换必须失败并保持上一活动配置。

#### FollowProfile

- 保留订阅 `rules` 的顺序和终结规则。
- 保留现有 bypass 转换行为，但 UI 明确说明 bypass 的优先级高于订阅。
- 不追加 CN 规则。
- 订阅没有规则或配置不能通过真实 Mihomo 校验时拒绝激活，不猜测用户意图。

#### GlobalProxy

- 使用 Mihomo `global` mode。
- TUN 捕获仍有效，但所有可代理数据流量由 `GLOBAL` 选择处理。
- 本地 Controller、代理节点自身连接、回环和服务健康检查必须继续避免代理回环。
- 用户切换节点后沿用现有 SelectionRepository 和 Controller API。

#### Direct

- 使用 Mihomo `direct` mode。
- TUN 可以保持开启，用于透明捕获、连接观测和 DNS 管理，但出口全部直连。
- UI 必须明确“已启用 TUN”与“当前全局直连”可以同时成立。

## 5. 命令、状态与事件

### 5.1 Rust API

在 `src-tauri/src/commands/network.rs` 中：

- `NetworkSettingsDto.mode` 替换为 `routing_policy`。
- 新增 `SetRoutingPolicyInput { routing_policy }`。
- 新命令 `set_routing_policy` 替代 `set_runtime_mode`。
- 命令继续获取 `RuntimeCoordinator` 和更新门禁，走候选配置、真实 Mihomo 测试、热加载/回滚事务。
- 策略变更事件统一为 `network://routing-policy-changed`，payload 使用完整 `NetworkSettingsDto`。

可以在一个兼容版本内保留内部 `set_runtime_mode` 映射，但不得在前端同时暴露两个写入口；下一次 schema 清理时删除兼容命令。

### 5.2 TypeScript API

在 `src/shared/api/network.ts` 中新增：

```typescript
export type RoutingPolicy =
  "smart" | "follow_profile" | "global_proxy" | "direct";

export interface NetworkStatus {
  routing_policy: RoutingPolicy;
  effective_core_mode: "rule" | "global" | "direct";
  allow_lan: boolean;
  bypass: string[];
  system_proxy: SystemProxyStatus;
}
```

`effective_core_mode` 是只读诊断字段，便于 UI 和日志确认实际状态，不作为第二个可写设置。

## 6. 切换事务

捕获方式或路由策略变化必须共用以下事务边界：

1. 获取更新门禁与 `RuntimeCoordinator`。
2. 读取活动 Profile、捕获方式、routing policy 和节点选择快照。
3. 生成候选配置并完成普通侧真实 `mihomo -t`。
4. TUN owner 活跃时由服务进行第二次受控验证。
5. 暂停调度器、测速和冲突写操作。
6. 热加载可安全完成时热加载；需要改变 core mode 或 owner 时执行现有停止/启动事务。
7. 健康检查、重放节点选择并恢复监控。
8. 最后持久化 routing policy 并发布事件。
9. 任一步失败恢复上一配置、owner、mode 和持久化值。

不得先保存新策略再尝试应用，否则失败后 UI 会显示与真实核心不一致的状态。

## 7. 前端设计

### 7.1 信息架构

在 Settings 的 Network Policy 面板中增加“路由策略”，使用紧凑的单选卡片或 segmented list：

- 智能分流：国内直连，其他流量使用当前代理。
- 跟随订阅：完全采用当前订阅的规则。
- 全局代理：可代理流量全部使用当前节点。
- 全局直连：所有流量直接连接。

捕获方式继续放在实验性 TUN 面板。两个区域各自显示一句关联说明：

- Network Policy：决定流量进入核心后的出口。
- TUN：决定哪些系统流量被透明捕获。

### 7.2 状态与交互

- 当前策略使用电光蓝描边和低透明度选中面，不使用大块实心高饱和按钮。
- `smart` 可显示小型“推荐”文本标签，不能使用夸张徽章。
- 切换期间整组禁用并显示现有 working 状态。
- 失败时保留原选中项，显示稳定错误，不乐观提交。
- `global_proxy` 在没有有效 `GLOBAL` 选择时禁用并解释原因。
- `direct` 显示“不使用代理节点”的确认说明，但无需破坏性二次弹窗。
- TUN + direct 同时存在时，Dashboard 分开显示“捕获：TUN”“路由：全局直连”。
- 加载、错误、禁用、无活动 Profile 和恢复中状态完整。

必须遵循 `design/FRONTEND_DESIGN_PROMPT.md`，复用现有主题令牌、卡片、按钮和焦点样式，并验证中英文长度、键盘操作、720px 窄窗口、200% 缩放和 reduced motion。

### 7.3 预计修改文件

- `src/features/network/NetworkSettingsPanel.tsx`
- `src/features/network/NetworkSettingsPanel.test.tsx`
- `src/features/network/NetworkQuickControls.tsx`
- `src/features/network/useNetworkStatus.ts`
- `src/features/dashboard/RuntimeSummary.tsx`
- `src/shared/api/network.ts`
- `src/shared/i18n/locales/zh-CN.json`
- `src/shared/i18n/locales/en.json`
- `src/index.css`（仅补充必要样式）

## 8. 兼容性与恢复

- Profile 文件和订阅源不迁移、不重写。
- v1 设置迁移失败时核心继续使用上一次活动配置，网络写操作进入明确错误状态。
- TUN 服务不可用时仍允许切换系统代理路径的 routing policy。
- TUN 运行时策略切换失败，保持服务 owner 和上一策略，不自动打开系统代理。
- 应用崩溃后从 v2 设置、活动配置和 core owner 对账，不根据 UI 缓存恢复。
- 诊断包记录 schema、routing policy、effective core mode 和 capture mode，不包含原始规则或订阅 URL。

## 9. 测试计划

### 9.1 模型与迁移

- 新安装默认 `smart`。
- v1 `rule/global/direct` 分别迁移为 `follow_profile/global_proxy/direct`。
- 未知 schema、未知 enum、损坏 JSON 不覆盖旧文件。
- 迁移写入中断保留可恢复文件。

### 9.2 物化矩阵

对四种 policy × 两种 capture mode 建立表驱动测试：

| Policy        | SystemProxy            | TUN                              |
| ------------- | ---------------------- | -------------------------------- |
| Smart         | `rule` + CN 基线       | `rule` + CN 基线 + TUN DNS       |
| FollowProfile | `rule` + Profile rules | `rule` + Profile rules + TUN DNS |
| GlobalProxy   | `global`               | `global` + TUN DNS               |
| Direct        | `direct`               | `direct` + TUN DNS               |

每个组合验证：受管端口、安全字段、规则顺序、DNS/TUN 字段、真实 `mihomo -t` 和配置大小上限。

### 9.3 命令与事务

- 切换成功后设置、活动配置、Controller mode 和事件 payload 一致。
- 配置生成、mihomo test、核心 reload/start、健康检查、持久化每个失败点都回滚。
- TUN owner 与 Local owner 使用相同 routing policy 语义。
- 更新进行中、恢复进行中和 Profile 缺失时拒绝写操作。
- 快速连续点击不会并发执行两个策略事务。

### 9.4 前端

- 四个策略正确渲染、选择和禁用。
- 后端失败不改变选中策略。
- Dashboard 同时呈现 capture 与 routing，避免把 TUN 显示成“全局代理”。
- 中英文、键盘、焦点、窄窗口和 200% 缩放通过。

### 9.5 Windows 人工矩阵

- 两种捕获方式分别切换四种策略。
- 浏览器、命令行、UWP/商店应用、UDP/QUIC 的实际出口符合策略。
- 策略切换期间没有双核心、系统代理/TUN 双接管或断网残留。
- 睡眠、网络切换、核心/服务强杀后恢复到持久化策略。

## 10. 必跑验证

```powershell
cargo fmt --manifest-path src-tauri/Cargo.toml -- --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml
cargo test --manifest-path src-tauri/Cargo.toml --test mihomo_sidecar
cargo test --manifest-path src-tauri/Cargo.toml --test profile_switching

cargo fmt --manifest-path src-service/Cargo.toml -- --check
cargo clippy --manifest-path src-service/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path src-service/Cargo.toml

npm run check
git diff --check
```

## 11. 验收标准

- [x] CaptureMode 与 RoutingPolicy 是两个独立、单一事实来源。
- [x] TUN 不再无条件强制 `rule`，四种策略与实际 Mihomo mode 一致。
- [x] 新安装默认智能分流，旧用户升级后流量行为不被静默改变。
- [x] Smart 在两种捕获方式下具有相同的国内直连语义。
- [x] FollowProfile 不注入 CN 规则，不改写订阅终结语义。
- [x] 失败切换完整回滚，UI、设置文件、活动配置和核心状态一致。
- [x] Dashboard 不再把“开启 TUN”表达为“全部经过代理节点”。
- [ ] 自动化与 Windows 人工矩阵通过，证据进入 `docs/validation/smart-routing-step-2/`。

## 12. 风险与应对

| 风险                           | 影响               | 应对                                         |
| ------------------------------ | ------------------ | -------------------------------------------- |
| v1 `rule` 直接迁移为 Smart     | 老用户流量路径变化 | 明确迁移为 FollowProfile，新安装才默认 Smart |
| UI 同时展示 mode 与 policy     | 双写和理解混乱     | 只暴露 RoutingPolicy，core mode 只读         |
| TUN 切到 Direct 被误认为已关闭 | 状态误导           | 捕获与路由分开展示                           |
| Global 组无有效选择            | 全局代理不可用     | 候选验证和明确禁用原因                       |
| 事务先持久化后失败             | UI 与核心不一致    | 健康提交成功后最后持久化                     |
