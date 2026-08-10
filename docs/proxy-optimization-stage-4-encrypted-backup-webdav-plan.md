# clashT 代理优化阶段 4：加密备份与 WebDAV 计划

> 文档版本：0.1
>
> 日期：2026-08-10
>
> 上级规划：[`proxy-capability-optimization-master-plan.md`](./proxy-capability-optimization-master-plan.md)
>
> 前置阶段：[`proxy-optimization-stage-3-dns-control-plan.md`](./proxy-optimization-stage-3-dns-control-plan.md)
>
> 后续阶段：[`proxy-optimization-stage-5-import-and-deep-link-plan.md`](./proxy-optimization-stage-5-import-and-deep-link-plan.md)
>
> 状态：待实施

## 1. 目标

提供可跨设备迁移的完整加密快照。备份在客户端完成压缩和加密，WebDAV 只能看到密文；恢复先在隔离区完成解密、schema 校验、迁移和真实配置验证，再事务替换当前状态。

## 2. 范围与非目标

### 2.1 必须完成

- 本地加密备份导出、预览和完整恢复。
- WebDAV HTTPS 配置、凭据安全存储、快照列表、上传、下载和删除。
- 版本化 manifest、明确包含/排除项和逐版本迁移。
- Argon2id 密钥派生、AES-256-GCM 认证加密和密码内存生命周期。
- 恢复 journal、候选验证、核心/TUN 协调和失败回滚。
- 远程最多保留 10 个快照，删除需要确认。

### 2.2 不实现

- 明文备份、免密码完整备份或服务器端解密。
- 字段级双向合并、多人协同或自动解决冲突。
- 保存备份密码、找回密码或恢复后门。
- 备份日志、诊断包、运行缓存、核心二进制或系统网络账本。

## 3. 备份内容

### 3.1 包含

- AppSettings、NetworkSettings、TunSettings。
- Profile 公共索引、订阅私有 URL/User-Agent、已提交来源和本地 Profile 正文。
- 组合 Profile 定义、结构化路由覆写和 DNS 设置。
- Profile 级节点选择、链路定义和相关可迁移偏好。
- 每个文件的逻辑类型、schema、大小和 SHA-256。

### 3.2 排除

- `runtime/active.yaml`、candidate、previous 和临时文件。
- Controller Secret、IPC Secret、nonce、服务 ACL、SID 和所有权账本。
- mihomo/Wintun/服务二进制、路由资产和更新安装器。
- 客户端/核心日志、连接、流量、DNS 查询和诊断 ZIP。
- WebDAV 密码、备份密码和 Windows Credential Manager 内容。

恢复后由本机重新生成 Controller/IPC Secret，并从受信安装资产重建运行配置。

## 4. 备份模型、架构与文件格式

逻辑格式：

```text
fixed header
  magic = CLASHT-BACKUP
  envelope_version = 1
  kdf = argon2id
  kdf parameters
  random salt (16 bytes)
  cipher = aes-256-gcm
  random nonce (12 bytes)
  ciphertext length
ciphertext = AES-GCM(zip payload, authenticated fixed header)
```

ZIP 内包含 `manifest.json` 和按固定相对路径排列的文件。manifest schema v1 记录应用版本、创建时间、平台、条目逻辑类型、schema、大小和 hash，不记录设备名、用户名或绝对路径。

要求：

- Salt、nonce 使用系统密码学随机源，每次备份重新生成。
- Argon2id 参数取经 Windows 最低目标机器性能验证的固定值，并写入允许范围内的 header；恢复拒绝超限参数，防止资源消耗攻击。
- AES-GCM 认证失败统一映射为密码错误或备份损坏，不泄漏更多判别信息。
- 密码不写日志、不保存在 React 状态管理或磁盘；Rust 调用结束尽快清零派生密钥和密码缓冲。
- 先压缩再加密，WebDAV 文件名只含时间戳和随机 ID，不含 Profile 名称。

## 5. WebDAV 边界

设置保存：服务 URL、用户名、远程固定目录、凭据 target ID；密码保存在 Windows Credential Manager，读取仅发生在 Rust 后端。

网络规则：

- 仅 HTTPS，默认端口 443；禁止 URL userinfo。
- 每次重定向重新校验 scheme、host 和目标地址，拒绝降级 HTTP。
- 用户显式配置的私有 WebDAV 主机允许访问私网，但 UI 必须标明该权限；这条规则只适用于 WebDAV，不复用于测速/导入。
- PROPFIND、PUT、GET、DELETE 使用固定方法和固定目录，文件名由应用生成，拒绝 `..`、编码分隔符和任意路径。
- 响应头、列表条目、单文件和总传输有上限，所有请求有连接/读取/总超时和取消。
- 上传使用临时远程名，完成后 MOVE 为最终名；服务器不支持原子 MOVE 时标记能力降低，并在上传后 GET 校验密文 hash。

## 6. 接口、数据流与状态机

Tauri commands：

