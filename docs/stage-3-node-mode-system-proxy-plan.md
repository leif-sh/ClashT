# clashT 阶段 3：节点、模式与系统代理详细设计与开发计划

> 文档版本：0.1
> 更新日期：2026-07-19
> 上级规划：`docs/clasht-development-plan.md`
> 前置阶段：`docs/stage-2-subscription-profile-plan.md`
> 前端规范：`design/FRONTEND_DESIGN_PROMPT.md`
> 阶段目标：将活动 Profile、mihomo 运行控制和 Windows 系统代理组成安全、一致、可恢复的日常代理闭环
> 阶段状态：实现与自动化验证完成；真实 Windows 人工矩阵有条件通过，PAC/自动检测恢复缺陷仍阻断完全验收

## 0. 设计结论

阶段 3 采用以下关键方案：

1. mihomo Controller 是核心运行期间策略组、当前节点、运行模式和延迟的事实来源。
2. 核心停止时由 Rust 从已校验配置构建脱敏的离线节点目录，用户可以预选节点；选择意图在下次核心启动后应用。
3. 节点选择按 Profile 和策略组持久化，不修改订阅源文件，也不向前端返回节点地址、密码、UUID 或完整配置。
4. Rule、Global、Direct 和 `allow-lan` 作为 clashT 管理的运行策略持久化，通过运行配置物化、真实 mihomo 校验、原子替换和热加载生效。
5. 系统代理第一版统一指向 clashT 管理的回环 `mixed-port`，不把 SOCKS 地址单独写入 Windows WinINet 设置。
6. 系统代理使用 Proxy Guard 保存启用前的完整原始状态。恢复采用所有权比较，只有当前值仍等于 clashT 写入值时才自动恢复，避免覆盖用户或其他软件的后续修改。
7. 手动停止核心、正常退出和核心异常时，先恢复系统代理再停止或恢复核心。强制结束后的残留状态在下一次启动时处理。
8. 批量测速使用有界并发、任务 ID、取消令牌和离散进度事件，不为每个节点创建无界线程或持续事件流。
9. 托盘、页面和 Dashboard 共用同一 Rust 服务与 Commands，不复制节点、模式或系统代理业务规则。
10. 阶段 3 只支持 Windows 当前用户的手动系统代理；PAC、TUN、规则编辑、连接监控和跨平台系统代理留给后续阶段。

## 1. 阶段目标

阶段 3 将阶段 2 已完成的“订阅或本地 YAML → 已校验 Profile → 活动配置 → mihomo”链路扩展为用户可以日常使用的代理控制面。完成后，用户应能查看策略组和节点、选择节点、测速、切换运行模式、启用系统代理，并在核心、应用或 Windows 网络状态变化后看到可信且可恢复的状态。

本阶段不是单独增加一个节点页面。节点、模式、LAN、系统代理、托盘和核心生命周期必须通过统一运行协调边界串联，避免出现以下静默不一致：

- UI 显示节点 A，mihomo 实际选中节点 B。
- UI 显示 Rule，活动配置或核心实际仍为 Global。
- UI 显示系统代理已启用，Windows 实际设置已被其他软件修改。
- Windows 指向 clashT 端口，但 mihomo 已停止或不健康。
- Profile 切换成功，但继续使用上一个 Profile 的失效节点选择。

### 1.1 必须完成

- 策略组和节点列表，覆盖 Select、URL-Test、Fallback 和 Load-Balance。
- 核心运行与停止状态下的安全节点目录。
- Select 组和 Global 模式入口的节点选择。
- 单节点测速、策略组测速和可取消的批量测速。
- Rule、Global 和 Direct 模式读取、切换、持久化和重启恢复。
- Windows 当前用户系统代理的读取、启用、关闭、状态检测和原始状态恢复。
- 可编辑、可校验、可恢复的系统代理绕过列表。
- 核心停止、异常退出、应用退出、强制结束后重启和外部代理修改场景的 Proxy Guard。
- `allow-lan` 开关、安全确认、配置物化和热加载。
- 托盘快速切换系统代理、运行模式和最近使用节点。
- 页面、托盘、核心和操作事件之间的状态同步。
- 有界后台任务、稳定错误码、敏感信息脱敏和阶段 3 验收证据。

### 1.2 用户可见能力

- 用户可以按策略组查看节点名称、类型、当前选择、延迟和可用状态。
- 用户可以搜索节点，并按名称、类型、延迟和可用性筛选或排序。
- 核心停止时仍可以查看当前 Profile 的脱敏节点目录并预选节点。
- 用户可以执行单项测速、组内测速、全部测速和取消测速。
- 用户可以切换 Rule、Global 和 Direct，重启后保持选择。
- 用户可以一键启用或关闭 Windows 系统代理，并编辑绕过列表。
- 用户启用系统代理时，如果核心尚未运行，应用会在确认活动 Profile 有效后启动核心、应用已保存节点选择，再写入 Windows 代理。
- 用户可以在设置页开启局域网连接，并看到明确的暴露风险说明。
- 托盘可以快速查看和切换当前状态，不要求打开主窗口。

### 1.3 不在本阶段实现

- PAC 地址、自动配置脚本和 WPAD 管理。
- 按协议分别配置 WinINet HTTP、HTTPS 和 SOCKS 地址。
- TUN、Wintun、路由、DNS Hijack 或 Windows Service。
- 规则编辑器、规则 Provider 管理和自定义测试 URL。
- 实时流量、连接列表、实时日志和诊断包。
- 节点收藏、跨设备同步和云端偏好。
- 自动选择“最快节点”的额外算法；URL-Test、Fallback 和 Load-Balance 继续由 mihomo 管理。
- macOS、Linux 和 ARM64 专项验收。
- 在应用退出后保持系统代理或 mihomo 后台运行。

## 2. 前置条件与当前约束

阶段 2 已于 2026-07-15 完成，当前实现提供：

- 固定 mihomo `v1.19.27` Sidecar、Controller Secret 和回环 Controller。
- `CoreManager` 启停、健康检查、异常恢复、配置测试和活动配置热加载。
- Profile 仓储、原始配置、已校验配置、活动配置及上一活动配置。
- Profile 下载、导入、生成、真实校验、切换、回滚和自动更新。
- Tauri Commands、Events、统一错误模型、托盘基础菜单、主题和中英文基础。

开发前必须正视以下现状：

