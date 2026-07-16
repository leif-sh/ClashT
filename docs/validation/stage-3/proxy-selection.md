# 阶段 3 节点目录、选择与恢复验证

验证日期：2026-07-16

## 范围

- 核心运行时的 Controller 在线目录与核心停止时的已校验配置离线目录。
- Select 与 GLOBAL 节点选择、离线待应用意图和在线读回确认。
- 按 Profile 隔离的选择仓储、最近选择上限、失效清理和 Profile 删除清理。
- 核心启动、异常恢复、Profile 切换、模式切换和 LAN 热加载后的选择重放。
- 公共目录 DTO 与离线 YAML 提取的敏感信息隔离。

## 实现结论

- `get_proxy_catalog` 根据核心真实状态选择 Controller 或 `generated.yaml`，并明确返回 `controller`/`validated_config` 来源与 `core_running`。
- 离线解析只提取节点名、类型、组关系和选择意图；延迟统一为未知，不读取或序列化服务器、端口及认证字段。
- 离线目录支持 Select、URL-Test、Fallback、Load-Balance、组嵌套引用和 GLOBAL 合成入口；仅 Select 与 GLOBAL 可人工选择。
- 核心停止时 `select_proxy` 校验组和节点关系后持久化意图并返回 `pending_apply = true`；核心运行时先由 Controller 选择并读回确认，再持久化。
- 选择保存在 `data/runtime-control/selections.json`，按 Profile ID 隔离；最近成功或待应用项最多保留 8 个。
- 核心启动、有限异常恢复、Profile 激活和运行配置热加载后都会重放当前 Profile 的有效选择。
- 节点删除、组删除或组改为自动管理时，失效选择会被清理，但不会回滚已成功的核心启动或 Profile/策略事务。
- Profile 删除后同步清理其选择记录；损坏的选择文件会备份并恢复为空仓储。

## 自动化证据

执行：

```powershell
cargo test --manifest-path src-tauri/Cargo.toml
```

结果：100 项库测试、3 项 Sidecar 集成测试和 1 项 Profile 热加载集成测试全部通过。新增覆盖包括：

- 离线目录脱敏、选择叠加、自动组只读、组嵌套和无节点空目录。
- Profile 隔离、原子持久化、最近项上限 8、损坏恢复、Profile 删除和失效选择清理。
- Command 边界拒绝空值、超长值和控制字符，并保留合法中文节点名。
- 固定 mihomo 契约继续覆盖在线 Select、GLOBAL 和选择后读回确认。

执行：

```powershell
cargo fmt --manifest-path src-tauri/Cargo.toml -- --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
```

结果：通过，未产生格式或 Clippy 警告。

前端 `npm run check` 仍被未修改的 `src/shared/api/core.ts` 与 `src/shared/api/profiles.ts` 既有 Prettier 差异阻断，本关卡没有修改前端文件。

## 关卡结论

关卡三通过，可以进入有界测速任务开发。
