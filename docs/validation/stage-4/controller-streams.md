# 阶段 4：Controller 监控契约

> 验收日期：2026-07-16
> 结论：通过

- Rust 只构造固定 `/traffic`、`/connections`、`/logs?level=` WebSocket 和 `/connections` REST 路径，前端不能传入 URL、Header 或 Secret。
- Controller 配置继续要求回环地址与受管 Secret；WebSocket 使用 Bearer 鉴权，二进制帧、无效 JSON 和超过 2 MiB 的消息失败关闭。
- 固定 mihomo `v1.19.27` 集成测试实际建立 `/connections` WebSocket，并覆盖空闲时 `connections: null` 的真实契约。
- Controller 错误正文不跨越 `CommandError` 边界，连接 ID 经过长度、控制字符、当前会话与当前快照校验。

证据：`core::adapter::tests::fixed_mihomo_matches_proxy_mode_and_selection_contracts`、`monitoring_websocket_paths_are_fixed`、完整 `cargo test`。
