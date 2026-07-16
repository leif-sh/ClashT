# 阶段 4：流量与 MonitoringSupervisor

> 验收日期：2026-07-16
> 结论：通过

- 每类流只维护一个 Worker；页面通过 Rust 生成的 consumer ID 引用计数，卸载后释放消费者。
- 流量保留最近 600 个真实采样；累计值优先来自当前连接快照，使用 `u64` 饱和加法。
- 重连、核心重启、异常恢复和 Profile 切换会建立新 session；前端按时间、session 与 sequence 丢弃迟到数据。
- WebSocket 使用 1 至 30 秒有界指数退避；500 ms 读超时只用于响应取消与刷新日志批次，不把安静连接误判为断开。

证据：`simulated_hour_and_high_load_buffers_remain_bounded` 模拟 3,600 个一秒采样后缓冲稳定为 600 项。
