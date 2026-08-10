# clashT 代理优化阶段 6：TUN 网段与进程排除计划

> 文档版本：0.1
>
> 日期：2026-08-10
>
> 上级规划：[`proxy-capability-optimization-master-plan.md`](./proxy-capability-optimization-master-plan.md)
>
> 前序阶段：[`proxy-optimization-stage-5-import-and-deep-link-plan.md`](./proxy-optimization-stage-5-import-and-deep-link-plan.md)
>
> 功能依赖：[`proxy-optimization-stage-1-routing-overrides-plan.md`](./proxy-optimization-stage-1-routing-overrides-plan.md)
>
> 后续阶段：[`proxy-optimization-stage-7-chain-and-speed-test-plan.md`](./proxy-optimization-stage-7-chain-and-speed-test-plan.md)
>
> 状态：待实施

## 1. 目标

让 Windows 用户能够排除不应进入 TUN 的目标网段，并让指定进程在仍被 TUN 捕获的情况下走 DIRECT。实现必须延续现有特权服务的所有权、认证、回滚和崩溃恢复语义，不通过任意系统命令或用户路径扩大 LocalSystem 边界。

## 2. 当前状态与语义定义

当前 TUN 设置只有捕获模式、Strict Route 和恢复相关选项；运行配置使用受管 auto-route/DNS Hijack，但没有用户 CIDR 排除或独立进程直连模型。现有连接监控能够读取进程名，可用于验证结果，但不是设置来源。

- **网段排除**：写入 mihomo TUN `route-exclude-address`，目标 CIDR 流量绕过 TUN 路由。
- **进程直连**：Windows 下 mihomo 不提供 Android package 式捕获排除；流量仍进入 TUN，然后由高优先级 `PROCESS-NAME`/`PROCESS-PATH` 规则选择 DIRECT。
- UI 和诊断必须使用上述准确术语，不把进程直连描述为“未捕获”。

## 3. 范围与非目标

### 3.1 必须完成

- TunSettings schema 迁移及版本化排除模型。
- IPv4/IPv6 CIDR 规范化、去重、冲突和上限校验。
- 进程名/路径直连规则及阶段 1 固定插入点。
- 常见局域网、WSL、Hyper-V/虚拟机预设，但不自动启用。
- 活动 TUN 配置事务更新、服务侧重复验证和失败恢复。
- Windows 实网、网络/电源变化和强杀矩阵。

### 3.2 不实现

- Android package、Linux UID 或 macOS bundle 规则。
- 用户自定义路由命令、接口脚本、注册表脚本或防火墙脚本。
- 自动扫描并上传进程列表、持续记录进程路径或访问历史。
- 根据 GeoIP 自动把整个国家网段排除 TUN。

## 4. 模型与上限

```rust
pub struct TunExclusionSettings {
    pub route_exclude_cidrs: Vec<IpNet>,
    pub process_direct_rules: Vec<ProcessDirectRule>,
}

pub struct ProcessDirectRule {
    pub id: Uuid,
    pub enabled: bool,
    pub kind: ProcessMatcherKind,
    pub value: String,
}

pub enum ProcessMatcherKind {
    Name,
    Path,
}
```

上限：CIDR 64 条，进程规则 128 条。CIDR 保存标准网络地址和前缀；完全包含的冗余子网在保存前合并并向 UI 返回提示。拒绝 unspecified 默认路由 `0.0.0.0/0`、`::/0`、多播和 clashT 受管 TUN/DNS 必需网段。

进程名只允许文件名，不含目录分隔符；路径必须为规范化 Windows 绝对路径，不展开环境变量，不解析 symlink/reparse point。匹配值保存在用户私有设置，公共 DTO 默认只返回文件名和路径脱敏摘要；编辑时通过受控 reveal command 临时返回当前用户自己的值。

## 5. 实施架构与配置数据流

- `materialize_tun` 在 TUN 开启时写入规范化 `route-exclude-address`。
- 不使用平台已废弃的 `inet4-route-exclude-address`/`inet6-route-exclude-address`。
- 进程规则插入总体规则顺序第 2 层：系统 bypass 之后、用户规则之前。
- 进程直连规则统一追加 `DIRECT`，用户不能在本阶段选择代理出口；需要自定义出口时使用阶段 1 规则。
- 系统代理模式保留进程规则定义但不物化，UI 显示“仅 TUN 生效”。

## 6. 服务与 IPC 边界判断

优先保持现有认证 Start/Reload 配置传输：排除数据只存在于已经认证并带 hash 的运行配置，不新增接收路径、命令或任意网络对象描述。

需要修改：

- 桌面端 TunSettings model/repository/commands 和 RuntimeMaterializer。
- `src-service` 配置 allowlist/validator，允许有界 `route-exclude-address` 并重复解析 CIDR。
- 服务运行配置 hash、mihomo 测试和状态摘要。

原则上不修改 `tun-protocol` 消息结构；只有当前 IPC 无法区分新配置 schema 时才同步提升协议版本。若发生协议变更，客户端、服务、安装器和锁定资产必须在同阶段一起升级。

