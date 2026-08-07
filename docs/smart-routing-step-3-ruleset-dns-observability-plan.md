# clashT 智能分流步骤 3：规则更新、DNS 分流与出口可观测性计划

> 文档版本：0.1
>
> 日期：2026-08-06
>
> 前置步骤：`docs/smart-routing-step-1-cn-direct-plan.md`、`docs/smart-routing-step-2-policy-model-plan.md`
>
> 前端规范：`design/FRONTEND_DESIGN_PROMPT.md`
>
> 状态：已实现（自动化验证完成，Windows 实网人工矩阵待发布候选执行）

## 1. 目标

在稳定的智能分流策略之上，补齐长期可维护的规则数据供应链、与路由策略一致的 DNS 解析，以及可验证“哪些流量直连、哪些流量经过代理”的运行时观测能力。

完成后用户能够：

- 在离线种子规则可用的前提下安全更新地理数据，并在更新失败时自动回滚。
- 让国内域名优先使用国内 DNS，代理目标使用代理侧可信 DNS，减少延迟与污染风险。
- 在连接页面看到命中的规则、规则载荷与最终出口。
- 在 Dashboard 看到直连、代理、拦截/失败、未知四类流量，而不是只看到无法解释的总流量。
- 使用域名规则检测器预判目标在当前策略下的出口。

## 2. 范围与非目标

### 2.1 本步骤必须完成

- 签名、版本化、可回滚的 GeoSite/MMDB 规则资产更新。
- 普通核心与 TUN 服务核心的资产一致性和原子激活。
- 按 RoutingPolicy 生成 DNS 配置与 `nameserver-policy`。
- 连接 DTO 增加规则载荷与规范化出口分类。
- 会话内按出口累计上传、下载与实时速率。
- Dashboard 摘要、连接筛选/标签和域名规则检测器。
- 诊断包增加脱敏规则版本、DNS 策略与分类计数。

### 2.2 本步骤不实现

- 任意第三方脚本执行或可编程路由 DSL。
- 用户上传未签名规则给 LocalSystem 服务。
- 代理供应商账单级流量核算。
- DNS 查询内容、完整浏览历史或目标域名持久化。
- 云端遥测、跨用户汇总或后台上传连接记录。
- 通过地理 IP 路由排除让中国流量绕过 TUN。
- 广告规则商店或无限数量的第三方规则源。

## 3. 规则资产供应链

### 3.1 Bundle 格式

步骤 1 的固定种子升级为版本化 bundle：

```text
routing-bundle/
  manifest.json
  manifest.sig
  GeoSite.dat
  Country.mmdb
  LICENSES/
    geosite.txt
    country-mmdb.txt
```

Manifest 至少包含：

```json
{
  "schemaVersion": 1,
  "bundleVersion": "2026.08.01",
  "createdAt": "2026-08-01T00:00:00Z",
  "minimumMihomoVersion": "1.19.27",
  "files": {
    "GeoSite.dat": { "size": 0, "sha256": "..." },
    "Country.mmdb": { "size": 0, "sha256": "..." }
  },
  "sources": []
}
```

要求：

- Manifest 使用 clashT 发布密钥离线签名，应用内只嵌入公钥。
- `bundleVersion` 必须单调递增；除显式恢复操作外拒绝降级。
- 每个文件同时校验允许名称、大小上限和 SHA-256。
- 解包拒绝绝对路径、`..`、链接/reparse point、重复文件名和额外可执行文件。
- 许可证与来源元数据随 bundle 和发布 SBOM 保存。

### 3.2 下载与调度

- 新安装始终带可用种子 bundle，更新不是联网前提。
- 默认每 7 天检查一次；应用启动后延迟执行，不阻塞核心启动。
- 用户可手动“检查规则更新”，但不能输入任意 URL。
- 只访问发布配置中的 HTTPS allowlist；限制重定向次数、响应体大小和总超时。
- 下载路由复用订阅更新的安全直连/代理重试机制，但日志只记录来源标签、版本和稳定错误。
- 更新检查、下载、验证和提交分别持久化状态，崩溃后清理 candidate，不破坏 active。
- 更新与应用安装、Profile 切换、TUN 切换共用写门禁，避免同时替换运行资产。

