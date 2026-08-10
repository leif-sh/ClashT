# clashT Rust 后端开发规范

本文档是 clashT Rust 后端开发的统一规范，既包含通用 Rust 工程要求，也固化本仓库的架构、安全、恢复、测试和发布约束。适用于 `src-tauri`、`src-service`、`crates/tun-protocol` 及后续新增的 Rust crate。文中的“必须”“不得”是合并门槛；“建议”允许在代码审查中说明理由后偏离。

## 目录

- [1. 适用范围与优先级](#1-适用范围与优先级)
- [2. 仓库后端架构](#2-仓库后端架构)
- [3. 通用 Rust 代码规范](#3-通用-rust-代码规范)
- [4. 模块与依赖设计](#4-模块与依赖设计)
- [5. 错误与边界契约](#5-错误与边界契约)
- [6. 并发、异步与阻塞操作](#6-并发异步与阻塞操作)
- [7. 数据持久化与配置](#7-数据持久化与配置)
- [8. 安全规范](#8-安全规范)
- [9. Tauri 应用后端规范](#9-tauri-应用后端规范)
- [10. TUN 服务与 IPC 规范](#10-tun-服务与-ipc-规范)
- [11. Windows 平台规范](#11-windows-平台规范)
- [12. 可观测性与隐私](#12-可观测性与隐私)
- [13. 测试规范](#13-测试规范)
- [14. 版本、资产与依赖](#14-版本资产与依赖)
- [15. 开发与验证流程](#15-开发与验证流程)
- [16. 代码审查清单](#16-代码审查清单)

## 1. 适用范围与优先级

1. 先遵守仓库根目录 `AGENTS.md`，再遵守本文档，最后遵守模块内就近文档和既有契约。
2. 修改 Rust 后端前必须确认影响的 crate、调用边界、持久化状态、系统副作用和回滚路径。
3. 不以“通用最佳实践”为由破坏现有协议、序列化格式、事件名、错误码、文件布局或恢复语义。
4. 纯文档、测试、重构、样式、构建或工具链调整不递增应用版本；完成并验证的功能或缺陷修复按 `AGENTS.md` 同步递增一次版本。

## 2. 仓库后端架构

### 2.1 三层职责

| 层 | 目录 | 职责 | 不应承担 |
| --- | --- | --- | --- |
| 桌面应用后端 | `src-tauri` | Tauri 命令、应用状态、mihomo 非特权生命周期、配置/订阅/代理/监控、桌面集成、调用 TUN 服务 | 直接在普通进程中实现必须提权的网络操作 |
| 高权限 TUN 服务 | `src-service` | Windows 服务安装与运行、特权 mihomo 生命周期、网络对象账本、失败恢复、受认证 IPC | UI 业务、前端模型、普通模式下的应用状态 |
| 共享协议 | `crates/tun-protocol` | IPC 消息、认证、帧格式、协议常量、两端共享错误码 | 任一端私有业务逻辑或平台执行逻辑 |

### 2.2 应用后端分层

- `commands/` 只做边界适配：接收和校验参数、取得 Tauri state、调用领域服务、映射稳定错误并发出事件。
- 领域模块（如 `profile/`、`runtime/`、`system_proxy/`、`tun/`）持有规则、状态机和事务编排。
- repository 负责磁盘状态的读取、校验、迁移、原子提交和损坏恢复，不把文件细节泄漏给 command。
- `core/`、`desktop/`、`monitoring/` 等基础设施模块封装进程、窗口、托盘和控制器交互。
- `lib.rs` 是组合根：注册插件、构造状态、执行启动恢复并注册 command。不得把新业务流程直接堆入组合根。

### 2.3 依赖方向

- 边界层依赖领域层，领域层通过小型 trait 依赖系统能力，平台实现位于外层。
- 共享协议 crate 不得反向依赖 `src-tauri` 或 `src-service`。
- 优先复用已有模型、错误和 repository；不得为绕过边界复制一套相似状态。
- 新依赖必须有明确收益，优先使用标准库和已引入 crate；避免只为少量辅助代码增加依赖。

## 3. 通用 Rust 代码规范

### 3.1 格式与命名

- 使用当前仓库锁定工具链可接受的稳定 Rust，保持 edition 2021 兼容。
- 所有 Rust 修改必须通过 `cargo fmt` 和 Clippy `-D warnings`。
- 类型和 trait 使用 `UpperCamelCase`，函数、模块和变量使用 `snake_case`，常量使用 `SCREAMING_SNAKE_CASE`。
- 名称表达领域含义和状态，不使用 `data`、`manager2`、`handle_stuff` 等含混命名。
- 注释解释约束、原因、所有权或安全不变量，不复述代码。`unsafe` 必须紧邻 `SAFETY:` 注释。

### 3.2 类型与所有权

- 用新类型、枚举和状态模型表达合法状态，避免字符串标志、魔法数字和多组相互矛盾的布尔值。
- API 优先借用 `&str`、`&Path`、切片；仅在需要持有或跨线程移动时取得所有权。
- 可序列化边界类型显式派生所需 trait；内部类型不要为了方便扩大可见性或序列化面。
- 能用迭代器和标准类型清晰表达时不手写索引；涉及上限、长度和整数收窄时使用检查转换。
- 生产路径不得使用 `unwrap`、`expect`、`panic!` 或 `unreachable!` 处理可恢复输入、I/O、锁或外部进程失败。固定常量的不变量例外必须显而易见。

### 3.3 API 与可见性

- 默认私有；跨模块但不对 crate 外公开时使用 `pub(crate)`；只公开稳定且确有调用方的最小 API。
- 函数保持单一职责。复杂事务拆为有命名的阶段，并显式记录已完成步骤以支持补偿。
- trait 应围绕调用方需求设计，保持小而可替换，以便状态机和系统副作用可独立测试。
- 不做无关重构、批量重命名或无需求驱动的抽象。

## 4. 模块与依赖设计

- 新能力放入最接近领域的现有模块；只有职责边界清晰且文件已难以维护时才拆新模块。
- 模型、repository/service/orchestrator、平台适配器分别承担数据、持久化、流程和系统调用。
- 跨模块共享常量只有一个定义来源。IPC 限额、版本、管道名等必须位于 `clasht-tun-protocol`。
- Windows 专用实现使用 `#[cfg(windows)]` 隔离；可测试的纯逻辑应保持平台无关。
- Cargo 依赖版本和 features 取最小集合。安全敏感 Windows 服务依赖需要明确锁定理由时使用精确版本。

## 5. 错误与边界契约

- 使用 `thiserror` 定义有语义的领域错误；保留底层错误为 `#[source]` 仅限不会泄漏敏感信息的内部链路。
- Tauri command 返回稳定的 `CommandError`/错误码契约，不把文件路径、订阅凭据、controller secret、系统 API 原文或调试堆栈暴露给前端。
- 错误分类必须能指导调用方决定重试、恢复、提示确认或永久失败，不能把所有失败压成同一字符串。
- `map_err` 不得无意丢失恢复决策所需的分类；若刻意收敛外部错误，应在内部日志保留脱敏上下文。
- 新增或修改公开错误码、事件载荷、Serde 字段时，必须同步前端消费者和契约测试。

## 6. 并发、异步与阻塞操作

- 不跨 `.await` 持有 `std::sync::MutexGuard`，不在持锁期间执行网络、磁盘、进程等待或事件回调。
- Tauri command 中的阻塞网络、文件重处理、进程等待应放入 `tauri::async_runtime::spawn_blocking` 或既有后台执行器。
- 后台任务必须具备明确的所有者、取消信号和退出路径；应用退出、更新安装、模式切换时应停止或等待相关任务。
- 所有轮询、IPC、HTTP、健康检查和进程停止必须设置超时或有界重试；不得无限等待。
- 状态转换必须序列化，重复操作应拒绝、合并或实现幂等，不能产生并行修改同一系统状态的竞态。
- 线程间共享对象只有在安全不变量真实成立时才实现 `Send`/`Sync`；`unsafe impl` 必须说明句柄所有权和释放规则。

## 7. 数据持久化与配置

- 外部输入和磁盘数据在使用前必须验证：格式、schema、范围、大小、路径和业务不变量均不可默认可信。
- 持久化采用“同目录唯一临时文件 → 写入 → `sync_all` → 原子替换/重命名 → 清理”的提交方式；失败时恢复旧文件或留下可识别的恢复状态。
- 多文件事务使用 journal、阶段标记或可重复执行的补偿步骤；崩溃恢复必须有测试。
- 损坏文件不得静默覆盖。按既有约定备份为 `.corrupt`、`.previous` 或通过 repository 恢复，并返回稳定状态。
- 路径从 `AppPaths`、服务数据目录或安装清单取得；不得依赖当前工作目录，也不得拼接未经验证的用户路径。
- 写入 YAML/JSON 前保留未知字段的策略必须明确；安全/IPC 边界默认 `deny_unknown_fields`，用户配置兼容性则按已有 schema 处理。

## 8. 安全规范

- 所有订阅内容、IPC 帧、更新/路由资产、磁盘配置和 Windows 状态都视为不可信输入。
- secret、token、订阅 URL 凭据和认证头不得进入日志、诊断包、UI 错误或测试快照；复用 `redaction` 和敏感文件权限实现。
- 随机密钥和 nonce 使用密码学安全随机源，不使用时间戳、进程 ID 或伪随机默认值。
- 比较资产和配置完整性时使用既有 SHA-256/签名验证；不得绕过 manifest、minisign 或锁定资产校验。
- 文件创建应限制权限并防止符号链接/重解析点、路径穿越和 TOCTOU；服务侧尤其要验证调用者、所有者和 ACL。
- 命令行参数使用 `Command::arg(s)` 逐项传入，不构造交给 shell 解释的命令字符串。
- 新增 `unsafe`/FFI 必须最小化作用域，检查空句柄和返回码，并用 RAII `Drop` 释放资源。

## 9. Tauri 应用后端规范

- 新 command 必须放入对应 `commands/*.rs`，在 `src-tauri/src/lib.rs` 的 `generate_handler!` 中注册，并同步前端调用类型与测试。
- command 参数和返回值使用明确的 Serde 模型；字段命名遵循现有前端契约，枚举通常使用 `snake_case`。
- `State<Mutex<T>>` 的锁只覆盖内存状态的最短临界区；发事件前释放锁。
- 应用启动顺序保持：发现路径 → 加载并恢复持久化状态 → 注册 state → 启动协调器/调度器 → 建立桌面集成 → 恢复运行意图。
- 系统代理、TUN、mihomo、更新安装之间存在互斥和所有权关系；任何修改必须检查冲突、启动恢复、应用退出和安装更新路径。
- 事件名使用稳定命名空间（现有形式为 `app://...`），载荷必须可版本化且不得包含隐私数据。

## 10. TUN 服务与 IPC 规范

### 10.1 权限边界

- 只有必须以高权限执行的 mihomo TUN 生命周期、网络清理、服务安装/修复和受保护资产操作放入 `src-service`。
- 客户端不得信任服务响应；服务不得信任客户端请求。双方都执行版本、认证、长度、枚举和业务状态校验。
- 服务操作必须支持重复调用、进程崩溃和机器重启后的确定性恢复。

### 10.2 协议演进

- IPC 消息和公共常量只在 `crates/tun-protocol` 修改，客户端与服务同一需求内同步升级。
- 请求/响应继续使用 HMAC 认证、请求 ID、nonce、防重放窗口、固定帧上限和 I/O/请求超时。
- 协议结构默认 `#[serde(deny_unknown_fields)]`；新增字段或变体视为协议变更，必须评估向前/向后兼容并按需要递增 `PROTOCOL_VERSION` 和管道版本。
- 认证必须覆盖稳定规范化内容，不能依赖 JSON map 字段顺序，也不能把 MAC 自身纳入签名。
- 限额必须在分配大缓冲、Base64 解码、解压或 YAML/JSON 解析之前执行；压缩包同时限制条目、展开大小和路径。

### 10.3 状态机与恢复

- TUN enable/disable/reload/repair 是事务，不是命令列表。每一步都定义前置条件、已完成进度、补偿顺序和最终恢复状态。
- 系统副作用必须记录所有权账本；只清理由 clashT 本次租约创建或明确拥有的网络对象。
- 回滚失败时进入显式 `RecoveryRequired`，保留足够账本，不得伪装为成功或直接清除证据。
- 清理、repair 和 stop 应尽可能幂等；进程句柄使用 Windows Job Object 等 RAII 机制保证父级异常退出后的收敛。
- 服务版本、应用版本、二进制哈希和大小必须一致；不允许用手工占位值绕过校验。

## 11. Windows 平台规范

- Windows API 调用检查每个返回值，并立即捕获需要的 `GetLastError` 语义；句柄、COM、服务和注册表资源由 RAII 封装。
- 路径使用 `Path`/`PathBuf` 和宽字符 API，不假设 ASCII，不手工拼接反斜杠。
- 启动后台子进程默认隐藏窗口，stdin 置空，stdout/stderr 定向到受控日志，并设置停止超时与强制收尾。
- 注册表、系统代理、服务 ACL 和网络对象修改前保存可验证快照；恢复时检查所有权，避免覆盖用户或其他程序的新变更。
- Windows 专用测试使用 `#[cfg(windows)]`；需要管理员权限的验证必须与普通单元测试分离并明确记录环境。

## 12. 可观测性与隐私

- 结构化日志包含稳定事件名、阶段、结果和脱敏错误分类；避免自由拼接大段外部响应。
- 生命周期事务至少记录开始、关键阶段、成功、回滚和 recovery-required，但不得用日志替代持久化账本。
- 诊断包采用白名单收集、大小限制和二次敏感内容扫描。
- 高频监控和重试日志应限流或聚合，避免磁盘膨胀和 UI 事件风暴。

## 13. 测试规范

- 修复缺陷先添加能重现问题的回归测试；新增功能覆盖成功、输入边界、失败、回滚、重试/幂等和恢复路径。
- 纯领域逻辑使用单元测试；文件事务使用 `tempfile`；系统副作用通过小型 trait 和 fake backend 验证调用顺序及补偿。
- 序列化/IPC 测试覆盖 round trip、未知字段、版本不匹配、篡改、重放、超限、截断和尾随字节。
- 状态机测试断言最终状态和已执行副作用，不只断言返回错误。
- Windows 集成测试必须清理自己创建的进程、服务、文件、注册表和网络状态；即使断言失败也尽量使用 RAII 收尾。
- 测试中允许 `unwrap`/`expect` 以保持断言清晰，但不得复用生产敏感数据或依赖执行顺序。

## 14. 版本、资产与依赖

- 功能或缺陷修复按 `AGENTS.md` 将 `MAJOR.MINOR.PATCH-N` 的末尾 `N` 递增一次，并同步应用、Tauri、服务和锁文件。
- 使用 npm/Cargo 命令更新锁文件，不手工编辑依赖解析结果。
- TUN 服务变更后重新构建锁定的 release 二进制，审核来源与目标，再由脚本更新 manifest 中的大小和 SHA-256。
- 路由数据、mihomo 和服务二进制都属于供应链边界；保留固定来源、签名/哈希、许可证及离线校验。
- 依赖升级单独评估 MSVC 目标、许可证、安全公告、features、最小系统兼容和产物体积。

## 15. 开发与验证流程

1. 阅读根 `AGENTS.md`、本文档、相关模块与测试，记录受影响的前端/应用/服务/协议/资产边界。
2. 先定义模型、状态转换、错误分类和失败补偿，再做最小实现。
3. 添加或更新测试；运行最接近修改的单元/集成测试。
4. 对所有改动的 Rust crate 执行格式化、Clippy 和测试。常用命令：

   ```powershell
   cargo fmt --manifest-path src-tauri/Cargo.toml -- --check
   cargo fmt --manifest-path src-service/Cargo.toml -- --check
   cargo fmt --manifest-path crates/tun-protocol/Cargo.toml -- --check
   cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets --all-features --target x86_64-pc-windows-msvc -- -D warnings
   cargo clippy --manifest-path src-service/Cargo.toml --all-targets --all-features --target x86_64-pc-windows-msvc -- -D warnings
   cargo clippy --manifest-path crates/tun-protocol/Cargo.toml --all-targets --all-features --target x86_64-pc-windows-msvc -- -D warnings
   cargo test --manifest-path src-tauri/Cargo.toml --target x86_64-pc-windows-msvc
   cargo test --manifest-path src-service/Cargo.toml --target x86_64-pc-windows-msvc
   cargo test --manifest-path crates/tun-protocol/Cargo.toml --target x86_64-pc-windows-msvc
   ```

5. 若需求触发版本递增，执行 `npm run release:version`、`npm run release:test` 和锁定 TUN 资产校验，并遵守 `AGENTS.md` 的完整版本流程。
6. 提交前运行与 `.github/workflows/ci.yml` 对齐的完整本地门禁：

   ```powershell
   pwsh -NoProfile -File .agents/skills/pre-commit-ci/scripts/verify-ci.ps1
   ```

7. 检查 `git diff` 和 `git status`，仅提交当前需求文件。不要声称本地门禁等同于已通过托管 GitHub Actions。

## 16. 代码审查清单

- [ ] 职责位于正确 crate/模块，依赖方向未反转，公开 API 最小。
- [ ] Tauri、IPC、Serde、事件和错误码契约已同步消费者并有兼容性判断。
- [ ] 外部输入有格式、范围、长度、路径和权限校验。
- [ ] 锁范围短，不跨等待；阻塞操作不占用异步执行线程；任务可取消且有超时。
- [ ] 文件和多步系统修改原子或可恢复；回滚失败进入显式恢复状态。
- [ ] 只修改自己拥有的系统代理、进程、网络对象和服务资源。
- [ ] secret、凭据、路径和外部原文不会泄漏到日志、错误、事件或诊断包。
- [ ] `unsafe`/FFI 有局部安全说明、返回值检查和 RAII 释放。
- [ ] 成功、失败、边界、回滚、幂等和崩溃恢复测试与风险匹配。
- [ ] 格式、Clippy、测试、release/资产校验及本地 CI 门禁全部通过。
- [ ] 版本是否需要递增已按 `AGENTS.md` 判断并同步处理。
