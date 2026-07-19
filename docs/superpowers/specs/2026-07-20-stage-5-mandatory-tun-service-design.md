# clashT 阶段 5 强制安装 TUN 服务设计

> 文档版本：0.1
>
> 日期：2026-07-20
>
> 上级规划：`docs/clasht-development-plan.md`
>
> 现有实施计划：`docs/stage-5-experimental-tun-plan.md`
>
> 状态：已确认，等待书面规格最终审阅

## 1. 背景与决策

阶段 5 为 clashT 增加 Windows x64 实验性 TUN。原计划允许用户安装客户端后再按需安装特权服务，用户现已明确选择：**安装客户端时强制安装服务，普通用户安装客户端也必须提权**。

本设计据此固定以下决策：

1. MSI 与 NSIS 均采用 per-machine 安装，安装过程必须取得管理员权限。
2. 安装器强制部署并注册 `clashTService`；服务安装失败时客户端安装整体失败。
3. 服务使用 LocalSystem 账号和 Demand Start，不随系统启动常驻。
4. `clasht.exe` 日常运行保持普通权限；只有服务、特权 mihomo、Wintun、路由和恢复账本位于特权边界。
5. TUN 功能仍默认关闭，并在界面明确标记为实验功能。
6. 服务升级和卸载由 MSI/NSIS 统一管理，不再提供独立安装或卸载 TUN 组件的产品流程。

## 2. 目标与非目标

### 2.1 目标

- 安装完成后，每台机器只有一个与客户端版本匹配的 `clashTService`。
- 普通权限 UI 能通过受保护的本机 IPC 控制固定语义的 TUN 操作。
- 普通核心与特权核心任意时刻最多运行一个。
- 启用、关闭、更新、卸载、崩溃和电源/网络恢复均有可验证的清理边界。
- 任何失败不会持久化虚假的 TUN 状态，也不会模糊删除非 clashT 创建的网络对象。

### 2.2 非目标

- macOS、Linux、Windows ARM64 TUN。
- 让整个 Tauri 应用以管理员身份运行。
- 用户自定义 TUN 设备名、MTU、路由表、CIDR、DNS 劫持表达式或出口接口。
- 同时启用 TUN 与 Windows 系统代理。
- 在线下载或旁加载独立 `wintun.dll`。
- 服务自动启动、长期空闲常驻或后台遥测。

## 3. 安装与服务生命周期

### 3.1 安装模式