### 3.3 原子激活与回滚

```text
download candidate
      ↓
签名、schema、版本、大小、hash 校验
      ↓
用当前四种 RoutingPolicy fixture 执行 mihomo -t
      ↓
写 candidate 目录并 flush
      ↓
active → previous，candidate → active
      ↓
重新物化配置并 reload/restart
      ↓
健康检查成功后提交；失败恢复 previous
```

- 本地核心从用户数据区只读取已验证的 active bundle。
- TUN 服务不得直接读取用户可写 active bundle。共享协议升级后新增固定语义命令 `InstallRoutingBundle`，只接受有界 bundle bytes、版本、hash 和签名，不接受路径或 URL。
- 服务在 ProgramData 临时目录重复执行完整验证，再原子提交到受保护的 active/previous 目录。
- 应用与服务上报各自 active bundle version；TUN 启动前必须一致，否则先同步或返回 `routing_assets_version_mismatch`。
- 协议字段发生不兼容变化时提升协议版本，并保持安装器保证客户端/服务同版本的既有约束。

## 4. DNS 策略

### 4.1 通用安全基线

TUN 下继续使用：

```yaml
dns:
  enable: true
  ipv6: false
  prefer-h3: false
  use-hosts: true
  use-system-hosts: true
  respect-rules: true
  enhanced-mode: fake-ip
  fake-ip-range: 198.18.0.1/16
  default-nameserver:
    - 223.5.5.5
    - 119.29.29.29
  proxy-server-nameserver:
    - https://dns.alidns.com/dns-query
    - https://doh.pub/dns-query
```

约束：

- `respect-rules: true` 时必须配置 `proxy-server-nameserver`，避免解析代理节点域名时形成规则递归。
- `prefer-h3` 保持关闭，除非后续独立验证证明启动和网络切换稳定。
- DNS 上游证书校验不得关闭。
- DNS bootstrap 使用 IP 或可无递归解析的固定入口。
- 不在日志或诊断包中保存查询域名。

### 4.2 Smart

```yaml
dns:
  nameserver-policy:
    "geosite:cn":
      - https://dns.alidns.com/dns-query
      - https://doh.pub/dns-query
  direct-nameserver:
    - https://dns.alidns.com/dns-query
    - https://doh.pub/dns-query
  direct-nameserver-follow-policy: true
  nameserver:
    - https://1.1.1.1/dns-query
    - https://8.8.8.8/dns-query
```

- 中国域名优先由国内 DNS 直连解析。
- 其他域名的可信 DNS 请求遵循规则并通过代理出口。
- 域名规则先于 GEOIP 决策，减少“先用境外 DNS 解析国内 CDN”的额外延迟。

### 4.3 FollowProfile

- 系统代理捕获下继续保留订阅 DNS，除非用户显式开启“由 clashT 管理 DNS”。
- TUN 下仍必须由 clashT 管理 DNS 劫持和防泄漏基线，但 `respect-rules` 使用订阅规则决定出口。
- 不用 Smart 的 `geosite:cn` policy 强行改变订阅分流语义。
- UI 明确区分“订阅 DNS”和“clashT 受管 TUN DNS”。

### 4.4 GlobalProxy 与 Direct

- `global_proxy`：除代理节点 bootstrap 外，DNS 上游连接使用全局代理。
- `direct`：DNS 上游全部直连，不为查询建立代理连接。
- 两者仍保留 Fake-IP、hosts 和局域网兼容过滤，捕获方式关闭 TUN 时不覆写订阅 DNS。

### 4.5 Fake-IP 兼容列表

维护小型、审计过的内置过滤列表，仅覆盖明确需要真实 IP 的类别：

