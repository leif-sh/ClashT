# 阶段 6：实现范围

## 桌面更新

- 版本统一为 `0.1.0-1`，并由脚本校验 npm、Cargo、Tauri 配置和锁文件。
- Tauri updater 与 process 插件采用最小权限，仅允许检查、下载、安装与重启。
- 前端更新状态机覆盖自动检查、可用、下载、准备安装、安装、错误和重试状态。
- 安装前 Rust 安全链路会暂停订阅调度、阻止运行态写操作、取消诊断和延迟测试、恢复 Windows 系统代理、停止 mihomo，并保留恢复快照。
- 准备失败或用户取消时执行恢复；进入已准备状态后，普通退出逻辑不再重复修改核心与系统代理。

## GitHub Releases

- `.github/workflows/release-beta.yml` 仅响应严格 Beta 标签，先验证标签提交位于 `master`。
- Tauri v2 直接复用 MSI、NSIS 安装器作为 updater 载荷，并为两个安装器生成同名 `.sig`；Release 在全部校验完成前保持 Draft。
- MSI 与 NSIS 均作为下载和更新资产发布；受 Tauri 单架构单 updater 约束，`latest.json` 固定选择 NSIS。
- 生成 npm/Rust CycloneDX SBOM、第三方许可证、源码说明、SHA-256 清单和可复现元数据。
- 校验本地与远端 Draft 的精确资产集合、不可变版本 URL、签名内容和递增版本。
- 发布版本化 Prerelease 后才更新固定 `beta-channel/latest.json`，并回读校验哈希。
- 全局并发锁避免两个 Beta 标签竞争更新固定通道。

## 持续集成

- `.github/workflows/ci.yml` 在 Windows 上执行版本契约、发布脚本测试、前端检查、Rust 格式、Clippy、测试和无 Bundle 构建。
- Actions 使用完整提交 SHA 固定；发布工具使用锁定版本安装。
