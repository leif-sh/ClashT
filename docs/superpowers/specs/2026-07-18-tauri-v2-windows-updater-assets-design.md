# Tauri v2 Windows Updater 资产契约设计

> 日期：2026-07-18
> 状态：已批准，等待文档复核

## 背景

clashT 尚未发布需要兼容的 Tauri v1 客户端。项目使用 `createUpdaterArtifacts: true`，真实 Windows x64 签名构建生成 NSIS `.exe`、MSI `.msi` 及各自同名 `.sig`。现有发布校验仍按 Tauri v1 兼容格式要求 `.nsis.zip` 和 `.msi.zip`，会错误拒绝有效的 Tauri v2 Draft Release。

## 决策

采用 Tauri v2 原生 Windows updater 资产格式，不启用 `"v1Compatible"`：

- NSIS 安装器：`clashT_<version>_x64-setup.exe`
- NSIS 签名：`clashT_<version>_x64-setup.exe.sig`
- MSI 安装器：`clashT_<version>_x64_en-US.msi`
- MSI 签名：`clashT_<version>_x64_en-US.msi.sig`

GitHub Release 保留两个安装器及两个签名。`latest.json` 使用 `updaterJsonPreferNsis: true`，固定 Windows x64 更新项引用 NSIS `.exe`，其 `signature` 必须等于同名 `.exe.sig` 文件内容。

## 校验边界

发布资产校验器必须：

- 精确要求一个 NSIS `.exe`、一个 MSI `.msi` 及各自同名 `.sig`。
- 要求本地资产集合与远端 Draft 资产集合完全一致且无重复。
- 要求 `latest.json` 只引用 NSIS `.exe`，并验证 URL 属于当前不可变版本 Release。
- 验证 `latest.json.signature` 与本地 NSIS `.exe.sig` 内容一致。
- 拒绝 `.nsis.zip`、`.msi.zip`、缺失签名、多余资产、外部 URL 和远端资产漂移。
- 继续要求许可证、SBOM、第三方声明、哈希、源码说明和发布元数据。

## 构建与警告

真实签名构建已经证明 `0.1.0-1` 能生成并签名 MSI 与 NSIS。重复使用已经被 Tauri 修改过 bundle type 标记的增量 release 二进制时，CLI 可能报告 `__TAURI_BUNDLE_TYPE` 不存在；干净 GitHub Runner 从未修补的二进制开始构建。正式发布仍以 GitHub 干净 Runner 的构建日志和 Draft 资产校验为准，出现该警告时不得直接公开 Release。

## 测试与证据

- 把发布资产测试夹具改为 `.exe/.msi + .sig`。
- 添加 ZIP 兼容资产必须被拒绝的测试。
- 保持 `latest.json` 的 NSIS 优先、签名一致性和不可变 URL 测试。
- 更新阶段六计划、实现、验证、运行手册和实施计划中的资产描述。
- 记录真实签名产物的文件名、非零大小与 SHA-256，不记录签名内容或私钥信息。
- GitHub `beta-release` Environment 必须存在 `TAURI_SIGNING_PRIVATE_KEY` 和 `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` 两个 Secret 名称。
