# clashT 开发规划

> 文档版本：0.3
> 更新日期：2026-07-22
> 目标平台：Windows 优先，后续支持 macOS 和 Linux  
> 客户端许可证：GPL-3.0  
> 代理核心：mihomo Sidecar  
> 商业模式：开源客户端 + 付费代理订阅服务

## 1. 项目目标

clashT 是一个基于 Rust、Tauri 和 mihomo 的跨平台代理客户端。第一阶段优先完成稳定的 Windows 桌面客户端，提供订阅管理、节点选择、系统代理、流量监控和实验性 TUN 等功能。

客户端本身按照 GPL-3.0 开源。收入主要来自独立部署的代理订阅、账户、套餐和客户服务系统。客户端不得内置未经授权的节点，不在客户端仓库中保存支付密钥、订阅签名私钥或服务端管理凭据。

### 1.1 第一版范围

- Windows 10/11 x64 和 ARM64。
- mihomo 独立 Sidecar 进程。
- Clash/Mihomo YAML 配置和订阅。
- Rule、Global 和 Direct 运行模式。
- HTTP、SOCKS5 和 Mixed 系统代理。
- 节点分组、节点切换和延迟测试。
- 实时日志、流量和连接信息。
- 系统托盘、开机启动和自动更新。
- 实验性 TUN 模式。
- 中文和英文界面。

### 1.2 第一版非目标

- 不自行实现代理协议或网络内核。
- 不同时支持多个代理核心。
- 不在客户端内实现完整支付流程。
- 不支持移动端。
- 不提供复杂的可视化规则编辑器。
- 不保证导入任意历史 Clash 分支的私有配置字段。

## 2. 总体架构

采用 Tauri 客户端、Windows 权限服务和 mihomo Sidecar 分层架构。

```text
React + TypeScript UI
          |
   Tauri Commands / Events
          |
Rust Application Services
  |         |          |          |
配置管理   订阅管理   系统代理   核心管理
          |
   Mihomo Controller Client
     REST + WebSocket
          |
     mihomo Sidecar
          |
 HTTP / SOCKS / Mixed / TUN
```

### 2.1 进程划分

1. `clasht.exe`
   - 提供用户界面和普通权限下的客户端业务。
   - 管理配置、订阅、托盘、自动更新和 mihomo API。

2. `mihomo.exe`
   - 作为 Tauri Sidecar 打包。
   - 负责协议、规则、DNS、代理入站和 TUN 数据面。

3. `clasht-service.exe`
   - 第一版仅在实验性 TUN 阶段引入。
   - 使用 Windows Service 处理管理员权限操作。
   - 负责启动特权 mihomo、管理 TUN 和恢复系统网络设置。

### 2.2 核心设计原则

- UI 不直接启动进程或修改系统设置，只调用 Rust 应用服务。
- mihomo API 封装在独立 `MihomoAdapter` 中。
- 配置生成、配置验证和进程启动是三个独立步骤。
- 启用系统代理前保存原始设置，退出和异常恢复时还原。
- 核心版本固定到经过测试的 release 和 SHA-256，不跟随上游分支自动构建。
- 客户端更新和核心更新使用独立版本号及回滚策略。

## 3. 主要功能点

### 3.1 核心生命周期

- 安装包携带受控版本的 mihomo。
- 启动、停止、重启和健康检查。
- 启动参数和工作目录管理。
- 配置测试通过后才切换运行配置。
- 核心异常退出检测和有限次数自动恢复。
- 记录客户端版本、核心版本和配置版本。
- 核心升级失败时回滚上一版本。

### 3.2 订阅与配置

- 通过 URL 添加订阅。
- 支持请求头、User-Agent 和更新间隔。
- 手动更新、自动更新和失败重试。
- 展示流量、到期时间等订阅响应头信息。
- 本地 YAML 文件导入。
- 多 Profile 保存、切换、重命名和删除。
- 保存原始订阅和生成后的运行配置。
- 配置覆盖：端口、LAN、DNS、TUN 和控制器设置。
- 更新前验证 YAML 和 mihomo 配置。
- 保留最近一个可运行配置用于回滚。