## 7. 活动 TUN 更新事务

```text
校验设置和受管网段冲突
  → 写 candidate TunSettings
  → 物化并本地 mihomo -t
  → 发送认证 reload 请求（bytes + hash）
  → 服务重复 schema/CIDR/安全字段验证
  → 服务原子替换受保护配置并 reload/restart
  → 健康检查、路由检查和 DNS 检查
  → 桌面端提交设置与 active config
```

服务失败恢复旧受保护配置；桌面端失败恢复旧设置。任一侧回滚失败保留 ledger 并进入 RecoveryRequired，不自动切到系统代理掩盖错误。

## 8. 前端设计

Routing 页“TUN 排除”分区：

- 分别显示“绕过 TUN 的目标网段”和“捕获后直连的进程”。
- 提供局域网、WSL、Hyper-V 常见 CIDR 模板，逐项预览后添加。
- CIDR 编辑实时显示规范网络地址、IP 版本和覆盖/冲突提示。
- 进程规则支持手动名称、受控文件选择和路径遮罩。
- 系统代理模式显示配置保留但未生效；TUN 运行中保存显示 reload/回滚状态。
- 修改可能造成内网不可达时要求确认，但不使用笼统管理员警告。

## 9. 错误、诊断与隐私

建议错误码：`tun_exclusion_invalid`、`tun_exclusion_conflict`、`tun_exclusion_reserved`、`tun_process_rule_invalid`、`tun_exclusion_reload_failed`、`tun_exclusion_recovery_required`。

诊断只记录 IPv4/IPv6 CIDR 数、进程规则数、配置 revision、服务应用阶段和错误码。不记录 CIDR 值、进程名、进程路径或文件选择路径。

## 10. 测试计划

### 10.1 自动化

- IPv4/IPv6 CIDR 规范化、重复、包含、保留网段、默认路由和数量上限。
- 进程名/路径合法、控制字符、相对路径、环境变量和路径上限。
- 固定规则优先级及系统代理模式不物化测试。
- TUN YAML 只使用 `route-exclude-address`，服务侧未知字段仍失败关闭。
- 本地验证、IPC 篡改/hash 不符、服务 reload、健康失败和双侧回滚。
- 配置更新中应用/服务退出后的 journal/ledger 恢复。
- 前端语义文案、模板、冲突、遮罩、未生效和 recovery 状态。

### 10.2 Windows 实网矩阵

- RFC1918、IPv6 ULA、本机 LAN、WSL2、Hyper-V 和至少一种第三方虚拟机网段。
- 浏览器、终端和一个路径包含非 ASCII 字符的应用进程直连。
- TCP、UDP、DNS、系统代理/TUN 切换和内网服务访问。
- Wi-Fi/有线切换、断网重连、睡眠、现代待机、应用/核心/服务强杀。
- 每项结束验证无多余路由、适配器、防火墙和双核心残留。

## 11. 必跑验证

```powershell
cargo fmt --manifest-path crates/tun-protocol/Cargo.toml -- --check
cargo test --manifest-path crates/tun-protocol/Cargo.toml --target x86_64-pc-windows-msvc
cargo fmt --manifest-path src-service/Cargo.toml -- --check
cargo clippy --manifest-path src-service/Cargo.toml --all-targets --all-features --target x86_64-pc-windows-msvc -- -D warnings
cargo test --manifest-path src-service/Cargo.toml --target x86_64-pc-windows-msvc
cargo fmt --manifest-path src-tauri/Cargo.toml -- --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets --all-features --target x86_64-pc-windows-msvc -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml --target x86_64-pc-windows-msvc
npm run check
npm run release:version
npm run release:test
powershell.exe -NoProfile -ExecutionPolicy Bypass -File scripts/tun/prepare-assets.ps1 -ValidateLockedAssetsOnly
pwsh -NoProfile -File .agents/skills/pre-commit-ci/scripts/verify-ci.ps1
git diff --check
```

## 12. 验收标准

- [ ] CIDR 排除真实绕过 TUN 路由，进程规则准确标记为捕获后 DIRECT。
- [ ] 排除设置在普通/TUN 核心间具有单一语义。
- [ ] 服务不接受用户路径、命令或未认证排除数据。
- [ ] 活动 TUN 更新失败恢复旧配置，回滚失败进入 RecoveryRequired。
- [ ] 日志、事件和诊断不泄漏网段或进程值。
- [ ] Windows 实网与零残留矩阵通过。

## 13. 风险与应对

| 风险 | 影响 | 应对 |
| --- | --- | --- |
| 排除关键网段 | 代理失效或泄漏 | 保留网段拒绝、影响预览、确认 |
| 进程匹配被误解 | 用户以为未捕获 | 精确术语和连接页验证 |
| 服务校验与桌面不一致 | TUN 无法 reload | 共享 fixture、双方重复解析 |
| 更新中断留下网络状态 | 断网 | 现有 ledger、幂等回滚、RecoveryRequired |
