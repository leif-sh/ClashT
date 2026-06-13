# 阶段 1 Controller Secret 验证

> 状态：通过  
> 建立日期：2026-06-13  
> 对应关卡：阶段 1 关卡五

## 实现范围

- 使用操作系统安全随机源生成 32 字节随机数据。
- 使用 64 位十六进制字符串保存 Secret。
- Secret 固定保存在 Rust 管理的应用数据目录。
- 首次启动生成，后续启动复用。
- 空值、弱值和损坏值会备份为 `controller.secret.invalid` 并重新生成。
- Secret 不通过 Command、Event 或前端状态返回。
- `get_app_info` 只返回 Secret 是否准备完成的布尔值。

## 验证重点

- 新 Secret 长度为 64 个十六进制字符。
- 同一路径重复加载得到同一个 Secret。
- 损坏 Secret 被备份并替换。
- 错误 DTO 不包含 Secret 或 Secret 文件的绝对路径。
- Windows ACL 关闭权限继承，只保留当前进程安全主体的完全控制。

## 实机验证结果

- Secret 文件：`%APPDATA%\com.clashz.desktop\data\controller.secret`。
- 文件长度：64 字节。
- 格式检查：64 位十六进制字符串。
- ACL 所有者：`lingPC\leif`。
- 权限继承：已关闭。
- ACL 访问主体：仅 `lingPC\leif`，非继承完全控制。

## 后续任务

- Secret 尚未写入 mihomo 运行配置，因为固定版本 Sidecar 和配置模板尚未进入仓库。
