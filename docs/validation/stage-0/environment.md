# 阶段 0 工程环境基线

> 状态：通过  
> 建立日期：2026-06-13

## 当前范围

本记录对应阶段 0 关卡一，验证 React、TypeScript、Vite、Tauri 2 和 Rust 测试骨架。

## 初始环境

- 操作系统：Windows 10.0.26100 x64
- 仓库初始状态：仅包含开发规划文档，无应用代码和 Git 提交
- 系统 PATH：未发现 Node.js、npm、pnpm、rustc 和 cargo
- Node.js：24.14.0，使用项目内便携运行时
- npm：11.9.0
- Rust：1.96.0 stable，`x86_64-pc-windows-msvc`
- Tauri：2.11.2
- Vite：8.0.16
- React：19
- WebView2 Runtime：149.0.4022.62
- C++ 工具链：Visual Studio Community 2022 17.14.12

## 本次产出

- React + TypeScript + Vite 最小前端。
- Tauri 2 最小应用配置和 Capability。
- Rust 命令通道及统一命令错误结构。
- 独立核心状态机和单元测试。
- 浏览器模式下可构建的技术验证界面。

## 验证命令

```powershell
npm run build
npm test
npm audit
cargo fmt --manifest-path src-tauri/Cargo.toml -- --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml
npm run tauri -- build --no-bundle
```

## 验证结果

- 前端 TypeScript 检查和 Vite 生产构建通过。
- 前端测试命令可运行；当前尚无前端测试文件。
- npm 安全审计通过，报告 0 个已知漏洞。
- `cargo fmt --check` 通过。
- Clippy 在 `-D warnings` 条件下通过。
- Rust 状态机测试 3 项全部通过。
- Tauri release 构建通过。
- 产物：`src-tauri/target/release/clasht.exe`
- 产物大小：8,877,568 字节。
- SHA-256：`38862F5717A4F16BF5961DEEEFA832A729DC714A6B72ECC25DE67CE555B9057A`

## 已知限制

- 当前界面使用模拟状态转换，尚未接入真实 mihomo Sidecar。
- 当前未生成安装包，本次仅验证 release 可执行文件构建。
- 应用内浏览器受到本地地址访问策略限制，未能通过该浏览器完成视觉检查；前端 DOM、TypeScript 和生产构建已验证。
- Windows ARM64 构建与运行验证尚未开始。

## 结论

阶段 0 关卡一的工程基线已建立并通过。下一关进入固定版本 mihomo Sidecar 集成。
