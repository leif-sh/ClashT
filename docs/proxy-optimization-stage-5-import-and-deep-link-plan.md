# clashT 代理优化阶段 5：深链、剪贴板与单节点导入计划

> 文档版本：0.1
>
> 日期：2026-08-10
>
> 上级规划：[`proxy-capability-optimization-master-plan.md`](./proxy-capability-optimization-master-plan.md)
>
> 前置阶段：[`proxy-optimization-stage-4-encrypted-backup-webdav-plan.md`](./proxy-optimization-stage-4-encrypted-backup-webdav-plan.md)
>
> 后续阶段：[`proxy-optimization-stage-6-tun-exclusions-plan.md`](./proxy-optimization-stage-6-tun-exclusions-plan.md)
>
> 状态：待实施

## 1. 目标

为 Profile 增加便捷但不自动生效的导入入口。所有输入统一经过“解析与脱敏预览 → 用户确认 → 私有持久化与真实验证”，无论来自剪贴板、文件、拖放、深链还是单节点 URI，都不能绕过现有 ProfileService 的安全边界。

## 2. 当前状态

当前 UI 支持订阅 URL 和本地 YAML 文件；后端已有受限 Base64/URI 解析器，但没有公开单节点导入、剪贴板读取、拖放、URL Scheme、统一预览或重复检测。

## 3. 范围与非目标

### 3.1 必须完成

- 统一 ImportCandidate、ImportPreview 和短期确认令牌。
- 用户主动剪贴板读取、YAML 拖放/文件选择。
- `clasht://install-config` 注册和单实例转发。
- 可选兼容 `clash://install-config` 关联，由用户显式启用。
- SS、VMess、VLESS、Trojan、Hysteria2、TUIC、SOCKS5、HTTP URI。
- 订阅 URL、Base64 节点列表和单节点 Profile 创建。
- 脱敏预览、去重、命名冲突处理和完整配置验证。

### 3.2 不实现

- 启动时自动读取剪贴板、摄像头扫码或后台监视剪贴板。
- 自动激活、自动启动核心或自动开启系统代理/TUN。
- 执行网页脚本、接受任意文件类型或自动导入下载附件。
- WireGuard 等没有稳定单 URI 契约的协议。
- 将原始 URI、订阅 URL 或凭据返回前端。

## 4. 统一导入模型

```rust
pub enum ImportSource {
    SubscriptionUrl,
    Clipboard,
    LocalFile,
    DeepLink,
    ProxyUri,
}

pub struct ImportPreviewDto {
    pub preview_id: Uuid,
    pub expires_at: DateTime<Utc>,
    pub source_kind: ImportSourceKind,
    pub suggested_name: String,
    pub protocol_counts: Vec<ProtocolCountDto>,
    pub node_count: u32,
    pub duplicate: Option<DuplicateSummaryDto>,
    pub warnings: Vec<ImportWarningDto>,
}
```

解析后的私有候选保存在 Rust 内存有界缓存中，使用随机 preview ID，5 分钟过期、单次消费、最多 8 个候选。前端只收到协议数量、脱敏主机类别、建议名称和警告。

## 5. 输入格式与校验

### 5.1 订阅和文件

- URL 只接受 HTTP/HTTPS，并复用现有订阅下载、重定向、大小、凭据脱敏和重试策略。
- 本地只接受普通 YAML/YML 文件；拒绝目录、symlink/reparse point、超限和空文件。
- 拖放只传入 Tauri 验证后的文件路径，前端不读取正文。

### 5.2 单节点 URI

- 扩展现有 parser，所有协议分别实现严格解析和测试 fixture。
- 必填 server、port、认证字段和协议版本；端口 1–65535。
- query 只接受该协议 allowlist 字段，未知安全敏感字段返回警告或拒绝，不能静默错配。
- URI fragment 只作为候选显示名；重复名称稳定加序号。
- HTTP/SOCKS URI 中的 userinfo 仅存 Rust 私有配置。

### 5.3 深链

支持：

```text
clasht://install-config?url=<percent-encoded-url>
clasht://install-proxy?uri=<percent-encoded-uri>
```

外层 query 只允许一个目标字段和可选 `name`；拒绝嵌套深链、控制字符、重复参数和超限解码。兼容 `clash://install-config` 仅在设置中显式注册，不静默覆盖其他应用关联。

## 6. 实施架构、两阶段数据流与失败恢复

```text
用户触发入口
  → Rust 有界读取/解码
  → 格式识别和私有解析
  → 重复检测和候选生成
  → mihomo 结构验证（不写正式 Profile）
  → 返回脱敏 ImportPreviewDto
  → 用户编辑公开名称并确认
  → 消费 preview token
  → 通过 ProfileService 原子创建
  → 可选由用户另行激活
```