### 3.3 节点与策略组

- 展示策略组及当前选中节点。
- 手动切换节点。
- 单节点和策略组延迟测试。
- 批量测速限流和取消。
- 按名称、延迟和类型过滤。
- 显示节点类型、延迟和可用状态。
- 支持 Select、URL-Test、Fallback 和 Load-Balance 等常用策略组。

### 3.4 代理模式

- Rule、Global 和 Direct 模式切换。
- HTTP、SOCKS5 和 Mixed 入站。
- Windows 系统代理开启、关闭和恢复。
- 代理绕过列表。
- 局域网连接开关和安全提示。
- 退出应用时按用户设置决定是否保持代理运行。

### 3.5 实验性 TUN

- 检查管理员权限和运行环境。
- 安装或加载合规来源的 Wintun。
- 启动、停止和状态检测。
- 配置 Route、DNS Hijack、Auto Route 和 Auto Detect Interface。
- 休眠恢复、网络切换和崩溃后的路由清理。
- TUN 功能默认关闭，并明确标记为实验功能。

### 3.6 运行监控

- 实时上传、下载和累计流量。
- 活跃连接列表。
- 按主机、规则、进程和链路过滤连接。
- 主动关闭单个或全部连接。
- 实时日志和日志等级切换。
- 导出脱敏后的诊断包。

### 3.7 桌面集成

- 系统托盘显示当前状态。
- 托盘快速切换系统代理、模式和常用节点。
- 单实例运行。
- 开机启动。
- 窗口位置和大小记忆。
- 深色和浅色主题。
- 中文和英文国际化。
- 新版本检查、下载、签名验证和安装。

### 3.8 安全与隐私

- Controller 仅监听回环地址。
- 每次安装生成随机 Controller Secret。
- 订阅 URL 和令牌在日志中脱敏。
- 禁止前端直接读取任意文件或执行任意命令。
- Tauri Capability 使用最小权限。
- 更新包和核心二进制必须校验签名或哈希。
- 诊断信息由用户确认后导出，不自动上传配置和节点凭据。

## 4. 技术选型

### 4.1 客户端

| 层级 | 技术 | 用途 |
|---|---|---|
| 桌面框架 | Tauri 2 | 窗口、托盘、打包和原生能力 |
| 后端语言 | Rust stable | 应用服务和系统集成 |
| 前端 | React + TypeScript | 桌面 UI |
| 构建工具 | Vite | 前端开发和构建 |
| 路由 | React Router | 页面路由 |
| 服务端状态 | TanStack Query | 异步状态和缓存 |
| 本地 UI 状态 | Zustand | 轻量客户端状态 |
| UI 基础组件 | Radix UI | 无障碍交互组件 |
| 样式 | Tailwind CSS | 样式系统 |
| 图标 | Lucide React | 桌面界面图标 |
| 国际化 | i18next | 多语言 |

### 4.2 Rust 后端

| 用途 | 推荐库 |
|---|---|
| 异步运行时 | `tokio` |
| 序列化 | `serde`、`serde_json`、`serde_yaml_ng` |
| HTTP 与 WebSocket | `reqwest`、`tokio-tungstenite` |
| 错误处理 | `thiserror`、`anyhow` |
| 日志 | `tracing`、`tracing-subscriber` |
| 并发状态 | `parking_lot`、`arc-swap` |
| 系统代理 | `sysproxy`，使用前固定版本并审核许可证 |
| 系统信息 | `sysinfo` |
| 本地路径 | `directories` |
| 加密 | `aes-gcm`、`getrandom` |
| 哈希 | `sha2` |
| 压缩 | `zip` |
| 重试 | `backon` |
| URL | `url` |
| 时间 | `chrono` |

### 4.3 Tauri 插件

