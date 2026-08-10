# clashT 代理能力七阶段整体优化规划

> 文档版本：0.1
>
> 日期：2026-08-10
>
> 状态：待实施
>
> 后端规范：[`rust-backend-development-guidelines.md`](./rust-backend-development-guidelines.md)
>
> 前端规范：[`FRONTEND_DESIGN_PROMPT.md`](../design/FRONTEND_DESIGN_PROMPT.md)

## 1. 目标

在不更换 mihomo 核心、不削弱现有安全与恢复能力的前提下，将 clashT 从具备基础代理闭环的 Windows 客户端，升级为支持可维护分流、多来源编排、安全迁移和高级代理工具的成熟客户端。

本规划是七个阶段的唯一上级约束，负责确定跨阶段术语、依赖、配置流水线、安全边界、发布门禁和验收口径。字段级模型、接口和测试由各阶段文档定义。

完成七阶段后，用户应能够：

- 使用图形界面维护自定义规则和策略组，订阅更新后仍稳定生效。
- 将多个订阅组合为一个可更新、可回滚、可观测的运行 Profile。
- 在不破坏现有智能分流语义的前提下管理 DNS。
- 通过加密本地文件或 WebDAV 完整迁移设置和敏感订阅信息。
- 通过剪贴板、文件、深链和单节点 URI 安全导入代理配置。
- 为 TUN 排除目标网段，并让指定 Windows 进程走直连。
- 创建固定两跳代理链，并执行有界、可取消的延迟和下载测速。

## 2. 当前基线与主要差距

### 2.1 已有能力

clashT 已交付：

- 订阅 URL、本地 Mihomo YAML、Base64 节点订阅和多 Profile CRUD。
- 订阅自动更新、失败分类、退避、真实 mihomo 验证和上一可运行配置回滚。
- Smart、FollowProfile、GlobalProxy、Direct 四种 RoutingPolicy。
- 节点选择、单节点/策略组延迟测试、系统代理守卫和 LAN/bypass 设置。
- 普通核心与特权 TUN 核心的生命周期、所有权、崩溃恢复和网络清理。
- 签名路由资产、受管 DNS 分流、规则检测、实时流量、连接、日志和脱敏诊断包。
- 托盘控制、自动更新、中英文和深浅主题。

### 2.2 对比成熟客户端的差距

相较 Karing 和 Clash Verge Rev，当前主要缺少：

1. 独立于订阅正文的结构化覆写和可视化规则/策略组编辑。
2. 多订阅节点的显式组合与统一分流。
3. 用户可管理的 DNS 控制中心。
4. 可跨设备恢复的加密备份与 WebDAV 快照。
5. 深链、剪贴板和单节点 URI 等便捷导入入口。
6. TUN 自定义网段排除和按进程直连。
7. 两跳链式代理及下载测速。

本规划不追求逐项复制竞品，而是基于 clashT 现有 Rust/Tauri/Windows 服务架构实现可验证的最小完整能力。

## 3. 范围与非目标

### 3.1 总体范围

- Windows 10/11 x64、ARM64 保持目标平台，所有系统级行为先在 Windows 收敛。
- 新增状态均使用版本化 schema、原子持久化、明确迁移和损坏恢复。
- 普通模式和 TUN 模式使用同一配置语义，特权服务只承担必须提权的执行。
- 新增前端统一遵循现有桌面控制台视觉语言和可访问性要求。
- 每阶段独立开发、验证、递增一次应用版本并发布，不进行七阶段大爆炸合并。

### 3.2 非目标

- 不支持 JavaScript、插件脚本或任意可执行配置变换。
- 不开放任意 YAML Merge；首版只接受结构化模型。
- 不建立隐式全局节点池，不自动混合所有 Profile。
- 不实现移动端按应用 VPN、云账户、实时协同或配置市场。
- 不切换多代理核心，不开放未经审核的核心在线升级通道。
- 不实现上传测速、无限多跳链或 Provider 动态节点的任意链式改写。
- 不持久化 DNS 查询历史、访问历史或完整连接历史。

## 4. 七阶段顺序与依赖

| 阶段 | 能力 | 依赖 | 独立完成标准 |
| --- | --- | --- | --- |
| 1 | 结构化覆写与规则编辑 | 现有 RuntimeMaterializer | 覆写可验证、激活、回滚 |
| 2 | 组合 Profile | 阶段 1 | 多来源节点可稳定合成 |
| 3 | DNS 控制中心 | 阶段 1、现有 Smart DNS | 用户设置与政策矩阵一致 |
| 4 | 加密备份与 WebDAV | 阶段 1–3 的稳定 schema | 完整导出与事务恢复 |
| 5 | 深链与多入口导入 | 现有 ProfileService | 所有入口经过预览确认 |
| 6 | TUN 网段/进程排除 | 阶段 1、现有 TUN 服务 | 排除语义可恢复、无残留 |
| 7 | 两跳链与高级测速 | 阶段 1–2 | 链路和测速有界且可取消 |