- `.lan`、本地域名与单标签主机名。
- Windows 网络连通性检测。
- mDNS/LLMNR 相关后缀。
- NTP、局域网发现和已验证会被 Fake-IP 破坏的系统服务。

不得把大型域名列表塞入 fake-ip-filter 代替路由规则。

## 5. 出口可观测性

### 5.1 规范化出口分类

在 `src-tauri/src/monitoring/model.rs` 增加：

```rust
#[serde(rename_all = "snake_case")]
pub enum RouteDecision {
    Direct,
    Proxy,
    Reject,
    Unknown,
}

pub struct ConnectionSummaryDto {
    // existing fields
    pub rule_payload: Option<String>,
    pub route_decision: RouteDecision,
    pub outbound: Option<String>,
}
```

分类规则集中在一个纯函数中：

- chain 最终出口为 `DIRECT` → `Direct`。
- 最终出口为 `REJECT`、`REJECT-DROP` 等明确拒绝类型 → `Reject`。
- chain 存在且最终出口为代理或代理组 → `Proxy`。
- 缺少 chain、遇到未知核心值或数据被截断 → `Unknown`，不得猜成 Direct。

保留 Mihomo 的原始 `rule`、有界 `rulePayload` 和有界 `chains` 用于解释，但 UI 使用规范化字段筛选和着色。

### 5.2 分类流量累计

现有总流量 websocket 只能提供全局速率和总量，不能可靠判断出口。新增会话内 accumulator，基于连接快照的每连接累计字节差值计算：

```rust
pub struct RouteTrafficDto {
    pub session_id: Uuid,
    pub observed_at: DateTime<Utc>,
    pub direct: TrafficBucketDto,
    pub proxy: TrafficBucketDto,
    pub reject: TrafficBucketDto,
    pub unknown: TrafficBucketDto,
}

pub struct TrafficBucketDto {
    pub upload_bytes_per_second: u64,
    pub download_bytes_per_second: u64,
    pub upload_total_bytes: u64,
    pub download_total_bytes: u64,
    pub active_connections: u32,
}
```

实现约束：

- 以 `(session_id, connection_id)` 保存上一次计数，只累加非负 delta。
- 连接计数回退、ID 重用或 session 变化时重置该连接基线，不能产生整数下溢或巨额尖峰。
- 状态表有上限和过期时间，连接关闭后保留一个短有界窗口处理最后快照。
- 分类变化时，新增 delta 计入最新可信分类；无法确定时计入 Unknown。
- 不持久化单连接历史，应用重启后开始新 session。
- UI 文案明确“节点流量估算不等同于供应商账单”，因为协议开销、重传和服务端统计口径可能不同。

### 5.3 域名规则检测器

在 Network Policy 面板增加小型“规则检测”工具：

- 输入只接受域名或 IP，不接受 URL 路径、任意 YAML 或脚本。
- 后端使用当前已物化配置和 Mihomo rule API/受控匹配能力返回预测的规则、payload 和 route decision。
- 检测结果明确标注“预测”；进程、端口、解析结果和运行时网络条件可能使实际连接不同。
- 输入长度、字符集和请求频率有界，不写日志正文。
- 无活动 Profile、核心不可用或规则资产不一致时显示明确空/错误状态。

## 6. 前端体验

### 6.1 Dashboard

在现有流量区域增加一个紧凑分项，不新建营销式大图：

- 当前代理速率：蓝色。
- 当前直连速率：紫色或中性冷色，避免使用成功色表达普通数据。
- 未知：低对比灰蓝；只有真实错误使用红色。
- tooltip 显示上传、下载、活动连接数和统计口径说明。
- 数据不可用时显示明确空状态，不补零伪装成实时数据。

### 6.2 Connections

- 每行显示 `DIRECT`、`PROXY`、`REJECT` 或 `UNKNOWN` 文本标签。
- 增加出口筛选和规则详情；保留现有域名、目标、进程和关闭连接能力。
- 规则详情显示 `rule`、`rulePayload`、outbound 和 chain，但全部使用已有长度上限。
- 状态不能只靠颜色区分，标签必须有文本。