| 插件 | 用途 |
|---|---|
| `tauri-plugin-shell` | 受控启动 mihomo Sidecar |
| `tauri-plugin-process` | 客户端进程操作 |
| `tauri-plugin-updater` | 签名自动更新 |
| `tauri-plugin-autostart` | 开机启动 |
| `tauri-plugin-single-instance` | 单实例 |
| `tauri-plugin-dialog` | 文件选择和确认对话框 |
| `tauri-plugin-fs` | 限定目录文件访问 |
| `tauri-plugin-notification` | 系统通知 |
| `tauri-plugin-window-state` | 窗口状态保存 |

### 4.4 工程质量

| 工具 | 用途 |
|---|---|
| `cargo fmt` | Rust 格式化 |
| `cargo clippy` | Rust 静态检查 |
| `cargo nextest` | Rust 测试执行 |
| `cargo deny` | 许可证、漏洞和依赖来源检查 |
| `cargo about` | 生成第三方许可证清单 |
| ESLint | TypeScript 静态检查 |
| Prettier | 前端格式化 |
| Vitest | 前端单元测试 |
| Playwright | 桌面关键流程测试 |
| GitHub Actions | 构建、测试和发布 |

## 5. 模块拆分

建议使用以下目录边界：

```text
src/
  app/
  pages/
  features/
    dashboard/
    profiles/
    proxies/
    connections/
    logs/
    settings/
  shared/

src-tauri/src/
  commands/
  core/
    adapter.rs
    mihomo.rs
    process.rs
    health.rs
  profile/
    repository.rs
    subscription.rs
    generator.rs
    validator.rs
  proxy/
    system_proxy.rs
    guard.rs
  tun/
    manager.rs
    service_client.rs
  monitoring/
    traffic.rs
    connections.rs
    logs.rs
  settings/
  updater/
  diagnostics/
```

### 5.1 `CoreAdapter`

虽然第一版只使用 mihomo，仍定义最小接口隔离核心细节：

```rust
trait CoreAdapter {
    async fn version(&self) -> Result<CoreVersion>;
    async fn health(&self) -> Result<CoreHealth>;
    async fn reload_config(&self, path: &Path) -> Result<()>;
    async fn set_mode(&self, mode: ProxyMode) -> Result<()>;
    async fn groups(&self) -> Result<Vec<ProxyGroup>>;
    async fn select_proxy(&self, group: &str, proxy: &str) -> Result<()>;
    async fn delay_test(&self, proxy: &str) -> Result<DelayResult>;
}
```

该接口不是为了第一版支持多核心，而是为了避免 UI、订阅模块和进程模块直接依赖 mihomo API 数据结构。

## 6. 分阶段开发规划

### 阶段 0：技术验证

目标：在正式开发前验证 mihomo 能满足产品关键路径。

开发内容：

- 创建最小 Tauri 2 + React 项目。
- 打包并启动固定版本 mihomo Sidecar。
- 验证 Controller 鉴权和健康检查。
- 验证配置测试、热加载和异常退出检测。
- 验证代理组、测速、日志、流量和连接 API。
- 验证 Windows 系统代理开启和恢复。
- 使用至少 20 份真实脱敏订阅建立兼容样本。

验收标准：

- 安装包能在干净的 Windows 10/11 环境启动。
- mihomo 无需用户手动安装。
- 关键 Controller API 均有自动化契约测试。
- 系统代理在正常退出和强制结束后均有恢复方案。

### 阶段 1：应用骨架与核心管理

状态：**已完成（2026-06-14）**

目标：建立可以长期扩展的客户端基础结构。

开发内容：

- 页面布局、路由、主题和国际化。
- Rust 命令、事件和统一错误模型。
- mihomo 进程启动、停止、重启和状态机。
- 应用目录、配置目录和日志目录管理。
- 单实例、窗口状态和托盘基础功能。
- Controller Secret 生成与安全保存。

验收标准：

- 应用能够稳定管理 mihomo 生命周期。
- UI 能准确展示停止、启动、运行和错误状态。
- 重复启动客户端不会产生多个实例或多个核心进程。

验收结论：

