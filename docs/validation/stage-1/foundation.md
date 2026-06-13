# 阶段 1 工程骨架与通信基线

> 状态：有限通过  
> 建立日期：2026-06-13  
> 对应关卡：阶段 1 关卡一至关卡三

## 本批范围

- 将 Stage 0 单页验证程序拆分为正式前端模块结构。
- 建立应用布局、页面路由、主题和中英文国际化基础。
- 建立统一前端 Command 和 Event 访问层。
- 将模拟状态转换命令替换为启动、停止和重启生命周期命令。
- 建立稳定错误码、前端错误归一化和核心状态 Event。
- 增加 ESLint、Prettier、Vitest 和统一检查脚本。

## 当前模块边界

```text
src/
  app/
  features/
  pages/
  shared/
    api/
    i18n/
    theme/

src-tauri/src/
  commands/
  core/
  error.rs
```

## 已实现契约

Commands：

```text
get_app_info
get_core_status
start_core
stop_core
restart_core
```

Events：

```text
core://status-changed
```

错误结构：

```json
{
  "code": "stable_machine_code",
  "message": "safe error message"
}
```

## 当前限制

- `start_core`、`stop_core` 和 `restart_core` 当前只操作正式状态机骨架，尚未管理真实 mihomo Sidecar。
- 主题和语言暂存于前端本地存储，后续关卡迁移到 Rust 设置仓储。
- 单实例、窗口状态和系统托盘尚未开始。
- in-app Browser 受到本地地址访问策略限制，无法打开 `127.0.0.1:4173` 或 `localhost:4173`，本批未完成浏览器视觉验收。

## 验证命令

```powershell
npm run check
cargo fmt --manifest-path src-tauri/Cargo.toml -- --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml
npm run tauri -- build --no-bundle
```

## 验证结果

- Prettier 格式检查通过。
- ESLint 静态检查通过。
- Vitest 运行 1 个测试文件，2 项测试全部通过。
- TypeScript 检查和 Vite 生产构建通过。
- Rust 格式检查通过。
- Clippy 在 `-D warnings` 条件下通过。
- Rust 运行 10 项单元测试和 1 项真实 Sidecar 集成测试，全部通过。
- Tauri release 构建通过。
- release 产物：`src-tauri/target/release/clashz.exe`。
- release 产物大小：16,324,096 字节。
- release SHA-256：`0956A1C8F8462D161EA0D0DBD6B790E2B0883328BC8663914CB1C5C53B9F8832`。
- npm 安装审计报告 0 个已知漏洞。
- 独立执行 `npm audit` 时受网络和沙箱 npm 缓存权限限制而失败，未将该次执行记为通过。

## 结论

阶段 1 关卡一至关卡三的首批基础实现已完成并通过自动化检查。由于真实 Sidecar 和桌面视觉验收尚未完成，本记录标记为有限通过；这些限制不阻塞进入路径、设置、Secret 和真实核心管理关卡。
