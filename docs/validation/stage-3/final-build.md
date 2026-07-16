# 阶段 3：最终构建验证

> 验证日期：2026-07-16
> 目标：`x86_64-pc-windows-msvc`
> 状态：Release EXE 通过

## 质量链

```powershell
npm run check
cargo fmt --manifest-path src-tauri/Cargo.toml -- --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml
```

结果：Prettier、ESLint、8 项 Vitest、TypeScript、Vite 生产构建、Rustfmt、Clippy、120 项 Rust 库测试和 4 项真实 Sidecar 集成测试通过。

## Release 构建

```powershell
npm run tauri build -- --target x86_64-pc-windows-msvc --no-bundle
```

- 产物：`src-tauri/target/x86_64-pc-windows-msvc/release/clasht.exe`
- 大小：19,013,632 字节。
- SHA-256：`898F32A3BE2BB71658A602F0E6ECF6685B87A6A93F84C44E1E4563BC7DB893CC`。
- 固定 mihomo SHA-256：`77F8DEE03001916C2B7C28C3094690BC5F78F0E8C2187F1488073214417DC44D`，与阶段 2 固定清单一致。

本关卡使用 `--no-bundle` 验证 Windows x64 Release EXE；安装包生成仍属于阶段 6 发布范围。
