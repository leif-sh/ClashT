# 阶段 2：Profile Commands、Events 与管理界面验证

> 验证日期：2026-07-15
> 对应关卡：阶段 2 关卡五
> 状态：通过

## 完成内容

- 新增 Profile 公共 DTO，包含脱敏来源、状态、版本、流量、到期和活动标识，不包含完整订阅 URL、私有记录或 YAML 正文。
- 新增列表、详情、创建订阅、编辑订阅、导入本地 YAML、重命名、删除和手动更新 Commands。
- 名称、订阅 URL、更新间隔和 UUID 在 Rust Command 边界再次校验。
- 下载、导入、生成和真实 mihomo 校验在阻塞任务中执行，不占用 UI 线程。
- 新增列表变更、更新进度和操作失败 Events；负载只包含 Profile ID、离散阶段、百分比和公共错误。
- 新增原生 YAML 文件选择器，Capability 仅开放 `dialog:allow-open`，文件内容仍由 Rust 校验和复制。
- 新增 `/profiles` 路由、侧栏入口、订阅创建、本地导入、编辑、手动更新、删除、状态和用量展示。
- 新增 HTTP 非阻断安全警告、危险操作确认、操作中按钮禁用和中英文文案。
- 增补响应式浅色/深色样式，沿用现有主题变量。

## 边界说明

- 完整订阅 URL 仅写入受权限保护的 `private.json`；前端编辑订阅时只提交新地址，永远无法读回旧地址。
- 本地文件选择取消返回空结果，不创建错误 Profile。
- 候选配置通过真实 mihomo 校验后才显示“配置已保存”。
- 运行时 Profile 切换需要关卡六的活动配置事务、热加载和失败回滚保证；因此 `switch_profile`、活动变更 Event 和切换按钮在关卡六一并启用。

## 自动化验证

执行：

```powershell
cargo fmt --manifest-path src-tauri/Cargo.toml -- --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml
node node_modules/eslint/bin/eslint.js .
node node_modules/vitest/vitest.mjs run
node node_modules/typescript/bin/tsc
node node_modules/vite/bin/vite.js build
```

结果：

- 63 项 Rust 单元测试通过。
- 3 项固定 mihomo Sidecar 集成测试通过。
- 4 项前端单元测试通过。
- Rust 格式检查和 Clippy 零警告通过。
- ESLint、TypeScript 编译和 Vite 生产构建通过。

## 关键测试

- Command 边界拒绝超过 80 个字符的名称和超过 2048 个字符的 URL。
- Profile DTO 序列化快照不存在 `source_url` 或 YAML 字段，仅保留脱敏来源。
- Profile 列表空状态可见，列表仅渲染脱敏订阅地址。
- 订阅和本地候选继续复用关卡三、四的大小限制、协议限制、YAML 生成和真实 mihomo 验证测试。
- 核心 50 轮启动停止集成测试继续通过，新增 UI 与 Dialog 插件没有破坏核心生命周期。

## 结论

用户现在可以通过中英文管理页面创建、导入、编辑、更新、重命名和删除 Profile，前端只能观察公共 DTO 与脱敏错误。关卡六将在此命令和事件边界上补齐可回滚的活动 Profile 切换。
