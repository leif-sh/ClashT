# clashT

[简体中文](README.md) | [English](README.en.md)

clashT 是一个基于 Tauri 2、React、TypeScript、Rust 和 mihomo 的 Windows 桌面代理客户端。项目将 mihomo 作为受控 Sidecar 运行，提供订阅与配置管理、节点选择、系统代理、运行监控和诊断能力。

> 当前版本为 `0.1.0-1`，处于 Windows x64 Beta 发布准备阶段。阶段 1、2、4 已完成，阶段 3 因 PAC/自动检测恢复与剩余 Windows 网络矩阵而有条件通过；实验性 TUN 和签名更新链路已经实现并完成自动化验证，但隔离 Windows 验收矩阵、远端 GitHub Release 闭环与真实应用内升级仍是发布门禁。

## 功能

- 管理订阅和本地 Clash/Mihomo YAML Profile，支持更新、切换和失败回滚。
- 管理 mihomo 核心的启动、停止、重启、健康状态和异常恢复。
- 展示策略组与节点，支持节点切换、单节点测速和批量测速。
- 切换 Rule、Global 和 Direct 模式。
- 开启、关闭和恢复 Windows 系统代理，管理代理绕过列表与 LAN 访问。
- 查看实时流量、活动连接和核心日志，并可关闭连接。
- 导出经过允许清单与敏感信息扫描的诊断包。
- 通过按需运行的特权 Windows Service 提供默认关闭的实验性 TUN，并支持受控切换、恢复和脱敏诊断。
- 检查、下载并安装经过 Ed25519 签名的 Beta 更新，在安装前安全收口核心、系统代理和 TUN 状态。
- 支持系统托盘、单实例、窗口状态记忆、深浅主题及中英文界面。

## 技术架构

```text
React + TypeScript UI
          │
   Tauri Commands / Events
          │
Rust 应用服务与安全边界
  ├─ Profile 与订阅管理
  ├─ 核心生命周期管理
  ├─ 节点、模式与系统代理
  ├─ 监控、日志与诊断
  └─ TUN 编排与更新安全停机
          │
 mihomo Controller（REST / WebSocket）或认证 IPC
          │
 普通 mihomo Sidecar / 特权 Windows Service + mihomo
```

前端不直接启动进程、修改系统设置或访问 mihomo Controller。Controller Secret、完整订阅 URL 和配置正文保留在 Rust 管理的私有边界中。

## 环境要求

当前开发与构建以 Windows 为主，建议准备：

- Windows 10/11 x64；ARM64 Sidecar 已纳入仓库，但完整 ARM64 构建与运行尚未验收。
- Node.js 24 与 npm 11，或兼容当前锁文件的较新版本。
- Rust stable，使用 `x86_64-pc-windows-msvc` 工具链。
- Visual Studio 2022 Build Tools，并安装“使用 C++ 的桌面开发”工作负载和 Windows SDK。
- Microsoft Edge WebView2 Runtime。

mihomo `v1.19.27` 的 x64 与 ARM64 Windows Sidecar 已固定在 `src-tauri/binaries/`，通常无需单独安装代理核心。

## 开始开发

安装依赖：

```powershell
npm install
```

启动 Tauri 桌面开发环境：

```powershell
npm run tauri dev
```

如只需调试前端界面，可启动 Vite：

```powershell
npm run dev
```

Vite 开发服务器默认运行在 `http://localhost:1420`。浏览器模式不具备 Tauri 原生命令、系统代理和 Sidecar 能力。

## 质量检查

运行完整前端检查：

```powershell
npm run check
```

运行 Rust 格式、静态检查和测试：

```powershell
cargo fmt --manifest-path src-tauri/Cargo.toml -- --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets --all-features -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml
cargo fmt --manifest-path crates/tun-protocol/Cargo.toml -- --check
cargo clippy --manifest-path crates/tun-protocol/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path crates/tun-protocol/Cargo.toml
cargo fmt --manifest-path src-service/Cargo.toml -- --check
cargo clippy --manifest-path src-service/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path src-service/Cargo.toml
```

