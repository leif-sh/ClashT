# 阶段 1 路径与设置验证

> 状态：通过  
> 建立日期：2026-06-13  
> 对应关卡：阶段 1 关卡四

## 实现范围

- 由 Rust 统一解析应用数据根目录。
- 启动时创建 `config`、`data`、`logs`、`cache` 和 `runtime` 目录。
- 设置文件固定为 `config/settings.json`。
- 设置包含版本、主题、语言、启动核心偏好和关闭到托盘偏好。
- 写入使用临时文件、同步、旧版本备份和替换流程。
- 损坏设置保存为 `settings.json.corrupt`，然后恢复安全默认值。
- 前端主题和语言已从 localStorage 迁移到 Rust 设置 Commands。

## Commands 与 Event

```text
get_app_settings
update_app_settings
app://settings-changed
```

## 验证重点

- 首次加载自动创建默认设置。
- 更新后重新加载可恢复相同设置。
- 损坏 JSON 会备份并恢复默认值。
- 不支持的设置版本会按损坏设置处理。
- 前端不直接访问设置文件。

## 实机验证结果

- release 应用启动后成功创建 `%APPDATA%\com.clashz.desktop`。
- `config/settings.json` 自动生成，文件大小 120 字节。
- `data/controller.secret` 自动生成。
- 目录服务在启动阶段完成初始化，失败会阻止应用进入不完整状态。

## 已知限制

- 设置迁移目前只有版本 1 的拒绝与恢复策略，尚未存在历史版本迁移函数。
- `start_core_on_launch` 将在桌面生命周期关卡接入。
- `close_to_tray` 将在系统托盘关卡接入。
