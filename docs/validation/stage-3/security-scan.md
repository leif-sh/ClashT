# 阶段 3：敏感信息扫描

> 扫描日期：2026-07-16
> 状态：自动化扫描通过

## 扫描范围

- Windows x64 Release 可执行文件。
- Vite `dist/` 生产资源。
- `docs/validation/stage-3/` 验收记录。
- 节点目录 DTO、Controller 错误、测速 Event、系统代理 Guard 与普通核心日志的结构性测试。

## 扫描方法与结果

使用测试源码中的订阅 Token、Controller 响应、Controller Secret 与核心日志金丝雀组合扫描 Release EXE、前端产物和阶段 3 验收文档；另对验收文档扫描 URL 查询凭据及密码/Secret 字段模式。

两组扫描均无匹配。具体金丝雀只保留在测试源码，避免验收记录自身产生误报。

## 结构性证据

- 在线和离线节点目录只序列化节点名、类型、离散可用状态与延迟，不包含服务器、端口、密码或 UUID。
- Controller Secret 只用于本地回环 Controller，Controller 错误正文不穿过 Command 边界。
- 测速 URL 与超时由 Rust 固定；Event 只包含任务/Profile ID、节点名、离散结果、稳定错误码和计数。
- Profile DTO 继续使用掩码订阅地址；完整地址只保存在权限收紧的私有文件。
- Proxy Guard 保存 Windows 代理结构快照，不保存订阅、节点或 Controller 凭据。
- 普通核心日志在写入前替换 Controller Secret，Debug 输出对私有 Profile 固定脱敏。

## 结论

未发现订阅凭据、节点认证字段、Controller Secret、Controller 错误正文或配置正文进入 Release 前端资源、公共 DTO/Event、普通日志或阶段 3 验收记录。
