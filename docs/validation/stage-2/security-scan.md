# 阶段 2：敏感信息扫描

> 扫描日期：2026-07-15
> 状态：通过

## 扫描范围

- Windows x64 Release 可执行文件。
- Vite `dist/` 生产前端资源。
- `docs/validation/stage-2/` 验收记录。
- Command DTO、Event 负载、Debug 输出和核心日志相关单元测试。

## 金丝雀与模式

扫描测试中使用的五组专用 Token、Controller Secret 和 URL 参数金丝雀。验收文档另扫描敏感查询参数、密码字段和值形 UUID 模式。具体金丝雀只保留在测试源码，避免验收记录自身产生误报。

```powershell
rg -a -n "<five test canary alternatives>" <release-exe> dist docs/validation/stage-2
rg -n "<credential field patterns>" docs/validation/stage-2
```

两项扫描均无匹配。测试夹具和 Rust 测试源码是金丝雀允许出现的位置，不进入 Release 产物。

## 结构性证据

- 完整订阅 URL 仅保存在权限收紧的 `private.json`。
- `ProfileDto` 序列化快照不存在 `source_url` 或 YAML 正文。
- 私有记录 Debug 输出固定显示 `[REDACTED]`。
- Controller Secret 在核心日志写入前替换为 `[REDACTED]`。
- Command/Event 错误只使用稳定公共错误码和固定摘要。
- YAML、mihomo 和网络错误不回显配置正文、响应正文或来源 URL。

## 结论

扫描与结构性测试未发现订阅 Token、节点凭据、Controller Secret 或配置正文进入前端、普通日志、验收记录或 Release 文本资源。
