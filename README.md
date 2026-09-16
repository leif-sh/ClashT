# clashT

[简体中文](README.md) | [English](README.en.md)

clashT 是一个面向 Windows 的桌面代理客户端，基于 Tauri 2、React、TypeScript、Rust 和 mihomo 构建。它将 mihomo 作为受控 Sidecar 运行，并把配置、系统代理、TUN、更新与诊断等高权限操作收敛在 Rust 安全边界内。

> 当前版本：`0.1.0-21`。项目仍处于 Beta 阶段，主要面向 Windows 10/11 x64；TUN、安装包和应用内更新等能力请先在非生产环境验证。

## 核心能力

- **配置管理**：导入本地 Clash/Mihomo YAML、管理订阅、组合多个 Profile，并在更新或切换失败时回滚。
- **智能路由**：提供智能分流、跟随配置、全局代理和直连策略，支持自定义路由规则、策略组、规则预览与签名地理数据更新。
- **节点与链路**：浏览策略组、切换节点、执行单节点或批量测速，并配置代理链。
- **系统集成**：管理 Windows 系统代理、绕过列表、LAN 访问、开机启动、系统托盘和单实例运行。
- **实验性 TUN**：通过按需启动的特权 Windows Service 管理 TUN，支持排除规则、状态恢复和脱敏诊断。
- **运行监控**：查看实时流量、资源占用、活动连接和核心日志，并可主动关闭连接。
- **备份与恢复**：支持本地加密备份及 WebDAV 备份，敏感数据保留在受控边界内。
- **安全更新**：检查、下载并安装经过签名的 Beta 更新，安装前安全收口核心、系统代理和 TUN 状态。
- **桌面体验**：支持深浅主题、中英文界面、窗口状态记忆和受控深链接导入。

## 快速开始

### 环境要求

- Windows 10/11 x64
- Node.js 24 与 npm 11，或与当前锁文件兼容的较新版本
- Rust stable，使用 `x86_64-pc-windows-msvc` 工具链
- Visual Studio 2022 Build Tools，并安装“使用 C++ 的桌面开发”工作负载和 Windows SDK
- Microsoft Edge WebView2 Runtime

仓库已经固定 mihomo `v1.19.30` 的 Windows x64 与 ARM64 Sidecar，通常不需要单独安装代理核心。ARM64 Sidecar 已包含在仓库中，但完整的 ARM64 构建与运行流程尚未验收。

### 安装依赖并启动

```powershell
npm install
npm run tauri dev
```

只调试前端界面时可以运行：

```powershell
npm run dev
```

Vite 默认监听 `http://localhost:1420`。浏览器模式不提供 Tauri 原生命令、系统代理、TUN 或 Sidecar 能力。

## 验证与构建

### 前端检查

```powershell
npm run check
```

该命令依次执行 Prettier 检查、ESLint、Vitest 和生产构建。

### Rust 检查

三个 Rust Workspace 分别位于 `src-tauri`、`crates/tun-protocol` 和 `src-service`。对每个清单运行：

```powershell
cargo fmt --manifest-path <path-to-Cargo.toml> -- --check
cargo clippy --manifest-path <path-to-Cargo.toml> --all-targets --all-features -- -D warnings
cargo test --manifest-path <path-to-Cargo.toml>
```

例如，桌面端清单为 `src-tauri/Cargo.toml`。

### 构建

```powershell
# 仅构建前端资源
npm run build

# 构建 Windows x64 可执行文件，不生成安装包
npm run tauri build -- --target x86_64-pc-windows-msvc --no-bundle

# 构建 MSI 与 NSIS 安装包
npm run tauri build -- --target x86_64-pc-windows-msvc
```

可执行文件位于 `src-tauri/target/release/`，安装包位于其 `bundle/` 子目录。

## 架构概览

```text
React + TypeScript UI
          │
   Tauri Commands / Events
          │
Rust 应用服务与安全边界
  ├─ Profile、订阅、组合配置与备份
  ├─ 核心生命周期、节点、路由与系统代理
  ├─ 监控、日志、诊断与更新
  └─ TUN 编排与安全恢复
          │
 mihomo Controller（REST / WebSocket）或认证 IPC
          │
 普通 mihomo Sidecar / 特权 Windows Service + mihomo
```

前端不能直接启动进程、修改系统设置或访问 mihomo Controller。Controller Secret、完整订阅 URL、配置正文和备份密钥由 Rust 管理，不暴露给普通前端日志。

## 项目结构

```text
clashT/
├─ src/                       # React 前端页面、功能模块与共享代码
├─ src-tauri/                 # Tauri/Rust 桌面端、Sidecar、资源与集成测试
├─ crates/tun-protocol/       # 桌面端与特权服务共享的认证 IPC 协议
├─ src-service/               # 实验性 TUN 的 Windows 特权服务
├─ scripts/                   # 发布、版本和 TUN 资产脚本
├─ design/                    # 前端视觉规范与参考图
└─ docs/                      # 设计方案、实施计划与验证记录
```

## 文档索引

- [总体开发规划](docs/clasht-development-plan.md)
- [代理能力优化总计划](docs/proxy-capability-optimization-master-plan.md)
- [智能路由：内置地理数据](docs/smart-routing-step-1-cn-direct-plan.md)
- [智能路由：策略模型](docs/smart-routing-step-2-policy-model-plan.md)
- [智能路由：规则集、DNS 与可观测性](docs/smart-routing-step-3-ruleset-dns-observability-plan.md)
- [Rust 后端开发规范](docs/rust-backend-development-guidelines.md)
- [发布运行手册](docs/validation/stage-6/release-runbook.md)
- [各阶段验证记录](docs/validation/)

## 安全与隐私

- mihomo Controller 仅监听回环地址，并使用安装时生成的随机 Secret。
- 前端不能读取 Controller Secret、任意文件或执行任意命令。
- 订阅 URL、Token、节点凭据和配置正文不会进入普通日志。
- 系统代理与 TUN 变更带有状态备份、启动恢复和退出清理机制。
- TUN 特权操作通过受限 ACL、HMAC、防重放和固定命令协议保护。
- 诊断包采用允许清单并执行敏感信息扫描，不包含原始订阅或完整代理配置。

请仅在遵守所在地法律、服务条款和网络管理政策的前提下使用本项目。

## 许可证

clashT 采用 [GPL-3.0-only](LICENSE) 许可证。分发二进制时还需满足 mihomo 及其他第三方依赖的许可证要求。
