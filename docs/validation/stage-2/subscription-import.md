# 阶段 2：订阅下载与本地导入验证

> 验证日期：2026-06-14
> 对应关卡：阶段 2 关卡三
> 状态：通过

## 完成内容

- 新增受限订阅客户端，设置连接超时、请求超时、固定 User-Agent 和最多 5 次重定向。
- 初始地址和重定向地址仅允许 HTTP 或 HTTPS，订阅地址在下载前完成格式校验。
- 响应正文采用流式读取，声明长度和实际读取长度均限制为 10 MiB。
- 401/403、404/410、408/429、服务端错误、空响应和超限响应映射为稳定公共错误。
- 解析 `subscription-userinfo` 和 `profile-update-interval` 响应头，并将有效元数据写入 Profile 公共记录。
- 下载正文只写入 `source.candidate.yaml`，不会替换核心使用的活动配置。
- 新增本地 YAML 导入器，仅接受普通 `.yaml` 或 `.yml` 文件，拒绝目录、符号链接、空文件和超限文件。
- 本地文件按内容复制到 Profile 候选目录，源路径不会进入 Profile 模型、公共索引或持久化记录。
- `ProfileService` 统一编排订阅刷新和本地导入，HTTP 与文件系统细节不向上层扩散。

## 安全边界

- 订阅下载结果的 `Debug` 输出只显示正文长度，不输出正文或来源 URL。
- 公共错误不包含订阅 Token、响应正文或本地文件路径。
- 重定向到 `file:` 等非 HTTP 协议时立即拒绝。
- 可选响应头格式无效时忽略该字段，不影响有效订阅正文的接收。
- 对本地 Profile 调用订阅暂存时，在写入候选文件前拒绝来源类型不匹配。
- 本关卡只保存候选源文件，不修改 `runtime/active.yaml`，配置生成、验证和激活由后续关卡处理。

## 自动化验证

执行：

```powershell
cargo fmt --manifest-path src-tauri/Cargo.toml -- --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml
node node_modules/prettier/bin/prettier.cjs --check "src/**/*.{ts,tsx,css,json}" "docs/validation/**/*.md"
node node_modules/eslint/bin/eslint.js .
node node_modules/vitest/vitest.mjs run
node node_modules/typescript/bin/tsc
node node_modules/vite/bin/vite.js build
```

结果：

- 51 项 Rust 单元测试通过。
- 3 项真实 Sidecar 集成测试通过。
- Rust 格式检查和 Clippy 零警告通过。
- 前端格式、Lint、测试、TypeScript 编译和 Vite 生产构建通过。

## 关键测试

- 不同字段顺序的订阅用量响应头均可解析。
- 更新间隔响应头按小时转换为分钟，越界或畸形值被忽略。
- 401 与 503 分别映射为认证错误和临时错误。
- 空正文和声明超限响应均被拒绝，流式读取路径同时保留独立的实际字节数上限。
- 非 HTTP 重定向被拒绝。
- 下载结果调试输出不泄露 URL 或正文。
- 本地 YAML 按值导入，公共索引中不出现源路径。
- 非 YAML、目录和空文件被拒绝。
- 本地 Profile 不能进入订阅暂存流程，且拒绝发生在候选文件写入之前。

## 结论

阶段 2 已具备受限订阅获取和本地 YAML 导入能力。外部输入统一停留在隔离的候选源文件中，敏感订阅地址、本地路径和响应正文不会进入公共状态或错误信息，为后续 YAML 解析、配置生成和真实 mihomo 验证提供了稳定输入边界。
