# 阶段 2：最终构建验证

> 验证日期：2026-07-15
> 目标：`x86_64-pc-windows-msvc`
> 状态：Release EXE 通过

## 质量链

```powershell
npm run check
cargo fmt --manifest-path src-tauri/Cargo.toml -- --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml
```

结果：前端格式、ESLint、5 项 Vitest、TypeScript、Vite 构建、Rustfmt、Clippy、78 项 Rust 单元测试和 4 项真实 Sidecar 集成测试全部通过。

## Release 构建

```powershell
tauri build --target x86_64-pc-windows-msvc --no-bundle
```

- 产物：`src-tauri/target/x86_64-pc-windows-msvc/release/clasht.exe`
- 大小：17,878,016 字节。
- SHA-256：`5FE4D30E4C37B05672847E6349C2AB71C8F1D94CB404ED30CF8786027BBCC5B0`
- 固定 mihomo SHA-256：`77F8DEE03001916C2B7C28C3094690BC5F78F0E8C2187F1488073214417DC44D`，与清单一致。

完整 `tauri build` 已成功生成同一 Release EXE，但 WiX 解压阶段因当前 Windows 沙箱拒绝访问而未生成 MSI。安装器属于阶段 6 发布工作；不影响阶段 2 的 x64 Release 编译和运行边界验收。
