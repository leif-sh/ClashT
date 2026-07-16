# 阶段 3 系统代理生命周期与状态对账验证

验证日期：2026-07-16

## 范围

- 应用启动、正常退出、手动停止/重启核心和核心异常退出时的系统代理恢复顺序。
- 当前会话的系统代理启用意图，以及核心恢复健康后的安全重新启用。
- 强制结束遗留 Guard 的下次启动恢复。
- 周期、窗口重新获得焦点和系统恢复触发的 Windows 实际状态对账。
- Profile 切换、活动订阅更新、核心操作和系统代理写入的高层串行边界。

## 实现结论

- 应用初始化在处理 `start_core_on_launch` 之前读取残留 Guard。当前 Windows 快照仍属于 clashT 时先恢复原始代理；外部修改或 Guard 损坏时不覆盖 Windows。
- `RuntimeCoordinator` 串行化核心启停、运行策略更新、Profile 切换、活动订阅更新和系统代理启停，避免启用代理期间并发停止或替换运行配置。
- 用户启用系统代理时，如果核心为 `Stopped`，先在阻塞工作线程启动核心、完成健康检查和节点选择重放，再写 Windows；`Starting`、`Stopping` 或 `Error` 状态不会写系统代理。
- 手动停止核心和正常退出会先恢复系统代理并清除会话启用意图，再停止核心。
- 手动重启和核心异常退出会先恢复系统代理但保留会话意图；核心有限恢复成功并完成节点选择重放后才尝试重新启用。
- 代理重新启用失败不会把已经健康的核心误判为恢复失败，也不会触发无意义的重复核心启动。
- 旧核心进程的迟到终止事件会通过 PID 所有权检查忽略，不会把重启后的新核心错误标记为异常。
- 系统代理受 clashT 管理时每 3 秒对账；非受管状态降为 30 秒。窗口重新获得焦点和系统恢复会立即对账。
- 对账发现完整 Windows 快照不再等于 Guard 应用快照时，持久化 `ownership_lost`、清除会话启用意图并停止高频轮询，不覆盖外部值。
- `system-proxy://status-changed` 只在离散状态或实际启用值变化时发送；后台任务可在应用退出时立即取消。

## 自动化证据

执行：

```powershell
cargo test --manifest-path src-tauri/Cargo.toml
```

结果：116 项库测试、3 项 Sidecar 集成测试和 1 项 Profile 热加载集成测试全部通过。新增覆盖包括：

- 生命周期恢复保留启用意图，核心健康后重新应用代理。
- 手动停止语义清除启用意图，后续核心启动不自动开启代理。
- 模拟强制结束后重新加载残留 `applied` Guard，启动时完整恢复原始快照且不继承旧会话意图。
- 周期对账把外部修改持久化为 `ownership_lost` 并清除会话意图。
- 受管/非受管对账间隔分别固定为 3 秒和 30 秒。
- 未变化状态不会重复生成状态 Event。

执行：

```powershell
cargo fmt --manifest-path src-tauri/Cargo.toml -- --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
```

结果：通过，未产生格式或 Clippy 警告。

前端 `npm run check` 仍被未修改的 `src/shared/api/core.ts` 与 `src/shared/api/profiles.ts` 既有 Prettier 差异阻断，本关卡没有修改前端文件。

## 关卡结论

关卡六通过，可以进入 Proxies 页面、网络设置组件、Dashboard 摘要与动态托盘开发。
