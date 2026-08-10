# clashT 代理优化阶段 7：两跳链式代理与高级测速计划

> 文档版本：0.1
>
> 日期：2026-08-10
>
> 上级规划：[`proxy-capability-optimization-master-plan.md`](./proxy-capability-optimization-master-plan.md)
>
> 前序阶段：[`proxy-optimization-stage-6-tun-exclusions-plan.md`](./proxy-optimization-stage-6-tun-exclusions-plan.md)
>
> 功能依赖：[`proxy-optimization-stage-1-routing-overrides-plan.md`](./proxy-optimization-stage-1-routing-overrides-plan.md)、[`proxy-optimization-stage-2-composite-profiles-plan.md`](./proxy-optimization-stage-2-composite-profiles-plan.md)
>
> 后续阶段：无（本轮最终阶段）
>
> 状态：待实施

## 1. 目标

提供可解释、可验证的固定两跳代理链，以及不会主动上传用户数据的延迟和下载测速。链式代理使用当前 mihomo 推荐的 `dialer-proxy`，不依赖已废弃 Relay 策略组；测速必须有 HTTPS/SSRF 防护、流量上限、取消和选择不变性。

## 2. 当前状态、术语与行为

当前代理页支持节点选择和单节点/策略组延迟测试，连接页能够展示 mihomo 上报的 chain；运行配置尚未持久化链路定义，也没有下载吞吐测试。现有能力继续作为本阶段的数据源和回归基线。

- **前置节点（dialer）**：本机首先连接的中转节点，负责建立到出口节点服务器的连接。
- **出口节点（exit）**：最终访问目标网站的代理节点，目标网站看到的是它的公网出口。
- **两跳链**：`clashT/mihomo → 前置节点 → 出口节点 → 目标`。
- **延迟测试**：使用 mihomo Controller 的代理/策略组 delay API。
- **下载测速**：通过当前有效出口下载有界测试内容并计算吞吐，不切换节点。

## 3. 范围与非目标

### 3.1 必须完成

- 版本化 ChainDefinition，固定一条前置和一条出口引用。
- `dialer-proxy` 物化、环路/兼容性验证和运行时回滚。
- 链路启停、编辑、预览、应用和连接页展示。
- 单节点/组延迟测试 URL 与 expected status 的安全配置。
- 当前有效出口下载测速、进度、取消、流量/时间上限。
- 代理页来源筛选、链路状态和测速结果。

### 3.2 不实现

- 三跳及以上、自适应链路、自动寻找中转或链路负载均衡。
- 已废弃 Relay 组。
- 对无法安全物化的远程 Provider 动态节点注入 `dialer-proxy`。
- 上传测速、后台定时下载测速或自动消耗订阅流量。
- 测速结果作为节点永久质量评分或自动切换依据。

## 4. 链路模型

```rust
pub struct ChainDefinition {
    pub schema_version: u16,
    pub revision: u64,
    pub id: Uuid,
    pub name: String,
    pub enabled: bool,
    pub profile_id: ProfileId,
    pub dialer: ProxyReference,
    pub exit: ProxyReference,
}
```

首版每个 Profile 最多一个启用链，可保存最多 16 个定义。`ProxyReference` 使用 Profile ID、来源 ID 和稳定节点 ID，不以展示名作为唯一键。普通订阅节点在解析时生成稳定 ID；组合节点沿用阶段 2 的来源命名空间。

验证要求：

- 前置与出口不能相同，不能是 DIRECT、REJECT、COMPATIBLE 或链式派生节点。
- 引用必须属于 ChainDefinition 指定 Profile 的已提交版本。
- 出口节点必须是可安全复制/覆写的内联节点；Provider 动态节点显示不支持原因。
- 前置可以是内联节点或只包含兼容节点的受控 Select 组。
- 禁止任何已有 `dialer-proxy` 引用导致的环路，引用深度固定为 2。
- 对上游文档明确提示兼容风险的 UDP/特殊 TLS 组合显示警告，但以真实 `mihomo -t` 为最终门禁。

