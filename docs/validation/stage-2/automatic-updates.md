# 阶段 2：自动更新、持久化恢复与指数退避验证

> 验证日期：2026-07-15
> 对应关卡：阶段 2 关卡七
> 状态：通过

## 完成内容

- 新增与应用生命周期绑定的 Profile 调度器，应用状态初始化完成后启动，退出时通过取消通知立即停止未开始任务。
- 仅订阅 Profile 建立自动任务；本地 YAML 不进入调度队列。
- 新建或编辑订阅会安排立即更新，成功后按用户设置的间隔持久化 `next_update_at`。
- 启动时直接从版本化 Profile 索引恢复未来任务和已过期任务，不维护第二份易漂移的调度存储。
- 每轮最多串行执行两个过期任务，下一轮继续处理剩余任务，避免启动瞬间并发下载。
- 自动更新执行前再次检查到期时间；手动更新已经完成时，先前选中但尚未开始的计划任务会被跳过。
- 手动和自动更新共同调用 `refresh_and_prepare`，复用下载、候选生成、真实 mihomo 校验和事务提交。
- 同一 `ProfileService` 互斥边界保证同一 Profile 不会并发下载或提交；活动 Profile 更新继续使用关卡六的核心切换锁与回滚路径。
- 临时网络错误执行有上限的指数退避与 20% 以内随机抖动；计算使用饱和运算。
- HTTP 429 的合法秒数型 `Retry-After` 可提高最低等待时间，非法值和超过六小时的值被忽略。
- 401、403、404、410、超大或空响应、无效 YAML 和 mihomo 配置拒绝会暂停自动更新。
- 编辑订阅或手动更新成功会清除失败次数、公共错误和暂停原因。
- 页面展示下次自动更新时间、脱敏错误和自动更新暂停原因。

## 持久化字段

- `next_update_at`：UTC RFC 3339 下次执行时间。
- `consecutive_failures`：连续失败次数，成功后清零。
- `last_error`：稳定公共错误码，不包含 URL、Token 或配置正文。
- `update_paused_reason`：永久错误暂停原因；旧索引通过 Serde 默认值兼容读取。

## 退避规则

```text
delay = min(60s × 2^(failures - 1), 6h) + jitter(0..20%)
```

- 指数上限和乘法均使用饱和计算，极大失败次数不会溢出。
- 合法 `Retry-After` 与指数结果取较大值，再计算有界抖动。
- 时钟和随机样本在纯函数测试中显式传入，结果可确定复现。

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

- 75 项 Rust 单元测试通过。
- 4 项固定 mihomo 与 Profile 切换集成测试通过。
- 4 项前端单元测试通过。
- Rust 格式检查和 Clippy 零警告通过。
- ESLint、TypeScript 编译和 Vite 生产构建通过。

## 关键测试

- 订阅首次创建立即到期，本地 Profile 永不进入调度队列。
- 临时错误的下次执行时间持久化，仓储重载后仍能准确恢复。
- 永久错误清空下次执行时间并持久化暂停原因。
- 编辑订阅清除暂停状态并重新安排任务。
- 指数延迟逐次增长，在六小时封顶且不会溢出。
- 固定随机样本产生确定且不超过 20% 的抖动。
- 合法、非法和超上限 `Retry-After` 分别得到接受或忽略。
- 每批只选择两个过期 Profile，防止集中执行。
- 调度器析构会设置取消状态并唤醒等待任务。

## 结论

阶段 2 已具备仅在应用运行期间工作的可恢复自动更新闭环。调度状态随 Profile 索引持久化，失败不会替换当前运行配置；永久错误显式暂停，临时错误按确定边界退避，且手动操作始终可以恢复或优先于未开始任务。
