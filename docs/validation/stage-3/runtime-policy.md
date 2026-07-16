# 阶段 3 运行策略、物化与事务验证

验证日期：2026-07-16

## 范围

- 版本化 `NetworkSettings` 持久化与损坏文件失败关闭。
- Rule、Global、Direct、LAN 和固定安全字段的结构化 YAML 物化。
- 手动及定时 Profile 激活统一使用运行物化候选。
- 核心停止/运行状态下的活动配置事务、设置提交与失败回滚。
- `get_network_status`、`set_runtime_mode` 和带确认参数的 `set_allow_lan` Commands。

## 实现结论

- 网络设置保存在 `data/runtime-control/network-settings.json`，默认值为 Rule、LAN 关闭及基础绕过列表。
- Profile 的 `generated.yaml` 保持稳定；每次激活或策略变化都生成独立的 `candidate-active.yaml`。
- 物化过程最后覆盖 `mode`、`allow-lan`、`bind-address`、`mixed-port`、回环 Controller 和 Controller Secret，并移除其他托管端口。
- 候选配置先由固定 mihomo 执行真实配置测试，再原子替换 `active.yaml`；核心运行时随后热加载并等待健康。
- 设置文件仅在活动配置与热加载成功后提交；设置提交失败会恢复上一活动配置，并在核心运行时再次热加载。
- LAN 从关闭切换为开启必须同时提供 `confirmed = true`，否则返回 `lan_confirmation_required`。
- 页面 Commands、Profile 手动切换和定时更新均复用同一 Rust 物化边界，前端不能传入端口、Controller 或 Secret。

## 自动化证据

执行：

```powershell
cargo test --manifest-path src-tauri/Cargo.toml
```

结果：92 项库测试、3 项 Sidecar 集成测试和 1 项 Profile 热加载集成测试全部通过。新增覆盖包括：

- 三种模式与 LAN 开关共 6 种组合均通过固定 mihomo `v1.19.27` 配置测试。
- Profile 中的冲突端口、模式、LAN、Controller 和 Secret 不能覆盖受控运行字段。
- 网络设置默认创建、持久化、重载、损坏和未知版本失败关闭。
- 核心停止时提交不会启动或热加载核心。
- 核心运行时设置提交失败会恢复活动文件并再次热加载；恢复成功时核心不进入错误态。

执行：

```powershell
cargo fmt --manifest-path src-tauri/Cargo.toml -- --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
```

结果：通过，未产生格式或 Clippy 警告。

前端 `npm run check` 仍被未修改的 `src/shared/api/core.ts` 与 `src/shared/api/profiles.ts` 既有 Prettier 差异阻断，本关卡未扩大范围修改这两个文件。

## 关卡结论

关卡二通过，可以进入节点目录、选择与恢复开发。