- 自动化测试、x64 Release 构建、50 轮核心压力测试及强制终止残留测试通过。
- 项目负责人已完成人工托盘功能验证。
- ARM64 验证暂不纳入阶段 1 完成条件。
- 阶段 1 通过，开发工作进入阶段 2。

### 阶段 2：订阅与 Profile

状态：**已完成（2026-07-15）**

目标：完成从订阅导入到生成可运行配置的完整流程。

开发内容：

- 添加、编辑、删除和更新订阅。
- 本地 YAML 导入。
- Profile 列表和当前 Profile 切换。
- 订阅响应头解析。
- 配置覆盖和运行配置生成。
- 配置校验、原子写入和失败回滚。
- 自动更新调度和指数退避。

验收标准：

- 配置更新失败不会破坏当前代理连接。
- 订阅 URL、令牌和节点凭据不出现在普通日志中。
- Profile 切换失败时自动恢复上一份可运行配置。

验收结论：

- 订阅、本地导入、生成、真实 mihomo 校验、切换、回滚和自动更新闭环完成。
- 78 项 Rust 单元测试、4 项真实 Sidecar 集成测试和 5 项前端测试通过。
- Windows x64 Release EXE 构建、安全扫描和浏览器可访问性/响应式验收通过。
- 阶段 2 通过，开发工作可以进入阶段 3。

### 阶段 3：节点、模式与系统代理

详细设计：`docs/stage-3-node-mode-system-proxy-plan.md`

状态：**实现与自动化验证完成；真实 Windows 人工矩阵有条件通过（更新于 2026-07-19）**

目标：达到可日常使用的代理客户端状态。

开发内容：

- 策略组和节点列表。
- 节点选择、单节点测速和批量测速。
- Rule、Global 和 Direct 模式。
- 系统代理开启、关闭、绕过列表和状态检测。
- 托盘快速切换模式和节点。
- 局域网连接开关。

验收标准：

- 用户可在三次操作内完成订阅添加、节点选择和代理开启。
- 网络切换后系统代理状态与 UI 保持一致。
- 批量测速不会阻塞 UI 或造成无界并发。

验收结论：

- 日常代理主路径、节点与模式控制、系统代理 Guard、动态托盘和完整自动化质量链已经完成。
- 真实 Windows 已验证手动代理接管与恢复、浏览器流量、外部修改、核心异常和客户端强制结束恢复。
- PAC/自动检测恢复缺陷仍阻断完全通过；网络切换、睡眠恢复、长绕过列表和原生 Release 托盘复核仍待人工执行。

### 阶段 4：监控与诊断

详细设计：`docs/stage-4-monitoring-diagnostics-plan.md`

状态：**已完成（2026-07-16）**

目标：提供日常排障和运行观察能力。

开发内容：

- 实时上下行流量。
- 连接列表、筛选和关闭连接。
- 实时日志、等级切换和暂停滚动。
- 客户端日志轮转。
- 脱敏诊断包导出。
- 核心崩溃信息和恢复记录。

验收标准：

- 长时间运行不会因日志或连接列表导致内存持续增长。
- 诊断包不包含明文订阅 URL、Secret 或节点密码。
- WebSocket 断开后可以自动恢复订阅。

验收结论：

- 流量、连接、核心日志、客户端日志、恢复记录和脱敏诊断包闭环完成。
- 有界缓存、背压、重连、压力、安全与 Windows x64 MSI/NSIS 构建验证通过。
- 阶段 4 通过；阶段 3 的真实 Windows 网络矩阵继续作为 Beta 发布前门禁。

### 阶段 5：实验性 TUN

详细计划：`docs/stage-5-experimental-tun-plan.md`

状态：**功能实现完成；隔离 Windows 验收矩阵待执行（更新于 2026-07-22）**

目标：提供可控、可恢复的 Windows TUN 功能。

开发内容：

- Windows Service 与 IPC。
- Service 安装、升级和卸载。
- 管理员权限处理。
- Wintun 依赖检查和合规分发。
- TUN 配置生成和状态检测。
- DNS 劫持、路由恢复、休眠恢复和网络切换。
- 启动失败时自动回退系统代理模式。