1. `MihomoAdapter` 目前只有健康检查、配置测试和热加载，没有代理组、节点、模式或延迟接口。
2. `ConfigGenerator` 固定写入 `mixed-port: 7890`、`allow-lan: false` 和回环 `bind-address`，没有可持久化运行策略输入。
3. Profile 的 `generated.yaml` 与 `runtime/active.yaml` 在切换时直接复制，尚无“已校验 Profile + 当前运行策略”的物化步骤。
4. 当前节点选择没有持久化；Profile 切换或核心重启后无法恢复用户选择。
5. 设置模型只有主题、语言、核心自启动和关闭到托盘，尚无网络设置模型。
6. 托盘只有显示、隐藏、启停核心和退出，菜单状态未随运行状态动态更新。
7. 当前退出路径直接停止核心，没有系统代理恢复前置步骤。
8. 仓库中没有正式 Windows 系统代理实现；阶段 0 文档只定义了验证目标。
9. 当前 `create_subscription` 只创建元数据，下载、校验和首次激活仍需后续操作；阶段 3 必须在不破坏阶段 2 原子与回滚边界的前提下收敛首次使用主路径。

## 3. 成功条件与核心不变量

### 3.1 可验证成功条件

- 从一个已添加且已激活的 Profile 出发，用户可以通过“选择节点 → 启用代理”完成可用代理；首次添加订阅时，主路径不超过“添加订阅 → 选择节点 → 启用代理”三次主要提交操作。
- 任何时刻批量测速中的实际 HTTP 请求不超过配置的并发上限，取消后不再启动新请求。
- 模式或 LAN 切换失败时，网络设置、活动配置、Profile 索引和 mihomo 运行状态不会部分提交。
- clashT 启用系统代理前的 Windows 原始值可以在正常关闭时逐字段恢复。
- 如果代理被外部程序修改，clashT 不自动覆盖外部值，并向 UI 报告所有权丢失。
- mihomo 不健康时 Windows 不长期指向 clashT 的监听端口。
- 所有公共 DTO、Events、日志和验证记录不包含节点服务器地址、认证字段、Controller Secret 或完整 YAML。

### 3.2 不变量

1. 前端和托盘不得直接访问 mihomo、注册表、配置文件或 Secret。
2. Windows 系统代理启用前，活动 Profile 必须有效，核心必须健康，回环 `mixed-port` 必须可确认。
3. clashT 只有在持有有效 Proxy Guard 且当前系统值与已应用快照一致时才自动恢复原始代理。
4. Proxy Guard 必须先持久化 `prepared` 状态，再修改 Windows；不得先修改系统后补写备份。
5. 运行策略只通过结构化 YAML 修改，不使用字符串替换。
6. 模式、LAN 和 Profile 切换共享运行配置事务，不允许并发替换 `runtime/active.yaml`。
7. 节点选择只保存组名和节点名等非机密标识，不保存节点服务器或认证字段。
8. 所有 Controller 路径参数必须进行 URL segment 编码，前端不得提供 Controller URL 或测速 URL。
9. 长操作不得在 Tauri UI 线程执行，Events 不在持有业务锁时发出。
10. 核心停止或错误时，运行态 DTO 不得用上一次缓存伪装成当前 mihomo 状态。

## 4. 总体架构

```text
React Pages / Tray
        |
  Tauri Commands + Events
        |
  RuntimeControlService ------------------------------+
    |            |             |             |         |
ProxyCatalog  SelectionStore  RuntimePolicy  DelayJobs |
    |            |             |             |         |
    +------ MihomoAdapter -----+             |         |
                  |                          |         |
           mihomo Controller                |         |
                                             |         |
Profile generated.yaml -> RuntimeMaterializer          |
                              |                         |
                   RuntimeConfigTransaction            |
                              |                         |
                    runtime/active.yaml                 |
                                                        |
SystemProxyService -> WindowsProxyBackend -> WinINet/Registry
        |
   ProxyGuardRepository
```

`RuntimeControlService` 是阶段 3 的业务编排入口，负责：

- 查询在线或离线代理目录。
- 保存并应用节点选择。
- 编排模式和 LAN 的运行配置事务。
- 管理测速任务。
- 在启用系统代理时确保核心和选择均已就绪。
- 在停止核心、退出和异常恢复前后协调 Proxy Guard。

它不替代 `ProfileService` 或 `CoreManager`，也不直接解析 Tauri 参数。

## 5. 目标模块与文件

```text
src/
  pages/
    proxies/
      ProxiesPage.tsx
  features/
    proxies/
      ProxyGroupList.tsx
      ProxyNodeList.tsx
      ProxyToolbar.tsx
      DelayTestStatus.tsx
      useProxies.ts
    network/
      RuntimeModeControl.tsx
      SystemProxyControl.tsx
      LanAccessControl.tsx
      BypassListEditor.tsx
      useNetworkStatus.ts
  shared/api/
    proxies.ts
    network.ts
  shared/i18n/locales/
    en.json
    zh-CN.json

src-tauri/src/
  commands/
    proxy.rs
    network.rs
  core/
    adapter.rs
  runtime/
    mod.rs
    model.rs
    policy.rs
    materializer.rs
    coordinator.rs
    service.rs
  proxy/
    mod.rs
    catalog.rs
    selection.rs
    delay.rs
  system_proxy/
    mod.rs
    model.rs
    backend.rs
    windows.rs
    guard.rs
    service.rs
    reconciler.rs
  desktop/
    tray.rs
  profile/
    generator.rs
    switcher.rs
    service.rs
  settings/
    network.rs
  error.rs
  lib.rs
```

目录可按实现调整，但职责必须保持：

| 模块                       | 负责                                | 不负责                 |
| -------------------------- | ----------------------------------- | ---------------------- |
| `core::adapter`            | Controller 请求、响应解析和错误映射 | 持久化、托盘和 UI 状态 |
| `proxy::catalog`           | 在线响应或配置生成的公共节点目录    | 返回节点认证字段       |
| `proxy::selection`         | 按 Profile 保存组选择和最近使用项   | 直接热加载配置         |
| `proxy::delay`             | 测速任务、并发、取消和进度          | UI 排序和筛选          |
| `runtime::policy`          | 模式、LAN、端口和绕过偏好           | Windows 原始代理备份   |
| `runtime::materializer`    | 对已校验 Profile 应用受控运行策略   | 下载和更新订阅         |
| `runtime::coordinator`     | 串行化配置、核心和系统代理关键变更  | 执行慢速测速           |
| `system_proxy::backend`    | 系统状态读写和刷新抽象              | 业务恢复决策           |
| `system_proxy::guard`      | Guard 原子持久化和所有权比较        | 修改 mihomo 配置       |
| `system_proxy::service`    | 启用、恢复、冲突和生命周期编排      | Tauri 参数校验         |
| `system_proxy::reconciler` | 有界轮询、焦点恢复和状态事件        | 无条件覆盖外部设置     |
| `commands`                 | 参数边界、DTO 和 Event 调用         | 注册表和文件细节       |