确认前 Profile、活动配置、核心和系统代理不得变化。窗口关闭、应用退出或候选过期时清除私有缓存。

提交阶段复用 ProfileService 的 candidate 和原子目录事务。解析、验证或写盘失败时删除候选且不创建公共索引记录；活动 Profile 的显式更新若在核心 reload/健康检查中失败，则恢复原来源、生成配置、活动配置和核心状态。回滚失败使用现有稳定恢复错误，不留下看似成功的导入记录。

## 7. 重复检测和命名

- 订阅 URL 以移除凭据后的规范化 URL hash 与私有完整 URL HMAC 双重判断；公共 DTO 不暴露 hash。
- 本地/节点内容使用规范化配置 SHA-256 判断完全重复。
- 完全重复默认阻止并提供“转到现有 Profile”；同源 URL 可由用户选择更新现有订阅。
- 名称按现有 Profile 大小写折叠规则校验；冲突时建议 `名称 (2)`，不自动覆盖。
- 深链的 `name` 只作为建议，不能覆盖订阅响应或用户确认。

## 8. 单实例与协议关联

- 复用 Tauri single-instance 插件；第二实例只把原始启动参数交给主实例的 Rust 解析器。
- 主实例未就绪时将事件放入最多 8 条的有界队列，UI ready 后逐一打开预览。
- URL Scheme 注册/取消由 Windows 平台适配器实现，记录并只清理 clashT 自己拥有的注册表值。
- 修改前验证现有所有者；`clash://` 已归属其他应用时必须提示并要求显式确认。
- 卸载只移除仍指向当前 clashT 安装路径的关联，不能覆盖后来接管者。

## 9. 接口与前端

Tauri commands：

- `preview_import_text`
- `preview_import_file`
- `commit_import`
- `discard_import_preview`
- `get_url_scheme_status`
- `set_clash_scheme_ownership`

事件：`import://preview-ready` 只携带 preview ID；前端再调用只读 API获取 DTO。

Profiles 页面新增统一“导入”对话框，包含 URL、剪贴板、文件和单节点标签。预览显示类型、节点数、协议数量、重复状态和警告；凭据以固定遮罩表示，不显示可复制的部分原文。

## 10. 错误、日志与诊断

建议错误码：`import_input_invalid`、`import_format_unsupported`、`import_preview_expired`、`import_duplicate`、`import_candidate_rejected`、`url_scheme_conflict`、`url_scheme_registration_failed`。

日志只记录入口类型、字节数、解析协议计数和稳定错误码。诊断包只记录最近导入入口/结果计数，不记录 URI、文件路径、URL、名称或 preview ID。

## 11. 测试计划

### 11.1 自动化

- 八类 URI 的成功、缺字段、未知字段、编码、IPv6、超长和凭据脱敏。
- YAML、Base64、订阅 URL 和随机文本格式识别。
- preview 过期、重复消费、缓存上限、应用退出清理。
- 完全重复、同源更新、名称冲突和非重复内容。
- 深链 percent encoding、重复参数、嵌套 URI、启动队列和单实例转发。
- URL Scheme 所有权、其他应用占用、取消注册和卸载保护。
- commit 前无副作用，提交失败不留下 Profile 目录。
- 前端剪贴板授权、预览、警告、确认和过期状态。

### 11.2 Windows 人工验证

- 浏览器触发 `clasht://`，应用关闭/后台/前台三种状态。
- 中文路径文件、拖放、剪贴板权限拒绝和其他 Clash 客户端关联冲突。
- 每类 URI 至少一个真实可验证 fixture，不使用生产凭据。
- 安装、升级、卸载后协议关联所有权检查。

## 12. 必跑验证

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

## 13. 验收标准

- [ ] 所有入口经过同一预览和确认流程。
- [ ] 确认前不创建 Profile、不激活配置、不改变核心或捕获状态。
- [ ] 原始 URI、订阅 URL、凭据和文件正文不进入前端或日志。
- [ ] 协议关联只修改 clashT 明确拥有或用户确认接管的值。
- [ ] 重复输入不会静默覆盖现有 Profile。
- [ ] 自动化与 Windows 协议关联矩阵通过。

## 14. 风险与应对

| 风险 | 影响 | 应对 |
| --- | --- | --- |
| 深链被网页滥用 | 未经意导入恶意节点 | 预览、确认、永不自动激活 |
| URI 方言不一致 | 配置可导入但不可用 | 字段 allowlist、真实 mihomo 验证 |
| 协议关联覆盖他人 | 破坏其他客户端 | 所有权检测、显式接管、条件卸载 |
| preview 缓存泄密 | 凭据驻留过久 | 内存有界、短 TTL、单次消费、退出清理 |
