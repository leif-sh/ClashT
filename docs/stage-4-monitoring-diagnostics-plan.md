# clashT 阶段 4：监控与诊断详细设计与开发计划

> 文档版本：0.1
> 更新日期：2026-07-19
> 上级规划：`docs/clasht-development-plan.md`
> 前置阶段：`docs/stage-3-node-mode-system-proxy-plan.md`
> 前端规范：`design/FRONTEND_DESIGN_PROMPT.md`
> 阶段目标：在不泄漏代理凭据或无限占用资源的前提下，提供可信、可恢复、可导出的运行观察与日常排障闭环
> 阶段状态：已完成并通过验收（2026-07-16）；阶段 3 人工网络矩阵继续作为 Beta 发布前条件

## 0. 设计结论

阶段 4 采用以下关键方案：

1. mihomo Controller 的 `/traffic`、`/connections` 和 `/logs` 是核心实时数据的事实来源；Rust 统一维护 WebSocket，不允许前端直连 Controller 或接触 Secret。
2. `MonitoringSupervisor` 按流量、连接和核心日志分别维护至多一个上游订阅。前端页面只订阅经过采样、限长和脱敏的 Tauri Events，避免重复连接和无界事件流。
3. 流量按 1 秒采样，内存只保留最近 10 分钟；连接只保留最新快照；核心实时日志只保留最近 2,000 条。阶段 4 不建立长期流量或连接历史数据库。
4. 所有实时流都带 `session_id`、`sequence` 和 `observed_at`。核心重启、Profile 切换或上游重连会开始新会话，前端必须丢弃旧会话迟到事件。
5. WebSocket 断开采用有上限的指数退避并带抖动；核心停止时进入明确的 `unavailable` 状态，不用旧数据伪装成实时状态。
6. 连接关闭按稳定连接 ID 执行并读回确认。关闭全部连接是破坏性操作，必须由 UI 二次确认；筛选只影响展示，不扩大后端操作范围。
7. 客户端日志改为结构化、有级别、可轮转的单写入边界；核心原始标准输出与客户端日志分开存储，任何模块不得自行打开日志文件追加任意正文。
8. 核心崩溃与自动恢复写入有限、结构化的恢复记录，只保存稳定错误码、退出码和阶段信息，不保存完整命令、配置正文、Controller 响应或原始系统代理值。
9. 诊断包由 Rust 按允许清单生成。默认不包含订阅 URL、原始 YAML、节点地址/凭据、Controller Secret、连接明细、进程完整路径、Windows 原始代理值或 mihomo 原始日志。
10. 诊断包生成采用隔离临时目录、逐项大小上限、敏感模式复扫和原子落盘；任一必选安全检查失败时拒绝导出，不产出“部分安全”的包。
11. Dashboard、Connections 和 Logs 页面共用同一监控服务。页面不可见时停止高频 UI 投递，但 Rust 上游连接的启停由统一引用计数和宽限期控制。
12. 阶段 3 的真实 Windows 网络人工矩阵按用户决定暂缓。该遗留项继续保留为发布前验收条件，不得在阶段 4 文档或证据中改写为已通过。

## 1. 阶段目标

阶段 4 将阶段 3 的日常代理控制闭环扩展为可观察、可诊断的桌面客户端。完成后，用户应能确认当前上下行速率，定位活动连接，查看核心实时日志，安全关闭异常连接，并在出现崩溃或恢复失败时导出可供排障的脱敏诊断包。

本阶段不是简单把 mihomo WebSocket 转发给 React。实时数据必须经过 Rust 的生命周期、资源、隐私和错误边界，避免以下问题：

- Dashboard、连接页和日志页各自建立 WebSocket，造成重复上游负载和状态分叉。
- 页面关闭后后台任务仍持续投递，导致内存、CPU 或事件队列持续增长。
- 核心重启后旧连接或旧日志事件覆盖新会话状态。
- 上游一次超大连接快照或日志行直接进入前端，造成界面冻结。
- 连接目标、进程路径、订阅信息或节点凭据进入客户端日志和诊断包。
- WebSocket 断开后 UI 继续显示“实时”或无限快速重连。
- 关闭连接命令使用筛选条件或可伪造字段，误关非目标连接。
- 诊断包为了“完整”直接复制整个数据目录或原始日志目录。

### 1.1 必须完成

- 实时上传、下载速率和累计流量读取。
- 最近 10 分钟的有界流量序列与 Dashboard 摘要。
- 活动连接列表、分页/虚拟化展示、搜索、筛选、排序和刷新状态。
- 单连接关闭和带确认的全部连接关闭。
- mihomo 实时日志、等级切换、暂停滚动、清屏和文本筛选。
- WebSocket 鉴权、消息上限、会话隔离、断线重连和核心生命周期联动。
- 客户端结构化日志、大小轮转、保留策略和安全字段边界。
- 核心崩溃、自动恢复尝试和最终结果记录。
- 允许清单驱动的脱敏诊断包预览与导出。
- Connections、Logs、Dashboard 页面及中英文、主题、键盘和窄窗口适配。
- 长时间运行、事件背压、异常消息、敏感信息和阶段收口验收。

### 1.2 用户可见能力

- 用户可以在 Dashboard 查看当前上下行速率、累计流量和最近趋势。
- 用户可以查看活动连接数量、网络类型、目标、规则、链路、上传量、下载量和持续时间。
- 用户可以按目标、规则、链路、网络类型和进程名筛选连接，并按流量或开始时间排序。
- 用户可以关闭单个连接；关闭全部连接前会看到影响说明并二次确认。
- 用户可以查看 Debug、Info、Warning 和 Error 级别的实时核心日志，暂停自动滚动而不停止接收。
- 用户可以清空当前显示缓冲，但不会误删磁盘日志或影响其他页面。
- WebSocket 断开、正在重连、核心停止和数据被截断时，用户能看到明确状态。
- 用户可以预览诊断包将包含和排除的内容，选择保存位置并导出 ZIP。
- 用户可以查看最近核心崩溃、恢复尝试次数、恢复结果和发生时间。

### 1.3 不在本阶段实现

- 抓包、TLS 解密、请求正文、HTTP Header、DNS 查询明细或内容审计。
- 长期流量统计、按日/月报表、SQLite 时序库或云端同步。
- 连接历史回放；连接从 mihomo 快照消失后不持久化。
- GeoIP 地图、国家旗帜推断、进程图标提取或规则编辑器。
- 正则表达式搜索、复杂查询语言或用户自定义 WebSocket 地址。
- 远程诊断上传、工单系统、遥测上报或后台自动发送诊断包。
- 修改 mihomo 日志输出文件配置或向前端返回原始 Controller JSON。
- 修改节点、规则、Profile 或系统代理的阶段 3 业务语义。
- Windows Event Log、崩溃转储、MiniDump 或内核级性能采样。
- macOS、Linux 和 ARM64 专项验收。

