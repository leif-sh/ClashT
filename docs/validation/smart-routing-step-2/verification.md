# 智能分流步骤 2 验证记录

日期：2026-08-06

## 自动验证

- `cargo check --manifest-path src-tauri/Cargo.toml`：通过。
- `cargo test --manifest-path src-tauri/Cargo.toml`：207 项通过；1 项既有 Windows 注册表隔离测试因环境返回码 5 失败，需单独复核。
- `npm run build`：通过（使用仓库可用的固定 Node/npm 路径执行）。
- RuntimeMaterializer 表驱动测试覆盖四种策略、两种捕获方式与 allow-lan 组合，并使用固定 Mihomo 做真实配置校验。
- 前端测试覆盖四种策略渲染、无代理时禁用全局代理、后端失败不乐观切换。

## 待完成

- Windows 人工矩阵：浏览器、命令行、商店应用、UDP/QUIC。
- 睡眠、网络切换、核心/服务强杀后的恢复验证。
- 720px、200% 缩放、reduced motion 的人工视觉验收。