- NSIS 设置 `installMode: "perMachine"`。
- MSI 保持机器级安装，并通过 WiX fragment 注册服务和清理动作。
- 客户端、服务和固定 mihomo 安装到管理员保护的 Program Files 目录。
- 服务数据与恢复账本位于 `%ProgramData%\clashT\`。
- 安装器在注册服务前校验服务 EXE、mihomo EXE、版本和 SHA-256。
- 文件复制、ACL、SCM 注册或服务配置任一失败，安装器回滚已经写入的文件和服务项。

### 3.2 服务配置

- 服务名：`clashTService`。
- 显示名：`clashT Experimental TUN Service`。
- 账号：LocalSystem。
- 服务类型：Own Process。
- 启动类型：Demand Start。
- 不允许交互式桌面。
- 接受 Stop、Shutdown、Preshutdown、PowerEvent 和 Interrogate。
- SCM 只自动重启两次，延迟 2 秒和 10 秒；第三次保持停止，避免持续断网循环。

### 3.3 更新

应用更新前必须：

1. 阻止新的 Profile、核心、节点、模式、系统代理和 TUN 写操作。
2. 停止特权核心并确认 lease 清理完成。
3. 停止 `clashTService`。
4. 恢复受管系统代理并停止普通核心。
5. 只有上述步骤全部成功后才允许 updater 安装。

新安装器原子替换客户端、服务和固定 mihomo，并重新确认 SCM ImagePath、版本和哈希。安装失败时保留上一组完整文件与服务注册，不产生混合版本。

### 3.4 卸载

卸载器必须先停止服务、终止受管核心、清理活动 lease、删除 SCM 注册，再删除程序和 ProgramData 中的受管文件。网络清理或服务删除失败时：

- 交互卸载停止并显示稳定错误与修复建议。
- 静默卸载返回非零退出码。
- 不显示卸载成功，也不删除恢复所需账本。

## 4. 特权边界与 IPC

### 4.1 文件与身份边界

- LocalSystem 服务只执行 Program Files 中由安装器写入并校验的 EXE。
- 普通用户不能写服务目录、修改 SCM ImagePath 或覆盖服务使用的 mihomo。
- ProgramData 服务目录只允许 SYSTEM、Administrators 和安装器登记的本机用户读取必要状态；Secret 文件使用更严格 ACL。
- Controller Secret 与 IPC Secret 分离，均不作为命令行参数传递。

### 4.2 命名管道

IPC 固定使用 `\\.\pipe\clashT.tun.v1`，并满足：

- `PIPE_REJECT_REMOTE_CLIENTS`。
- DACL 拒绝 Network 与 Anonymous。
- 只允许 SYSTEM、Administrators 和登记用户 SID。
- 4 字节小端帧长度，单帧最大 4 MiB。
- 读写超时 5 秒，完整请求超时 15 秒。
- 协议版本、请求 ID、16 字节 nonce 和 HMAC-SHA256。
- 服务保存 60 秒、最多 256 个 nonce 的有界防重放窗口。
- 未知字段、未知命令、版本错误、错误 HMAC、重复 nonce 和超长帧全部拒绝。

服务只接受：

- `GetStatus`
- `StartTun`
- `ReloadTun`
- `StopTun`
- `RepairNetworkState`
- `PrepareServiceUpgrade`

服务不得接受客户端提供的任意 EXE 路径、命令行、工作目录、Controller 地址、Shell 文本或网络清理表达式。

## 5. 核心所有权与数据流

`CoreManager` 继续作为应用内唯一核心事实来源，并增加：

```rust
pub enum CoreOwner {
    Local,
    Service,
}
```

本地 owner 使用现有进程与 Job Object；服务 owner 通过 IPC 控制特权 mihomo。Controller 仍固定监听 `127.0.0.1:9090`，因此节点、测速和监控继续使用现有 Adapter，不接触进程权限细节。

### 5.1 启用 TUN

1. 检查更新门禁并获取 `RuntimeCoordinator`。
2. 校验活动 Profile、服务协议、服务版本和恢复状态。
3. 生成受控 TUN candidate；普通侧和服务侧分别解析并测试。
4. 暂停调度器，取消测速和冲突后台任务。
5. 恢复 Windows 系统代理并停止普通核心。
6. 服务建立 lease，启动特权核心并等待 Controller 与 TUN 网络对象健康。
7. `CoreOwner` 切换为 Service，重放节点选择并恢复监控。
8. 最后持久化 `enabled_intent=true` 并发布状态事件。

### 5.2 关闭 TUN

1. 暂停冲突写操作并记录系统代理意图。
2. 服务停止特权核心并清理当前 lease。
3. 清理成功后将 owner 切回 Local。
4. 使用普通配置启动核心，恢复节点选择与监控。
5. 按先前意图恢复系统代理。
6. 最后持久化 `enabled_intent=false`。

### 5.3 失败回退

启用流程任何一步失败都执行反向补偿：停止服务核心、清理 lease、切回 Local、启动普通核心并恢复监控。只有用户已确认 `fallback_to_system_proxy=true` 时才重新启用系统代理。

回退自身失败时进入 `recovery_required`，禁止再次启用 TUN，但保留修复网络状态和导出诊断入口。

## 6. TUN 配置与 Wintun

来源 Profile 不得决定特权 TUN 字段。运行配置固定覆盖：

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

`strict-route` 是唯一首阶段可调高级项，默认关闭，并在 UI 显示 VirtualBox 等兼容性警告。其他来源 TUN 字段全部删除。

固定 mihomo `v1.19.27` 已内嵌 Wintun 加载路径。安装器只分发固定 mihomo，不另带 `wintun.dll`；清单记录 mihomo 来源、哈希、Wintun 上游版本与再分发依据。

## 7. 网络账本与恢复

- 每次 `StartTun` 生成唯一 lease ID。
- 服务记录启动前摘要与启动后新增对象的稳定身份，只记录本次 lease 创建的对象。
- 账本使用临时文件、flush 和 rename 原子写入。
- 服务启动时发现未完成 lease，先终止受管 PID，再按稳定对象 ID 清理。
- 不按网卡名称前缀、默认路由范围或相似防火墙名称批量删除。
- 未登记或身份不确定的对象保持不动，并进入 `recovery_required`。
- PowerEvent Resume 与网络接口变化触发同一个去重 reconcile。
- 网络变化去抖 2 秒；恢复最多 3 次，退避 1、3、10 秒。
- 恢复耗尽后停止特权核心、清理受管对象并等待用户处理。

## 8. 前端体验

Settings 中新增“实验性 TUN”面板：

- 服务由安装器强制安装，因此不显示安装/卸载组件按钮。
- 正常状态显示服务版本、TUN 状态、固定 mixed 栈、自动路由和 DNS 劫持摘要。
- 首次启用使用两段确认，明确全局流量、DNS、虚拟网卡、兼容性和失败回退。
- `strict-route` 位于高级区域，默认关闭。
- 运行态显示 Service owner、最近健康时间和恢复状态，不伪造 IP、DNS 或路由数据。
- `recovery_required` 提供修复、关闭实验功能和导出诊断入口。
- 服务缺失或版本不匹配属于安装损坏，显示“修复客户端安装”，不尝试从应用内下载服务。

页面遵循 `design/FRONTEND_DESIGN_PROMPT.md`，覆盖中英文、深浅主题、键盘、720px 窄窗口、200% 缩放和 reduced motion。

## 9. 错误、日志与诊断

- 所有 Win32、SCM、IPC 和 mihomo 原始错误映射为稳定错误码。
- 服务日志只记录事件、阶段、请求 ID、lease ID 哈希前缀、版本、耗时、对象数量和错误码。
- 不记录 IPC 帧、Secret、配置正文、订阅 URL、SID、接口地址或系统网络原值。
- 诊断包只新增脱敏状态、服务/协议版本、恢复次数、对象计数和时间。
- 默认不包含 ProgramData 原始账本、服务 Secret、active YAML 或完整服务日志。

## 10. 测试与验收

### 10.1 自动化

- 协议 canonical bytes、HMAC、nonce、防重放、限长、超时和版本错误。
- 安装路径、哈希、ACL、SCM 配置、安装失败回滚和混合版本拒绝。
- 普通/TUN 配置覆盖、恶意字段删除和真实 mihomo `-t`。
- 启用/关闭每一步的故障注入和反向补偿。
- 双核心防护、Profile 热加载、更新门禁和卸载阻断。
- 账本损坏、外部网络变化、重复停止和恢复次数耗尽。
- 前端正常、切换、恢复、安装损坏、键盘和窄窗口状态。

### 10.2 Windows 人工矩阵

- Windows 10 22H2 与 Windows 11 23H2/24H2 x64。
- 管理员安装、标准用户触发 UAC、UAC 取消、安装失败回滚。
- Wi-Fi、有线、双网卡、断网重连、VPN/VirtualBox/Hyper-V 共存。
- 睡眠、现代待机、休眠、注销和关机。
- 应用、服务和 mihomo 强制终止。
- MSI/NSIS 安装、应用内更新、升级失败和卸载。
- 100 轮普通/TUN 切换，验证单核心和零受管网络残留。

### 10.3 阶段退出

阶段 5 只有在以下条件同时满足时通过：

1. 两种安装器均强制安装版本匹配的服务，失败可完整回滚。
2. 日常应用保持普通权限，IPC 与服务文件边界通过负向安全测试。
3. 普通/服务核心唯一所有权和完整切换事务通过。
4. 网络、电源、崩溃、更新和卸载恢复只处理受管对象。
5. Windows 10/11 x64 人工矩阵无高严重级别断网或本地提权问题。
6. 阶段 3 遗留门禁保持真实状态，不被阶段 5 证据错误关闭。

## 11. 已否决方案

### 11.1 按需安装服务

优点是普通代理用户安装客户端无需提权；缺点是应用和服务可能版本错配，安装、升级、修复和卸载路径分叉。用户已明确否决。

### 11.2 整个应用以管理员身份运行

实现较简单，但扩大 WebView、插件、Profile 和普通业务代码的特权攻击面，不符合最小权限原则。

### 11.3 安装并自动常驻服务

可以减少首次启用等待，但在 TUN 默认关闭时仍消耗后台资源并扩大长期攻击面。采用 Demand Start 更符合实验功能边界。