## 2. 前置条件与当前约束

阶段 3 的自动化实现和证据已完成，阶段 4 可以依赖：

- `CoreManager` 的启动、停止、异常检测、有限恢复和脱敏标准输出落盘。
- 固定 mihomo `v1.19.27`、回环 Controller、随机 Secret 和 `.no_proxy()` HTTP 边界。
- `RuntimeCoordinator` 对 Profile、运行配置、核心与系统代理关键变更的串行化。
- `ProfileService` 的活动 Profile 事实来源和安全公共 DTO。
- Dashboard、Proxies、Settings、Tauri Commands/Events、主题和中英文基础。
- 阶段 3 已验证的 Controller 鉴权、错误正文隔离和敏感信息扫描模式。

开发前必须正视以下现状：

1. 当前 `MihomoAdapter` 使用阻塞 HTTP 请求，没有正式 WebSocket 客户端和流式任务生命周期。
2. 当前 `CoreManager` 直接将 Sidecar stdout/stderr 追加到 `mihomo.log`，只有 5 MiB 单备份轮转和 Controller Secret 替换，没有统一客户端日志服务。
3. 当前核心异常只在 `CoreStatus.last_error` 中保存字符串和重启次数，没有可查询的结构化历史。
4. 当前 Tauri Events 主要用于低频状态变化，尚未验证每秒流量、连接快照和日志批次的背压。
5. 当前前端没有 Connections 和 Logs 路由，也没有图表或大列表虚拟化依赖。
6. 当前诊断导出没有安全允许清单、压缩格式、大小预算或用户可见预览。
7. 阶段 3 人工 Windows 网络矩阵尚未执行；阶段 4 不应通过监控功能触发或替代该验证。

### 2.1 阶段 3 人工验收的处理

- `docs/validation/stage-3/completion.md` 保持“有条件通过”，不伪造人工结论。
- 阶段 4 开发可以基于阶段 3 已通过的自动化边界开始。
- 若阶段 4 修改 `CoreManager`、退出路径、系统代理生命周期或托盘行为，必须重新执行相关阶段 3 自动化回归。
- 真实代理流量、Wi-Fi/有线切换、睡眠恢复和真实 Internet Settings 矩阵仍是 Beta/发布前阻断项。

## 3. 成功条件与核心不变量

### 3.1 可验证成功条件

- 核心运行时，流量、连接和日志流均能在 3 秒内进入实时状态。
- 人为断开任一 WebSocket 后自动重连；30 秒内仍失败时保持有界退避并显示明确错误。
- 同一类型上游流在任意时刻最多存在一个连接，页面反复挂载不会累积后台任务。
- 60 分钟高流量、2,000 活动连接和高频日志压力下，内存不会随事件总量线性增长。
- 核心停止、重启、Profile 切换后旧 `session_id` 数据不会出现在新会话视图中。
- 单连接关闭只使用当前会话中已见且格式合法的连接 ID，并通过后续快照确认消失。
- 客户端日志按大小轮转并执行保留上限，失败时不影响代理主链路。
- 诊断包只包含清单内文件，生成前后扫描均不发现订阅 URL、Secret、节点认证字段或原始配置正文。
- 诊断包生成取消或失败时不留下可被误认作完整包的目标文件。
- 页面不可见、主窗口隐藏和核心停止时，高频任务按设计降载或停止。

### 3.2 不变量

1. 前端不得接收 Controller 地址、Secret、WebSocket URL 或原始响应。
2. 监控服务不得持有 `RuntimeCoordinator`、`CoreManager` 或 Profile 仓储锁进行网络等待或 Event 发送。
3. 每类上游流最多一个活动任务；重连前必须结束或取消旧任务。
4. 所有流式 DTO 必须有显式长度、数量和枚举边界，未知字段不得透传。
5. 流量与连接数据只在内存保存；诊断包默认不包含连接明细和访问目标。
6. 暂停滚动只改变 UI 跟随行为，不停止接收、重连或后端限长。
7. 清屏只清除当前前端缓冲，不删除日志文件或改变核心日志等级。
8. 连接关闭只接受稳定 ID；不得按目标、规则、索引、筛选结果或整行 DTO 执行。
9. 核心停止或错误时，实时状态必须标为不可用，不复用最后快照伪装在线。
10. 普通日志不得记录订阅 URL、Controller Secret、原始 YAML、节点服务器/认证、连接目标或进程完整路径。
11. 诊断导出只允许 Rust 生成的固定相对路径；不得递归复制应用数据目录。
12. 任一监控或日志失败不得阻断核心停止、Proxy Guard 恢复或应用退出。

## 4. 总体架构

```text
Dashboard / Connections / Logs / Diagnostics
                    |
          Tauri Commands + Events
                    |
             MonitoringService
                    |
          MonitoringSupervisor
         /          |           \
 TrafficWorker  ConnectionWorker  CoreLogWorker
         \          |           /
              MihomoAdapter
        WS /traffic /connections /logs

CoreManager ---------- RecoveryHistoryRepository
    |
StructuredLogService -- rotating client logs
    |
DiagnosticsService
    +-- allowlisted snapshots
    +-- recovery history
    +-- structured client log tail
    +-- manifest + checksums
    `-- atomic ZIP export
```

### 4.1 职责边界

| 模块                       | 负责                                                      | 不负责                   |
| -------------------------- | --------------------------------------------------------- | ------------------------ |
| `core::monitoring_adapter` | 固定 Controller WebSocket/REST 契约、鉴权、解析和错误映射 | UI 缓冲、磁盘历史        |
| `monitoring::supervisor`   | 单实例任务、取消、重连、会话和订阅引用                    | 业务筛选、文件导出       |
| `monitoring::traffic`      | 采样、单位、累计值和有界环形缓冲                          | 长期统计、账单流量       |
| `monitoring::connections`  | 快照归一化、截断、稳定 ID 和关闭确认                      | 连接历史、内容检查       |
| `monitoring::core_logs`    | 日志等级、批次、限长和内存缓冲                            | 客户端磁盘日志           |
| `logging`                  | 客户端结构化日志、脱敏、轮转和保留                        | 保存 Controller 原始正文 |
| `recovery`                 | 崩溃与恢复事件的有限持久化                                | 进程恢复决策本身         |
| `diagnostics`              | 允许清单、快照、复扫、ZIP 和原子落盘                      | 自动上传、复制整个目录   |
| `commands`                 | 参数校验、会话校验、DTO 和用户触发边界                    | 建立任意 Controller 连接 |
| React hooks                | 订阅事件、丢弃迟到事件、页面状态                          | 自行轮询 Controller      |

## 5. 目标模块与文件

```text
src/
  pages/
    connections/
      ConnectionsPage.tsx
    logs/
      LogsPage.tsx
    settings/
      SettingsPage.tsx
  features/
    monitoring/
      TrafficSummary.tsx
      TrafficChart.tsx
      MonitoringStatus.tsx
      useTrafficMonitor.ts
    connections/
      ConnectionToolbar.tsx
      ConnectionTable.tsx
      ConnectionDetails.tsx
      useConnections.ts
    logs/
      LogToolbar.tsx
      LogViewer.tsx
      useCoreLogs.ts
    diagnostics/
      DiagnosticExportPanel.tsx
      RecoveryHistory.tsx
      useDiagnostics.ts
  shared/api/
    monitoring.ts
    diagnostics.ts
  shared/i18n/locales/
    en.json
    zh-CN.json

