# 阶段 4：客户端日志与恢复历史

> 验收日期：2026-07-16
> 结论：通过

- `client.log` 只接受代码固定的 level/component/event/outcome 与整数状态，序列化为单行 JSON；调用点不能传入任意用户正文、URL 或路径。
- `client.log` 单文件 5 MiB、保留 3 个备份；`mihomo.log` 保留原有 5 MiB 当前文件与 1 个备份，且不进入默认诊断包。
- 异常退出先写入一条 pending 恢复记录，后续在同一记录更新为 recovered、blocked 或 exhausted；最多保留 50 条。
- 损坏历史会改名备份并恢复为空，不阻断核心启动；监控流在异常退出时立即进入 unavailable，恢复后按现有消费者重新订阅。

证据：多轮日志轮转、50 条历史上限、损坏历史备份和既有核心恢复回归测试。
