# 阶段 6：本地验证

> 验证日期：2026-07-18

## 已通过

- Prettier：全部目标文件通过。
- ESLint：通过。
- TypeScript：通过。
- Vite 生产构建：通过，99 个模块完成转换。
- Vitest：9 个文件、21 项测试通过。
- Node 发布契约：17 项测试通过，包括 Tauri v1 ZIP 资产拒绝测试。
- Actionlint `1.7.12`：两个 GitHub Actions 工作流语义校验通过。
- Rustfmt：通过。
- `cargo check --all-targets`：通过。
- `cargo test --lib`：138 项测试通过。
- `npm audit`：290 个依赖，0 个已知漏洞；`undici` 已升级到 `7.28.0`。
- 浏览器视觉验收：桌面与 900px 窄窗口均无横向溢出，更新卡片与现有深色视觉体系一致。

## 真实签名构建

- 使用真实 Tauri Ed25519 私钥完成 `0.1.0-1` Windows x64 构建；密码仅在内存中解密，临时 DPAPI 凭据已删除，签名内容未输出。
- 生成 `clashT_0.1.0-1_x64_en-US.msi`（SHA-256 `f217593a99d00489fbdcd59e1148eba37cbb778cc47e23a22f53fd606c135b2b`）及同名 `.sig`。
- 生成 `clashT_0.1.0-1_x64-setup.exe`（SHA-256 `e5f6d5e81814432af22a716c406aba312cb46e5e6a7ec62df0d0f806d76e063c`）及同名 `.sig`。
- 两个签名文件均为非空文件；发布契约确认 `latest.json` 只引用 NSIS 安装器，并拒绝旧版 `.msi.zip`/`.nsis.zip` 资产。
- GitHub `beta-release` Environment 已配置 `TAURI_SIGNING_PRIVATE_KEY` 与 `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`。

## 尚待远端闭环

- 阶段 6 实现已提交至 `master`；下一步创建并推送 `v0.1.0-1` 标签，验证 GitHub Draft、Prerelease 和固定 `beta-channel` 的真实端到端流程。
- 若干净 GitHub Runner 出现 bundle hook 警告或资产集合不符，不得公开 Draft，也不得更新固定通道。