src-tauri/src/
  commands/
    monitoring.rs
    diagnostics.rs
  core/
    monitoring_adapter.rs
    state.rs
  monitoring/
    mod.rs
    model.rs
    supervisor.rs
    traffic.rs
    connections.rs
    core_logs.rs
  logging/
    mod.rs
    model.rs
    redaction.rs
    writer.rs
  recovery/
    mod.rs
    model.rs
    repository.rs
  diagnostics/
    mod.rs
    model.rs
    collector.rs
    scanner.rs
    archive.rs
  paths/
    mod.rs
  error.rs
  lib.rs
```

目录可以按实现调整，但必须保持“上游适配、流生命周期、客户端日志、恢复历史和诊断导出”五个边界独立。

## 6. Controller 契约与安全边界

### 6.1 固定接口

阶段 4 只允许访问固定 mihomo `v1.19.27` 的以下接口：

| 能力         | 方法与路径                 | 使用方式                        |
| ------------ | -------------------------- | ------------------------------- |
| 实时流量     | `GET /traffic`             | WebSocket，只读                 |
| 连接快照     | `GET /connections`         | WebSocket，只读                 |
| 核心日志     | `GET /logs?level={level}`  | WebSocket，只读，等级为固定枚举 |
| 关闭单连接   | `DELETE /connections/{id}` | REST，URL segment 编码          |
| 关闭全部连接 | `DELETE /connections`      | REST，明确用户操作              |

实现规则：

- 复用固定回环地址和 `Authorization: Bearer <secret>`，拒绝非回环地址和不匹配 Secret。
- WebSocket 客户端禁用系统代理，不跟随重定向，不接受前端提供的路径、Query 或 Header。
- 单条 WebSocket 文本消息最大 2 MiB；超过上限关闭该流并返回稳定错误码。
- 二进制帧、无效 UTF-8、无效 JSON、缺少关键字段和不合理数值均不得透传。
- Ping/Pong 和关闭帧由适配层处理；连续空消息不产生 UI Event。
- Controller 原始错误正文不进入 AppError、Event、客户端日志或诊断包。
- 连接 ID 最大 256 字符，拒绝空值、控制字符和不属于当前会话已见集合的 ID。

### 6.2 流量模型

```rust
struct TrafficSampleDto {
    session_id: Uuid,
    sequence: u64,
    observed_at: DateTime<Utc>,
    upload_bytes_per_second: u64,
    download_bytes_per_second: u64,
    upload_total_bytes: u64,
    download_total_bytes: u64,
}
```

- `/traffic` 的瞬时 `up`、`down` 归一化为每秒字节数。
- 累计值来自连接快照总量或当前会话积分时必须标明来源；阶段 4 优先使用 Controller 的可信累计字段。
- 所有字节数使用 `u64` 和饱和运算；拒绝负数、浮点无穷和溢出值。
- 后端环形缓冲固定 600 个样本，采样间隔 1 秒。
- 事件最多每秒一次；一秒内多个上游消息只保留最新合法值。
- 重连后新建 `session_id`，趋势图断开显示，不把间隔补成零。

### 6.3 连接公共模型

```rust
enum ConnectionNetwork { Tcp, Udp, Unknown }
enum ConnectionType { Http, Https, Socks, Mixed, Tun, Redir, Tproxy, Unknown }

struct ConnectionSummaryDto {
    id: String,
    session_id: Uuid,
    started_at: Option<DateTime<Utc>>,
    network: ConnectionNetwork,
    inbound_type: ConnectionType,
    source: String,
    destination: String,
    host: Option<String>,
    process_name: Option<String>,
    rule: Option<String>,
    rule_payload: Option<String>,
    chains: Vec<String>,
    upload_bytes: u64,
    download_bytes: u64,
}

struct ConnectionSnapshotDto {
    session_id: Uuid,
    sequence: u64,
    observed_at: DateTime<Utc>,
    total_count: u32,
    visible_count: u32,
    truncated: bool,
    connections: Vec<ConnectionSummaryDto>,
}
```

隐私与资源规则：

- 实时本地 UI 可以显示连接目标，但该字段不得写入普通日志、恢复记录或默认诊断包。
- `process_name` 只保留文件名，不返回完整进程路径、命令行或用户目录。
- `source`、`destination` 由 Rust 规范化，不接受超长字符串；每项最大 512 字符。
- `host`、`rule`、`rule_payload` 和单个链路名最大 512 字符；链路最多 32 项。
- 单快照最多向前端发送 2,000 条连接。超过上限时优先保留流量最大的项目，设置 `truncated = true` 并保留真实总数。
- 后端只保存一个最新快照和当前会话 ID 集合；新快照替换旧快照，不累积连接历史。
- 前端搜索和排序在当前有界快照上执行；不将任意筛选表达式发送给 Controller。

### 6.4 核心实时日志模型

```rust
enum CoreLogLevel { Debug, Info, Warning, Error }

struct CoreLogEntryDto {
    session_id: Uuid,
    sequence: u64,
    observed_at: DateTime<Utc>,
    level: CoreLogLevel,
    message: String,
}

struct CoreLogBatchDto {
    session_id: Uuid,
    first_sequence: u64,
    last_sequence: u64,
    dropped_since_last_batch: u32,
    entries: Vec<CoreLogEntryDto>,
}
```

- 日志等级由固定枚举映射到 Controller Query；切换等级只重启日志流，不影响流量和连接流。
- 单条日志正文最大 16 KiB，超出时安全截断并添加本地化外的结构标记。
- Rust 内存环形缓冲最多 2,000 条或 8 MiB，以先达到者为准。
- Tauri Event 每 200 ms 或累计 50 条发送一个批次，避免逐行事件风暴。
- 缓冲满时丢弃最旧项并累计 `dropped_since_last_batch`，UI 必须明确显示丢弃数量。
- 核心日志正文执行 Secret、URL 凭据和已知认证键脱敏；无法证明安全的结构不得进入客户端结构化日志。

## 7. 监控任务生命周期与背压

### 7.1 监控状态

```rust
enum StreamPhase { Idle, Connecting, Live, Reconnecting, Unavailable, Failed }