- `export_encrypted_backup`
- `preview_backup_restore`
- `commit_backup_restore`
- `get_webdav_settings` / `save_webdav_settings`
- `test_webdav_connection`
- `list_webdav_backups`
- `upload_webdav_backup`
- `download_webdav_backup`
- `delete_webdav_backup`
- `cancel_backup_job`

长操作返回 job ID，通过 `backup://job-progress` 报告 preparing、compressing、encrypting、uploading/downloading、validating、restoring、rolling_back、completed/failed。

恢复流程：

```text
选择文件/远程快照
  → 有界读取 header
  → Argon2id + AES-GCM 解密到受限临时目录
  → ZIP 条目、manifest、hash、schema 和路径校验
  → 生成脱敏恢复预览
  → 用户二次确认
  → 停止调度器并获取配置写门禁
  → 保存当前状态快照和 restore journal
  → 迁移候选、重建所有 Profile、逐项 mihomo -t
  → 若核心运行，安全切换并健康检查
  → 提交新状态、重新启动调度器
  → 删除 journal；失败恢复原状态
```

TUN 运行时恢复前必须先安全禁用并保存原捕获意图；恢复成功后只在新状态明确允许且服务版本一致时恢复，否则保持关闭并提示。回滚失败进入 RecoveryRequired。

## 7. 前端设计

Settings 增加“备份与恢复”：

- 本地导出、从文件恢复、WebDAV 设置和远程快照列表。
- 密码输入与确认仅在当前对话框存在，关闭即清空。
- 恢复预览显示版本、时间、Profile/规则/设置数量、兼容性和将被替换的范围。
- 明确提示完整恢复覆盖当前配置且无法找回遗忘密码。
- 远程删除、恢复和覆盖分别二次确认。
- 进度可取消的阶段显示取消；进入本地提交阶段后禁用取消以保证事务收敛。

## 8. 错误、诊断与隐私

建议错误码：`backup_invalid`、`backup_authentication_failed`、`backup_schema_unsupported`、`backup_too_large`、`backup_restore_failed`、`backup_restore_recovery_required`、`webdav_authentication_failed`、`webdav_unavailable`、`webdav_capability_unsupported`。

日志和诊断只记录 job ID、阶段、字节数量、条目数量、服务能力和稳定错误。不得记录服务 URL query、用户名、密码、Profile 名、订阅 URL、备份 header/ciphertext 或远程原始响应。

## 9. 限额

- 加密备份文件最大 64 MiB。
- ZIP 最多 512 个条目，展开总量最大 128 MiB，单条目最大 16 MiB。
- manifest 最大 1 MiB；文件名最大 128 字符；目录深度固定。
- WebDAV 列表最多读取 100 条，UI 默认显示最近 10 条。
- 同时只允许一个备份/恢复任务；应用退出和更新安装必须取消网络阶段或等待不可取消提交阶段完成。

## 10. 测试计划

### 10.1 自动化

- 加密 round trip、随机 salt/nonce、错误密码、篡改 header/ciphertext/tag。
- Argon2 参数超限、截断、尾随字节、超大长度和未知 envelope 版本。
- Zip Slip、绝对路径、链接、重复条目、压缩炸弹和 hash 不符。
- manifest v1、未知 schema、迁移成功和迁移失败。
- WebDAV 认证、重定向、MOVE 支持/不支持、中断、取消和远程 hash 校验。
- 恢复各阶段故障注入、journal 重启恢复、核心/TUN 回滚。
- 备份内容白名单与 Secret/日志/运行文件排除扫描。
- 前端密码清理、预览、二次确认、进度和错误状态。

### 10.2 Windows 人工验证

- 两台干净 Windows 用户环境之间导出/恢复。
- 非 ASCII 路径、不同 DPI、Credential Manager 新建/更新/删除。
- 常见 WebDAV 服务、代理网络、断网续传失败和证书错误。
- 恢复时核心运行、系统代理开启、TUN 开启、应用强杀和机器重启。

## 11. 必跑验证

```powershell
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

- [ ] WebDAV 和磁盘上只有认证加密后的完整备份。
- [ ] 密码和 WebDAV Secret 不进入普通持久化、日志、事件或诊断。
- [ ] 恢复前可预览，提交前二次确认，失败可完整回滚。
- [ ] 新机器恢复后重新生成本机 Secret 和运行配置。
- [ ] 恶意归档和资源消耗输入在分配/解压前受到限制。
- [ ] Windows 跨设备和中断恢复矩阵通过。

## 13. 风险与应对

| 风险 | 影响 | 应对 |
| --- | --- | --- |
| 用户忘记密码 | 永久无法恢复 | 明确提示、二次输入，不设后门 |
| KDF 参数被滥用 | CPU/内存耗尽 | 固定允许范围、解密前校验 |
| 恢复覆盖当前状态 | 配置丢失 | 预览、二次确认、事务前本地快照 |
| WebDAV 行为不一致 | 上传半成品 | 临时名、MOVE、下载 hash 复核 |