当前进展：

- 已完成共享认证协议、per-machine 服务安装与供应链清单、受控 TUN 配置物化，以及普通/服务核心唯一 owner。
- 认证服务 IPC、固定特权 mihomo、Tauri 三段切换事务、持久化启动恢复、网络/电源协调器和 Settings 实验面板已接通。
- 诊断导出采用固定字段允许清单并通过敏感模式扫描；NSIS/MSI 已构建并静态验证提权、回滚与有序清理动作。
- 尚待在隔离 Windows 10/11 环境完成真实安装返回码、强杀恢复、100 轮真实切换、60 分钟 TUN、网络/电源及完整打包态视觉矩阵；在这些高风险门禁通过前不标记阶段完成。

验收结论：

- 共享协议、特权服务、TUN 配置、切换与恢复事务、设置界面、诊断导出和安装器清理已实现，完整自动化质量链及 MSI/NSIS 构建通过。
- 阶段 5 有条件通过；只有隔离 Windows 验收矩阵完成且不存在高严重级别网络残留或双核心缺陷后，才开放实验性 TUN。
- 详细证据与唯一结论见 `docs/validation/stage-5/completion.md`。

验收标准：

- TUN 默认关闭，并明确标记为实验功能。
- 异常退出后不会永久破坏系统 DNS 或路由。
- 普通权限 UI 不直接执行特权网络操作。
- Windows 10/11 的 Wi-Fi、有线网络和休眠恢复通过测试。

### 阶段 6：发布与更新

详细计划：`docs/stage-6-release-update-plan.md`

状态：**Windows x64 Beta 实现与真实签名构建完成；远端发布闭环待验收（更新于 2026-07-19）**

目标：形成可持续发布的 Windows 产品。

开发内容：

- Windows 安装包和卸载流程。
- 应用代码签名。
- 更新清单和安装包签名。
- mihomo 独立版本清单、哈希验证和回滚。
- CI 构建、测试、SBOM 和许可证报告。
- Stable、Beta 和 Nightly 更新通道。
- 隐私政策、用户协议和第三方许可证页面。

验收标准：

- 更新包签名不匹配时拒绝安装。
- 卸载时提示并清理系统代理、服务和 TUN 状态。
- 发布产物可追溯到 Git commit、依赖锁文件和核心版本。

当前结论：

- `0.1.0-1` 版本契约、Tauri Updater、安装前安全停机与失败恢复、更新界面和 GitHub Actions 发布流水线已经实现。
- 真实 Windows x64 签名构建已生成 MSI、NSIS 及各自同名 `.sig`，本地质量、发布契约、供应链和视觉验证通过。
- 尚待创建并推送 `v0.1.0-1`，完成 GitHub Draft、版本化 Prerelease、固定 `beta-channel` 和真实应用内升级回归；阶段 3 人工网络矩阵仍是对外 Beta 门禁。

### 阶段 7：跨平台扩展

目标：在 Windows 稳定后支持 macOS 和 Linux。

开发内容：

- 抽象系统代理和特权服务接口。
- macOS LaunchDaemon/Helper 与签名、公证。
- Linux 桌面集成、代理设置和发行包。
- 平台特定 TUN 权限与路由管理。
- 跨平台安装、升级和卸载测试。

验收标准：

- 平台特定实现不进入通用业务模块。
- 同一 Profile 在受支持平台具有一致的基础代理行为。

## 7. 测试策略

### 7.1 单元测试

- Profile 持久化和迁移。
- YAML 覆盖和运行配置生成。
- 订阅响应头解析。
- 日志脱敏。
- 核心状态机。
- 系统代理备份和恢复决策。

### 7.2 契约测试

针对固定 mihomo 版本测试：

- 版本和配置 API。
- Proxy Group 数据结构。
- 节点切换和延迟测试。
- 流量、连接和日志 WebSocket。
- 模式切换和配置热加载。

### 7.3 集成测试