struct StreamStatusDto {
    stream: MonitoringStream,
    phase: StreamPhase,
    session_id: Option<Uuid>,
    retry_attempt: u8,
    next_retry_at: Option<DateTime<Utc>>,
    last_sample_at: Option<DateTime<Utc>>,
    error_code: Option<String>,
}
```

- `idle`：没有消费者且已超过关闭宽限期。
- `connecting`：核心健康且正在首次连接。
- `live`：最近一个预期周期内收到合法数据。
- `reconnecting`：意外断开，正在有界退避。
- `unavailable`：核心停止、启动中或没有活动 Profile。
- `failed`：协议不兼容、鉴权失败或连续无效消息等不应盲目重试的错误。

### 7.2 订阅与引用计数

- 页面通过 `start_monitoring(streams)` 获取 `consumer_id` 和当前快照。
- `stop_monitoring(consumer_id)` 必须幂等；窗口关闭、页面卸载和前端异常都有后端超时清理。
- Dashboard 默认订阅流量；Connections 页面订阅流量和连接；Logs 页面只订阅核心日志。
- 同一流只启动一个 Worker，并向所有本地消费者广播同一有界 DTO。
- 最后消费者离开后保留 5 秒宽限期，避免页面快速切换反复重连。
- 主窗口隐藏且无可见消费者时停止高频流；核心生命周期监控和 Proxy Guard 不受影响。
- 应用退出时先取消监控 Worker，再执行现有系统代理恢复与核心停止；取消等待有总时限，不得卡住退出。

### 7.3 重连策略

- 延迟序列为 1、2、4、8、16、30 秒，之后保持 30 秒上限，并加入不超过 20% 的抖动。
- 连接拒绝、短暂网络错误、正常关闭帧和核心重启可以重试。
- 401、非回环 Controller、Secret 不匹配、协议结构持续不兼容和消息超限进入 `failed`，等待核心代次变化或用户重试。
- 每次成功收到合法消息后清零重试次数。
- 核心 PID 或运行代次变化时，取消全部旧 Worker、清空连接 ID 集合并生成新会话。
- Profile 热加载但核心 PID 不变时，连接快照和日志继续；若 Controller 流断开则按普通重连处理。

### 7.4 Event 背压

- 流量事件固定最多 1 Hz。
- 连接事件固定最多 1 Hz，状态未变化时仍可用轻量心跳更新 `observed_at`，但不得重发完整快照超过 5 秒一次。
- 日志事件按批次发送，最大 5 Hz。
- Event 在释放所有业务锁后发送。
- 序列化后的单事件最大 4 MiB；超过时进一步截断并标记，不允许 Tauri IPC 隐式无限扩张。
- 前端只保留当前会话数据；页面落后时直接采用最新连接快照，不排队重放中间快照。

## 8. 连接查询与关闭事务

### 8.1 展示与筛选

- 后端提供未过滤的有界最新快照；前端执行普通文本搜索、枚举筛选和排序。
- 默认按 `download_bytes + upload_bytes` 降序，再按开始时间排序。
- 搜索覆盖目标、主机、进程名、规则和链路，使用大小写不敏感的普通包含匹配。
- 筛选包含 TCP/UDP、入站类型、规则和当前链路；未知枚举必须可见而不是丢弃。
- 大于 300 行时使用虚拟化或等价的窗口化渲染；不一次挂载 2,000 个复杂详情组件。
- 连接详情按当前快照展开，不额外请求或展示请求内容。

### 8.2 关闭单连接

1. Command 校验 `session_id` 与当前会话一致。
2. 校验连接 ID 存在于当前最新快照的已见集合。
3. 对 ID 进行 URL segment 编码并调用固定 DELETE 接口。
4. 等待后续连接快照，最多 3 秒确认该 ID 消失。
5. 成功后返回关闭结果；超时返回“已发送但未确认”的稳定状态，不伪装成功。

连接自然结束与关闭请求竞争时，只要读回确认连接已不存在即可视为完成。

### 8.3 关闭全部连接

- UI 必须展示当前连接数和“现有连接会中断，新连接仍可建立”的明确说明。
- 用户二次确认后调用不带筛选条件的专用 Command。
- Command 只接受当前 `session_id` 和一次性确认令牌，不接受 ID 列表或前端筛选表达式。
- DELETE 成功后等待快照为空；新建连接不影响“命令已执行”判定，但 UI 应展示实际剩余数量。
- 操作写入结构化审计事件，只记录数量、结果和稳定错误码，不记录连接目标。

## 9. 客户端日志与轮转

### 9.1 日志分类

```text
data/logs/
  client.log
  client.log.1
  client.log.2
  mihomo.log
  mihomo.log.1
  recovery-history.json
```

- `client.log`：clashT 自身结构化运行日志。
- `mihomo.log`：Sidecar stdout/stderr 的本地故障兜底，不进入默认诊断包。
- `recovery-history.json`：结构化核心崩溃与恢复历史，不与普通日志混写。

### 9.2 客户端结构化日志

```rust
struct ClientLogRecord {
    timestamp: DateTime<Utc>,
    level: ClientLogLevel,
    component: &'static str,
    event: &'static str,
    outcome: Option<&'static str>,
    error_code: Option<&'static str>,
    fields: BTreeMap<&'static str, SafeLogValue>,
}
```

- `component`、`event`、`outcome` 和字段键必须来自代码中的固定标识。
- `SafeLogValue` 只允许布尔、整数、枚举、计数、时长、版本和已脱敏 ID。
- 普通调用点不得传入任意 URL、路径、YAML、Controller 正文、连接目标或用户输入。
- Profile ID、诊断任务 ID等使用短哈希或明确非机密标识；用户目录路径只记录路径类别。
- 序列化为单行 JSON，写入失败只产生内存状态，不递归记录日志。

### 9.3 轮转与保留

- `client.log` 单文件最大 5 MiB，保留当前文件和 3 个历史文件。
- `mihomo.log` 单文件最大 5 MiB，保留当前文件和 1 个历史文件。
- 轮转在单写入锁内执行，使用重命名顺序避免覆盖当前文件。
- 启动时清理超出保留数量的已知命名文件，不使用通配符删除。
- 日志目录权限沿用应用私有目录；无法收紧权限时诊断导出失败关闭，但代理主链路继续。
- 压力测试至少写入 10 倍轮转容量并确认磁盘使用有上限。

## 10. 核心崩溃与恢复历史

### 10.1 模型

```rust
enum RecoveryOutcome { Pending, Recovered, Stopped, Exhausted, Blocked }