阶段 4 必须在需要备份的持久化 schema 稳定后实施。阶段 5 可以独立开发，但发布顺序保持在阶段 4 之后，避免备份格式在短期内连续迁移。阶段 6、7 不得反向修改阶段 1 已确定的规则优先级。

详细文档：

1. [`proxy-optimization-stage-1-routing-overrides-plan.md`](./proxy-optimization-stage-1-routing-overrides-plan.md)
2. [`proxy-optimization-stage-2-composite-profiles-plan.md`](./proxy-optimization-stage-2-composite-profiles-plan.md)
3. [`proxy-optimization-stage-3-dns-control-plan.md`](./proxy-optimization-stage-3-dns-control-plan.md)
4. [`proxy-optimization-stage-4-encrypted-backup-webdav-plan.md`](./proxy-optimization-stage-4-encrypted-backup-webdav-plan.md)
5. [`proxy-optimization-stage-5-import-and-deep-link-plan.md`](./proxy-optimization-stage-5-import-and-deep-link-plan.md)
6. [`proxy-optimization-stage-6-tun-exclusions-plan.md`](./proxy-optimization-stage-6-tun-exclusions-plan.md)
7. [`proxy-optimization-stage-7-chain-and-speed-test-plan.md`](./proxy-optimization-stage-7-chain-and-speed-test-plan.md)

## 5. 统一配置架构

### 5.1 配置流水线

```text
订阅 / 本地文件
        ↓ 下载、规范化、来源级验证
普通 Profile / 组合 Profile
        ↓ 节点与 Provider 合成、稳定命名
结构化策略组 / 用户规则 / DNS / 链式代理
        ↓ RuntimeMaterializer
安全监听字段 / RoutingPolicy / TUN 捕获策略
        ↓ mihomo -t
candidate runtime config
        ↓ reload 或 restart + health check
runtime/active.yaml 原子提交
```

每一层只能修改自己拥有的字段。任何订阅、备份或用户设置都不能覆盖 Controller 地址、Secret、受管端口、TUN 所有权和服务认证字段。

### 5.2 固定规则优先级

所有阶段共享以下顺序：

1. 系统代理 bypass 转换的直连规则。
2. 阶段 6 的进程直连规则。
3. 阶段 1 的用户结构化规则。
4. 活动普通 Profile 的显式规则；组合 Profile 不继承成员规则。
5. Smart 的受管局域网、中国域名和中国 IP 规则。
6. 由 RoutingPolicy 决定的唯一终结规则。

`FollowProfile` 必须要求普通 Profile 提供合法终结语义；组合 Profile 必须由结构化规则或 RoutingPolicy 生成终结规则。任何阶段不得在终结规则之后追加有效规则。

### 5.3 状态与事务

- 持久化文件包含 `schema_version`，未知版本失败关闭，不静默重置。
- 单文件使用同目录临时文件、flush、原子替换；损坏源保留 `.corrupt` 证据。
- 多文件操作使用 journal 和可重入阶段，启动时完成回滚或收敛到显式恢复状态。
- 配置变更先写 candidate，不先改公开 active 状态。
- 核心运行时：验证 → reload/restart → 健康检查 → 提交；失败恢复旧配置和旧设置。
- 核心停止时：验证并提交磁盘状态，下一次启动仍重新物化和验证。
- TUN 运行时由桌面端发起认证请求，服务侧重复验证，回滚失败进入 `RecoveryRequired`。

## 6. 组件职责

| 组件 | 新增职责 | 禁止职责 |
| --- | --- | --- |
| React 前端 | 编辑 DTO、预览、确认、展示真实状态 | 读取私有 YAML、密码或订阅正文 |
| Tauri commands | 输入边界、状态获取、调用服务、稳定错误映射 | 持有领域事务或执行任意文件操作 |
| Profile 领域 | 来源、组合、导入、更新及最后可运行版本 | 修改 Windows 系统状态 |
| Routing/Runtime 领域 | 覆写、DNS、链路、规则优先级和配置物化 | 绕过 mihomo 验证或安全覆盖 |
| Core adapter | Controller API、测试、reload、健康检查 | 接收前端提供的 Controller 地址 |
| TUN orchestrator | 普通侧事务、服务同步与恢复协调 | 直接执行需要 LocalSystem 的操作 |
| `src-service` | 特权核心、路由对象、受保护配置和确定性清理 | UI、WebDAV、备份或订阅业务 |
| `tun-protocol` | 只有实际需要的新认证 IPC 契约 | 任一端私有模型或文件路径 |

## 7. 前端信息架构

