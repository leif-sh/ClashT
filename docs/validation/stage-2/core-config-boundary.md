# 阶段 2：核心配置边界验证

> 验证日期：2026-06-14
> 对应关卡：阶段 2 关卡一
> 状态：通过

## 完成内容

- `AppPaths` 增加 Profile 根目录、索引、活动配置和运行时回滚配置路径。
- 新增 `MihomoAdapter`，集中处理活动配置安全检查、真实 mihomo 配置测试、健康检查和 Controller 热加载。
- mihomo 启动改为只读取 `runtime/active.yaml`，不再临时生成空白直连配置。
- 活动配置必须使用回环 Controller，并包含与应用一致的 Controller Secret。
- 没有有效活动 Profile 时返回稳定的 `profile_required` 错误，核心保持停止且不进入恢复重试。
- 配置测试使用受控 Sidecar 参数、独立超时和有限公共错误信息。
- 应用阶段标识及中英文运行提示更新为阶段 2。

## 自动化验证

执行：

```powershell
node node_modules/vitest/vitest.mjs run
node node_modules/typescript/bin/tsc
node node_modules/vite/bin/vite.js build
cargo fmt --manifest-path src-tauri/Cargo.toml -- --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml
```

结果：

- 前端测试：2 项通过。
- TypeScript 编译和 Vite 生产构建通过。
- 18 项 Rust 单元测试、文档测试和 3 项集成测试通过。
- 真实 Sidecar 启停测试通过。
- 真实 Sidecar 对有效配置返回成功、对无效 YAML 返回失败。
- 50 轮真实 Sidecar 启动、健康检查和停止测试通过。
- Rust 格式检查和 Clippy 零警告通过。

## 关键测试

- Profile 目录和活动配置路径稳定生成。
- 活动配置缺失时返回 `ProfileRequired`。
- 缺少 Profile 时核心保持 `stopped`，恢复次数保持为 0。
- `ProfileRequired` 不进入自动恢复。
- 非回环 Controller 或不匹配的 Secret 被拒绝。
- `profile_required` 公共错误不包含本地文件路径。

## 结论

阶段 2 后续 Profile 流水线已有稳定的核心配置入口。候选配置可以通过后端边界执行真实 mihomo 测试；只有安全且已提交的 `runtime/active.yaml` 才能用于启动或热加载核心。