struct RecoveryRecord {
    event_id: Uuid,
    occurred_at: DateTime<Utc>,
    core_generation: u64,
    exit_code: Option<i32>,
    phase_before_exit: CorePhase,
    proxy_was_managed: bool,
    proxy_restore_outcome: Option<String>,
    attempts: u8,
    outcome: RecoveryOutcome,
    error_code: Option<String>,
    completed_at: Option<DateTime<Utc>>,
}
```

- 异常退出时先创建 `pending` 记录，再执行现有 Proxy Guard 恢复和有限核心恢复。
- 每次恢复尝试原子更新同一记录，不为一次崩溃生成大量独立记录。
- 正常手动停止和应用退出不记为崩溃；可写普通结构化生命周期日志。
- 历史最多保留 50 条，使用原子写入和 schema version。
- 损坏历史文件备份后以空历史恢复，但生成稳定警告；不得影响核心启动。
- UI 展示时间、退出码、恢复次数和结果，不展示原始 stderr 或完整错误字符串。

### 10.2 与监控会话的关系

- 异常退出立即把所有流状态切换为 `unavailable` 并取消 Worker。
- 恢复成功且核心健康后生成新 `session_id` 并按当前消费者重新订阅。
- 恢复耗尽时流保持不可用，Dashboard 和页面共同展示同一核心错误入口。
- 诊断包读取恢复历史快照，不直接持有 `CoreManager` 锁进行压缩。

## 11. 脱敏诊断包

### 11.1 包内容允许清单

```text
clasht-diagnostics-<timestamp>.zip
  manifest.json
  app-info.json
  core-status.json
  network-status.json
  profile-summary.json
  monitoring-status.json
  recovery-history.json
  client-log-tail.jsonl
  checksums.sha256
