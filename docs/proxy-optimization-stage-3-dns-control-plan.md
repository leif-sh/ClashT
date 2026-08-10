# clashT 代理优化阶段 3：DNS 控制中心计划

> 文档版本：0.1
>
> 日期：2026-08-10
>
> 上级规划：[`proxy-capability-optimization-master-plan.md`](./proxy-capability-optimization-master-plan.md)
>
> 前序阶段：[`proxy-optimization-stage-2-composite-profiles-plan.md`](./proxy-optimization-stage-2-composite-profiles-plan.md)
>
> 功能依赖：[`proxy-optimization-stage-1-routing-overrides-plan.md`](./proxy-optimization-stage-1-routing-overrides-plan.md)
>
> 后续阶段：[`proxy-optimization-stage-4-encrypted-backup-webdav-plan.md`](./proxy-optimization-stage-4-encrypted-backup-webdav-plan.md)
>
> 既有基础：[`smart-routing-step-3-ruleset-dns-observability-plan.md`](./smart-routing-step-3-ruleset-dns-observability-plan.md)
>
> 状态：待实施

## 1. 目标

把现有按 RoutingPolicy 自动生成的受管 DNS 扩展为用户可理解、可安全调整的 DNS 控制中心。新增设置必须继续由 `RuntimeMaterializer` 统一物化，不能建立第二套 DNS 状态或允许订阅覆盖 TUN 防泄漏基线。

## 2. 当前状态

Smart 分流已经具备固定国内/国外 DNS、Fake-IP、Bootstrap、防递归和出口可观测性。当前缺少用户可配置的服务器组、Fake-IP/IPv6/Hosts/ECS/TTL，以及 DNS 测试和缓存操作 UI。

## 3. 范围与非目标

### 3.1 必须完成

- 在 `NetworkSettings` 中增加版本化 `DnsSettings` 并迁移现有 schema。
- FollowProfile 和 Managed 两种 DNS 来源模式。
- Bootstrap、Direct、Proxy、Final 四类服务器组。
- UDP/TCP DNS、DoH、DoT 地址校验。
- Fake-IP、IPv6、Hosts、ECS、TTL 和固定兼容过滤设置。
- DNS 服务器延迟测试、缓存清理和防泄漏检测入口。
- 四种 RoutingPolicy × 两种 CaptureMode 的明确矩阵。

### 3.2 不实现

- DNS 查询日志、历史、统计域名或云端泄漏报告。
- 关闭 TLS 证书校验、任意证书注入或明文凭据 URL。
- 用户替换 TUN DNS Hijack、安全 Fake-IP 网段或 Controller 配置。
- 任意数量服务器、规则级可编程 DNS 或第三方插件。

## 4. 模型与默认值

```rust
pub struct DnsSettings {
    pub source: DnsSource,
    pub ipv6: bool,
    pub enhanced_mode: DnsEnhancedMode,
    pub ecs: Option<EcsSettings>,
    pub cache_ttl_seconds: Option<u32>,
    pub servers: DnsServerGroups,
    pub hosts: Vec<StaticHostEntry>,
    pub fake_ip_filters: Vec<String>,
}

pub enum DnsSource {
    FollowProfile,
    Managed,
}

pub enum DnsEnhancedMode {
    FakeIp,
    RedirHost,
}
```

默认保持当前行为：新安装为 Managed；从既有网络 schema 迁移时根据 RoutingPolicy/CaptureMode 生成等价默认值，不改变实际 DNS 路径。每组最多 8 个服务器、Hosts 128 条、Fake-IP 自定义过滤 128 条；内置兼容过滤不可删除，只能查看。

服务器模型保存规范化 endpoint 和 enabled，不保存解析结果。DoH 仅允许 `https://`；DoT 使用 `tls://host[:port]`；普通 DNS 使用合法 IP 和可选端口。URL 不允许 userinfo、fragment 或超限 query。

## 5. 实施架构与数据流：RoutingPolicy 与捕获矩阵

| RoutingPolicy | 系统代理 + FollowProfile | 系统代理 + Managed | TUN（任意来源选择） |
| --- | --- | --- | --- |
| Smart | 保留 Profile DNS | 国内 Direct、国外 Proxy | 强制受管 Hijack；用户组作为上游 |
| FollowProfile | 完整保留 Profile DNS | 用户上游按 Profile 规则 | 强制受管基线，路由仍遵循 Profile |
| GlobalProxy | 保留 Profile DNS | 除 Bootstrap 外经 GLOBAL | 强制受管，除 Bootstrap 外经 GLOBAL |
| Direct | 保留 Profile DNS | 所有上游直连 | 强制受管，所有上游直连 |

TUN 下即使选择 FollowProfile，也只继承可安全使用的上游和规则语义；`enable`、Hijack、`respect-rules`、Bootstrap、防递归和 Fake-IP 安全字段仍由 clashT 管理。

## 6. Bootstrap 与防递归

