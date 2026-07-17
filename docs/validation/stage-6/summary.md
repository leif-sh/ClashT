# 阶段 6：Windows x64 Beta 发布闭环

> 状态：实现与真实 Windows x64 签名构建完成；等待提交推送后以 `v0.1.0-1` 验证 GitHub Releases 远端闭环。

本阶段建立由 `v*-*` 标签触发的 GitHub Releases 流程，并把桌面端更新检查、安全停机、签名更新安装和重启恢复串成完整链路。

- [实现范围](./implementation.md)
- [本地验证](./verification.md)
- [发布运行手册](./release-runbook.md)

项目根目录已纳入 GPLv3 完整许可证文本，npm、Cargo 与 Tauri 打包元数据统一使用 SPDX 标识 `GPL-3.0-only`。Tauri Ed25519 公钥（Key ID `EB87CF2E6A06BC04`）及固定 Beta 更新端点已经写入配置，GitHub `beta-release` Environment 已配置私钥和密码 Secret。真实本地签名构建已生成 MSI、NSIS 及各自同名 `.sig`；在本阶段提交推送到 `master` 前不得创建 Beta 标签。