```

各文件规则：

- `manifest.json`：schema、生成时间、平台、文件列表、截断标记和排除说明。
- `app-info.json`：clashT 版本、目标架构、固定 mihomo 版本和配置 schema，不含本机用户名或完整路径。
- `core-status.json`：阶段、健康、运行时长、重启次数和稳定错误码，不含 PID、命令行和原始错误正文。
- `network-status.json`：模式、LAN、系统代理受管/冲突状态和绕过项数量，不含原始代理服务器、PAC URL 或绕过正文。
- `profile-summary.json`：Profile 数量、类型、活动项短哈希、更新时间和状态，不含名称、订阅 URL、文件路径或配置哈希原文。
- `monitoring-status.json`：各流状态、重连次数、最后样本时间、丢弃/截断计数，不含流量明细、连接目标或日志正文。
- `recovery-history.json`：最多 50 条结构化恢复记录。
- `client-log-tail.jsonl`：最多最近 2,000 条、总计 2 MiB 的结构化客户端日志。
- `checksums.sha256`：包内数据文件哈希，不包含 ZIP 自身。

默认明确排除：

- `profiles/`、`runtime/active.yaml`、`generated.yaml` 和所有原始配置。
- 订阅私有文件、Controller Secret 和 Proxy Guard 原始快照。
- `mihomo.log`、Controller 实时日志、连接快照和流量历史。
- 用户名、主目录、进程完整路径、目标主机/IP 和节点名称。

### 11.2 生成流程

1. Command 创建不可猜测的诊断任务 ID，不直接开始写目标文件。
2. Rust 收集各服务的只读 DTO 快照，快速释放业务锁。
3. 在应用私有临时目录创建任务目录，只写固定文件名。
4. 对每个结构化文件执行 schema 校验、大小限制和敏感模式扫描。
5. 生成 manifest 与 SHA-256 清单。
6. 压缩到同目录临时 ZIP，总大小上限 20 MiB。
7. 再次检查 ZIP 条目名、数量、解压后总大小和敏感模式。
8. 用户选择目标后原子复制/替换为 `.zip`；默认不覆盖现有文件。
9. 成功或失败后清理任务目录；启动时清理超过 24 小时的已知诊断临时目录。

### 11.3 预览与取消

- `preview_diagnostic_bundle` 返回将包含的类别、预计大小、截断项和明确排除项。
- `export_diagnostic_bundle` 返回任务 ID，通过低频进度 Event 报告 collecting、scanning、archiving、writing。
- `cancel_diagnostic_export` 设置取消令牌；取消后不开始下一阶段，并删除未完成目标临时文件。
- 前端不能提供自定义包含路径、额外文件名、扫描规则或压缩条目。
- 保存路径必须是绝对 `.zip` 文件、父目录已存在；覆盖必须由文件选择器明确确认。

### 11.4 敏感扫描

- 检查已知 Controller Secret、完整订阅 URL 金丝雀、认证字段键、URL 用户信息和常见 Token Query。
- 检查配置结构标志，如完整 `proxies:`、`proxy-providers:` 与认证字段组合。
- 检查 Windows 原始代理/PAC 字段值是否意外进入包。
- 扫描只能作为允许清单后的第二道防线，不能用“先复制全部再替换字符串”代替结构化收集。
- 扫描失败返回稳定错误码并保留无敏感正文的本地结构化事件。

## 12. Commands、Events 与错误模型

### 12.1 Commands

```text
get_monitoring_status
start_monitoring(streams)
stop_monitoring(consumer_id)
get_traffic_snapshot
get_connection_snapshot
close_connection(session_id, connection_id)
prepare_close_all_connections(session_id)
close_all_connections(session_id, confirmation_token)
set_core_log_level(level)
get_core_log_snapshot
list_recovery_history
preview_diagnostic_bundle
export_diagnostic_bundle(destination)
cancel_diagnostic_export(task_id)
```

- 所有枚举拒绝未知值，所有字符串有长度和控制字符校验。
- `consumer_id`、`session_id`、确认令牌和任务 ID 都由 Rust 生成。
- 快照 Command 用于页面首次加载和 Event 丢失恢复，不能变成高频前端轮询。
- 导出 Command 在后台任务执行，不能阻塞 Tauri UI 线程。

### 12.2 Events

```text
monitoring://status-changed
monitoring://traffic-sample
monitoring://connections-snapshot
monitoring://core-log-batch
diagnostics://export-progress
recovery://history-changed
```

- Event 名称集中定义，不在组件中手写散落字符串。
- 监听器注册后立即通过 Command 读取当前快照，处理“先变化后监听”的竞态。
- Hook 卸载必须解除监听并停止对应 consumer。
- Event 载荷只使用公共 DTO，不包含内部错误或路径。

### 12.3 稳定错误码

至少新增：

```text
monitoring_core_unavailable
monitoring_stream_failed
monitoring_protocol_invalid
monitoring_message_too_large
monitoring_session_stale
connection_not_found
connection_close_unconfirmed
connection_confirmation_invalid
diagnostic_export_in_progress
diagnostic_destination_invalid
diagnostic_size_limit
diagnostic_sensitive_content
diagnostic_cancelled
log_storage_unavailable
recovery_history_corrupt
```

用户可见错误由前端按稳定错误码本地化；原始 WebSocket、文件系统和压缩库错误正文不得直接显示。

## 13. 前端信息架构与视觉规范

### 13.1 导航与页面

- 侧栏新增 Connections 和 Logs，位置延续参考图中 Proxies 后的监控路径；本阶段不新增无功能的 Rules 页面。
- Dashboard 增加上传、下载、活动连接和最近 10 分钟流量趋势，继续复用现有真实核心、Profile、模式和系统代理摘要。
- Connections 页面承担大列表、筛选、详情和关闭操作。
- Logs 页面承担日志等级、文本筛选、暂停滚动、清屏和重连状态。
- Settings 的诊断区域提供恢复历史和诊断包预览/导出；不单独增加只含一个按钮的 Diagnostics 顶级页面。

### 13.2 Dashboard

- 使用参考图的深海军蓝卡片、冷蓝细线图和紫色次数据，但只展示真实采样。
- 上传与下载分别使用紫色和电光蓝；正常运行状态仍使用薄荷青绿。
- 当前速率卡显示明确单位并采用稳定宽度数字，避免数值变化造成布局跳动。
- 趋势图缺口按断线显示，不用插值或零值掩盖不可用期。
- 核心停止时显示空状态和启动入口，不显示虚构曲线。
- 图表提供可访问名称、最新值文字摘要和减少动态效果支持；不依赖颜色区分上下行。

### 13.3 Connections 页面

- 顶部工具栏包含普通文本搜索、网络/入站/规则筛选、排序、刷新状态和关闭全部。
- 桌面宽度使用高密度表格；窄窗口切换为主信息行加可展开详情，不依赖横向滚动完成关闭操作。
- 关键列为目标、进程、规则/链路、上传、下载、持续时间和操作；低优先级字段进入详情。
- 连接数被后端截断时在工具栏显示“显示 2,000 / 总数 N”，不误称完整列表。
- 关闭单项后显示行内处理中和读回结果；关闭全部使用危险语义色和二次确认。
- 空、核心停止、连接中、重连、协议错误和无筛选结果分别呈现。

### 13.4 Logs 页面

- 日志区使用等宽字体但保持与整体卡片一致的深色表面、细描边和克制高亮。
- 等级通过文字和图标共同表达；Debug、Info 不使用高饱和状态色，Warning/Error 才使用语义色。
- 暂停滚动后继续接收并显示“新增 N 条”，用户恢复时可跳到最新位置。
- 清屏按钮只清当前视图，并在辅助文本中明确不会删除磁盘日志。
- 搜索使用普通文本高亮；无匹配时不清除后端缓冲。
- 高日志速率下采用窗口化渲染，键盘可以聚焦工具栏、日志行和跳到最新按钮。

### 13.5 视觉自检要求

每个页面完成后必须对照 `design/clashT主界面设计风格.png` 和 `design/FRONTEND_DESIGN_PROMPT.md` 检查：

- 深海军蓝、蓝紫冷光和卡片层级与现有页面一致。
- 图表为细线、柔和面积填充和低对比网格，不使用 3D、地图或虚构装饰。
- 1440×900、窄窗口、中英文、深色和浅色主题均可完成核心任务。
- 加载、空、错误、禁用、重连、截断和成功状态齐全。
- 所有操作可由键盘完成，焦点可见，动画尊重 `prefers-reduced-motion`。
- 页面不显示虚构 CPU、内存、节点分布或地理统计。

## 14. 数据格式化与可访问性

- 字节使用 IEC 单位或明确统一的 SI 单位，项目内只能选择一种；计划默认 IEC（KiB、MiB、GiB）。
- 速率显示为 `KiB/s`、`MiB/s`，保留不超过两位小数；排序使用原始字节数。
- 时间统一保存 UTC，UI 按本地时区格式化并提供完整时间 Tooltip。
- 持续时间使用单调时钟计算展示，不受系统时间回拨影响。
- 图表 Tooltip 和表格数值使用本地化数字格式，但 DTO 保持整数。
- 表格行选择、展开和关闭按钮具有明确可访问名称，不用颜色或图标单独传达状态。
- 实时区域使用克制的 `aria-live`；每秒流量和逐条日志不得触发屏幕阅读器事件风暴。

## 15. 实施关卡与提交边界

### 15.1 关卡一：固定 Controller 监控契约

主要工作：

- 增加 WebSocket 客户端依赖和固定 Controller 连接器。
- 实现流量、连接、日志解析及关闭连接 REST 契约。
- 建立消息上限、鉴权、错误分类和固定 mihomo 集成夹具。

完成条件：

- 三类流可从真实固定 mihomo 持续读取。
- 无效消息、超限、断开和 401 使用稳定错误码。
- 证据写入 `docs/validation/stage-4/controller-streams.md`。

### 15.2 关卡二：MonitoringSupervisor 与流量

主要工作：

- 建立单 Worker、引用计数、取消、会话、采样和重连。
- 实现 600 点流量环形缓冲、状态 DTO 和 Events。
- 联动核心启动、停止、异常恢复和窗口可见性。

完成条件：

- 重复页面挂载不创建重复上游连接。
- 流量 1 Hz、有界保存，旧会话事件被拒绝。
- 证据写入 `docs/validation/stage-4/traffic-supervisor.md`。

### 15.3 关卡三：连接快照与关闭操作

主要工作：

- 实现连接归一化、2,000 项上限和最新快照替换。
- 实现单连接关闭、全部关闭、会话与读回确认。
- 完成连接搜索、筛选、排序、虚拟化和详情 UI。

完成条件：

- 大快照不会冻结 UI 或导致内存随时间增长。
- 关闭操作不能跨会话或按筛选误操作。
- 证据写入 `docs/validation/stage-4/connections.md`。

### 15.4 关卡四：核心实时日志

主要工作：

- 实现等级切换、2,000 条/8 MiB 环形缓冲和批次 Event。
- 完成暂停滚动、清屏、文本筛选、丢弃计数和虚拟化 UI。
- 验证日志正文脱敏、截断和高频背压。

完成条件：

- 高日志速率下事件频率和内存保持有界。
- 暂停滚动不丢失后端状态，清屏不删除磁盘文件。
- 证据写入 `docs/validation/stage-4/core-logs.md`。

### 15.5 关卡五：客户端日志与恢复历史

主要工作：

- 建立结构化客户端日志、安全字段类型、轮转和保留。
- 将核心异常与恢复流程接入结构化历史。
- 为损坏、写入失败和容量压力建立回归测试。

完成条件：

- 日志磁盘占用有上限，敏感值不能进入结构化字段。
- 一次崩溃形成一条完整、可更新、有限保存的恢复记录。
- 证据写入 `docs/validation/stage-4/client-logs-recovery.md`。

### 15.6 关卡六：诊断包

主要工作：

- 实现允许清单收集、预览、大小预算、敏感扫描和 ZIP。
- 实现后台任务、进度、取消、原子落盘和临时文件清理。
- 完成 Settings 诊断区域和恢复历史展示。

完成条件：

- ZIP 内容严格等于允许清单，失败和取消不留下目标文件。
- 金丝雀和结构扫描证明不含订阅、Secret、节点凭据或原始配置。
- 证据写入 `docs/validation/stage-4/diagnostic-bundle.md`。

### 15.7 关卡七：Dashboard、导航与视觉收口

主要工作：

- Dashboard 接入真实流量趋势与连接摘要。
- 增加 Connections、Logs 路由、导航、中英文和可访问性。
- 对照参考图完成深浅主题、1440×900 和窄窗口视觉检查。

完成条件：

- Dashboard、Connections、Logs 使用同一监控状态来源。
- 没有虚构指标、横向核心任务阻塞或无标签图表。
- 证据写入 `docs/validation/stage-4/monitoring-ui.md`。

### 15.8 关卡八：长时间运行、安全与阶段收口

主要工作：

- 执行 60 分钟流量/连接/日志压力、重复挂载和断线重连测试。
- 执行敏感信息扫描、阶段 1 至阶段 3 相关回归和 Windows x64 Release 构建。
- 汇总证据、已知限制和阶段退出结论。

完成条件：

- 不存在无界内存、任务、事件、日志文件或临时诊断包增长。
- 阻断和高严重级别问题关闭。
- 证据写入 `docs/validation/stage-4/completion.md`。

## 16. 测试策略

### 16.1 Rust 单元测试

- 流量数值解析、饱和运算、采样和 600 点环形缓冲。
- 连接 DTO 允许字段、未知枚举、2,000 项截断和排序选择。
- 日志等级、16 KiB 截断、2,000 条/8 MiB 双上限和批次计数。
- 引用计数、最后消费者宽限期、取消和单 Worker 不变量。
- 会话代次、序列号和迟到消息丢弃。
- 重连退避上限、抖动范围、成功清零和不可重试错误。
- 单连接 ID 校验、当前会话集合和关闭读回结果。
- 全部连接确认令牌一次性、过期和跨会话拒绝。
- 结构化日志字段类型、轮转顺序、保留上限和写入失败。
- 恢复历史原子写入、损坏备份、50 条上限和状态更新。
- 诊断允许清单、条目路径、防 Zip Slip、大小预算、取消和原子落盘。
- 诊断敏感模式、金丝雀和禁止文件永不进入包。

### 16.2 前端测试

- Dashboard 初始、实时、断线、核心停止和趋势缺口。
- 连接加载、空、2,000 项截断、搜索、组合筛选、排序和详情。
- 单连接关闭成功、未确认、自然结束和迟到会话。
- 关闭全部二次确认、一次性令牌和实际剩余数量。
- 日志等级切换、批次追加、暂停滚动、新增计数、清屏和丢弃提示。
- Hook 监听注册/清理、consumer 停止和旧会话 Event 丢弃。
- 诊断预览、导出进度、取消、安全失败和目标已存在。
- 中文、英文、键盘、焦点、浅深主题、窄窗口和减少动态效果。

### 16.3 固定 mihomo 契约与集成测试

- `/traffic` 产生真实测试流量并读取非零上下行。
- `/connections` 读取 TCP/UDP、累计流量、规则和链路字段。
- `/logs` 四种等级连接、消息解析和切换重连。
- 单连接 DELETE 与全部连接 DELETE 后读回确认。
- 主动关闭 WebSocket 后按策略恢复订阅。
- 核心停止、重启和异常恢复后旧会话终止、新会话建立。
- Controller Secret 不匹配、消息超限和无效结构安全失败。

### 16.4 压力与长期运行

- 60 分钟同时运行三类流，记录内存、CPU、线程/任务数和 Event 计数。
- 100 次页面挂载/卸载和 100 次窗口显示/隐藏后 Worker 数归一。
- 100 次 WebSocket 断开/恢复后没有并行重连和悬挂任务。
- 2,000 活动连接、每秒更新和持续排序筛选时 UI 可操作。
- 每秒至少 1,000 条模拟日志输入时后端缓冲、Event 频率和丢弃计数符合上限。
- 写入至少 50 MiB 客户端日志后只保留规定文件和总容量。
- 连续生成、取消和失败 100 次诊断包后没有临时文件累积。

### 16.5 安全与隐私测试

- 在订阅 URL、节点服务器、密码、UUID、Controller Secret、PAC URL 和连接目标中植入专用金丝雀。
- 扫描前端 DTO/Event、client.log、恢复历史、诊断 ZIP、Release EXE 和阶段证据。
- 验证连接目标只存在于实时内存 DTO，不进入普通日志和默认诊断包。
- 验证完整进程路径被转换为文件名，用户目录不进入公共边界。
- 验证 ZIP 不接受绝对路径、`..`、重复条目、符号链接或超量解压内容。

### 16.6 质量命令

```powershell
npm run check
cargo fmt --manifest-path src-tauri/Cargo.toml -- --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml
npm run tauri build -- --target x86_64-pc-windows-msvc --no-bundle
```

若引入新的 Rust WebSocket、压缩或前端虚拟化/图表依赖，还必须执行许可证和依赖来源检查，并在阶段证据中记录版本、用途和许可证。

## 17. 验证证据目录

```text
docs/validation/stage-4/
  foundation.md
  controller-streams.md
  traffic-supervisor.md
  connections.md
  core-logs.md
  client-logs-recovery.md
  diagnostic-bundle.md
  monitoring-ui.md
  security-scan.md
  stability.md
  final-build.md
  summary.md
  completion.md