## 6. 领域模型与持久化

### 6.1 公共代理模型

```rust
enum CatalogSource { Controller, ValidatedConfig }
enum ProxyGroupKind { Select, UrlTest, Fallback, LoadBalance, Global, Other }
enum ProxyAvailability { Unknown, Available, Timeout, Failed }

struct ProxyNodeSummary {
    name: String,
    proxy_type: String,
    delay_ms: Option<u32>,
    availability: ProxyAvailability,
}

struct ProxyGroupSummary {
    name: String,
    kind: ProxyGroupKind,
    current: Option<String>,
    selectable: bool,
    nodes: Vec<ProxyNodeSummary>,
}

struct ProxyCatalogDto {
    profile_id: String,
    source: CatalogSource,
    core_running: bool,
    groups: Vec<ProxyGroupSummary>,
    fetched_at: String,
}
```

公共模型只包含名称、类型、组关系、延迟和状态。以下字段禁止进入公共模型：

- 节点服务器地址和端口。
- UUID、密码、证书、私钥、公钥和插件参数。
- 完整代理链内部对象。
- Controller 原始 JSON 和配置 YAML 片段。

在线目录由 Controller 返回值转换；离线目录由 Rust 读取当前 Profile 的 `generated.yaml` 后只提取允许字段。离线目录中的延迟统一为未知，不复用可能过期的在线健康状态。

### 6.2 节点选择记录

```text
data/runtime-control/
  selections.json
```

```rust
struct SelectionStore {
    schema_version: u16,
    profiles: Map<ProfileId, ProfileSelections>,
}

struct ProfileSelections {
    groups: Map<String, String>,
    recent: Vec<RecentSelection>,
    updated_at: DateTime<Utc>,
}
```

- 选择记录使用原子写入。
- `recent` 每个 Profile 最多保留 8 项，按最近成功或离线确认选择排序。
- Profile 删除时同步删除选择记录。
- 组或节点不再存在时视为失效项，在下一次目录校验后移除。
- 核心停止时选择只更新意图；核心运行时先调用 Controller、重新读取确认，再提交持久化。
- Profile 切换或核心启动后逐组应用仍有效的 Select 选择；失效项产生非阻断警告，不回滚已成功的 Profile 切换。

### 6.3 运行策略

```text
data/runtime-control/
  network-settings.json
```

```rust
struct NetworkSettings {
    schema_version: u16,
    mode: RuntimeMode,
    allow_lan: bool,
    bypass: Vec<String>,
}

enum RuntimeMode { Rule, Global, Direct }
```

初始默认值：

- `mode = rule`
- `allow_lan = false`
- `bypass = ["localhost", "127.*", "<local>"]`

`mixed-port` 第一版固定为 `7890`，Controller 固定为回环地址，均不开放前端修改。`allow_lan = false` 时 `bind-address` 强制为 `127.0.0.1`；启用时使用 mihomo 支持的通配监听值。系统代理始终使用 `127.0.0.1:7890`，与 LAN 监听范围无关。

### 6.4 Proxy Guard

```text
data/runtime-control/
  proxy-guard.json
```

```rust
enum GuardPhase { Prepared, Applied, Restoring, OwnershipLost }

struct WindowsProxySnapshot {
    proxy_enable: bool,
    proxy_server: Option<String>,
    proxy_override: Option<String>,
    auto_config_url: Option<String>,
    auto_detect: Option<bool>,
}

struct ProxyGuard {
    schema_version: u16,
    guard_id: Uuid,
    phase: GuardPhase,
    original: WindowsProxySnapshot,
    applied: WindowsProxySnapshot,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}
```

Guard 保存原始值和 clashT 写入值的逐字段快照。即使阶段 3 不主动修改 PAC 与自动检测字段，也要读取并保留它们，确保恢复决策不会误判完整状态。Guard 文件使用当前用户私有权限、临时文件、落盘刷新和原子替换。

## 7. Mihomo Adapter 契约

阶段 3 扩展 `MihomoAdapter` 的最小接口：

```rust
trait RuntimeCoreAdapter {
    fn proxy_groups(&self) -> Result<Vec<ProxyGroup>, AppError>;
    fn select_proxy(&self, group: &str, proxy: &str) -> Result<(), AppError>;
    fn delay_test(&self, proxy: &str, timeout: Duration) -> Result<DelayResult, AppError>;
    fn runtime_mode(&self) -> Result<RuntimeMode, AppError>;
}
```

实现规则：

- 复用阶段 2 的回环 Controller 地址、Bearer Secret、`.no_proxy()` 和超时策略。
- 组名和节点名使用 URL segment 编码，不直接拼接原始字符串。
- 测速 URL 使用应用内固定、可审计的 HTTPS 地址；阶段 3 不接收前端自定义 URL。
- 单次测速默认超时 5 秒，可在 Rust 常量范围内调整，前端不能请求无限超时。
- Select 组允许人工切换；URL-Test、Fallback 和 Load-Balance 展示当前节点但默认只读。
- Global 模式使用 mihomo 暴露的 `GLOBAL` 组作为可选择入口，UI 使用本地化标签，不依赖硬编码展示顺序。
- 写操作返回成功后必须重新读取受影响组或模式进行确认。
- Controller 未启动、超时、拒绝、目标不存在、不可选择和测速失败使用不同稳定错误码。
- Controller 原始错误正文不得直接进入 Command、Event 或普通日志。

## 8. 运行配置物化与事务

### 8.1 物化边界

阶段 2 的 `generated.yaml` 继续表示“Profile 内容经过安全字段覆盖并通过 mihomo 校验”的稳定配置。阶段 3 增加运行物化步骤：

```text
generated.yaml
    + NetworkSettings(mode, allow_lan, fixed ports)
    -> candidate-active.yaml
    -> mihomo -t
    -> runtime/active.yaml
```

这样可以避免每次模式或 LAN 变化时批量重写全部 Profile，也确保旧 Profile 在下次切换时自动应用最新运行策略。

Profile 更新仍生成和校验 `generated.yaml`。Profile 切换、模式切换和 LAN 切换必须调用同一个 `RuntimeMaterializer`，不得直接复制旧的 `generated.yaml` 到活动路径。

### 8.2 事务步骤

运行策略或活动 Profile 变化时：

