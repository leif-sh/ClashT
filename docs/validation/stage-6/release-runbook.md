# Windows x64 Beta 发布运行手册

## 一次性配置

1. 确定项目许可证并在仓库根目录提交 `LICENSE`，同步补全 npm 与 Cargo 包许可证元数据。
2. 在可信机器生成 Tauri updater Ed25519 密钥对；私钥不得写入仓库或聊天记录。
3. 将公钥写入 `src-tauri/tauri.conf.json` 的 updater 配置，并使用固定端点 `https://github.com/leif-sh/clashT/releases/download/beta-channel/latest.json`。
4. 在 GitHub Environment `beta-release` 中配置 `TAURI_SIGNING_PRIVATE_KEY`；有密码时同时配置 `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`。
5. 为 `beta-release` Environment 配置所需审核规则。

## 每次发布

1. 更新五处版本源，版本必须等于标签去掉 `v` 后的值，例如 `0.1.0-1`。
2. 合并并确认发布提交可从 `origin/master` 到达。
3. 创建并推送精确标签，例如 `v0.1.0-1`。
4. 等待 `Windows x64 Beta Release` 工作流完成。
5. 检查版本化 GitHub Prerelease 的 MSI、NSIS、两个安装器的同名 `.sig`、SBOM、许可证、源码说明、哈希与元数据资产；不得出现旧版 `.msi.zip` 或 `.nsis.zip`。
6. 从固定 Beta 通道检查更新，完成下载、安装、应用重启、核心恢复和 Windows 系统代理恢复的实机回归。

## 失败处理

- Draft 阶段失败：保持 Draft，不更新固定 Beta 通道；修复后重跑，或确认无用后手动删除 Draft。
- 版本化 Prerelease 已发布但固定通道失败：不要移动标签；核对 Release 资产和 `latest.json` 后再修复通道指针。
- 签名或资产校验失败：不得手工跳过校验发布。
- 更新安装失败：保留安全恢复状态和诊断记录，禁止自动降级到未签名包。
