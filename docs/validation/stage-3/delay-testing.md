# 阶段 3 有界测速验证

验证日期：2026-07-16

## 范围

- 单节点、策略组和全部节点测速 Commands。
- 任务 ID、Profile ID、节点去重、离散进度和完成事件。
- 同 Profile 单一批量任务、显式取消和生命周期自动取消。
- 单任务及重叠任务的全局并发硬上限。
- 任务完成、取消和被替代后的注册表清理。

## 实现结论

- `test_proxy_delay` 执行单节点测速；`start_delay_test` 的 `group` 为空时测速全部节点，有值时只测速指定策略组。
- 多个策略组引用同名节点时使用名称去重，每个任务只发起一次请求。
- 测速地址和 5 秒超时由 Rust 固定，前端不能传入 URL、Controller 地址或任意超时。
- 每个 Profile 同时只有一个当前批量任务；新任务先取消旧任务，再注册新的 UUID 任务。
- 所有单项和批量请求共享同一个并发闸门。旧任务已发出的请求自然结束并与新任务重叠时，全局实际测速请求仍不超过 8。
- 取消令牌在取出新目标和等待并发许可时都被检查；取消后不再启动新请求。
- 进度 Event 只包含 job/profile ID、节点名、离散状态、延迟、稳定错误码和计数；不包含节点地址或 Controller 正文。
- Profile 切换/删除、模式或 LAN 热加载、核心停止/重启、核心异常和定时活动配置更新都会取消受影响任务。
- 完成或取消后移除任务记录；旧任务结束不会移除同 Profile 的新任务。

## 自动化证据

执行：

```powershell
cargo test --manifest-path src-tauri/Cargo.toml
```

结果：104 项库测试、3 项 Sidecar 集成测试和 1 项 Profile 热加载集成测试全部通过。新增压力与边界覆盖包括：

- 100 个目标的单任务最大并发不超过 8。
- 两个重叠任务共享全局闸门，总并发不超过 8。
- 取消后已启动请求自然收尾，但 100 个目标不会继续全部启动。
- 新任务取消同 Profile 旧任务；旧任务和新任务依次完成后注册表归零。
- 正常延迟、超时和失败只输出离散状态及稳定错误码。
- 固定 mihomo Adapter 契约继续验证固定测速 URL、超时参数和 Controller 路径编码。

执行：

```powershell
cargo fmt --manifest-path src-tauri/Cargo.toml -- --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
```

结果：通过，未产生格式或 Clippy 警告。

前端 `npm run check` 仍被未修改的 `src/shared/api/core.ts` 与 `src/shared/api/profiles.ts` 既有 Prettier 差异阻断，本关卡没有修改前端文件。

## 关卡结论

关卡四通过，可以进入 Windows 系统代理后端与 Proxy Guard 开发。