1. 获取 `RuntimeCoordinator` 写锁。
2. 读取目标 Profile、当前 `NetworkSettings` 和切换前状态。
3. 结构化解析目标 `generated.yaml`。
4. 最后写入 clashT 管理的 `mode`、`allow-lan`、`bind-address`、`mixed-port`、Controller 和 Secret 字段。
5. 将结果写入隔离候选文件。
6. 使用固定 mihomo 执行配置测试。
7. 保存 `previous-active.yaml` 并原子替换 `active.yaml`。
8. 核心运行时执行热加载和健康确认；停止时不启动核心。
9. 热加载失败则恢复上一活动配置并再次热加载。
10. 成功后才提交 Profile 索引或 `NetworkSettings`。
11. 释放锁后发出 Event，并重新读取在线模式和策略组。

任何失败路径都不得留下“设置已更新但活动配置未更新”或“活动文件已更新但核心运行旧配置”的静默状态。

### 8.3 与节点选择的关系

- 配置热加载可能重置策略组当前选择，因此事务成功后重新应用目标 Profile 的有效保存选择。
- 选择重放失败不回滚已成功的配置事务，因为订阅可能已经删除该节点；失败项作为警告返回并从选择存储移除。
- 用户直接选择节点时不重写 YAML，不触发完整配置热加载。

## 9. 节点目录、选择与测速

### 9.1 目录加载

- 核心运行且健康：从 Controller 读取在线目录，返回真实当前选择。
- 核心停止：从活动 Profile 的已校验配置构建离线目录，并叠加已保存选择意图。
- 核心启动中、停止中或错误：返回明确状态；可在配置有效时同时返回离线目录，但不得标记为在线。
- 没有活动 Profile：返回 `profile_required` 和引导添加 Profile 的空状态。
- Profile 更新、切换、核心状态或选择变化后使前端查询缓存失效。

### 9.2 选择流程

在线选择：

1. 校验 Profile、组和节点名长度。
2. 从在线目录确认组可选择且节点属于该组。
3. 调用 Controller 切换。
4. 重新读取组并确认 `current` 等于目标节点。
5. 原子保存选择与最近使用记录。
6. 发出 `proxy://selection-changed`。

离线选择：

1. 从已校验配置确认组和节点关系。
2. 保存选择意图和最近使用记录。
3. 返回 `pending_apply = true`。
4. 核心启动或 Profile 激活后应用并确认。

### 9.3 测速任务

```rust
struct DelayJob {
    id: Uuid,
    profile_id: ProfileId,
    targets: Vec<String>,
    concurrency: usize,
    cancellation: CancellationToken,
}
```

- 单节点测速可直接返回结果，但仍使用统一超时和错误分类。
- 组内和全部测速创建任务并立即返回 `job_id`。
- 默认并发上限为 8，硬上限也为 8；未来调整必须有压力测试依据。
- 对多个策略组共享的相同节点按名称去重，每个任务只请求一次。
- 任务开始前固定 Profile ID；Profile 切换后取消旧任务并忽略迟到事件。
- Event 只包含任务 ID、Profile ID、节点名、状态、延迟和计数，不包含底层地址。
- 进度事件按单节点完成发送，但 UI 合并渲染；不得按网络读取块发送。
- 取消后已发出的请求允许自然结束，但不再启动新请求，最终发送 `cancelled`。
- 同一 Profile 同时只允许一个批量任务；新的显式任务可以先取消旧任务再启动。
- 任务完成、取消或失败后从注册表移除，避免长期增长。

## 10. Windows 系统代理设计

### 10.1 作用域与写入值

- 作用域为当前 Windows 用户，不要求管理员权限。
- 后端读取和写入 WinINet 当前用户的手动代理相关状态，并触发设置变化与刷新通知。
- clashT 应用值为：
  - `ProxyEnable = true`
  - `ProxyServer = 127.0.0.1:7890`
  - `ProxyOverride =` 规范化后的绕过列表
- 不主动清除 PAC URL 或自动检测值。启用前如果检测到与手动代理冲突的自动配置，UI 提示其优先级和限制；阶段 3 不替用户修改该配置。
- `sysproxy` 或其他依赖只有在固定版本、许可证、维护状态和读写语义审核通过后才能采用；否则实现最小 Windows 后端。业务层只依赖 `WindowsProxyBackend` 接口。

### 10.2 启用事务

1. 获取运行协调锁和系统代理操作锁。
2. 确认活动 Profile 有效。
3. 如果核心停止，启动核心；如果核心错误，返回可恢复错误。
4. 应用当前 Profile 的有效节点选择并确认核心健康。
5. 读取系统代理完整快照。
6. 若存在未处理 Guard，先执行启动恢复或所有权判定，不覆盖旧 Guard。
7. 生成 clashT 应用快照。
8. 原子写入 `prepared` Guard。
9. 写入 Windows 并刷新 WinINet。
10. 重新读取并逐字段确认应用值。
11. 将 Guard 更新为 `applied`。
12. 更新内存会话意图并发出状态 Event。

如果第 9 至 11 步失败，立即尝试恢复原始快照。恢复成功后删除 Guard 并返回启用失败；恢复失败则保留 Guard、进入高优先级错误状态并提示用户检查 Windows 代理设置。

### 10.3 关闭与恢复

1. 读取 Guard 和当前 Windows 快照。
2. Guard 不存在时不猜测原始值；报告当前代理为外部状态。
3. 当前快照等于 Guard 的 `applied` 时，将 Guard 标记为 `restoring`，写回 `original` 并刷新。
4. 重新读取确认恢复成功后删除 Guard。
5. 当前快照不等于 `applied` 时，不写回 `original`，将 Guard 标记为 `ownership_lost`，向 UI 报告外部修改。
6. 用户再次明确启用时，可将当前外部值作为新的原始快照创建新 Guard；旧的所有权丢失记录只保留脱敏诊断摘要，不无限累积。

`关闭系统代理` 的含义是恢复启用前状态，而不是固定写成“关闭”。如果用户原来就使用另一个代理，恢复后该代理应重新生效。

### 10.4 生命周期策略

| 场景                         | 系统代理处理                                       | 核心处理                 |
| ---------------------------- | -------------------------------------------------- | ------------------------ |
| 用户手动停止核心             | 先恢复代理                                         | 再停止核心               |
| 正常退出应用                 | 先恢复代理                                         | 再停止核心并退出         |
| 核心异常退出                 | 立即恢复代理，保留本次会话启用意图                 | 执行现有有限恢复         |
| 核心恢复成功                 | 重新应用节点选择并确认健康后，可按会话意图重新启用 | 保持运行                 |
| 核心恢复失败                 | 保持系统代理已恢复                                 | 核心进入 Error           |
| 客户端被强制结束             | 无法即时执行                                       | 下次启动处理残留 Guard   |
| 应用启动发现 `applied` Guard | 当前值仍等于应用值时先恢复原始值                   | 恢复完成后再处理自动启动 |
| Windows 值被外部修改         | 标记所有权丢失，不覆盖                             | 不受影响                 |