`npm run check` 依次执行 Prettier 检查、ESLint、Vitest 和生产构建。

## 构建

仅构建前端生产资源：

```powershell
npm run build
```

构建 Windows x64 可执行文件但不生成安装包：

```powershell
npm run tauri build -- --target x86_64-pc-windows-msvc --no-bundle
```

构建 MSI 与 NSIS 安装包：

```powershell
npm run tauri build -- --target x86_64-pc-windows-msvc
```

构建产物位于 `src-tauri/target/release/`，安装包位于其 `bundle/` 子目录。

## 项目结构

```text
clashT/
├─ src/                       # React 前端
│  ├─ app/                    # 路由与全局 Provider
│  ├─ features/               # 业务组件与状态逻辑
│  ├─ pages/                  # Dashboard、Profile、节点、连接、日志、设置
│  └─ shared/                 # API、国际化、主题与共享设置
├─ src-tauri/
│  ├─ src/                    # Rust 应用服务、Commands 与桌面集成
│  ├─ binaries/               # 固定版本的 mihomo Sidecar 与校验清单
│  ├─ tests/                  # Rust 集成和 Sidecar 契约测试
│  └─ tauri.conf.json         # Tauri 窗口、打包与安全配置
├─ crates/tun-protocol/       # 应用与特权服务共享的认证 IPC 协议
├─ src-service/               # 实验性 TUN 的 Windows 特权服务
├─ design/                    # 前端视觉规范与参考图
└─ docs/                      # 分阶段规划、设计与验证记录
```

## 开发状态

| 阶段 | 内容                 | 状态                                          |
| ---- | -------------------- | --------------------------------------------- |
| 0    | 技术验证             | 已完成                                        |
| 1    | 应用骨架与核心管理   | 已完成                                        |
| 2    | 订阅与 Profile       | 已完成                                        |
| 3    | 节点、模式与系统代理 | 自动化验证完成；人工网络矩阵待补充            |
| 4    | 监控与诊断           | 已完成                                        |
| 5    | 实验性 TUN           | 实现与自动化验证完成；隔离 Windows 验收待补充 |
| 6    | 发布与更新           | 实现与签名构建完成；远端发布和真实升级待验收  |
| 7    | macOS 与 Linux 扩展  | 待规划实施                                    |

详细路线与验收证据见：

- [总体开发规划](docs/clasht-development-plan.md)
- [阶段 3：节点、模式与系统代理](docs/stage-3-node-mode-system-proxy-plan.md)
- [阶段 4：监控与诊断](docs/stage-4-monitoring-diagnostics-plan.md)
- [阶段 4 验证摘要](docs/validation/stage-4/summary.md)
- [阶段 5：实验性 Windows TUN](docs/stage-5-experimental-tun-plan.md)
- [阶段 5 验收结论](docs/validation/stage-5/completion.md)
- [阶段 6：发布与更新](docs/stage-6-release-update-plan.md)
- [阶段 6 验证摘要](docs/validation/stage-6/summary.md)

## 安全与隐私

- mihomo Controller 仅监听回环地址，并使用安装时生成的随机 Secret。
- 前端不能读取 Controller Secret、任意文件或执行任意命令。
- 订阅 URL、Token、节点凭据和配置正文不会进入普通日志。
- 系统代理变更带有原始状态备份、启动恢复与退出清理机制。
- TUN 特权操作由按需 Windows Service 执行，并通过受限 ACL、HMAC、防重放和固定命令协议保护。
- 诊断包默认不包含原始订阅、连接明细、完整进程路径或敏感代理配置。

请仅在遵守所在地法律、服务条款和网络管理政策的前提下使用本项目。

## 许可证

项目在 Rust 包清单中声明采用 [GPL-3.0](https://www.gnu.org/licenses/gpl-3.0.html)。分发二进制时应同时满足 clashT、mihomo 及其他第三方依赖的许可证要求。
