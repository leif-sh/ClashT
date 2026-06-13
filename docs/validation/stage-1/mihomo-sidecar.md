# 阶段 1 mihomo Sidecar 清单

> 状态：通过  
> 建立日期：2026-06-13  
> 固定版本：v1.19.27  
> 官方发布：https://github.com/MetaCubeX/mihomo/releases/tag/v1.19.27

## 版本选择

2026-06-13 检查 mihomo 官方 GitHub Release，最新稳定版本为 `v1.19.27`，发布时间为 2026-06-06。本项目固定使用该版本，不自动跟随后续 release。

## Windows 资产

| 目标  | 官方资产                            | ZIP SHA-256                                                        | EXE SHA-256                                                        |
| ----- | ----------------------------------- | ------------------------------------------------------------------ | ------------------------------------------------------------------ |
| x64   | `mihomo-windows-amd64-v1.19.27.zip` | `34B4C5BC0C176EEBD298F6624AA23EA41985A2C54EFB04EB0E9C4542E45190EE` | `77F8DEE03001916C2B7C28C3094690BC5F78F0E8C2187F1488073214417DC44D` |
| ARM64 | `mihomo-windows-arm64-v1.19.27.zip` | `DCBFE6F81A72DFB6B8B549F1AEC32EB47644E592AC7DFFEFC026B15E9C25213A` | `2EC7792C5CE02414BB0B3EB4DE93F2BA4B95030C07D1D0883CD1775D24CCC9EA` |

## 仓库文件

```text
src-tauri/binaries/
  manifest.json
  mihomo-x86_64-pc-windows-msvc.exe
  mihomo-aarch64-pc-windows-msvc.exe
```

Tauri `externalBin` 名称固定为 `binaries/mihomo`，构建时按目标三元组选择对应文件。

## 安全边界

- 资产仅从 `MetaCubeX/mihomo` 官方 GitHub Release 下载。
- ZIP 和解压后的 EXE 均记录 SHA-256。
- 客户端不得从前端提供任意 Sidecar 路径或启动参数。
- 更新 mihomo 版本时必须同时更新二进制、清单、哈希和契约测试。

## 验证结果

- x64 release 构建将目标三元组二进制复制为 `target/release/mihomo.exe`。
- release Sidecar 大小为 47,169,024 字节，与清单一致。
- Rust 只通过固定名称 `mihomo` 启动 Sidecar，参数由 Rust 生成。
- 运行配置使用 JSON 结构化生成，并由 mihomo 作为 YAML 兼容格式加载。
- Controller 动态选择本地空闲端口，只监听 `127.0.0.1`。
- 正确 Bearer Secret 请求 `/version` 成功。
- 无 Secret 请求 `/version` 返回 HTTP 401。
- 集成测试结束后 mihomo 进程被回收。

## 后续验证

- ARM64 已准备正确资产，仍需完成 ARM64 构建和真实设备运行验证。