阶段 3 不支持应用退出后保持代理运行，因此所有正常退出路径都必须恢复系统代理。

### 10.5 状态模型与对账

```rust
enum SystemProxyOwnership { None, Managed, External, Lost }
enum SystemProxyPhase { Disabled, Enabling, Enabled, Restoring, Conflict, Error }

struct SystemProxyStatusDto {
    phase: SystemProxyPhase,
    ownership: SystemProxyOwnership,
    effective: bool,
    server: Option<String>,
    bypass: Vec<String>,
    core_ready: bool,
    last_error_code: Option<String>,
}
```

状态由 Windows 实际值、Guard 和核心健康共同计算，不单独相信前端开关或内存布尔值。

`SystemProxyReconciler` 在应用运行期间使用单个可取消后台任务：

- 系统代理受 clashT 管理时，每 3 秒读取一次状态。
- 主窗口重新获得焦点、系统恢复和网络变化信号到达时立即对账。
- 状态未变化时不发 Event。
- 检测到外部修改时标记所有权丢失并停止高频管理轮询。
- 应用退出时取消任务，不遗留后台线程。

周期读取是状态一致性的保底方案；如果后续验证 Windows 通知接口可靠，可增加事件触发，但不能删除启动和周期对账。

## 11. 绕过列表与 LAN 安全

### 11.1 绕过列表

- UI 按条目编辑，Rust 负责去空白、去重和序列化为 Windows 分号格式。
- 单项最长 255 字符，总长度不超过 4096 字符，最多 128 项。
- 拒绝控制字符、换行和内嵌分号。
- 支持 Windows 常见主机、通配符和 `<local>` 形式，不扩展为自定义正则表达式。
- 保存绕过列表不会自动启用系统代理。
- 系统代理正在启用时修改绕过列表，必须复用 Guard 所有权规则：只更新 `applied` 快照，不覆盖 `original`。
- 写入失败时恢复修改前应用快照和设置文件。

### 11.2 LAN 开关

- 默认关闭。
- 开启前 UI 必须展示“代理端口将对局域网可见”的确认说明。
- Command 同时接收 `confirmed = true`，避免其他前端调用绕过确认。
- 开启后设置 `allow-lan: true` 和通配监听；关闭后恢复 `allow-lan: false` 与回环监听。
- LAN 切换使用第 8 节的完整配置事务和真实 mihomo 校验。
- LAN 设置不修改 Windows 防火墙，不承诺跨子网可达；UI 应明确说明防火墙可能阻止连接。
- 系统代理服务器仍固定为回环地址，不因 LAN 开启而写入局域网 IP。

## 12. Commands、Events 与错误码

### 12.1 Commands

```text
get_proxy_catalog
select_proxy
test_proxy_delay
start_delay_test
cancel_delay_test

get_network_status
set_runtime_mode
update_proxy_bypass
set_allow_lan
enable_system_proxy
disable_system_proxy
```

约束：

- 列表 Command 返回一次性 DTO；前端使用 Event 触发重新读取，不通过 Event 传完整目录。
- `select_proxy` 只接受 Profile ID、组名和节点名。
- `start_delay_test` 只接受目标范围，不接受 URL、Controller 地址或任意超时。
- `enable_system_proxy` 不接受代理服务器地址；服务器由受控运行配置决定。
- 所有字符串在 Rust 边界限制长度并拒绝空值或控制字符。

### 12.2 Events

```text
proxy://catalog-changed
proxy://selection-changed
proxy://delay-progress
proxy://delay-finished
network://mode-changed
network://settings-changed
system-proxy://status-changed
```

Events 只包含 ID、离散状态、计数、延迟和稳定错误码。页面挂载和卸载必须正确清理监听；迟到的测速事件通过 `job_id` 和 `profile_id` 丢弃。

### 12.3 新增错误码

```text
core_not_running
controller_unavailable
proxy_group_not_found
proxy_node_not_found
proxy_group_not_selectable
proxy_selection_unconfirmed
delay_test_timeout
delay_job_conflict
delay_job_not_found
invalid_runtime_mode
runtime_policy_commit_failed
invalid_proxy_bypass
lan_confirmation_required
system_proxy_read_failed
system_proxy_write_failed
system_proxy_refresh_failed
system_proxy_guard_corrupt
system_proxy_restore_failed
system_proxy_ownership_lost
system_proxy_core_unavailable
```

错误消息必须可本地化、可执行且脱敏。底层注册表路径、用户目录、节点地址、Secret 和原始 Controller 响应不发送到前端。

## 13. 并发、锁与事件顺序

### 13.1 锁域

- `RuntimeCoordinator`：Profile 切换、活动配置物化、模式、LAN、核心启停和系统代理启停的高层串行边界。
- `ProfileService`：沿用阶段 2 Profile 仓储锁。
- `CoreManager`：沿用核心状态锁。
- `SystemProxyService`：Guard 与 Windows 状态写操作锁。
- `DelayJobRegistry`：只保护任务表，不进入运行配置或系统代理锁域。

### 13.2 固定顺序

需要多个锁时统一使用：

```text
RuntimeCoordinator
  -> NetworkSettings / SelectionStore
  -> ProfileService
  -> CoreManager
  -> SystemProxyService
```

- 不得持有 `CoreManager` 锁执行长时间批量测速。
- 不得在持有任何业务锁时调用 `emit`。
- Controller 单次请求使用短生命周期 Adapter 快照，不让 HTTP 请求持有仓储锁。
- 启用系统代理在同一个高层操作中阻止并发停止核心；Windows IO 前后都检查核心状态。
- Profile 切换会取消旧 Profile 测速任务，并在提交后重建托盘菜单。

### 13.3 事件顺序

- 状态先持久化或完成系统写入，再发 Event。
- 配置事务成功：`profile active/mode/settings changed` → 选择重放 → `catalog-changed`。
- 系统代理启用：Guard `applied` 且读回确认后才发 `enabled`。
- 恢复失败先持久化 Guard 错误状态，再发高优先级状态 Event。
- 前端收到 Event 后重新调用查询 Command，以查询结果为准。

## 14. 前端与托盘设计