## 5. 实施架构与配置物化

- 不直接修改来源 Profile 的节点；在运行候选中复制出口节点为受管派生节点。
- 派生名称采用固定内部前缀和 chain ID，UI 单独显示用户名称。
- 在派生出口节点上写入 `dialer-proxy: <前置节点或受控组名>`。
- 创建受管 Select 组暴露派生出口，阶段 1 的规则和 GLOBAL 可引用该稳定组。
- 禁止订阅更新写入受管前缀；发现冲突时使用内部 ID 派生命名并报告稳定错误。
- 链路关闭后不再物化派生节点/组，原始节点和既有选择保持不变。

官方语义参考：[mihomo dialer-proxy](https://wiki.metacubex.one/en/config/proxies/dialer-proxy/)。

## 6. 链路应用事务

```text
解析稳定引用和兼容性
  → 写 candidate chain definition
  → 物化派生出口和组
  → 检查引用图与两跳上限
  → mihomo -t
  → reload/restart + health check
  → 通过 Controller 读取实际组/节点
  → 提交定义与 active config
  → 发 proxy://chain-changed
```

失败恢复旧定义、旧运行配置和原选择。链路节点在订阅刷新后消失时，不自动替换：保留定义并标记 `unavailable`，活动配置继续使用最后可运行版本；用户刷新并确认新节点后再提交。

## 7. 测速模型与安全默认值

```rust
pub enum SpeedTestKind {
    Delay,
    Download,
}

pub struct SpeedTestJobDto {
    pub job_id: Uuid,
    pub kind: SpeedTestKind,
    pub phase: SpeedTestPhase,
    pub elapsed_ms: u64,
    pub transferred_bytes: u64,
    pub bytes_per_second: Option<u64>,
}
```

默认值：延迟超时 5 秒；下载最长 10 秒、最多 20 MiB；同时仅一个下载测速任务；结果只保留当前会话。用户可把下载上限调低到 1 MiB，不能超过 20 MiB。

测试 URL：

- 内置两个经过审核的 HTTPS endpoint，用户可选择或添加 HTTPS 自定义 URL。
- 禁止 userinfo、fragment、回环、私网、链路本地、未指定、多播和非标准危险端口。
- DNS 解析后及每次重定向后重新检查所有地址；混合合法/非法结果时拒绝。
- 最多 3 次 HTTPS 重定向，禁止 scheme 降级。
- expected status 支持固定值或 200–299，响应头和正文读取有上限。
- 下载响应不落盘、不解析内容，达到时间/字节上限立即停止。

## 8. 选择不变性与数据流

### 8.1 延迟

调用 mihomo `/proxies/{name}/delay` 或组 delay API，传入已保存测试 URL、timeout 和 expected。延迟测试不得改变 Select 组当前选择；若上游组 API 会清理自动组固定状态，只对用户显式确认的组测试使用该 API，其他情况逐节点测试。

### 8.2 下载测速

下载测速只测试“当前实际有效出口”：

- 从 Controller 读取当前活动 Profile、策略组、选择和链路状态。
- 创建使用本地受管 Mixed 入站的 Rust HTTP 请求，使流量遵循当前实际路由。
- 开始前记录选择 revision，结束后再次读取；中途变化则将结果标记为 invalidated。
- 不为测试临时切换节点，不写入选择 repository。
- TUN/系统代理关闭但核心运行时仍通过显式本地代理测试；核心停止时拒绝。

## 9. 接口与任务生命周期

Tauri commands：

- `get_chain_definitions`
- `validate_chain_definition`
- `apply_chain_definition`
- `disable_chain_definition`
- `start_proxy_delay_test`（扩展现有能力）
- `start_download_speed_test`
- `cancel_speed_test`
- `get_speed_test_status`

事件 `proxy://speed-test-progress` 只包含 job DTO，不包含 URL、节点名或响应正文。应用退出、Profile 切换、核心停止、TUN 切换和更新安装必须取消测速并有界等待 worker 退出。

## 10. 前端设计

Proxies 页面新增：

- “链式代理”紧凑面板，分别选择前置和出口，箭头明确数据方向。
- 预览显示最终公网出口是出口节点，不把中转节点标成最终出口。
- 不支持、兼容性警告、节点消失、应用中和回滚中状态。
- 当前出口测速卡：延迟、下载速率、已用流量、耗时和取消。
- 开始下载前展示最多消耗流量并要求用户点击确认。
- 历史结果不持久化；无结果显示明确空状态。

Connections 页面在已有 `chains` 上增加规范化的“前置 → 出口”展示；无法确认时显示原始有界 chain，不猜测顺序。

## 11. 错误、诊断与隐私

建议错误码：`chain_invalid`、`chain_cycle`、`chain_proxy_missing`、`chain_proxy_unsupported`、`chain_candidate_rejected`、`speed_test_url_invalid`、`speed_test_timeout`、`speed_test_cancelled`、`speed_test_invalidated`。

诊断只记录链路启用状态、引用种类、最近验证错误、测速种类/阶段/字节数和错误码。不记录节点名称、服务器、测试 URL、响应头或正文。

## 12. 测试计划

### 12.1 自动化

- 相同节点、DIRECT/REJECT、缺失引用、Provider 动态节点、已有 dialer、环路和深度测试。
- 派生节点/组命名稳定、订阅刷新、链路关闭和来源不被修改测试。
- `mihomo -t`、reload、Controller 读回、健康失败和回滚测试。
- 测速 URL scheme、userinfo、DNS rebinding、混合地址、重定向、端口和上限测试。
- 下载超时、20 MiB 截止、取消、核心停止、Profile/选择 revision 改变。
- 断言测速前后选择 repository 与核心 Select 选择不变。
- 前端链路方向、兼容警告、流量确认、进度、取消和 invalidated 状态。

### 12.2 Windows 实网验证

- 至少三种协议组合的两跳 TCP；兼容时验证 UDP，不兼容时准确报错。
- 系统代理和 TUN 下通过公网 IP 验证最终出口与连接链。
- 链路运行时订阅刷新、网络切换、睡眠、应用/普通核心/服务核心强杀。
- 不同网络质量下延迟、取消、流量截止和下载速率合理性。
- 测速结束后验证节点选择、系统代理、TUN 和连接状态未改变。

## 13. 必跑验证

```powershell
cargo fmt --manifest-path src-tauri/Cargo.toml -- --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets --all-features --target x86_64-pc-windows-msvc -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml --target x86_64-pc-windows-msvc
cargo test --manifest-path src-tauri/Cargo.toml --test mihomo_sidecar
npm run check
npm run release:version
npm run release:test
powershell.exe -NoProfile -ExecutionPolicy Bypass -File scripts/tun/prepare-assets.ps1 -ValidateLockedAssetsOnly
pwsh -NoProfile -File .agents/skills/pre-commit-ci/scripts/verify-ci.ps1
git diff --check
```

## 14. 验收标准

- [ ] 链式代理只允许固定两跳并使用 `dialer-proxy`。
- [ ] 用户能准确区分前置节点和最终出口节点。
- [ ] 链路配置失败恢复旧定义、运行配置和选择。
- [ ] 下载测速只测试当前有效出口，不上传、不切换节点。
- [ ] URL、DNS 和重定向均通过 SSRF 防护，任务有界可取消。
- [ ] 自动化和 Windows 实网矩阵通过。

## 15. 风险与应对

| 风险 | 影响 | 应对 |
| --- | --- | --- |
| 对 dialer/exit 理解相反 | 错误隐私预期 | 固定术语、方向图、出口验证 |
| 协议组合不兼容 | 链路建立失败 | 预警、真实核心验证、不自动替换 |
| 测速被用于 SSRF | 探测本地服务 | 解析/重定向逐次过滤、HTTPS only |
| 测速意外耗流量 | 套餐损失 | 显式确认、20 MiB/10 秒上限、无后台任务 |
