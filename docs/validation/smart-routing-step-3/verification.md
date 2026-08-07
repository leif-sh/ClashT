# 智能分流步骤 3 验证记录

日期：2026-08-07

## 已验证范围

- 规则 bundle 仅接受固定文件清单、有界大小、SHA-256 与签名；线上更新使用现有 Tauri Updater Minisign 公钥。
- 更新地址固定为 `routing-channel/routing-bundle.zip`，重定向仅允许 GitHub HTTPS 资产域名。
- Local 使用用户数据区 `active/previous/candidate`，服务通过 HMAC IPC 接收有界 bundle 内容，不接受路径或 URL。
- 服务端重复执行签名、版本、文件名、大小与哈希校验；Local 或 Service 提交、核心 reload/start 失败会尝试恢复 previous。
- 四种 RoutingPolicy 与两种 CaptureMode 的 DNS 物化矩阵已由 Rust 测试覆盖。
- 连接出口分类、按出口会话流量累计、规则检测、Dashboard、Connections、Settings 和诊断导出已由 Rust/前端测试覆盖。
- 锁定的 `clasht-service-x86_64-pc-windows-msvc.exe` 已由当前源码重新构建，并与 `src-tauri/binaries/manifest.json` 对账。

## 自动化结果

- `cargo fmt --check`：协议、服务、桌面端通过。
- `cargo clippy --all-targets -- -D warnings`：协议、服务、桌面端通过。
- `cargo test`：协议、服务、桌面端通过；Windows HKCU 隔离测试在沙箱外通过。
- `cargo test --test mihomo_sidecar`：通过。
- `npm run check`：格式、ESLint、46 项前端测试和生产构建通过。
- `npm run release:test`：27 项发布契约测试通过。
- `scripts/tun/prepare-assets.ps1`：锁定服务、mihomo 与安装配置对账通过。
- `npm run tauri build`：release executable、NSIS 与 MSI 均成功生成。
- `git diff --check`：通过。

## 发布后人工矩阵

以下项目需要在首个包含 `routing-channel` 的 Beta 候选发布后执行，不能由源码测试伪造结论：

- 国内/国外域名与 IP、TCP、UDP、QUIC 的真实出口和 DNS 泄漏检查。
- Wi-Fi/有线切换、断网、睡眠与恢复。
- 已安装 LocalSystem 服务下的在线更新、应用/服务强杀和 previous 回滚。
- 至少两种订阅下 Smart 与 FollowProfile 的行为差异。

人工验证不得保存 DNS 查询历史、完整连接列表、订阅 URL 或 Secret。
