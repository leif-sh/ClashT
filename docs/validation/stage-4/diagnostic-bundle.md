# 阶段 4：脱敏诊断包

> 验收日期：2026-07-16
> 结论：通过

固定允许清单只有：

- `environment.json`
- `runtime-status.json`
- `recovery-history.json`
- `client-log-tail.ndjson`
- `manifest.json`

导出在后台执行，限制 5 MiB 解压总量，逐项写入 SHA-256、使用隔离 `.part` 文件、写入前扫描、ZIP 读回复扫并最终原子改名。目标已存在、目录无效、敏感模式、大小超限或取消时拒绝生成完整包并清理临时文件。

默认明确排除订阅 URL、Profile YAML、节点凭据、Controller Secret、连接目标、系统代理原值和 mihomo 原始日志。

证据：固定清单精确匹配、敏感内容拒绝、目标覆盖拒绝和取消无残留测试。
