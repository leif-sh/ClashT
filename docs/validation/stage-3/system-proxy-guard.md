# 阶段 3 Windows 系统代理与 Proxy Guard 验证

验证日期：2026-07-16

## 范围

- Windows 当前用户 WinINet 手动代理的读取、写入、通知刷新与读回确认。
- 原始系统代理快照、clashT 应用快照和持久化 Proxy Guard 状态机。
- 启用、关闭、旁路列表更新、失败回滚和外部修改后的所有权丢失处理。
- 注册表读写验证仅使用 `HKCU\\Software\\clashT\\Tests\\<UUID>` 临时子键。

## 实现结论

- 启用前先读取 `ProxyEnable`、`ProxyServer`、`ProxyOverride`、`AutoConfigURL` 和 `AutoDetect`，再以原子写入保存 `prepared` Guard；Guard 落盘失败时不会修改 Windows。
- clashT 只把手动代理改为 `127.0.0.1:7890` 并应用规范化旁路列表，不主动清除 PAC URL 或自动检测设置。
- Windows 写入与刷新成功后必须读回完整应用快照，完全一致才把 Guard 提交为 `applied`。
- 关闭时仅在当前完整快照仍等于 Guard 的应用快照时恢复原始值。任何外部差异都会持久化为 `ownership_lost`，且不覆盖当前 Windows 设置。
- 写入、刷新或读回确认失败会尝试恢复原始快照；恢复失败时保留 `restoring` Guard，并返回独立恢复错误。
- Guard JSON 损坏后会备份为 `.corrupt`，当前及后续启动均锁止系统代理写操作，避免丢失所有权证据。
- 旁路列表会 trim、丢弃空项、大小写不敏感去重，并限制为 128 项、单项 255 字符、总 UTF-8 长度 4096；控制字符和分号被拒绝。
- 网络状态只暴露离散所有权状态和是否启用，不返回用户原有代理服务器或 PAC 内容。

## 自动化证据

执行：

```powershell
cargo test --manifest-path src-tauri/Cargo.toml
```

结果：111 项库测试、3 项 Sidecar 集成测试和 1 项 Profile 热加载集成测试全部通过。新增覆盖包括：

- Guard 在第一次后端写入前已经以 `prepared` 落盘。
- 启用后完整读回确认，关闭后完整恢复原始快照。
- PAC 与自动检测字段在手动代理启用期间保持原值。
- 外部修改后进入 `ownership_lost`，不执行恢复写入。
- 应用失败后回滚原始快照并清理 Guard。
- 损坏 Guard 备份后跨重新加载持续锁止写入。
- 隔离 HKCU 临时子键中的 Unicode 字符串、DWORD、缺失值往返一致。

执行：

```powershell
cargo fmt --manifest-path src-tauri/Cargo.toml -- --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
```

结果：通过，未产生格式或 Clippy 警告。

前端 `npm run check` 仍被未修改的 `src/shared/api/core.ts` 与 `src/shared/api/profiles.ts` 既有 Prettier 差异阻断，本关卡没有修改前端文件。

## 关卡结论

关卡五通过，可以进入启动恢复、退出恢复与核心异常联动的完整生命周期协调开发。
