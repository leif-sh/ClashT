# clashT 阶段 5：实验性 Windows TUN Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use `superpowers:subagent-driven-development` (recommended) or `superpowers:executing-plans` to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 通过必须提权的 per-machine 安装器统一部署客户端与特权服务，在不提升 React/Tauri 日常进程权限、不破坏普通系统代理路径的前提下，交付默认关闭、可升级、可恢复、可卸载的 Windows x64 实验性 TUN。

**Architecture:** MSI 与 NSIS 均以 per-machine 模式把 `clasht.exe`、按需运行的 `clashTService` 和固定 mihomo 原子部署到受保护的 Program Files，任一服务安装步骤失败都会回滚整个客户端安装。LocalSystem 服务管理专用 mihomo、Wintun、路由和 DNS 防泄漏状态；普通权限应用只通过带 ACL、版本和消息认证的本机命名管道发送固定语义命令，并用一个 TUN 编排事务串联配置物化、核心所有权切换、系统代理恢复、监控重连和失败回退。

**Tech Stack:** Rust stable、Tauri 2、React 19、TypeScript、mihomo `v1.19.27`、Windows Service Control Manager、Win32 Named Pipes/IP Helper API、`windows-service = 0.8.1`、serde/serde_json、HMAC-SHA256、Vitest、Cargo tests、Windows 10/11 x64

## Global Constraints

- TUN 必须默认关闭，并在所有界面明确标记“实验功能”。
- MSI 与 NSIS 必须采用 per-machine 安装并强制注册版本匹配的 `clashTService`；服务安装失败时客户端安装整体失败。
- React/WebView、Tauri 主进程和普通代理模式不得要求管理员权限。
- LocalSystem 服务不得从 `%LOCALAPPDATA%`、用户 Profile 目录、临时目录或其他普通用户可写路径执行 EXE/DLL。
- 服务只能接受固定协议命令；不得接受任意可执行路径、命令行、工作目录、Controller 地址或 Shell 片段。
- 普通核心和特权核心在任意时刻最多运行一个；所有切换都持有 `RuntimeCoordinator`。
- TUN 活跃时系统代理必须处于已恢复状态；不能同时宣称两种接管模式均已启用。
- 更新安装、Profile 写入、节点/模式切换、系统代理和 TUN 切换共用同一变更门禁。
- 任何异常退出、休眠恢复、网络切换、服务升级或卸载都不得删除非 clashT 创建的路由、DNS、防火墙或网卡状态。
- IPC、日志、事件和诊断包不得暴露 Controller Secret、IPC Secret、原始 YAML、订阅 URL、节点凭据或原始系统网络快照。
- 固定 mihomo `v1.19.27` 已内嵌 Wintun；阶段 5 不旁加载独立 `wintun.dll`，只记录并验证其来源、版本、哈希和再分发依据。
- 阶段 3 的 PAC/AutoDetect 恢复缺陷和剩余 Windows 人工矩阵继续作为发布门禁；阶段 5 不得将其改写为已通过。
- 前端实现必须遵循 `design/FRONTEND_DESIGN_PROMPT.md`，并完成其中的视觉一致性自检。

---

> 文档版本：0.1
>
> 更新日期：2026-07-22
>
> 上级规划：`docs/clasht-development-plan.md`
>
> 已批准规格：`docs/superpowers/specs/2026-07-20-stage-5-mandatory-tun-service-design.md`
>
> 前置阶段：`docs/stage-4-monitoring-diagnostics-plan.md`、`docs/stage-6-release-update-plan.md`
>
> 前端规范：`design/FRONTEND_DESIGN_PROMPT.md`
>
> 阶段状态：实现与自动化验证完成，有条件通过；隔离 Windows 安装、网络、电源、长稳和打包态视觉矩阵仍为开放门禁

## 0. 设计结论

