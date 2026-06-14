# 阶段 2：Profile 仓储与敏感存储验证

> 验证日期：2026-06-14
> 对应关卡：阶段 2 关卡二
> 状态：通过

## 完成内容

- 新增版本化 `ProfileIndex`、UUID `ProfileId`、公共 Profile 元数据和私有订阅记录。
- Profile 公共索引仅保存脱敏来源地址，完整订阅 URL 只写入对应目录的 `private.json`。
- `private.json` 与 Controller Secret 共用 Windows 当前用户 ACL 收紧实现。
- Profile 索引和私有记录使用同目录临时文件、落盘刷新、旧文件回滚和原子替换。
- 索引语法损坏或结构损坏时备份为 `index.json.corrupt` 并停止加载。
- 索引缺失但 Profile 目录仍存在时停止加载并保留全部文件，不按首次启动清空数据。
- 未知存储版本保持原文件不变并返回明确错误，避免旧客户端误写新格式。
- Profile 目录名只由解析后的 UUID 生成，不接受任意路径字符串。
- 创建订阅、重命名和删除均通过 `ProfileService` 与仓储边界执行。
- 名称长度、控制字符、Unicode 大小写冲突和更新间隔在仓储层校验。
- 当前 Profile 禁止删除；非当前 Profile 删除使用同根临时目录保护索引提交失败时的恢复。

## 安全边界

- `PrivateProfileRecord` 的 `Debug` 输出固定显示 `[REDACTED]`。
- URL 脱敏结果只保留协议、主机和显式端口，不保留用户信息、路径或查询参数。
- 公共错误不回显用户输入的订阅 URL。
- 公共 `index.json` 测试确认不包含测试 Token。
- 私有文件权限收紧失败时，创建事务删除本次 Profile 半成品。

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

覆盖内容：

- Profile ID 序列化往返与路径型输入拒绝。
- 空索引创建、重复加载和未知版本拒绝。
- 损坏索引备份。
- 完整 URL 与 Token 不进入公共索引。
- 私有记录 Debug 脱敏。
- URL 用户信息、路径和查询参数脱敏。
- 名称、同名冲突和更新间隔校验。
- Profile 创建、重命名、持久化重载和删除。
- 当前 Profile 删除保护。
- 原子替换成功路径和提交前失败恢复。
- 中断写入后的 `.previous`、`.tmp` 和 `.deleting` 恢复。
- 索引意外缺失时的目录保留。
- Controller Secret 在权限模块抽取后继续通过创建、复用和损坏恢复测试。

## 结论

Profile 仓储已经形成可供后续订阅下载、YAML 导入和配置生成复用的稳定边界。公共状态与完整订阅凭据在模型、文件和调试输出层面保持分离，索引和私有记录具备明确的原子提交及损坏处理策略。