- 启动客户端并拉起 Sidecar。
- 导入订阅并启用系统代理。
- 切换 Profile 和节点。
- 模拟配置错误并验证回滚。
- 模拟 mihomo 崩溃并验证恢复。
- 模拟客户端强制退出并验证系统代理恢复。

### 7.4 发布测试

- 干净 Windows 虚拟机安装与卸载。
- x64 和 ARM64。
- 无管理员权限运行。
- TUN 提权安装和卸载。
- 从上一稳定版本升级。
- 更新失败和断电恢复。

## 8. 开源与商业合规

### 8.1 GPL-3.0 客户端

- 分发客户端二进制时同时提供对应版本完整源码。
- 提供构建说明、许可证文本和第三方版权声明。
- 不删除上游项目版权和许可证信息。
- 修改 mihomo 或其他 GPL 组件时，公开对应修改源码。
- 品牌、Logo、域名和商标独立设计，不冒充上游官方产品。

### 8.2 商业服务边界

- 代理订阅后端独立部署，不与客户端源码混合。
- 支付、套餐、节点调度和运营后台可以作为独立服务维护。
- 客户端通过公开协议访问服务端，不嵌入管理密钥。
- 客户端必须允许用户导入其他兼容订阅，避免形成不必要的强绑定。
- 服务运营必须遵守公司注册地、服务器所在地和用户所在地法律。

### 8.3 依赖审核

CI 中执行：

```text
cargo deny check
cargo about generate
pnpm licenses list
```

允许清单优先包括：

- MIT
- Apache-2.0
- BSD-2-Clause
- BSD-3-Clause
- ISC
- MPL-2.0
- GPL-3.0-compatible licenses

新增依赖必须检查：

- 直接许可证和子依赖许可证。
- 商标与品牌附加限制。
- 预编译二进制再分发条款。
- 字体、图标、GeoData、规则集和数据库授权。
- 是否包含不可商用或来源不明的素材。

## 9. 关键风险

| 风险 | 处理方式 |
|---|---|
| mihomo 上游仓库或发布渠道变化 | 固定 release、commit 和哈希；维护镜像和回滚版本 |
| 配置格式持续变化 | 建立配置兼容样本和契约测试 |
| TUN 导致断网 | 默认关闭；独立权限服务；保存和恢复路由/DNS |
| 系统代理未恢复 | Proxy Guard、启动时检测残留状态、卸载清理 |
| 订阅泄漏 | 日志脱敏、最小诊断数据、Secret 不进入前端 |
| 更新供应链攻击 | 签名更新、哈希校验、固定依赖和 SBOM |
| GPL 分发不合规 | 发布流程自动生成源码链接和许可证清单 |
| 单人维护范围过大 | 第一版只做 Windows 和单核心，延后规则编辑器与多核心 |

## 10. 第一版发布标准

满足以下条件后发布 `1.0.0`：

- Windows 10/11 x64 日常运行稳定。
- 订阅、Profile、节点、模式和系统代理流程完整。
- mihomo 崩溃不会长期破坏系统代理状态。
- 关键 API 具有契约测试。
- 普通模式连续运行 72 小时无明显内存增长。
- 实验性 TUN 可以独立关闭，不阻塞基础版本发布。
- 安装包和更新包完成签名验证。
- 源码、构建说明、GPL-3.0 和第三方许可证同步发布。
- 隐私政策、用户协议和服务条款完成审查。

## 11. 建议开发顺序

严格按照以下顺序推进：

1. 完成阶段 0，确认 mihomo API 和 Windows 系统代理路径。
2. 完成阶段 1 至阶段 3，形成最小可用客户端。
3. 发布内部 Alpha，验证真实订阅兼容性。
4. 完成阶段 4 和阶段 6，发布不含 TUN 承诺的 Beta。
5. 独立推进阶段 5，TUN 作为实验功能交付。
6. Windows 稳定后再开始阶段 7。

不建议在阶段 3 完成前开发支付、复杂动画、规则编辑器、多核心或 macOS/Linux 版本。