1. 阶段 5 不把整个 clashT 以管理员身份重启。新增按需启动的 Windows Service，只有特权 mihomo、Wintun、路由、DNS 防泄漏和恢复账本位于特权边界内。
2. 服务名固定为 `clashTService`，显示名固定为 `clashT Experimental TUN Service`，启动类型为 Demand Start；MSI 与 NSIS 安装客户端时统一提权、部署和注册服务，服务不随系统启动常驻。
3. 安装器把 `clasht.exe`、`clasht-service.exe` 和固定 mihomo 部署到受保护的 `%ProgramFiles%\clashT\` 版本目录，先校验编译期清单哈希，再原子提交文件与 SCM 注册。任一步失败都回滚整个客户端安装。
4. 服务数据只写 `%ProgramData%\clashT\`。目录 ACL 只允许 SYSTEM、Administrators 和安装时登记的用户 SID；特权可执行目录不向普通用户授予写权限。
5. IPC 使用 `\\.\pipe\clashT.tun.v1`，设置 `PIPE_REJECT_REMOTE_CLIENTS`，显式拒绝 `NT AUTHORITY\NETWORK` 和 Anonymous，并只允许 SYSTEM、Administrators 与登记用户 SID。
6. ACL 不是唯一认证。每次安装生成 32 字节 IPC Secret，客户端请求包含协议版本、请求 ID、随机 nonce 和 HMAC-SHA256；服务维护 60 秒、最多 256 个 nonce 的防重放窗口。
7. IPC 帧使用 4 字节小端长度前缀和 JSON 正文，单帧最大 4 MiB，读写和整个请求分别限制为 5 秒、15 秒；未知字段、未知命令、超长帧、重复 nonce 和版本不匹配全部拒绝。
8. 服务只接受 `GetStatus`、`StartTun`、`ReloadTun`、`StopTun`、`RepairNetworkState` 和 `PrepareServiceUpgrade` 六类业务命令；安装/升级/卸载 helper 只由已提权的 MSI/NSIS 以固定 CLI 子命令调用，不向普通应用开放，不经 IPC 扩大权限。
9. 应用继续用 `CoreManager` 作为唯一核心事实来源，但将其扩展为 `CoreOwner::Local | Service`。本地后端保留现有进程/Job Object 实现，服务后端通过 IPC 控制同一个固定 mihomo 版本。
10. TUN 启用采用准备、切换、提交三段事务：验证组件与配置，恢复系统代理并停止本地核心，启动服务核心并确认 Controller/TUN 状态，最后持久化意图和恢复监控。失败时停止特权核心并按用户确认的策略回退系统代理。
11. TUN 关闭采用相反事务：停止服务核心、确认已清理受管网络对象、启动普通核心、恢复节点选择与监控，再按之前的系统代理意图决定是否重新启用。
12. Profile 更新、Profile 切换、模式/LAN 修改和应用启动都从同一 `TunSettingsRepository` 读取捕获模式，生成正确候选配置；服务活跃时的热加载仍由服务先测试再原子替换。
13. 首个增量固定 `stack: mixed`、`auto-route: true`、`auto-detect-interface: true`、`dns-hijack: [any:53, tcp://any:53]`。`strict-route` 默认关闭，只作为带兼容性警告的高级开关。
14. 服务在启动 TUN 前后采集有限网络快照并记录新增对象的稳定身份；恢复时只处理账本中由本次 lease 创建的对象，不按模糊名称或路由范围批量删除。
15. 服务处理 Stop、Shutdown、Preshutdown 和 PowerEvent。网络变化采用 2 秒去抖；恢复后先健康检查，最多 3 次有界重启，仍失败则清理 TUN 并进入 `recovery_required`，不无限重启。
16. `clashTService` 是 Windows 安装的必要组件但只按需运行；服务缺失、哈希错误或版本不匹配属于安装损坏，UI 只能引导修复完整客户端安装，不提供应用内下载服务的旁路。

## 1. 阶段目标与范围

### 1.1 必须完成

- Windows x64 per-machine MSI/NSIS、特权服务、SCM 原子安装/升级/卸载和明确 UAC 交互。
- 版本化、安全 ACL 的服务/核心部署目录与哈希验证。
- 本机命名管道、消息认证、版本协商、超时、限长和防重放。
- TUN 配置的受控物化、真实 mihomo 校验和服务端二次验证。
- 普通核心与服务核心唯一所有权、切换、重启、热加载和状态统一。
- TUN 开启、关闭、启动恢复、失败回退和 `recovery_required` 修复流程。
- Wintun 来源/嵌入方式/许可证证据与真实 Windows 适配器验证。
- Wi-Fi/有线网络切换、休眠/现代待机、服务崩溃和应用强制结束恢复。
- 更新安装前 TUN 安全停止、服务版本协调和 MSI/NSIS 卸载清理。
- 设置页实验功能面板、二次确认、状态/错误/修复操作和中英文。
- 诊断包中的脱敏 TUN 状态、服务版本、恢复历史和网络对象计数。
- 单元、协议、真实 Sidecar、服务、安装器和 Windows 人工矩阵证据。

### 1.2 用户可见能力

- 安装客户端时看到系统级安装的 UAC；安装完成后服务已注册但保持停止。
- 用户可以启用 TUN，并看到准备、切换、运行、恢复或失败状态。
- 启用前明确获知全局流量、DNS、虚拟网卡、兼容性和自动回退影响。
- 可以选择 `strict-route`，但必须看到其可能影响 VirtualBox 等软件的警告。
- 服务缺失或版本不兼容时只能修复完整客户端安装，不能从应用内单独下载或替换服务。
- TUN 启动失败时自动清理，并在已确认回退策略时恢复普通核心和系统代理。
- 网络切换、休眠恢复或核心崩溃时看到有界恢复进度，而不是虚假“已连接”。
- 用户可以关闭 TUN、修复残留状态；服务随完整客户端卸载，不删除 Profile 之外的用户选择需由卸载器明确确认。

### 1.3 不在本阶段实现

- macOS、Linux、Windows ARM64 TUN。
- 用户自定义 TUN 设备名、MTU、路由表、CIDR、出口网卡或 DNS 劫持表达式。
- 分应用代理、UID/包名规则、热点共享、IPv6 强制开启和路由编辑器。
- 同时运行普通核心与特权核心，或系统代理与 TUN 双接管。
- 第三方核心、独立 Wintun 下载器、在线驱动更新或内核驱动自行编译。
- 无提示提权、静默安装服务、开机自动常驻服务或后台遥测。
- 自动删除名称相似的虚拟网卡、防火墙规则、DNS 或路由。

## 2. 当前基线与前置条件

阶段 5 可以依赖以下现有实现：

- 固定 mihomo `v1.19.27`、Controller 回环监听、随机 Secret 和真实配置测试。
- `CoreManager` 的本地进程、Windows Job Object、有限恢复与状态事件。
- `RuntimeCoordinator` 对 Profile、运行配置、核心和系统代理变更的串行化。
- `RuntimeMaterializer`、活动/上一活动配置和 Profile 事务回滚。
- `SystemProxyService`、Proxy Guard、启动恢复、生命周期恢复和状态对账。
- `MonitoringSupervisor` 的单上游流、会话隔离和重连。
- `UpdateInstallGuard` 的统一写门禁、安装前安全关闭和失败恢复。
- 结构化客户端日志、恢复历史和允许清单诊断包。
- Settings、Network 面板、主题、中英文和键盘基础。

实现前必须正视以下现状：

1. `src-tauri/src/profile/generator.rs` 会无条件把 `tun.enable` 写成 `false`。
2. `RuntimeMaterializer::materialize` 当前没有捕获模式参数，也不会重写 TUN 安全字段。
3. `CoreManager` 只知道由 Tauri 主进程创建的本地子进程。
4. `run_from_app`、Profile 更新、网络设置和 updater 都直接锁定 `CoreManager`。
5. 仓库没有 Windows Service、共享 IPC 协议、ProgramData 恢复账本或提权安装器。
6. 当前 NSIS 默认按用户安装，阶段 5 必须切换为 `perMachine`；MSI/NSIS 均需在 Program Files 中部署服务与核心并以安装失败回滚保证版本一致。
7. 固定 mihomo 二进制中可检出 `wintun/memmod`、`wintun.dll` 和 `wintun.sys`，说明它使用内嵌加载路径；仓库没有单独 `wintun.dll`，也不应重复分发。
8. 阶段 3 的 PAC/AutoDetect 恢复缺陷仍存在，阶段 5 的回归不能掩盖该问题。

## 3. 成功条件与核心不变量

### 3.1 可验证成功条件

- 服务已注册但处于停止状态时，普通核心、系统代理、Profile、监控和更新的现有测试全部通过。
- 服务文件复制、ACL、哈希或 SCM 注册任一步失败时，MSI/NSIS 安装返回失败且不留下可启动的客户端或孤立服务。
- 未提权的 `clasht.exe` 无法写服务程序目录、替换服务 EXE 或修改服务 ImagePath。
- 非登记用户、远程 Named Pipe 客户端、错误 HMAC、重复 nonce 和协议版本不匹配均无法控制服务。
- 连续 100 次普通/TUN 切换中任意时刻最多一个 mihomo，且没有遗留受管路由、DNS、防火墙规则或 Wintun 适配器。
- TUN 开启后 10 秒内 Controller 健康、TUN 适配器存在且真实浏览器 TCP/UDP/DNS 流量可用。
- 服务核心启动、测试或健康检查任一步失败时，15 秒内停止特权核心并清理本次 lease 的网络对象。
- 应用、服务和 mihomo 分别强制终止后，重启服务或应用能识别未完成 lease 并安全清理或明确进入 `recovery_required`。
- Wi-Fi 到有线、有线到 Wi-Fi、断网重连、睡眠/现代待机恢复后 30 秒内恢复，或停止接管并显示错误；不得无限重启。
- updater 准备期间所有 TUN/网络/Profile/核心写命令返回 `update_in_progress`；TUN 未安全停止时安装调用次数为零。
- MSI/NSIS 卸载前停止 TUN、清理受管网络对象并删除服务；清理失败必须阻止静默卸载并给出修复路径。
- 诊断包敏感扫描找不到 IPC Secret、Controller Secret、原始配置和网络原值。

### 3.2 不变量

1. 特权服务从不信任客户端提供的路径、哈希、版本、Controller 地址或 TUN 安全字段。
2. 服务运行的 EXE 必须位于受保护的版本化 Program Files 目录，且与编译期清单一致。
3. IPC Secret 和 Controller Secret 分离；二者都不得作为命令行参数传递。
4. IPC 请求必须同时通过 OS ACL、协议版本、长度边界、HMAC 和 nonce 检查。
5. 普通核心与服务核心的所有权切换必须在持有 `RuntimeCoordinator` 时完成。
6. TUN 开启事务提交前，不持久化 `enabled_intent = true`。
7. TUN 活跃时不得启用系统代理；系统代理启用命令返回稳定冲突错误。
8. 服务端必须再次解析配置并覆盖受管字段，不能只信任 Tauri 侧测试结果。
9. 网络恢复只按 lease ID 和稳定对象身份处理，不按名称前缀或“默认路由”模糊删除。
10. 服务异常不得自动打开系统代理；只有普通应用根据用户已确认的回退策略执行回退。
11. `strict-route` 默认关闭，且开启状态必须持久化并在 UI/诊断中可见。
12. TUN 失败不删除 Profile、普通活动配置、节点选择或普通系统代理 Guard。
13. 更新、退出和卸载的停止流程必须幂等；重复调用不得重新创建路由或覆盖首个错误。
14. 服务日志只记录请求 ID、稳定事件码、版本、阶段、计数和耗时，不记录配置正文或 Secret。

## 4. 总体架构

```text
Settings / TUN Panel
        |
        | Tauri commands + events
        v
TunOrchestrator -------- RuntimeCoordinator / UpdateInstallGuard
   |       |                     |
   |       +-- SystemProxyService|-- Profile / Network mutation gate
   |       +-- CoreManager       |
   |       +-- Monitoring        |
   |
TunServiceClient
   |  Named Pipe v1 + DACL + HMAC + nonce
   v
clashTService (LocalSystem, demand start)
   +-- protocol validator
   +-- config validator + atomic store
   +-- privileged mihomo + Job Object
   +-- lease-scoped network inventory
   +-- power/network reconciler
   `-- recovery ledger in ProgramData
            |
            v
       Wintun / routes / DNS / firewall
```

### 4.1 责任边界

| 单元                    | 负责                                          | 不负责                           |
| ----------------------- | --------------------------------------------- | -------------------------------- |
| `TunOrchestrator`       | 用户意图、跨模块事务、普通/服务核心切换、回退 | 直接修改路由、SCM 或 Wintun      |
| `CoreManager`           | 统一核心状态和唯一 owner                      | 安装服务、决定 UI 文案           |
| `TunServiceClient`      | 固定 IPC、认证、超时、错误映射                | 接受前端 URL/路径或自行提权      |
| `clasht-tun-protocol`   | 协议 DTO、版本、帧上限、HMAC canonical bytes  | 文件、进程、Windows API          |
| `clashTService`         | 特权核心、配置二次验证、网络 lease、恢复      | Profile 仓储、系统代理、用户提示 |
| `TunComponentInstaller` | 固定文件部署、SCM、ACL、版本升级/卸载         | 启动代理流量、读取订阅           |
| `RuntimeMaterializer`   | 生成普通/TUN 受控配置                         | 启动核心、写 ProgramData         |
| React 面板              | 明确风险、确认、状态、修复/卸载入口           | 直接执行 Shell、保存 Secret      |

## 5. 目标模块与文件结构

```text
crates/
  tun-protocol/
    Cargo.toml
    src/lib.rs

src-service/
  Cargo.toml
  src/
    main.rs
    service.rs
    ipc.rs
    security.rs
    installer.rs
    core.rs
    network.rs
    ledger.rs

src-tauri/src/
  commands/tun.rs
  tun/
    mod.rs
    model.rs
    repository.rs
    client.rs
    installer.rs
    orchestrator.rs
    reconciler.rs
  core/state.rs
  core/process.rs
  runtime/model.rs
  runtime/materializer.rs
  commands/core.rs
  commands/network.rs
  commands/profile.rs
  commands/update.rs
  profile/scheduler.rs
  diagnostics/mod.rs
  logging/mod.rs
  paths/mod.rs
  error.rs
  lib.rs
  tauri.conf.json

src/
  shared/api/tun.ts
  features/tun/useTunStatus.ts
  features/tun/TunSettingsPanel.tsx
  features/tun/TunSettingsPanel.test.tsx
  pages/settings/SettingsPage.tsx
  shared/i18n/locales/en.json
  shared/i18n/locales/zh-CN.json
  index.css

src-tauri/windows/
  hooks.nsh
  fragments/tun-service.wxs

scripts/release/
  validate-tun-assets.mjs
  validate-tun-assets.test.mjs
scripts/tun/
  prepare-assets.ps1

src-tauri/resources/tun/
  manifest.json              # 构建时生成，不提交 EXE

docs/validation/stage-5/
  foundation.md
  ipc-security.md
  config-contract.md
  lifecycle-recovery.md
  windows-manual-matrix.md
  installer-uninstall.md
  security-scan.md
  final-build.md
  completion.md
  summary.md
```

目录可在实现时按现有代码规模微调，但共享协议、特权服务、应用编排、配置物化和前端状态五个边界不得合并。

## 6. 共享协议与特权服务契约

`crates/tun-protocol/src/lib.rs` 产生以下公共接口，应用与服务必须使用同一 path dependency，不复制 DTO：

```rust
pub const PROTOCOL_VERSION: u16 = 1;
pub const MAX_FRAME_BYTES: usize = 4 * 1024 * 1024;

pub struct AuthenticatedRequest {
    pub protocol_version: u16,
    pub request_id: uuid::Uuid,
    pub nonce: [u8; 16],
    pub body: TunRequest,
    pub mac: [u8; 32],
}

pub enum TunRequest {
    GetStatus,
    StartTun { config: Vec<u8>, config_sha256: [u8; 32] },
    ReloadTun { config: Vec<u8>, config_sha256: [u8; 32] },
    StopTun { reason: StopReason },
    RepairNetworkState,
    PrepareServiceUpgrade,
}

pub enum StopReason {
    User,
    AppExit,
    Update,
    ServiceUpgrade,
    Recovery,
}

pub enum TunResponse {
    Status(ServiceStatus),
    Accepted { operation_id: uuid::Uuid },
    Completed(ServiceStatus),
    Rejected { code: ServiceErrorCode },
}

pub enum ServicePhase {
    Stopped,
    Starting,
    Running,
    Reloading,
    Stopping,
    Recovering,
    RecoveryRequired,
    VersionMismatch,
}

pub struct ServiceStatus {
    pub protocol_version: u16,
    pub service_version: String,
    pub core_version: String,
    pub phase: ServicePhase,
    pub active_lease: Option<uuid::Uuid>,
    pub recovery_attempts: u8,
}

pub enum ServiceErrorCode {
    AuthenticationFailed,
    ProtocolMismatch,
    InvalidConfig,
    CoreStartFailed,
    CoreStopFailed,
    NetworkCleanupFailed,
    RecoveryRequired,
}
```

Canonical HMAC 输入固定为 `protocol_version || request_id || nonce || sha256(body_json)`；`mac` 字段自身不参与序列化。响应使用相同 request ID 和独立 response nonce。单连接一次只处理一个请求，避免跨请求乱序和权限混淆。

服务端配置二次校验必须断言：

- `external-controller == 127.0.0.1:9090`，Secret 非空但不记录。
- `allow-lan` 和 `bind-address` 与应用网络设置一致，且 Controller 不可远程监听。
- `tun.enable == true`、`stack == mixed`、`auto-route == true`、`auto-detect-interface == true`。
- `dns-hijack` 只允许 `any:53` 与 `tcp://any:53`。
- `strict-route` 为布尔值；其他受管 TUN 路由、UID、包名、接口和设备字段全部删除。
- YAML 与 IPC 帧均不超过 4 MiB，根节点必须为非空映射。

## 7. 安装、升级与卸载

### 7.1 安装布局

```text
%ProgramFiles%\clashT\Service\<app-version>\
  clasht-service.exe
  mihomo.exe
  manifest.json

%ProgramData%\clashT\
  service.json
  service.secret
  runtime\active.yaml
  runtime\previous-active.yaml
  state\network-lease.json
  logs\service.log
```

`manifest.json` 固定包含应用版本、服务协议版本、mihomo 版本、客户端/服务/核心 EXE 的 SHA-256 和源发布 URL。MSI/NSIS 只从同一构建输出读取编译期固定文件，复制前后各校验一次；Program Files 目标目录只允许 SYSTEM/Administrators 写入。

`scripts/tun/prepare-assets.ps1` 在构建机先编译 `src-service`，再把服务 EXE、固定 mihomo 和生成清单复制到 `src-tauri/resources/tun/`；`tauri.conf.json` 只打包该目录并为 NSIS 设置 `installMode: "perMachine"`。脚本拒绝 Debug 产物、错误 target、版本不一致或哈希不匹配，构建结束不把生成的 EXE 纳入 Git。

### 7.2 SCM 配置

- `ServiceType::OWN_PROCESS`，账号 LocalSystem，Demand Start，不允许桌面交互。
- 接受 STOP、SHUTDOWN、PRESHUTDOWN、POWEREVENT 和 INTERROGATE。
- Preshutdown 等待上限 20 秒；正常停止预算 15 秒。
- SCM 失败动作只重启两次，延迟 2 秒与 10 秒，24 小时重置；第三次保持停止，避免断网循环。
- ImagePath 必须是 Program Files 中当前版本的绝对路径，参数只允许 `service`。

### 7.3 原子安装、升级与卸载

- 首次安装在提交客户端快捷方式和卸载信息前完成文件哈希、ACL 与 SCM 注册；任一步失败都删除本次写入并恢复先前安装状态。
- 服务协议不兼容时 UI 只允许“修复客户端安装”，不允许启用或应用内单独升级服务。
- 升级先 `PrepareServiceUpgrade`，确认 TUN 停止和 lease 清理，再由新版 MSI/NSIS 原子替换客户端与服务；失败保留上一完整版本并恢复 SCM ImagePath。
- `prepare_update_install` 必须先关闭 TUN，再执行现有系统代理/核心停机；应用更新失败时只恢复普通模式，不自动重新启用实验性 TUN。
- NSIS `NSIS_HOOK_PREUNINSTALL` 与 WiX fragment 调用固定卸载 helper；卸载 helper 先停服务、修复 lease、删除 SCM 项，再删除 Program Files/ProgramData 中的受管文件和客户端文件。
- 若网络清理或 SCM 删除失败，交互卸载必须停止并显示稳定错误；静默卸载返回非零退出码，不留下“卸载成功”的假象。

## 8. TUN 设置、配置物化与 Wintun

`src-tauri/src/tun/model.rs` 定义：

```rust
pub const TUN_SETTINGS_VERSION: u16 = 1;

pub struct TunSettings {
    pub schema_version: u16,
    pub enabled_intent: bool,
    pub strict_route: bool,
    pub fallback_to_system_proxy: bool,
}

pub enum CaptureMode<'a> {
    SystemProxy,
    Tun(&'a TunSettings),
}
```

默认值固定为 `enabled_intent=false`、`strict_route=false`、`fallback_to_system_proxy=true`。首次启用对话框必须把回退行为作为明确文案呈现；取消确认时不写设置。

`RuntimeMaterializer::materialize` 扩展为：

```rust
pub(crate) fn materialize(
    generated_path: &Path,
    candidate_path: &Path,
    network: &NetworkSettings,
    capture: CaptureMode<'_>,
    controller_secret: &str,
) -> Result<(), AppError>;
```

普通模式继续强制 `tun.enable=false`。TUN 模式最后覆盖以下配置：

```yaml
tun:
  enable: true
  stack: mixed
  auto-route: true
  auto-detect-interface: true
  dns-hijack:
    - any:53
    - tcp://any:53
  strict-route: false
```

来源 Profile 中其他 TUN 字段不能进入运行配置。固定 mihomo 已将 Wintun 以 `memmod` 方式内嵌，阶段 5 的供应链任务更新 `src-tauri/binaries/manifest.json`，记录嵌入证据、上游 Wintun `0.14.1` 分发页面、固定归档 SHA-256 `07c256185d6ee3652e09fa55c0b673e2624b565e02c4b9091c79ca7d2f24ef51` 和预编译签名 DLL 的再分发说明；不新增独立 DLL。

## 9. 核心所有权与 TUN 事务

`CoreManager` 增加：

```rust
pub enum CoreOwner { Local, Service }

pub struct CoreStatus {
    // 保留现有字段
    pub owner: CoreOwner,
    pub tun_active: bool,
}
```

所有 Controller Adapter 仍使用回环地址和已有 Secret，因此代理组、节点选择、测速和监控不需要知道进程权限。只有进程启动、停止、配置测试/热加载和崩溃恢复按 owner 分派。

### 9.1 启用事务

1. `UpdateInstallGuard::ensure_mutations_allowed`，随后获取 `RuntimeCoordinator`。
2. 校验活动 Profile、服务版本、IPC、清单和 `recovery_required == false`。
3. 生成 TUN candidate；普通进程执行 `mihomo -t`，服务再次校验并执行特权 `-t`。
4. 暂停 ProfileScheduler，取消测速与诊断任务，记录核心/系统代理/监控/回退快照。
5. 恢复受管系统代理，停止本地核心，确认没有第二个受管 mihomo。
6. 发送 `StartTun`，服务创建 lease、启动特权核心并等待 Controller 与 TUN 对象就绪。
7. 将 owner 切为 Service，重放节点选择，恢复 MonitoringSupervisor，发出核心/TUN/系统代理事件。
8. 最后持久化 `enabled_intent=true`，恢复调度器并提交事务。

### 9.2 失败回退

- 服务未启动成功：发送幂等 `StopTun`，确认 lease 已清理，owner 回到 Local。
- 启动普通核心并恢复节点选择/监控。
- 仅当用户已确认 `fallback_to_system_proxy=true` 时启用系统代理；否则保持普通核心运行但系统代理关闭。
- 回退自身失败时进入 `recovery_required`，禁止再次启用 TUN，但保留“修复网络状态”和导出诊断入口。

### 9.3 关闭事务

- 记录先前系统代理意图，暂停后台写操作。
- 服务停止特权核心并报告 lease 对象清理结果。
- 清理成功后 owner 切回 Local，使用普通活动配置启动核心并恢复选择/监控。
- 仅按快照恢复系统代理；完成后持久化 `enabled_intent=false`。
- 清理失败时不启动第二个核心，不伪造关闭成功，进入 `recovery_required`。

## 10. 网络、休眠、崩溃与启动恢复

- 服务每次 StartTun 生成随机 lease ID，记录启动前接口/路由/DNS/防火墙摘要和启动后新增对象的稳定 ID。
- 账本采用 write-temp、flush、rename 原子写入，包含 schema、lease ID、core PID、对象 ID、阶段和校验和，不包含完整系统原值。
- 服务启动时若账本阶段不是 `clean`，先终止受管 PID，再按稳定 ID 修复；修复完成前不开放 StartTun。
- 应用启动时先读取服务状态：`enabled_intent=true` 且服务健康时接管 owner；服务不可用时清理并按确认策略回退。
- Service Stop/Shutdown/Preshutdown 共享幂等停止函数；Job Object 关闭是最后兜底，不替代优雅停止。
- PowerEvent Resume 与应用 `RunEvent::Resumed` 都触发同一个有去重键的 reconcile；并发触发只能运行一个恢复任务。
- 网络接口变化通过 IP Helper 通知，2 秒去抖；若 Controller/TUN 对象仍健康则不重启。
- 每个 lease 最多 3 次恢复，退避 1/3/10 秒；耗尽后停止核心、清理网络并标记 `recovery_required`。

## 11. Commands、Events 与稳定错误码

### 11.1 Tauri Commands

```text
get_tun_status() -> TunStatusDto
enable_tun(input: EnableTunInput) -> TunStatusDto
disable_tun() -> TunStatusDto
repair_tun_network_state() -> TunStatusDto
```

`EnableTunInput` 只包含 `confirmed: bool`、`strict_route: bool` 和 `fallback_to_system_proxy: bool`。前端不能传配置正文、路径、设备名或服务命令。

公共 DTO 固定为：

```rust
pub struct EnableTunInput {
    pub confirmed: bool,
    pub strict_route: bool,
    pub fallback_to_system_proxy: bool,
}

pub struct TunStatusDto {
    pub component: TunComponentState,
    pub phase: TunPhase,
    pub service_version: Option<String>,
    pub protocol_version: Option<u16>,
    pub strict_route: bool,
    pub fallback_to_system_proxy: bool,
    pub core_owner: CoreOwner,
    pub last_healthy_at: Option<String>,
    pub recovery_attempts: u8,
}

pub enum TunComponentState { Ready, InstallCorrupt, VersionMismatch, RepairRequired }
pub enum TunPhase { Disabled, Preparing, Running, Recovering, RecoveryRequired }
```

### 11.2 Events

```text
tun://status-changed       TunStatusDto
tun://operation-progress   { operation_id, stage, percent }
tun://recovery-required    { code, occurred_at }
core://status-changed      扩展 owner 与 tun_active
system-proxy://status-changed
```

前端只接受当前 `operation_id` 的进度；事件最多每 250 ms 一次，不能把服务原始日志转发到 WebView。

### 11.3 新增错误码

```text
tun_not_supported
tun_component_missing
tun_component_version_mismatch
tun_elevation_cancelled
tun_service_unavailable
tun_ipc_auth_failed
tun_ipc_protocol_mismatch
tun_config_invalid
tun_core_start_failed
tun_core_stop_failed
tun_health_timeout
tun_system_proxy_conflict
tun_network_cleanup_failed
tun_recovery_required
tun_upgrade_required
tun_uninstall_blocked
```

错误消息只给稳定用户建议；原始 Win32、SCM、IPC 和 mihomo 正文仅转换为受控错误类别。

## 12. 前端信息架构与视觉规范

`TunSettingsPanel` 位于 Settings 的 Network 面板之后、Diagnostics 之前：

- 标题区显示“实验性 TUN”、服务版本和 `可用/运行/恢复中/安装损坏/需修复` 状态胶囊。
- 服务缺失、哈希损坏或版本不匹配时显示安装损坏说明和“修复客户端安装”指引，不提供下载或执行按钮。
- 可用态显示主开关、固定 `mixed` 栈说明、自动路由/DNS 劫持摘要、回退策略。
- `strict-route` 放在折叠的高级区域，带兼容性警告和非颜色图标。
- 启用使用两段确认：先说明影响，再确认自动回退；确认期间所有冲突控件禁用。
- 运行态突出当前核心 owner、TUN 适配器、最近健康时间；不伪造实时 IP、DNS 或路由数量。
- `recovery_required` 显示错误、修复、关闭实验功能和导出诊断四个明确动作。
- 服务升级/卸载不在应用内单独执行；界面说明它们由完整客户端安装器管理。
- 720px 窄窗口不横向滚动，键盘顺序和 focus-visible 完整，尊重 reduced motion。

完成后逐项执行 `design/FRONTEND_DESIGN_PROMPT.md` 的视觉一致性自检，并把截图与键盘验证写入 `docs/validation/stage-5/`。

## 13. 日志、诊断与安全边界

- 服务日志：5 MiB 单文件、2 个备份；字段仅允许 event、phase、request_id、lease_id 哈希前缀、version、duration_ms、object_count、error_code。
- 应用日志增加 `tun_component_*`、`tun_transition_*`、`tun_recovery_*` 稳定事件，不记录 IPC 帧或配置。
- 诊断包新增 `tun/status.json`、`tun/component.json`、`tun/recovery-summary.json`，只包含枚举状态、版本、计数和时间。
- 默认不包含 ProgramData 原始账本、service.secret、active.yaml、完整服务日志、接口名、IP、DNS 地址、SID 或防火墙规则正文。
- 诊断扫描新增 HMAC/Secret、SID、Program Files/User path、订阅字段和 YAML 认证字段模式。

## 14. 实施任务与提交边界

### Task 1: 固定共享协议与服务安全骨架

**Files:**

- Create: `crates/tun-protocol/Cargo.toml`
- Create: `crates/tun-protocol/src/lib.rs`
- Create: `src-service/Cargo.toml`
- Create: `src-service/src/main.rs`
- Create: `src-service/src/service.rs`
- Create: `src-service/src/ipc.rs`
- Create: `src-service/src/security.rs`

**Interfaces:**

- Produces: `AuthenticatedRequest`, `TunRequest`, `TunResponse`, `ServicePhase`, `PROTOCOL_VERSION`, `MAX_FRAME_BYTES`
- Consumes: Windows Service Control Manager、Named Pipe、安装用户 SID 与 32 字节 IPC Secret

- [x] 写协议 canonical bytes、HMAC、防重放、4 MiB 限长和版本不匹配的失败测试。
- [x] 运行 `cargo test --manifest-path crates/tun-protocol/Cargo.toml`，确认测试先因类型/函数缺失失败。
- [x] 实现最小共享协议和纯内存 nonce 窗口，使失败测试通过。
- [x] 写 Named Pipe DACL、远程拒绝、服务状态转换与停止幂等测试。
- [x] 实现服务骨架，不启动 mihomo；运行两个 crate 的 fmt/clippy/test。
- [x] 提交：`feat(tun): add authenticated service protocol`

### Task 2: 实现强制 per-machine 安装、SCM 与供应链清单

**Files:**

- Create: `src-service/src/installer.rs`
- Modify: `src-service/src/main.rs`
- Modify: `src-tauri/binaries/manifest.json`
- Modify: `src-tauri/tauri.conf.json`
- Create: `src-tauri/windows/hooks.nsh`
- Create: `src-tauri/windows/fragments/tun-service.wxs`
- Create: `scripts/release/validate-tun-assets.mjs`
- Create: `scripts/release/validate-tun-assets.test.mjs`
- Create: `scripts/tun/prepare-assets.ps1`

**Interfaces:**

- Produces: fixed helper CLI `install|upgrade|repair|uninstall|service`、per-machine MSI/NSIS、`TunComponentState`
- Consumes: versioned service/mihomo manifest and protected Program Files/ProgramData paths

- [x] 写路径拒绝、哈希不匹配、版本回滚、ACL、SCM 配置和“服务失败导致完整安装失败”测试。
- [x] 实现固定资源发现、双重哈希、版本化部署、Demand Start、per-machine 安装和完整失败回滚。
- [x] 写发布脚本测试，断言缺少服务 EXE、mihomo、哈希、Wintun 元数据时失败。
- [x] 运行 `npm run release:test` 与服务 crate 测试。
- [x] 提交：`feat(tun): install privileged service safely`

> 安全复核：既有提交完成了 SCM、per-machine 和资源校验骨架，但尚未原子配置 ProgramData、登记用户 SID 与 IPC Secret；Restricted service SID 也必须显式进入数据目录 ACL。NSIS 的现有 `RequestExecutionLevel admin` 模板在 hooks 运行前已经提权，不能用当前令牌恢复 over-the-shoulder UAC 前的标准用户身份，因此 Task 2 重新打开。

- [x] 固定登记用户、Restricted service SID、目录、私有文件和 Secret 的受保护 DACL 契约，并拒绝服务、内置组和 well-known SID 冒充登记用户。
- [x] 实现固定 KnownFolder 布局、`service.json`/32 字节 Secret、reparse/硬链接拒绝、幂等 repair 和仅回滚本次新建对象的 ProgramData 配置事务。
- [x] helper 在 SCM Restricted SID 配置后解析固定 service SID；MSI 通过 `UserSID` 显式配置 ProgramData，repair 版本提交失败时回滚本次新建对象。
- [x] NSIS 通过提权前 bootstrap 显式传入登记 SID；裸 helper 命令稳定失败并触发安装回滚，不从提权令牌猜测身份。
- [x] MSI 使用受保护、固定 schema 的 commit/rollback receipt；后续步骤失败时只清理首次安装本次创建的数据和 SCM 服务，拒绝路径注入、未知字段、硬链接与 reparse point。

### Task 3: 实现配置物化与服务端二次验证

**Files:**

- Create: `src-tauri/src/tun/model.rs`
- Create: `src-tauri/src/tun/repository.rs`
- Modify: `src-tauri/src/runtime/materializer.rs`
- Modify: `src-tauri/src/profile/generator.rs`
- Create: `src-service/src/core.rs`
- Modify: `src-service/src/ipc.rs`

**Interfaces:**

- Produces: `TunSettings`, `CaptureMode`, extended `RuntimeMaterializer::materialize`, `StartTun/ReloadTun`
- Consumes: generated Profile、NetworkSettings、Controller Secret、fixed mihomo

- [x] 写普通模式强制关闭 TUN、TUN 固定字段覆盖、恶意字段删除和 4 MiB 上限测试。
- [x] 运行目标 Rust 测试并确认旧签名/缺失实现导致失败。
- [x] 实现 Tauri 物化与服务端独立解析验证。
- [x] 用固定 mihomo 对普通/TUN candidate 运行 `-t` 契约测试。
- [x] 提交：`feat(tun): materialize hardened tun configs`

### Task 4: 统一核心 owner 与生命周期

**Files:**

- Modify: `src-tauri/src/core/state.rs`
- Modify: `src-tauri/src/core/process.rs`
- Create: `src-tauri/src/tun/client.rs`
- Modify: `src-tauri/src/commands/core.rs`
- Modify: `src-tauri/src/commands/profile.rs`
- Modify: `src-tauri/src/profile/scheduler.rs`
- Modify: `src-tauri/src/lib.rs`

**Interfaces:**

- Produces: `CoreOwner::Local|Service`、owner-aware start/stop/restart/test/reload/status
- Consumes: `TunServiceClient`、现有 Controller Adapter 与 MonitoringSupervisor

- [x] 写任意时刻只允许一个 owner、服务断开、热加载和 Profile 更新分派测试。
- [x] 扩展 `CoreManager` 而不改变 Controller 公共 DTO 的安全边界。
- [x] 回归本地核心 50 轮压力、强制终止与 Profile switching 测试。
- [x] 提交：`refactor(core): support privileged tun owner`

### Task 5: 实现启用、关闭、回退与恢复事务

**Files:**

- Create: `src-tauri/src/tun/orchestrator.rs`
- Create: `src-tauri/src/tun/reconciler.rs`
- Create: `src-tauri/src/commands/tun.rs`
- Modify: `src-tauri/src/commands/network.rs`
- Modify: `src-tauri/src/commands/update.rs`
- Modify: `src-tauri/src/app_update/guard.rs`
- Modify: `src-tauri/src/error.rs`
- Modify: `src-tauri/src/lib.rs`

**Interfaces:**

- Produces: TUN commands/events/errors、atomic transition snapshot、update-safe shutdown
- Consumes: RuntimeCoordinator、CoreManager、SystemProxyService、scheduler、monitoring、diagnostics

> 当前进度：故障注入事务核心、更新安装门禁、认证服务分派，以及系统代理启用的固定协调锁序和 TUN owner/phase 冲突门禁已提交；Windows 服务会加载受保护身份与 Secret、持续监听本机命名管道，Tauri 客户端也已接入真实认证传输、按需启动 SCM 服务和状态查询。安装器仅向登记用户授予查询/启动/停止服务权限，不授予改配置、删除或改 DACL。服务端已用固定 Program Files 资产、Job Object、Controller 鉴权健康检查和 lease 网络差集接通特权 mihomo 的启停/重载；Tauri 启用/关闭命令在同一 RuntimeCoordinator 下完成双候选配置、系统代理意图保留、Core Owner 切换、服务核心启停、监控/选择重放及失败回滚。应用启动时会读取持久化的本地核心/系统代理意图，复用已有健康 service lease 或按需恢复服务核心，并在失败时保持单核心约束、进入 `recovery_required`。服务侧网络/电源恢复协调器和前端 Settings 面板均已接线；Task 5 实现完成。

- [x] 用 fake backends 覆盖每一个启用/关闭步骤的故障注入与回滚结果。
- [x] 实现固定锁顺序和三段事务，禁止系统代理/TUN 冲突。
- [x] 扩展 updater 快照，验证 TUN 清理失败时安装不发生。
- [x] 运行 Rust 全量测试和 `git diff --check`。
- [x] 提交事务核心：`feat(tun): add safe transition transaction core`
- [x] 补充认证服务分派：`feat(tun): authenticate service dispatch`
- [x] 接入应用启动恢复、持久化运行快照和 service owner 复用。

### Task 6: 实现 lease 账本与 Windows 恢复

**Files:**

- Create: `src-service/src/network.rs`
- Create: `src-service/src/ledger.rs`
- Modify: `src-service/src/core.rs`
- Modify: `src-service/src/service.rs`
- Modify: `src-tauri/src/tun/reconciler.rs`

**Interfaces:**

- Produces: lease-scoped inventory、PowerEvent/network reconcile、`RepairNetworkState`
- Consumes: IP Helper/Firewall/adapter APIs and SCM controls

> 当前进度：已实现固定上限的稳定网络对象身份、before/after 差集与精确 cleanup 交集，以及带 schema、SHA-256、同目录 flush/原子替换、reparse/硬链接拒绝和 lease ID 门禁的账本基础。Windows IP Helper 路由适配器已接入稳定 LUID、完整身份交集和逐条精确删除；服务启动前后会同时枚举稳定网卡 GUID/LUID 与 DNS 地址，并且只在核心退出后确认本 lease 的网卡/DNS 已消失时清空账本，残留时失败关闭。SCM Resume 与 Windows IP 接口变化现由独立恢复线程汇入同一个 2 秒去抖、1/3/10 秒三次重试控制器；重启沿用原 lease ID、持久化尝试次数，并向 IPC 暴露恢复阶段。防火墙枚举与残留网卡/DNS 主动删除仍未接入。

- [x] 写账本损坏、重复停止、未知对象、外部路由变化和崩溃恢复测试。
- [x] 实现前后快照 diff、稳定对象 ID、原子账本和仅受管对象修复。
- [x] 实现 2 秒去抖、1/3/10 秒三次恢复和 `recovery_required`。
- [ ] 在隔离 Windows VM 执行服务/mihomo/app 强杀矩阵并归档结果。
- [x] 提交：网络状态恢复拆分为 `647fb42` 与 `1f20fba`。

### Task 7: 实现 Settings 实验功能体验

**Files:**

- Create: `src/shared/api/tun.ts`
- Create: `src/features/tun/useTunStatus.ts`
- Create: `src/features/tun/TunSettingsPanel.tsx`
- Create: `src/features/tun/TunSettingsPanel.test.tsx`
- Modify: `src/pages/settings/SettingsPage.tsx`
- Modify: `src/shared/i18n/locales/en.json`
- Modify: `src/shared/i18n/locales/zh-CN.json`
- Modify: `src/index.css`

**Interfaces:**

- Produces: install/enable/disable/repair/upgrade/uninstall UI and typed Tauri API
- Consumes: TUN commands/events and stable error codes

> 当前进度：设置页已接入聚合 TUN 状态、服务版本、owner、恢复次数、严格路由与回退策略；安装损坏/版本错配失败关闭，启用使用两段确认，运行、恢复中和需修复均有独立动作。已完成 ESLint、32 项 Vitest、TypeScript/Vite build 及深色主题 1440/960/720 浏览器布局检查；200% 缩放、reduced motion、键盘焦点与浅色主题打包态人工验证仍待完成。

- [x] 写确认取消、运行、服务安装损坏、版本不匹配、恢复中、需修复和窄窗口测试。
- [x] 实现面板与 hook，所有危险动作有清晰确认且可键盘完成。
- [x] 运行 Vitest、ESLint、Prettier、TypeScript build。
- [ ] 按前端规范检查深浅主题、720/960/1440 宽度、200% 缩放与 reduced motion。
- [x] 提交：`feat(tun): add experimental settings controls`（`46a5281`）

### Task 8: 完成诊断、安全与阶段收口

**Files:**

- Modify: `src-tauri/tauri.conf.json`
- Modify: `src-tauri/src/diagnostics/mod.rs`
- Modify: `.github/workflows/release-beta.yml`
- Create/Modify: `docs/validation/stage-5/*.md`
- Modify: `docs/clasht-development-plan.md`

**Interfaces:**

- Produces: MSI/NSIS cleanup hooks、sanitized diagnostics、stage evidence and final decision
- Consumes: component uninstaller、release asset validator、Windows manual matrix

> 当前进度：NSIS 已使用 Tauri CLI 2.11.4 固定模板实现 `asInvoker` 外层、当前 token SID 采集、`runas` 等待与显式 SID 传递；MSI/NSIS 均已成功构建并检查自定义动作。卸载 helper 已按“停止服务 → lease 精确修复 → 删除 SCM → 删除固定 ProgramData 对象”执行，任一步失败都会返回非零并阻止安装器继续。固定字段诊断导出与敏感扫描、100 轮事务级切换回归、完整 Rust/前端/发布测试和最终 MSI/NSIS 构建已通过；真实安装/卸载返回值、100 轮真实 TUN、60 分钟长稳和 Windows 10/11 矩阵仍需在隔离 VM 验证。

- [x] 写诊断允许清单和敏感模式失败测试。
- [x] 实现 NSIS/WiX 卸载前清理和失败传播；真实安装包成功/失败返回值仍待隔离 VM 验证。
- [x] 运行完整自动化质量链和 100 轮事务级切换；100 轮真实 TUN、60 分钟压力和 Windows 10/11 矩阵仍待执行。
- [x] 检查所有阶段 5 证据，输出唯一阶段结论：当前为有条件通过，隔离 Windows 门禁通过前不开放实验功能。
- [x] 提交最终验证记录：`test(tun): record final validation status`（`c037009`）

## 15. 测试策略与质量命令

### 15.1 自动化测试

- 协议：canonical bytes、HMAC、nonce、防重放、版本、帧截断、超时和未知命令。
- 服务：SCM 状态、ACL、路径、哈希、原子升级、停止幂等和失败动作。
- 配置：普通/TUN 双模式、安全字段覆盖、恶意 YAML、真实 `mihomo -t`。
- 编排：每个事务步骤故障注入、系统代理意图、双核心防护、回退失败。
- 恢复：账本损坏、未知对象、外部修改、服务/核心崩溃、恢复次数耗尽。
- 前端：所有状态、二次确认、事件迟到、错误恢复、键盘和窄窗口。
- 发布：服务/核心资产、版本、哈希、清单、安装器 hook、SBOM 和许可证。

### 15.2 必跑命令

```powershell
cargo fmt --manifest-path crates/tun-protocol/Cargo.toml -- --check
cargo clippy --manifest-path crates/tun-protocol/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path crates/tun-protocol/Cargo.toml

cargo fmt --manifest-path src-service/Cargo.toml -- --check
cargo clippy --manifest-path src-service/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path src-service/Cargo.toml

cargo fmt --manifest-path src-tauri/Cargo.toml -- --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml
cargo test --manifest-path src-tauri/Cargo.toml --test mihomo_sidecar
cargo test --manifest-path src-tauri/Cargo.toml --test profile_switching

npm run check
npm run release:test
npm run tauri build
cargo deny --manifest-path src-tauri/Cargo.toml check
git diff --check
```

预期：全部退出码为 0；MSI、NSIS、updater `.sig`、服务 EXE、固定 mihomo、哈希、SBOM 和许可证材料均由同一 commit 生成。

### 15.3 Windows 人工矩阵

- Windows 10 22H2 x64、Windows 11 23H2/24H2 x64。
- 管理员安装、标准用户触发 UAC、UAC 取消、提权使用不同管理员凭据、安装失败回滚。
- MSI/NSIS 首次安装、完整客户端升级、修复和卸载；每次验证服务与客户端版本一致。
- Wi-Fi、有线、两者同时连接、断网重连、VPN/VirtualBox/Hyper-V 共存。
- 睡眠、现代待机、休眠、注销、关机、服务重启。
- TCP、UDP、DNS、局域网访问、IPv4；IPv6 只验证“不破坏”，不承诺强制接管。
- 应用、服务、mihomo 强杀以及更新安装中断。
- TUN 关闭后普通系统代理、Profile、节点、监控和 updater 回归。

## 16. 验证证据与阶段退出

所有证据进入 `docs/validation/stage-5/`，不得包含 Secret、SID、用户路径、真实订阅或系统网络原值。至少记录：

- 测试命令、退出码、目标 triple、Windows build、应用/服务/mihomo 版本和 commit。
- IPC 负向安全矩阵与 ACL 审核结果。
- 100 轮切换的单核心/零残留统计。
- 服务、核心、应用崩溃与启动恢复结果。
- Windows 网络/电源矩阵、安装器与卸载结果。
- 诊断包敏感扫描和最终 Release 构建产物清单。

只有同时满足以下条件才能标记阶段 5 完成：

1. MSI/NSIS 均以 per-machine 模式强制部署版本匹配的服务；安装任一步失败可完整回滚，不留下孤立服务或可启动客户端。
2. 安装后的日常应用保持普通权限，特权二进制、SCM、ProgramData、Named Pipe 与消息认证通过安全验收。
3. TUN 配置受双边验证，固定 Wintun 来源和再分发证据完整。
4. 普通/服务核心唯一所有权、启用/关闭/热加载/回退事务全部通过。
5. 异常退出、网络切换、休眠恢复、启动恢复和修复只处理受管对象。
6. updater、MSI/NSIS 升级与卸载不会留下活动 TUN、服务或网络残留。
7. Settings 面板通过中英文、主题、键盘、缩放、窄窗口和视觉规范验收。
8. Windows 10/11 x64 的 Wi-Fi、有线和电源矩阵通过，无高严重级别断网风险。
9. 阶段 3 遗留门禁保持真实状态，没有被阶段 5 证据错误关闭。

输出结论只能是：

- `通过：实验性 Windows x64 TUN 已形成可安装、可恢复、可卸载闭环`
- `有条件通过：完成列明的网络、电源或安装器整改后开放实验性 TUN`
- `不通过：修复特权边界、网络残留或双核心问题后重新验证`

## 17. 风险与应对

| 风险                         | 影响                 | 应对                                                       |
| ---------------------------- | -------------------- | ---------------------------------------------------------- |
| LocalSystem 执行用户可写文件 | 本地提权             | Program Files 版本目录、双重哈希、固定 ImagePath、严格 ACL |
| Named Pipe 被同机进程滥用    | 未授权网络接管       | DACL、拒绝远程、HMAC、nonce、限长、固定命令                |
| 普通/特权 mihomo 同时运行    | 端口冲突或路由分叉   | CoreOwner、RuntimeCoordinator、切换前后进程盘点            |
| 崩溃遗留路由/DNS             | 断网或泄漏           | lease 账本、稳定对象 ID、启动修复、有限恢复                |
| 模糊清理误删外部配置         | 破坏 VPN/企业网络    | 只按 lease 创建对象处理，未知对象不删除                    |
| strict-route 兼容性          | VirtualBox 等不可用  | 默认关闭、高级警告、明确诊断字段                           |
| 多网卡 auto-detect 选错      | 流量中断             | 网络通知、健康检查、有界重启、人工矩阵                     |
| 服务与应用版本错配           | 协议或恢复语义不一致 | 协议版本握手、升级阻断、旧版本回滚                         |
| 安装服务失败但客户端已提交   | 客户端与服务版本分叉 | per-machine 事务、先注册服务后提交安装、完整回滚           |
| updater/卸载未先停 TUN       | 文件占用或网络残留   | UpdateInstallGuard、NSIS/WiX hooks、失败阻断               |
| 重复分发 Wintun              | 供应链和许可证混乱   | 使用固定 mihomo 内嵌版本，不旁加载 DLL，记录上游证据       |

## 18. 主要参考资料

- mihomo 顶层 TUN 配置：`https://wiki.metacubex.one/en/config/inbound/tun/`
- Wintun 官方分发与许可证说明：`https://www.wintun.net/`
- Windows Service 概览：`https://learn.microsoft.com/en-us/windows/win32/services/about-services`
- Windows Named Pipes：`https://learn.microsoft.com/en-us/windows/win32/ipc/named-pipes`
- Named Pipe 安全与访问权限：`https://learn.microsoft.com/en-us/windows/win32/ipc/named-pipe-security-and-access-rights`
- Rust `windows-service` `0.8.1`：`https://docs.rs/windows-service/0.8.1/windows_service/`
- Tauri Windows Installer/NSIS hooks/WiX fragments：`https://v2.tauri.app/distribute/windows-installer/`