所有新增页面和组件必须遵循 `design/FRONTEND_DESIGN_PROMPT.md`，并以 `design/clashT主界面设计风格.png` 的深海军蓝、蓝紫冷光、高密度桌面控制台视觉语言为准。

### 14.1 信息架构

- 新增 `/proxies` 路由和侧栏“代理节点”入口。
- 页面顶部紧凑工具栏包含：Profile、搜索、筛选、排序、刷新和批量测速。
- 主内容采用两栏：左侧策略组列表，右侧节点列表；中等宽度下压缩左栏，窄窗口改为组选择器，不依赖横向滚动。
- 节点行展示真实字段：名称、类型、所属组、延迟、可用状态和当前选择。
- Rule、Global、Direct 使用紧凑分段控件；模式状态同时显示文字和图标。
- 系统代理开关放在全局可见但克制的位置，并在设置页提供完整状态与绕过列表。
- LAN 开关仅放在网络设置区，不与日常系统代理开关并列为同等推荐操作。
- Dashboard 只增加当前 Profile、当前模式、当前节点和系统代理状态的真实摘要，不在阶段 3 伪造流量图表。

### 14.2 关键状态

- `loading`：目录骨架或行内加载，保留布局稳定。
- `offline catalog`：明确标记“核心未运行，选择将在启动后应用”。
- `empty`：区分无 Profile、Profile 无策略组和筛选无结果。
- `testing`：显示完成数、总数、取消按钮和节点行内状态。
- `error`：稳定错误说明和重试/打开设置等可执行动作。
- `pending selection`：离线预选但尚未由核心确认。
- `system proxy conflict`：显示外部程序已修改，禁止用绿色已连接状态。
- `disabled`：不可选择的自动策略组保留可读当前节点和解释。
- `success`：只在 Controller 或 Windows 读回确认后展示。

所有状态不能只靠颜色表达。列表和工具栏支持键盘操作，焦点环清晰；测速动态尊重 `prefers-reduced-motion`。中英文文本不得依赖固定宽度截断关键操作。

### 14.3 三步主路径

以首次使用为例：

1. 在 Profile 页面提交订阅；同一次用户操作在后台完成创建、下载、生成和校验。仅当当前没有活动 Profile 时，将首个有效 Profile 设为活动项，但不因为 Profile 切换隐式启动核心。下载或校验失败时保留可重试的失败 Profile，不生成活动配置。
2. 在节点页使用离线目录选择一个 Select 节点，保存待应用意图。
3. 点击“启用系统代理”；该明确操作负责启动核心、应用并确认节点选择、再启用 Windows 代理。

任一步失败都停留在可恢复状态，尤其不得在核心或节点选择未就绪时写入 Windows 代理。

### 14.4 托盘

托盘菜单动态包含：

- 显示/隐藏窗口。
- 系统代理启用/关闭及状态标记。
- Rule、Global、Direct 单选项。
- 当前 Profile 的最近 8 个成功或待应用节点，按策略组分层。
- 启动/停止核心。
- 退出 clashT。

菜单由状态快照重建或更新，复用 Commands 对应的服务入口。核心未运行时，节点项允许保存待应用选择；自动策略组只展示不可点击状态。托盘操作失败时使用系统通知或打开窗口后的全局反馈，不静默吞掉错误。菜单文案随当前语言更新。

### 14.5 视觉自检

- [ ] 页面延续深海军蓝、蓝紫冷光的专业桌面控制台风格。
- [ ] 策略组、节点、模式和系统代理具有清晰层级，不使用通用后台表格模板。
- [ ] 成功青绿只用于已确认的核心和系统代理状态。
- [ ] 延迟、超时、失败和未知不只靠颜色区分。
- [ ] 加载、离线、空数据、错误、取消和冲突状态完整。
- [ ] 中英文和窄窗口下核心操作不被遮挡或强制横向滚动。
- [ ] 键盘焦点、减少动态效果和对比度符合规范。
- [ ] 未增加无数据来源的地图、流量、连接或装饰图表。

## 15. 开发关卡

### 15.1 关卡一：Controller 契约与公共模型

主要工作：

- 增加代理组、选择、延迟和模式 Controller 契约。
- 建立公共模型、错误分类、URL 编码和脱敏测试。
- 使用固定 mihomo 与 Select、URL-Test、Fallback、Load-Balance 夹具做契约测试。

完成条件：

- 在线目录、选择确认、三种模式和正常/超时测速可重复验证。
- 原始 Controller JSON 不穿透到 Commands。
- 证据写入 `docs/validation/stage-3/controller-contracts.md`。

### 15.2 关卡二：运行策略、物化与事务

主要工作：

- 增加 `NetworkSettings`、版本化仓储和迁移。
- 实现 `RuntimeMaterializer` 和统一配置事务。
- 让 Profile 切换和更新后的活动提交应用最新运行策略。
- 实现 Rule、Global、Direct 和 LAN 的停止/运行状态事务。

完成条件：

- 模式和 LAN 重启后保持。
- 热加载或持久化失败可以恢复上一配置和设置。
- 证据写入 `docs/validation/stage-3/runtime-policy.md`。

### 15.3 关卡三：节点目录、选择与恢复

主要工作：

- 实现在线/离线目录和选择仓储。
- 实现在线确认、离线待应用、启动重放和 Profile 隔离。
- Profile 删除清理、配置更新失效选择清理和托盘最近项。

完成条件：

- 核心停止时可预选，启动后得到 Controller 确认。
- Profile 切换不串用选择，失效选择不破坏切换。
- 证据写入 `docs/validation/stage-3/proxy-selection.md`。

### 15.4 关卡四：有界测速

主要工作：

- 实现单项、组内和全部测速。
- 增加任务注册、去重、并发上限、取消和进度事件。
- 覆盖 Profile 切换、核心停止和迟到响应。

完成条件：

- 压力测试证明并发不超过 8，取消后不再启动新请求。
- UI 不因大量节点事件阻塞或持续增长内存。
- 证据写入 `docs/validation/stage-3/delay-testing.md`。

### 15.5 关卡五：Windows 后端与 Proxy Guard

主要工作：

- 固定并审核系统代理技术路径。
- 实现 Windows 当前用户状态读取、写入、刷新和读回确认。
- 实现 Guard 原子持久化、所有权比较、恢复和损坏处理。
- 覆盖关闭、已有外部代理、PAC、绕过列表和非 ASCII 数据。

完成条件：

- 原始值逐字段恢复，外部修改不会被覆盖。
- 普通权限可运行，Guard 损坏不会静默改系统设置。
- 证据写入 `docs/validation/stage-3/system-proxy-guard.md`。

