# 阶段 3 Controller 契约验证

验证日期：2026-07-16

## 范围

- mihomo `v1.19.27` 的代理组目录、节点选择、运行模式和延迟接口。
- Select、URL-Test、Fallback、Load-Balance、GLOBAL 和未知组类型映射。
- Controller 路径段编码、选择后读回确认、固定测速地址和超时上限。
- 公共模型允许字段与 Controller 错误正文脱敏。

## 实现结论

- `RuntimeCoreAdapter` 只暴露结构化代理组、选择、延迟和模式接口，不返回 Controller 原始 JSON。
- 组名和节点名按 RFC 3986 路径段规则编码，仅保留字母、数字、`-`、`.`、`_`、`~`。
- 只有 Select 和 GLOBAL 允许人工选择；URL-Test、Fallback、Load-Balance 保持只读。
- 选择请求成功后重新读取代理目录，只有当前节点与目标一致才返回成功。
- 测速地址固定为应用内常量，调用方只能传入受上限约束的超时时间。
- Controller 非成功响应和原始正文统一映射为稳定、脱敏错误。

## 自动化证据

执行：

```powershell
cargo test --manifest-path src-tauri/Cargo.toml core::adapter::tests --lib
```

结果：9 项通过，0 项失败。其中真实固定 mihomo 测试验证了 Select、URL-Test、Fallback、Load-Balance、GLOBAL、Rule 模式和节点选择读回；本地固定响应测试验证了延迟正常/超时分类、未知类型兼容、特殊字符路径编码与敏感字段隔离。

全量 `cargo test --manifest-path src-tauri/Cargo.toml` 同样通过：84 项库测试、3 项 Sidecar 集成测试和 1 项 Profile 热加载集成测试均无失败。

执行：

```powershell
cargo fmt --manifest-path src-tauri/Cargo.toml -- --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
```

结果：通过，未产生格式或 Clippy 警告。

`npm run check` 已执行但停在既有 `src/shared/api/core.ts` 与 `src/shared/api/profiles.ts` 的 Prettier 检查；本关卡未修改这两个文件，也未扩大范围处理该历史格式差异。

## 安全检查

- 序列化后的公共代理模型不含服务器地址、端口、密码、UUID、证书或 Controller 原始字段。
- Controller 错误响应正文不会进入 `CommandError`。
- 测试夹具只使用内置 DIRECT/REJECT，不含真实订阅或节点信息。

## 关卡结论

关卡一通过，可以进入运行策略、物化与事务开发。