```

证据不得包含真实订阅 URL、节点地址、节点认证、Controller Secret、连接目标、进程完整路径、用户目录、原始系统代理值、完整日志正文或配置 YAML。压力结果只记录计数、容量、持续时间和结论。

## 18. 建议提交顺序

1. `feat: add mihomo monitoring stream contracts`
2. `feat: supervise bounded traffic monitoring`
3. `feat: monitor and close active connections`
4. `feat: stream bounded core logs`
5. `feat: rotate client logs and record recovery`
6. `feat: export redacted diagnostic bundles`
7. `feat: add monitoring and diagnostics views`
8. `test: cover stage 4 security and stability`
9. `docs: complete stage 4 validation`

每个关卡同时交付实现、测试和证据；只暂存当前关卡文件，不使用 `git add .` 或 `git add -A`。

## 19. 阶段总验收清单

### 19.1 Controller 与流生命周期

- [ ] 流量、连接和日志固定契约通过。
- [ ] Controller 仍只允许回环、匹配 Secret 和固定路径。
- [ ] 每类上游流最多一个 Worker，消费者退出后可取消。
- [ ] 断线有界重连，不可重试错误明确停止。
- [ ] 核心代次变化会隔离旧会话和迟到事件。

### 19.2 流量与 Dashboard

- [ ] 上下行速率、累计流量和 10 分钟趋势来自真实数据。
- [ ] 流量采样、事件频率和 600 点缓冲符合上限。
- [ ] 断线显示趋势缺口，核心停止不显示缓存伪状态。
- [ ] Dashboard 与监控页面使用同一状态来源。

### 19.3 连接

- [ ] 连接模型只暴露必要字段，完整进程路径不进入前端。
- [ ] 2,000 项截断、虚拟化、搜索、筛选和排序可用。
- [ ] 单连接关闭按当前会话 ID 执行并读回确认。
- [ ] 关闭全部连接有二次确认且不受前端筛选影响。
- [ ] 连接目标不进入普通日志、恢复历史和默认诊断包。

### 19.4 实时与客户端日志

- [ ] 四种核心日志等级、批次、暂停滚动和清屏可用。
- [ ] 单条、条数、内存和事件频率均有硬上限。
- [ ] 客户端日志只接受结构化安全字段。
- [ ] client.log 和 mihomo.log 按规定轮转和保留。
- [ ] 日志写入失败不阻断代理生命周期。

### 19.5 恢复与诊断

- [ ] 异常退出和有限恢复形成最多 50 条结构化历史。
- [ ] 诊断预览与实际 ZIP 清单一致。
- [ ] ZIP 只含固定允许文件并有 manifest 与 SHA-256。
- [ ] 取消、失败和敏感扫描拒绝不留下目标包。
- [ ] 默认包不含原始配置、mihomo 原始日志、连接明细或系统代理原值。

### 19.6 UI 与可访问性

- [ ] Connections、Logs、Dashboard 和 Settings 信息层级清楚。
- [ ] 加载、空、错误、重连、截断、取消和成功状态齐全。
- [ ] 中英文、键盘、焦点、主题、窄窗口和减少动态效果通过。
- [ ] 对照前端设计提示词和参考图完成视觉自检。
- [ ] 没有虚构 CPU、内存、地理或历史数据。

### 19.7 阶段收口

- [ ] 前端和 Rust 质量链通过。
- [ ] 固定 mihomo WebSocket/REST 集成测试通过。
- [ ] 60 分钟及高负载稳定性矩阵通过。
- [ ] Windows x64 Release 构建通过。
- [ ] 敏感信息扫描通过。
- [ ] 阻断和高严重级别问题全部关闭并回归。
- [ ] `docs/validation/stage-4/` 证据和结论归档。
- [ ] 阶段 3 人工 Windows 网络矩阵仍明确列为发布前遗留条件，未被误标完成。

## 20. 风险与应对

| 风险                      | 影响                         | 应对                                            |
| ------------------------- | ---------------------------- | ----------------------------------------------- |
| 多页面重复建立 WebSocket  | 核心负载、重复事件和状态分叉 | Supervisor 单 Worker、引用计数和宽限期          |
| 高频日志造成 IPC 堵塞     | UI 卡顿、内存增长            | 200 ms/50 条批次、双上限和丢弃计数              |
| 超大连接快照              | 解析和渲染冻结               | 消息上限、2,000 项截断、最新快照替换和虚拟化    |
| WebSocket 断线风暴        | CPU、日志和连接耗尽          | 指数退避、抖动、错误分类和核心代次取消          |
| 核心重启后迟到事件        | 显示旧流量或误关连接         | session_id、sequence 和当前 ID 集合             |
| 连接目标泄漏              | 用户访问隐私暴露             | 只在实时内存 DTO 使用，禁止持久化和默认导出     |
| mihomo 日志包含配置或地址 | 凭据进入日志/诊断            | 限长脱敏，原始日志不进入默认诊断包              |
| 任意日志字段绕过脱敏      | 普通日志泄漏用户数据         | SafeLogValue 类型和固定事件字段，不接收任意正文 |
| 诊断包递归复制目录        | 大小失控和敏感文件泄漏       | 固定条目生成、双重扫描、总量上限                |
| ZIP 路径或压缩炸弹        | 写出目录或资源耗尽           | 固定相对名、条目/解压上限和无符号链接           |
| 关闭连接与快照竞争        | 误报失败或误关新连接         | 当前会话 ID、稳定连接 ID和读回确认              |
| 日志轮转失败              | 磁盘增长或主链路受阻         | 有界保留、失败降级、绝不阻断 Proxy Guard/退出   |
| 图表追求视觉效果          | 数据失真、可访问性差         | 真实值、趋势缺口、文字摘要和减少动态效果        |
| 阶段 3 人工验证被遗忘     | 发布时真实网络风险未覆盖     | 在阶段 4/6 完成清单持续保留显式遗留项           |

## 21. 阶段退出条件

只有同时满足以下条件，阶段 4 才可以标记完成：

1. 流量、连接和日志流经过统一 Supervisor 安全、稳定地提供给前端。
2. 所有流具有消息上限、内存上限、事件频率上限、取消、会话隔离和断线重连。
3. Dashboard 使用真实流量和连接摘要，核心停止或断线时不显示伪实时状态。
4. 连接列表在大快照下保持可用，单项和全部关闭具有会话校验与读回确认。
5. 核心实时日志具有等级、批次、暂停滚动、清屏、背压和脱敏。
6. 客户端日志结构化、可轮转、容量有界，核心恢复历史可复核且不含原始敏感正文。
7. 诊断包严格按允许清单生成，取消/失败原子，安全扫描通过。
8. 60 分钟与高负载矩阵证明内存、任务、Event、磁盘日志和临时文件不随总事件量持续增长。
9. Windows x64 Release、固定 mihomo 集成、前端可访问性与视觉验收通过。
10. 阻断和高严重级别问题关闭，输出以下结论之一：

- `通过：进入阶段 6 Beta 发布准备；阶段 3 人工网络矩阵仍为发布前条件`
- `有条件通过：完成列明整改后进入阶段 6`
- `不通过：调整监控背压、隐私或诊断包边界后重新验证`

阶段 4 完成不自动豁免阶段 3 暂缓的人工 Windows 网络矩阵，也不自动授权开始实验性 TUN。

## 22. 阶段完成产出

- 固定 mihomo 流量、连接、日志 WebSocket 与连接关闭 REST 适配层。
- 单 Worker、可取消、可重连、会话隔离的 MonitoringSupervisor。
- 10 分钟有界流量序列和 Dashboard 真实趋势。
- 有界连接快照、搜索筛选排序、虚拟化和关闭操作。
- 有界核心实时日志、等级、批次、暂停滚动和清屏。
- 结构化客户端日志、轮转、保留和安全字段边界。
- 核心崩溃与自动恢复历史。
- 允许清单驱动、可预览、可取消、原子且脱敏的诊断 ZIP。
- Connections、Logs、Dashboard 和 Settings 诊断界面。
- Rust、前端、真实 Sidecar、压力、安全和 Windows x64 Release 证据。
- `docs/validation/stage-4/` 完整验收记录。
- 提供给阶段 6 的可诊断 Beta 运行边界，并显式携带阶段 3 人工网络矩阵遗留条件。