### 15.6 关卡六：生命周期与状态对账

主要工作：

- 将 Proxy Guard 接入核心停止、异常恢复、应用退出和启动恢复。
- 实现会话启用意图和恢复后安全重启用。
- 实现有界状态对账、焦点/恢复触发和外部修改检测。

完成条件：

- 核心不健康时不长期遗留 clashT 系统代理。
- 强制结束后下次启动能够恢复，网络切换后 UI 与 Windows 一致。
- 证据写入 `docs/validation/stage-3/lifecycle-recovery.md`。

### 15.7 关卡七：页面、Dashboard 与托盘

主要工作：

- 增加 Proxies 页面、网络设置组件和 Dashboard 真实摘要。
- 增加 Commands/Events hooks、中英文和可访问性测试。
- 将首次订阅提交编排为创建、下载、生成、校验和无活动项时的首次激活，后续 Profile 仍由用户明确切换。
- 动态托盘模式、系统代理和最近节点菜单。
- 对照前端规范和参考图完成视觉自检。

完成条件：

- 三步主路径、键盘操作、中英文、主题和窄窗口通过。
- 页面与托盘调用同一服务，状态读回一致。
- 证据写入 `docs/validation/stage-3/proxy-ui-tray.md`。

### 15.8 关卡八：安全、稳定性与阶段收口

主要工作：

- 并发竞争、强制结束、Guard 损坏、外部代理竞争和长时间运行测试。
- 敏感信息金丝雀扫描。
- Windows x64 Release 构建和真实代理流量人工验收。
- 汇总阶段证据、问题和退出结论。

完成条件：

- 阻断和高严重级别问题关闭。
- 自动化质量链、真实 Sidecar 和 x64 Release 通过。
- 证据写入 `docs/validation/stage-3/completion.md`。

每个关卡必须同时交付实现、自动化测试和可复核证据，不在阶段末补写历史。

## 16. 测试策略

### 16.1 Rust 单元测试

- Controller DTO 转换、未知类型容错和 URL segment 编码。
- 在线/离线目录只暴露允许字段。
- 选择仓储原子写入、损坏恢复、Profile 隔离、最近项上限和失效清理。
- 运行策略版本、默认值、迁移和输入校验。
- 结构化物化的字段优先级、确定性和安全覆盖。
- 配置事务在测试、替换、热加载、设置提交和回滚各点失败。
- 单项测速超时、批量去重、并发上限、取消和注册表清理。
- Windows 快照序列化、应用值生成和绕过列表转换。
- Guard `prepared`、`applied`、`restoring`、`ownership_lost` 状态转换。
- 当前值匹配与不匹配时的恢复决策。
- 系统代理读、写、刷新和读回失败路径。
- 锁顺序和 Event 在释放锁后发送。

### 16.2 前端测试

- 在线、离线、空、加载、错误和冲突目录状态。
- 策略组选择、节点搜索、筛选、排序和当前项展示。
- 离线选择的待应用标记。
- 单节点、批量测速进度、取消和迟到事件忽略。
- 三种模式、系统代理和 LAN 确认交互。
- 绕过列表校验与错误关联。
- 托盘状态快照对应的菜单模型测试。
- Commands 和 Events DTO 契约及监听清理。
- 中文、英文、键盘导航、焦点、窄窗口和减少动态效果。

### 16.3 真实 Sidecar 集成测试

- 读取 Select、URL-Test、Fallback、Load-Balance 和 GLOBAL。
- 在线选择后重新读取确认。
- Rule、Global、Direct 配置事务与重启恢复。
- 正常、超时和不可用节点测速。
- Profile 切换后应用对应选择，不串用旧 Profile。
- LAN 开关热加载后监听范围符合配置。
- 系统代理启用前核心健康，核心停止前代理已恢复。

### 16.4 Windows 集成与人工验收

至少覆盖以下初始环境：

| 初始状态                 | 必测结果                               |
| ------------------------ | -------------------------------------- |
| 系统代理关闭             | 启用后指向 clashT，关闭后恢复关闭      |
| 已有其他手动代理         | clashT 关闭后完整恢复原代理和绕过列表  |
| 有 PAC URL 或自动检测    | 不静默清除，展示限制并保持原值         |
| 含 Unicode/长绕过列表    | 可往返读取，超限时在写入前拒绝         |
| 外部程序在运行中修改代理 | clashT 检测冲突且不覆盖外部值          |
| 核心异常退出并恢复       | 代理先恢复，核心健康后按会话意图重启用 |
| 客户端强制结束           | 下次启动识别 Guard 并恢复              |
| Wi-Fi/有线网络切换       | Windows 实际状态与 UI 在对账周期内一致 |
| 睡眠后恢复               | 立即重新读取，不用缓存显示已连接       |

人工验收还包括：

- 添加订阅、离线选节点、启用代理三步主路径。
- 浏览器通过系统代理访问测试站点，关闭后恢复原网络行为。
- 托盘切换节点、模式和系统代理。
- LAN 开启警告、监听验证和关闭恢复。
- 1440×900、窄窗口、中文、英文、深色和浅色主题。

### 16.5 质量命令

```powershell
npm run check
cargo fmt --manifest-path src-tauri/Cargo.toml -- --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml
npm run tauri build -- --target x86_64-pc-windows-msvc --no-bundle
```

## 17. 验证证据目录

```text
docs/validation/stage-3/
  foundation.md
  controller-contracts.md
  runtime-policy.md
  proxy-selection.md
  delay-testing.md
  system-proxy-guard.md
  lifecycle-recovery.md
  proxy-ui-tray.md
  security-scan.md
  stability.md
  final-build.md
  summary.md
  completion.md
```

证据不得包含真实订阅 URL、节点地址、节点认证字段、Controller Secret、用户注册表导出或完整本地路径。Windows 原始代理值只记录脱敏结构和结果。

## 18. 建议提交顺序

1. `feat: add mihomo proxy control contracts`
2. `feat: materialize runtime network policy`
3. `feat: persist proxy group selections`
4. `feat: run cancellable bounded delay tests`
5. `feat: guard Windows system proxy state`
6. `feat: reconcile proxy lifecycle recovery`
7. `feat: add proxy controls and tray actions`
8. `test: cover stage 3 security and stability`
9. `docs: complete stage 3 validation`

每个提交只暂存当前关卡相关文件，提交前检查暂存列表，不使用 `git add .` 或 `git add -A`。

## 19. 阶段总验收清单

### 19.1 Controller 与目录

