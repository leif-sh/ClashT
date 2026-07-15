# 阶段 2：Profile 切换、热加载与失败回滚验证

> 验证日期：2026-07-15
> 对应关卡：阶段 2 关卡六
> 状态：通过

## 完成内容

- 新增活动配置事务，将切换前 `runtime/active.yaml` 原子保存为 `runtime/previous-active.yaml`，再原子写入目标 `generated.yaml`。
- 目标 Profile 必须处于 Ready 状态、配置版本大于零且存在已验证的 `generated.yaml`。
- 核心停止时只提交活动文件和 Profile 索引，不隐式启动核心。
- 核心运行时先热加载新活动文件，再调用 Controller 健康检查，成功后才提交活动 Profile 索引。
- 初次热加载或健康检查失败时恢复 `previous-active.yaml`，再次热加载旧配置，并保持旧 Profile 为当前项。
- 活动文件恢复或旧配置热加载失败时，将核心状态置为 Error，并返回稳定的 `profile_rollback_failed` 错误。
- Profile 切换与核心启动、停止和重启共同使用 `CoreManager` 互斥边界；与更新、删除等 Profile 操作共同使用 `ProfileService` 互斥边界。
- 新增 `switch_profile` Command、`profile://active-changed` Event、切换确认交互和中英文成功/回滚状态。

## 事务顺序

### 核心停止

1. 校验目标已生成配置。
2. 保存旧活动配置快照。
3. 原子写入新活动配置。
4. 提交 `active_profile_id`。
5. 释放业务锁后发送列表和活动变更 Events。

### 核心运行

1. 同时持有 Profile 服务锁和核心生命周期锁。
2. 写入新活动配置并调用 mihomo `PUT /configs?force=true`。
3. 调用 `/version` 确认核心仍然健康。
4. 成功后提交 `active_profile_id`。
5. 失败时恢复跨 Profile 活动快照并再次热加载。

## 一致性保证

- 活动索引是切换事务的最终提交点；热加载失败时索引从未指向目标 Profile。
- 索引提交失败时也恢复活动文件；运行中的核心同时恢复旧配置。
- 回滚使用运行时级 `previous-active.yaml`，不会误用目标 Profile 自身的 `previous.yaml`。
- 切换后当前 Profile 仍禁止删除，旧 Profile 可以正常删除。
- 事件只在索引提交后发送，因此观察者不会提前看到未提交活动状态。

## 自动化验证

执行：

```powershell
cargo fmt --manifest-path src-tauri/Cargo.toml -- --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml
node node_modules/eslint/bin/eslint.js .
node node_modules/vitest/vitest.mjs run
node node_modules/typescript/bin/tsc
node node_modules/vite/bin/vite.js build
```

结果：

- 68 项 Rust 单元测试通过。
- 原有 3 项固定 mihomo Sidecar 集成测试通过。
- 新增 1 项真实 mihomo 热加载与跨配置恢复集成测试通过。
- 4 项前端单元测试通过。
- Rust 格式检查和 Clippy 零警告通过。
- ESLint、TypeScript 编译和 Vite 生产构建通过。

## 关键测试

- 停止状态切换不调用核心重载，活动索引和活动文件同时更新。
- 运行状态首次热加载失败后，活动文件和活动索引保持旧 Profile。
- 旧配置二次热加载失败会标记核心错误并返回 `profile_rollback_failed`。
- 首次创建活动配置的事务回滚会删除未提交的 `active.yaml`。
- 跨 Profile 快照准确保存旧运行配置。
- 固定 mihomo 在运行中真实加载目标配置，并能再次加载恢复配置。

## 结论

Profile 切换现在具有明确的文件、核心与索引提交顺序。正常失败可以自动恢复旧运行配置；无法恢复的高风险失败会进入显式错误状态，不会留下静默的“索引指向 A、核心运行 B”不一致。