### 6.3 Settings

- 显示 active 规则版本、更新时间、下次检查时间和更新状态。
- 提供“检查更新”和“恢复随包版本”；恢复操作需要确认并走同一原子验证流程。
- DNS 区域只显示当前 policy 的摘要和高级开关，不默认暴露所有 Mihomo 字段。
- FollowProfile 下准确显示 DNS 来源。

所有新增界面遵循 `design/FRONTEND_DESIGN_PROMPT.md`：复用现有深海军蓝表面、冷蓝描边、10–16px 圆角、紧凑桌面密度和 150–220ms 状态过渡；覆盖 hover、focus-visible、loading、empty、error、disabled、窄窗口、200% 缩放和 reduced motion。

## 7. 诊断、隐私与安全

诊断包允许新增：

- routing bundle schema/version、文件哈希前 12 位、active/previous 状态。
- RoutingPolicy、capture mode、effective core mode。
- DNS policy 名称和受管/订阅来源，不包含查询域名。
- Direct/Proxy/Reject/Unknown 的累计计数与字节汇总。
- 规则更新稳定错误码、尝试时间和回滚结果。

诊断包禁止包含：

- 原始规则文件、完整连接列表、DNS 查询历史。
- 订阅 URL、节点凭据、Controller/IPC Secret。
- 用户输入的规则检测域名。
- ProgramData 原始账本、签名私钥或完整本机路径。

## 8. 预计模块与文件

```text
src-tauri/src/
  routing/
    mod.rs
    model.rs
    repository.rs
    updater.rs
    verifier.rs
  runtime/materializer.rs
  monitoring/model.rs
  monitoring/supervisor.rs
  commands/network.rs
  commands/monitoring.rs
  diagnostics/mod.rs
  paths/mod.rs
  error.rs

crates/tun-protocol/src/lib.rs
src-service/src/
  protocol.rs
  provision.rs
  runtime.rs

src/shared/api/
  network.ts
  monitoring.ts

src/features/
  network/NetworkSettingsPanel.tsx
  monitoring/ConnectionsPanel.tsx
  monitoring/TrafficPanel.tsx
  dashboard/RuntimeSummary.tsx

scripts/routing/
scripts/release/
docs/validation/smart-routing-step-3/
```

目录可按现有模块规模微调，但资产验证、运行时物化、监控累计和 UI 展示不得合并成一个无边界模块。

## 9. 测试计划

### 9.1 Bundle 安全

- 正确签名、hash、大小、版本与许可证清单通过。
- 错误签名、未知 key、降级、路径穿越、额外 EXE、重复文件和超限压缩包被拒绝。
- candidate 提交、reload 和服务同步各失败点恢复 previous。
- Local 与 Service active version 不一致时阻止 TUN 启动。
- 断网时继续使用种子或 active bundle。

### 9.2 DNS 配置

- 四种 RoutingPolicy × 两种 CaptureMode 的 DNS 快照测试。
- Smart 的 CN domain 命中国内 DNS，国外域名 DNS 连接走代理。
- 代理节点域名通过 bootstrap 解析，无规则递归。
- GlobalProxy、Direct 和 FollowProfile 符合各自来源与出口语义。
- DNS 上游失败、网络切换和睡眠恢复执行有界恢复，不无限重试。
- 使用 DNS 泄漏检测和抓包验证实际出口；测试材料只保存脱敏结论。

### 9.3 分类与累计

- DIRECT、代理 chain、REJECT、空 chain、未知值正确分类。
- 字节增加、计数回退、连接消失、ID 重用、session 切换和截断快照正确处理。
- 2,000 个连接上限下内存有界，worker 不阻塞 websocket 接收。
- 分类桶之和不超过可解释的连接字节累计；差额进入 Unknown，不强行对齐总流量。

### 9.4 前端