- 代理节点服务器域名只通过 Bootstrap 组解析。
- Bootstrap 首选 IP 地址；域名型 DoH/DoT 必须能由固定 default-nameserver 无递归解析。
- `respect-rules: true` 时必须生成 `proxy-server-nameserver`。
- Direct/Proxy/Final 组为空时使用受审计默认值，不回退系统 DNS 而不提示。
- 配置图分析必须拒绝“Bootstrap 自身需要代理节点 DNS 才能解析”的明显环路。
- 网络切换后复用 mihomo 缓存清理能力，不持久化解析记录。

## 7. 接口与事务

Tauri commands：

- `get_dns_settings`
- `validate_dns_settings`
- `apply_dns_settings`
- `test_dns_server`
- `flush_dns_cache`
- `prepare_dns_leak_test`

`test_dns_server` 接收已保存 server ID 和固定测试域名类别，不接受前端传入任意 URL；返回解析成功、总耗时、地址族和稳定错误，不返回完整响应包。泄漏检测打开固定 allowlist 页面，只标记为参考工具，不把外部网页结论作为应用健康状态。

设置事务复用网络设置写门禁：验证输入 → 写 candidate settings → 物化候选 → `mihomo -t` → reload/restart → 健康检查 → 提交 settings 和 active config。TUN 服务侧重复验证 DNS/TUN 安全字段。

## 8. 前端设计

Routing 页面新增 DNS 分区：

- 顶部显示来源、当前政策、捕获模式和“实际生效来源”。
- 默认只显示模式、IPv6、Fake-IP 和四组服务器摘要。
- 高级区域包含 ECS、TTL、Hosts 和 Fake-IP 自定义过滤。
- 每个服务器显示种类、脱敏 endpoint、启用状态和最近手动测试结果。
- 保存前展示将从 Profile DNS 切换为 Managed 的影响。
- 缓存清理、泄漏检测、测试均使用独立状态，不伪装为配置保存成功。

## 9. 安全、错误与诊断

DNS endpoint 必须进行长度、scheme、host、port、解析目标和重定向验证。测试禁止回环、私网、链路本地和多播目标；固定内置国内公共 DNS IP 由代码 allowlist 管理。

建议错误码：`dns_settings_invalid`、`dns_server_invalid`、`dns_bootstrap_cycle`、`dns_candidate_rejected`、`dns_test_timeout`、`dns_cache_flush_failed`。

诊断包允许记录 source、enhanced mode、IPv6、各组启用数量、设置 revision 和测试错误类别；禁止记录自定义 endpoint、Hosts、ECS 地址、测试域名、查询或响应。

## 10. 测试计划

### 10.1 自动化

- 旧 NetworkSettings 迁移后配置字节与现有行为等价。
- UDP/TCP/DoH/DoT 地址合法、非法、凭据、超长和私网测试。
- 四种 RoutingPolicy × 两种 CaptureMode × 两种来源快照。
- Bootstrap 环路、空组回退、IPv6、Fake-IP、Hosts、ECS 和 TTL 上限测试。
- 普通/TUN candidate 验证、reload、健康失败和回滚测试。
- DNS 测试超时、取消、解析失败和缓存清理错误测试。
- 前端来源切换、服务器编辑、测试、保存、警告和错误状态测试。

### 10.2 Windows 实网验证

- 国内/国外域名、IPv4/IPv6、CDN、QUIC 和代理节点域名 Bootstrap。
- 系统代理和 TUN 下抓包确认 DNS 出口，无回环或明文意外泄漏。
- Wi-Fi/有线切换、断网恢复、睡眠/现代待机和核心强杀。
- 至少两个带不同 DNS 的 Profile 验证 FollowProfile 与 Managed 差异。

## 11. 必跑验证

```powershell
cargo fmt --manifest-path src-tauri/Cargo.toml -- --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets --all-features --target x86_64-pc-windows-msvc -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml --target x86_64-pc-windows-msvc
cargo test --manifest-path src-service/Cargo.toml --target x86_64-pc-windows-msvc
npm run check
npm run release:version
npm run release:test
powershell.exe -NoProfile -ExecutionPolicy Bypass -File scripts/tun/prepare-assets.ps1 -ValidateLockedAssetsOnly
pwsh -NoProfile -File .agents/skills/pre-commit-ci/scripts/verify-ci.ps1
git diff --check
```

## 12. 验收标准

- [ ] 现有用户升级后 DNS 路径不被静默改变。
- [ ] DNS 只有一个持久化事实来源并由 RuntimeMaterializer 物化。
- [ ] 八种政策/捕获组合与来源模式符合矩阵。
- [ ] Bootstrap 无递归，TUN 防泄漏字段不可被用户绕过。
- [ ] 日志、事件和诊断不包含 DNS 查询或自定义敏感值。
- [ ] 自动化与 Windows 实网矩阵通过。

## 13. 风险与应对

| 风险 | 影响 | 应对 |
| --- | --- | --- |
| 用户配置形成递归 | 全部域名不可用 | 配置图验证、固定 Bootstrap |
| Managed 改变旧用户行为 | 升级后断网 | 等价迁移、显式切换确认 |
| DNS 测试被用于 SSRF | 探测本地网络 | 保存 ID、目标过滤、无任意 URL |
| 高级选项过多 | 用户误配置 | 渐进披露、默认预设、实时验证 |