- 新增一个一级 `Routing` 工作区，承载策略摘要、结构化规则、自定义策略组、DNS 和 TUN 排除入口。
- `Profiles` 保持来源管理中心，增加组合 Profile、导入预览和来源健康状态。
- `Settings` 增加备份/WebDAV、协议关联和全局安全选项，不放置规则编辑器。
- `Proxies` 增加链路配置、当前出口测速和来源筛选，不复制 Profile 编辑能力。
- `Connections` 继续作为真实路由结果观察入口，显示链路与规则命中，但不承担配置修改。

页面必须覆盖 loading、empty、error、disabled、saving、validating、rollback、degraded 和 recovery-required 状态；不使用虚构指标，不只靠颜色表达状态。

## 8. 公共契约与错误原则

- DTO 与事件字段使用 `snake_case`，新增枚举拒绝未知值。
- command 返回稳定错误码，不返回路径、URL、密码、节点凭据、YAML 原文或外部响应正文。
- 长任务使用 job ID、进度事件、取消信号和有界生命周期。
- 配置变更事件仅在事务提交后发出；回滚事件携带稳定原因和最终状态。
- 所有列表、字符串、压缩包、HTTP 响应、规则、CIDR、URI 和重定向均有明确上限。
- 诊断包只加入 schema、数量、状态、版本和稳定错误；不加入规则值、DNS 查询、订阅 URL、WebDAV 地址中的凭据或备份密文。

建议统一事件命名空间：

- `routing://overrides-changed`
- `profile://composite-changed`
- `network://dns-settings-changed`
- `backup://job-progress`
- `import://preview-invalidated`
- `tun://exclusions-changed`
- `proxy://chain-changed`
- `proxy://speed-test-progress`

## 9. 安全与隐私

- WebDAV 和测速仅允许 HTTPS；订阅导入保持现有 HTTP/HTTPS 兼容边界，并在使用 HTTP 时明确警告。所有远程访问都限制重定向、响应大小和总超时。
- SSRF 防护在解析后和每次重定向后执行。测速一律拒绝回环、私网、链路本地、未指定和多播目标；用户显式配置的私有 WebDAV 是隔离的例外，订阅继续复用现有安全策略。
- 备份加密密码只存在于当前调用内存，尽快清零，不进入持久化或前端全局状态。
- WebDAV Secret 使用 Windows Credential Manager；普通设置只保存凭据引用。
- 深链、剪贴板和备份恢复都必须先预览、再确认，不自动激活或启动代理。
- 进程路径只用于本地匹配，DTO 和诊断输出默认只展示进程名或脱敏摘要。

## 10. 统一验证与发布门禁

每阶段至少执行：

1. 领域单元测试、repository 故障注入和 DTO/Serde 契约测试。
2. 真实固定 mihomo 的配置测试及相关 Controller 集成测试。
3. 受影响 Rust crate 的 fmt、Clippy `-D warnings` 和测试。
4. 前端 ESLint、Vitest、TypeScript 和生产构建。
5. 版本契约、锁定 TUN 资产验证及完整本地 CI 等价门禁。
6. 对应 Windows 实网、网络切换、睡眠、强杀和恢复矩阵。
7. 敏感信息扫描、`git diff --check` 和仅暂存本阶段文件。

每个完成并验证的阶段作为一个功能需求只递增一次 `MAJOR.MINOR.PATCH-N`。涉及 `src-service` 时必须重建并审核服务二进制，同步应用/服务版本、大小和 SHA-256。自动化通过不替代阶段文档指定的 Windows 人工门禁。

## 11. 总体验收标准

- [ ] 七阶段均有独立实现证据、自动化结果和 Windows 人工验证记录。
- [ ] 普通 Profile 的既有行为和升级迁移保持兼容。
- [ ] 所有新状态可从中断、损坏和核心失败中恢复，不能伪装成功。
- [ ] 普通核心与 TUN 核心对同一配置语义产生一致结果。
- [ ] 订阅更新不会覆盖结构化规则、DNS、组合或链路定义。
- [ ] 备份、深链和测速不会泄漏凭据或访问本机敏感网络目标。
- [ ] UI 能解释来源、捕获方式、路由决策、DNS 来源、链路和降级状态。
- [ ] 日志、事件、错误和诊断包均通过敏感信息扫描。

## 12. 总体风险

| 风险 | 影响 | 统一应对 |
| --- | --- | --- |
| 多层配置优先级漂移 | 同一设置产生不同路由 | 固定流水线与快照矩阵 |
| 多文件事务中断 | Profile 与运行配置不一致 | journal、幂等恢复、最后提交公开状态 |
| TUN 服务信任用户文件 | LocalSystem 边界被突破 | 认证 IPC、服务侧重复验证、禁止路径输入 |
| 备份或导入泄密 | 凭据外泄 | 客户端加密、脱敏 DTO、白名单诊断 |
| 新功能造成后台资源增长 | 长时间运行退化 | 上限、取消、TTL、单任务所有者和压力测试 |
| UI 功能堆叠 | 桌面操作复杂 | 一个 Routing 工作区、渐进披露、明确状态 |