- Dashboard、Connections、Settings 的 live/loading/empty/error/reconnecting 状态。
- 筛选、规则详情、手动更新、恢复 bundle 和域名检测键盘可操作。
- 中英文、窄窗口、200% 缩放、浅色兼容和 reduced motion。
- 无数据时不显示伪造统计；Unknown 不错误显示为 Direct。

### 9.5 Windows 人工矩阵

- 国内/国外域名与 IP、CDN、TCP、UDP、QUIC。
- Wi-Fi/有线切换、断网重连、睡眠、现代待机。
- Local 与 Service core 分别验证 DNS 和 bundle 版本。
- 更新下载中退出、服务强杀、应用强杀、更新回滚。
- 使用至少两种订阅验证 Smart 与 FollowProfile 的差异。

## 10. 性能预算

- 路由资产检查不阻塞首屏或核心启动。
- bundle 校验在后台线程完成，单文件读取有大小上限。
- 连接分类为 O(连接数)，每个快照最多处理现有 `MAX_CONNECTIONS`。
- accumulator 状态不超过连接上限加短期 tombstone 上限。
- Dashboard 更新频率沿用现有监控节奏，不为图表创建第二条 Controller websocket。
- 域名检测单用户串行、短超时并限频。

## 11. 必跑验证

```powershell
cargo fmt --manifest-path crates/tun-protocol/Cargo.toml -- --check
cargo clippy --manifest-path crates/tun-protocol/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path crates/tun-protocol/Cargo.toml

cargo fmt --manifest-path src-service/Cargo.toml -- --check
cargo clippy --manifest-path src-service/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path src-service/Cargo.toml

cargo fmt --manifest-path src-tauri/Cargo.toml -- --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml
cargo test --manifest-path src-tauri/Cargo.toml --test mihomo_sidecar

npm run check
npm run release:test
npm run tauri build
git diff --check
```

## 12. 验收标准

- [ ] 新安装断网可用，在线更新经过签名、hash、版本和大小验证。
- [ ] 更新失败或核心 reload 失败会恢复 previous bundle。
- [ ] Local 与 Service 使用相同 bundle 版本，特权服务不信任用户可写路径。
- [ ] Smart 国内 DNS 直连、国外 DNS 遵循代理策略，节点 bootstrap 无递归。
- [ ] FollowProfile、GlobalProxy、Direct 的 DNS 行为与产品语义一致。
- [ ] 每个连接展示实际规则和规范化出口，未知状态不会猜测。
- [ ] Dashboard 可区分直连与代理流量，并明确不是供应商账单口径。
- [ ] 诊断材料不包含域名历史、原始规则、订阅 URL 或 Secret。
- [ ] 自动化、性能检查与 Windows 人工矩阵通过，证据进入 `docs/validation/smart-routing-step-3/`。

## 13. 风险与应对

| 风险                        | 影响               | 应对                                            |
| --------------------------- | ------------------ | ----------------------------------------------- |
| 规则源或签名链被攻击        | 流量被恶意改道     | 固定 allowlist、离线签名、内置公钥、hash 和回滚 |
| Local/Service bundle 不一致 | 同一策略行为不同   | 启动前版本握手，不一致时阻止 TUN                |
| DNS policy 递归             | 节点无法解析或断网 | 独立 bootstrap、真实网络测试、有限恢复          |
| 分类流量与供应商账单不一致  | 用户误解用量       | 标注估算边界，不宣称账单精度                    |
| 空 chain 被当作 Direct      | 低估代理流量       | 缺少证据一律归 Unknown                          |
| 连接快照累计内存增长        | 长时间运行退化     | 上限、TTL、session 重置和压力测试               |

## 14. 参考资料

- Mihomo DNS：`https://wiki.metacubex.one/en/config/dns/`
- Mihomo Rule Providers：`https://wiki.metacubex.one/en/config/rule-providers/`
- Mihomo 路由规则：`https://wiki.metacubex.one/en/config/rules/`
- Karing 分流：`https://karing.app/en/tutorial/diversion`
- Clash Verge Rev Bypass：`https://www.clashverge.dev/guide/bypass.html`
