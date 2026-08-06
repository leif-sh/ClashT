# 智能分流步骤 1 自动化验证

日期：2026-08-06

## 通过

- `cargo fmt --manifest-path src-tauri/Cargo.toml -- --check`
- `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings`
- `cargo test --manifest-path src-tauri/Cargo.toml runtime::materializer`：10 项通过，包含真实 Mihomo 地理规则配置检查。
- `cargo test --manifest-path src-tauri/Cargo.toml routing_assets`：3 项通过。
- `cargo test --manifest-path src-tauri/Cargo.toml --test mihomo_sidecar`：3 项通过。
- `cargo fmt --manifest-path src-service/Cargo.toml -- --check`
- `cargo clippy --manifest-path src-service/Cargo.toml --all-targets -- -D warnings`
- `cargo test --manifest-path src-service/Cargo.toml`：72 项通过。
- `npm run check`：42 项前端测试、ESLint、TypeScript 与 Vite build 通过。
- `npm run release:test` 等价命令：26 项发布脚本测试通过。
- `scripts/tun/prepare-assets.ps1 -ValidateLockedAssetsOnly`：锁定服务与 Mihomo 清单通过。
- `scripts/release/validate-routing-assets.mjs`：两个地理资产的大小与 SHA-256 通过。
- `npm run tauri -- build`：成功生成 x64 NSIS 与 MSI；生成的安装脚本均包含 `routing/GeoSite.dat`、`routing/Country.mmdb` 与 `routing/manifest.json`，NSIS 卸载段包含对应删除项。
- `git diff --check`

## 环境限制与未执行项

- `cargo test --manifest-path src-tauri/Cargo.toml --lib` 共 204 项，203 项通过；既有 `system_proxy::windows::platform::tests::round_trips_snapshot_in_isolated_current_user_key` 因测试环境注册表写入返回 Windows 错误 5 失败。该测试不在本次改动范围，定向测试与 clippy 均通过。
- 未在本开发会话安装生成的 MSI/NSIS，也未执行需要真实网络、TUN 网卡和多 Windows 版本的人工矩阵。
