# 阶段 3：实现与证据索引

> 更新日期：2026-07-16

阶段 3 在阶段 2 的活动 Profile 与核心事务边界上，增加节点目录、运行策略、Windows 系统代理和桌面控制面。各关卡保持独立提交与可复核证据。

| 关卡                       | 证据                               | 提交      |
| -------------------------- | ---------------------------------- | --------- |
| Controller 契约            | `controller-contracts.md`          | `87742be` |
| 运行策略与配置物化         | `runtime-policy.md`                | `759f649` |
| 节点选择与恢复             | `proxy-selection.md`               | `6d1e798` |
| 有界测速                   | `delay-testing.md`                 | `03ef855` |
| Windows 系统代理与 Guard   | `system-proxy-guard.md`            | `a39bec9` |
| 生命周期与状态对账         | `lifecycle-recovery.md`            | `ed6c461` |
| 页面、Dashboard 与动态托盘 | `proxy-ui-tray.md`                 | `54951f1` |
| 首次订阅三步主路径         | `proxy-ui-tray.md`                 | `270b3ae` |
| 安全、稳定性与压力回归     | `security-scan.md`、`stability.md` | `d21a506` |

阶段收口证据由 `security-scan.md`、`stability.md`、`final-build.md`、`summary.md` 与 `completion.md` 汇总。
