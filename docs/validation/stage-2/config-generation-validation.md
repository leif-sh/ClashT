# 阶段 2：配置生成、校验与事务提交验证

> 验证日期：2026-06-14
> 对应关卡：阶段 2 关卡四
> 状态：通过

## 完成内容

- 新增结构化 YAML 生成器，使用 `serde_yaml_ng::Value` 修改配置，不执行文本替换。
- 拒绝 YAML 语法错误、空映射、非映射根节点和不兼容的 TUN 结构。
- 保留未被 ClashZ 管理的合法未知字段。
- 强制使用 `mixed-port: 7890` 和 `external-controller: 127.0.0.1:9090`。
- 强制写入应用持有的 Controller Secret。
- 强制关闭 `allow-lan` 和 TUN，并将 `bind-address` 限制为回环地址。
- 移除来源配置中的独立 HTTP、SOCKS、REDIR 和 TPROXY 监听端口。
- 对生成后的确定性 YAML 字节计算 SHA-256。
- 新增真实 mihomo 校验器，复用受控 Sidecar 路径、参数和超时边界。
- 验证成功后提交 `source.yaml`、`generated.yaml`、`previous.yaml` 和 Profile 版本元数据。
- 配置生成和验证成功不会自动替换 `runtime/active.yaml`，Profile 切换仍由后续关卡负责。

## 事务边界

- `source.candidate.yaml` 和 `generated.candidate.yaml` 在验证前保持隔离。
- 提交开始前写入 `config.commit.json`，记录目标版本、哈希和事务阶段。
- 当前生成配置在提交时复制为 `previous.yaml`。
- Profile 索引是最终提交点；版本号和哈希只在文件替换完成后更新。
- 索引提交失败时恢复原有 source、generated 和 previous 文件，并将新文件放回候选区。
- 应用启动时发现未提交事务会自动回滚。
- 应用启动时发现索引已经提交但清理未完成，会保留新版本并删除事务备份。

## 安全边界

- 来源 YAML 无法覆盖 Controller 地址、Secret、监听范围、TUN 状态和受控端口。
- YAML 和 mihomo 校验错误使用固定公共消息，不包含代理密码、UUID 或完整配置行。
- Sidecar 配置测试不继承标准输出和标准错误到公共错误。
- 配置哈希只针对生成配置字节，不包含时间等不稳定字段。
- 未经真实 mihomo 测试的候选配置不会进入 `generated.yaml`。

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

- 60 项 Rust 单元测试通过。
- 3 项真实 Sidecar 集成测试通过。
- 生成器产物通过固定版本 mihomo 原生配置测试。
- Rust 格式检查和 Clippy 零警告通过。
- 前端格式、Lint、测试、TypeScript 编译和 Vite 生产构建通过。

## 关键测试

- YAML 语法错误、空映射和序列根节点被拒绝。
- 恶意 Controller、Secret、LAN、TUN 和端口字段被最终覆盖。
- TUN 内未受控字段和其他合法未知字段得到保留。
- 相同输入和 Secret 产生相同字节与 SHA-256。
- 已有 generated 配置在成功提交后成为 previous 配置。
- 索引提交失败时三份旧配置全部恢复，候选文件可继续重试。
- 启动时回滚未提交事务。
- 启动时完成已提交事务的残留清理。
- YAML 公共错误不包含凭据或配置正文。

## 结论

阶段 2 已形成从候选源 YAML 到已校验运行配置的稳定后端流水线。外部配置只能影响未受 ClashZ 管理的字段，真实 mihomo 验证与可恢复事务共同保证失败候选不会替换现有可运行版本。
