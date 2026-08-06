# 智能分流步骤 2 实现记录

日期：2026-08-06

## 已实现

- NetworkSettings schema 升级至 v2，新增 `RoutingPolicy`，新安装默认 `smart`。
- v1 的 `rule/global/direct` 通过显式 DTO 分别迁移为 `follow_profile/global_proxy/direct`，解析失败时不覆盖源文件。
- CaptureMode 与 RoutingPolicy 解耦；TUN 不再覆盖 Mihomo mode。
- Smart 在系统代理与 TUN 下使用同一套 CN 直连基线，并以 `MATCH,GLOBAL` 兜底。
- FollowProfile 保留 Profile 规则顺序和终结语义；无规则配置拒绝激活。
- 固定 Geo 数据在 Smart 候选配置生成前校验并原子预置到 runtime，关闭在线 Geo 更新。
- 策略命令采用候选生成、真实 Mihomo 校验、热加载/回滚、最后持久化的事务顺序。
- 设置页、快捷控制、托盘和 Dashboard 统一显示四种路由策略；捕获状态与路由状态分开展示。
- 诊断包新增脱敏的 `network/status.json`，仅包含 schema、策略、有效 core mode 与捕获方式。

## 兼容性说明

- 前端只保留 `set_routing_policy` 写入口，`effective_core_mode` 只读。
- 当前 Profile 没有代理节点或 provider 时，后端拒绝 `global_proxy`，前端同步禁用并解释原因。
- 与本需求无关的工作区修改未纳入实现或提交。