- [ ] 固定 mihomo 的代理组、选择、模式和测速契约通过。
- [ ] Select、URL-Test、Fallback、Load-Balance 和 GLOBAL 正确转换。
- [ ] 在线和离线目录都不暴露节点认证或服务器字段。
- [ ] Controller 错误正文和 Secret 不进入公共边界。

### 19.2 运行策略

- [ ] Rule、Global、Direct 在运行和停止状态均可设置。
- [ ] 模式与 LAN 通过配置物化和真实校验生效。
- [ ] Profile 切换总是应用最新运行策略。
- [ ] 任一事务失败能恢复设置、活动文件和核心状态。

### 19.3 节点与测速

- [ ] 在线选择得到 Controller 读回确认。
- [ ] 离线选择在核心启动后应用并确认。
- [ ] Profile 间选择隔离，失效选择安全清理。
- [ ] 批量测速并发不超过 8，可取消且不泄漏任务。
- [ ] Profile 切换后迟到事件不会污染当前页面。

### 19.4 系统代理

- [ ] 启用前 Guard 已持久化且核心健康。
- [ ] Windows 写入后完成刷新和读回确认。
- [ ] 关闭恢复原始值而不是固定默认值。
- [ ] 外部修改不会被 clashT 覆盖。
- [ ] Guard 损坏或恢复失败会阻止危险写入并明确报错。
- [ ] 普通权限下完成当前用户代理管理。

### 19.5 生命周期

- [ ] 手动停核和正常退出前先恢复系统代理。
- [ ] 核心异常时代理及时恢复，恢复成功后可按会话意图重启用。
- [ ] 强制结束后下次启动能处理残留 Guard。
- [ ] 网络切换、窗口聚焦和睡眠恢复后状态重新读取。
- [ ] 后台对账任务可取消且状态不变时不产生事件风暴。

### 19.6 UI 与托盘

- [ ] 三步主路径通过。
- [ ] 页面覆盖加载、离线、空、错误、取消、冲突和成功状态。
- [ ] 托盘、Dashboard 和页面使用同一状态来源。
- [ ] 中英文、键盘、主题、窄窗口和减少动态效果通过。
- [ ] 对照前端设计提示词和参考图完成视觉自检。

### 19.7 阶段收口

- [ ] Rust 和前端质量链通过。
- [ ] 真实 Sidecar 契约与集成测试通过。
- [ ] Windows 系统代理矩阵通过。
- [ ] x64 Release 构建通过。
- [ ] 敏感信息扫描通过。
- [ ] 阻断和高严重级别问题全部关闭并回归。
- [ ] `docs/validation/stage-3/` 证据和结论归档。

## 20. 风险与应对

| 风险                           | 影响                        | 应对                                                      |
| ------------------------------ | --------------------------- | --------------------------------------------------------- |
| 外部软件与 clashT 竞争系统代理 | 覆盖用户设置或 UI 失真      | Guard 所有权比较、周期对账、冲突时停止写入                |
| 客户端强制结束                 | Windows 残留不可用代理      | `prepared`/`applied` Guard、下次启动优先恢复              |
| 核心崩溃时代理仍启用           | 用户网络中断                | 异常事件先恢复代理，健康恢复后再按会话意图启用            |
| 模式或 LAN 只改内存            | 重启后回退或状态不一致      | 运行策略持久化、活动配置物化和事务提交                    |
| Profile 切换复制旧策略         | 新 Profile 恢复旧模式或 LAN | 所有激活路径统一经过 `RuntimeMaterializer`                |
| 批量测速无界并发               | UI 卡顿、句柄和网络资源耗尽 | 并发硬上限 8、去重、取消和任务注册清理                    |
| 节点名称含特殊字符             | Controller 路径错误或注入   | URL segment 编码、长度和控制字符校验                      |
| 节点 DTO 泄漏凭据              | 订阅隐私泄漏                | 允许字段映射、序列化测试和金丝雀扫描                      |
| 热加载重置选择                 | 用户节点与 UI 不一致        | 配置事务后重放选择并重新读取目录                          |
| Guard 文件损坏                 | 无法确定原始代理            | 阻止自动覆盖、保留损坏备份、引导用户检查系统设置          |
| PAC 与手动代理优先级复杂       | 应用值写入但流量未经过代理  | 不清除 PAC，启用前提示，状态 DTO 区分“已写入”和“实际可用” |
| LAN 开启扩大暴露面             | 局域网未授权访问            | 默认关闭、双层确认、受控字段和明确防火墙说明              |
| 托盘与页面重复业务逻辑         | 状态分叉                    | 共用服务入口，托盘只构建菜单和触发操作                    |

## 21. 阶段退出条件

只有同时满足以下条件，阶段 3 才可以标记完成：

1. 策略组、节点列表、在线/离线选择和选择恢复流程完整。
2. 单节点、组内和全部测速具有超时、有界并发、取消和进度反馈。
3. Rule、Global、Direct 和 LAN 通过已校验运行配置事务生效并持久化。
4. Windows 系统代理可以读取、启用、确认、恢复和检测外部修改。
5. 正常退出、核心异常和强制结束后重启均不会长期遗留 clashT 的不可用代理。
6. Profile 切换、模式、节点、核心和系统代理状态在页面、Dashboard 与托盘中一致。
7. 用户可以在三次主要提交操作内完成首次订阅添加、节点选择和代理启用。
8. 普通日志、DTO、Events、测试输出和验收证据通过敏感信息扫描。
9. Windows x64 Release 构建、固定 mihomo 集成测试和系统代理验收矩阵通过。
10. 阻断和高严重级别问题关闭，输出以下结论之一：

- `通过：进入阶段 4`
- `有条件通过：完成列明整改后进入阶段 4`
- `不通过：调整运行控制或 Proxy Guard 方案后重新验证`

## 22. 阶段完成产出

- mihomo 策略组、节点、选择、模式和测速适配层。
- 在线与离线脱敏节点目录。
- Profile 级节点选择和最近使用记录。
- 可取消、有界并发的批量测速服务。
- 持久化运行策略和统一活动配置物化事务。
- Windows 当前用户系统代理后端。
- Proxy Guard、所有权比较、生命周期恢复和状态对账。
- 绕过列表和 LAN 安全设置。
- Proxies 页面、Dashboard 摘要、网络设置和动态托盘菜单。
- Rust、前端、真实 Sidecar 和 Windows 系统代理测试。
- Windows x64 Release 构建记录。
- `docs/validation/stage-3/` 完整验收证据。
- 提供给阶段 4 的可信当前节点、模式、核心与系统代理状态边界。
