# 阶段 3：Windows 人工网络矩阵

> 验收日期：2026-07-17
>
> 环境：Windows x64，原生 Release EXE
>
> 当前结论：**部分通过；PAC/自动检测恢复存在阻断缺陷**

## 验收产物

- Release EXE：`src-tauri/target/release/clasht.exe`
- SHA-256：`7504068EC210E76FF03776A18CB39133B8BA5C338865110ED2E68832A4FE2063`
- 测试 Profile：仓库内无凭据的 DIRECT 固定夹具；验收记录不包含用户代理地址、订阅地址或节点凭据。
- 每项代理测试均以真实用户 Internet Settings 为准，并在结束后用脱敏快照哈希确认恢复。

## 已通过

### 系统代理关闭状态往返

- 初始 `ProxyEnable=0`，clashT、mihomo 和 Proxy Guard 均不存在。
- 从 Proxies 页面启用系统代理后，真实用户注册表写入 `ProxyEnable=1`，代理指向 clashT 回环 `mixed-port`，Proxy Guard 进入 `applied`。
- 浏览器成功访问 `https://example.com/`；mihomo 日志记录该连接经固定 DIRECT Profile 的 `Proxy[DIRECT]` 处理，证明流量实际经过 clashT，而不是只更新 UI。
- 页面恢复系统代理后，`ProxyEnable=0`、Guard 删除，恢复快照 SHA-256 与启用前一致。

### 已有手动代理状态往返

- 临时启用用户已有的手动代理字段，clashT 查询状态为 `unmanaged` 且 `enabled=true`，页面显示“外部代理已启用”。
- clashT 接管并恢复后，原手动代理五字段快照 SHA-256 与接管前一致。
- 验收结束后再次恢复到最初的系统代理关闭快照，未在证据中记录原代理地址或绕过列表正文。

### 外部程序修改代理

- clashT 管理代理期间，将代理服务器临时修改为本机无服务测试端口。
- 等待 3 秒对账周期后，外部值仍被保留，clashT 没有覆盖该值；页面明确显示“所有权已丢失”。
- 按 Guard 中的原始快照完成人工恢复并清理 Guard，最终快照哈希回到验收前基线。

### 核心异常退出与恢复

- clashT 管理系统代理时强制结束 mihomo。
- 500 ms：系统代理已关闭，mihomo 尚未恢复。
- 1,000 ms：新 mihomo 已启动，系统代理仍关闭。
- 1,500 ms：新核心健康后，系统代理才按会话意图重新启用。
- 结果证明恢复顺序为“先撤销不可用代理，再恢复核心，健康后重新启用”。

### 客户端强制结束后启动恢复

- clashT 管理代理期间强制结束客户端；结束后 `ProxyEnable=1` 且 Guard 保留，mihomo 子进程已退出。
- 新实例启动约 1,000 ms 后恢复 `ProxyEnable=0`，约 1,500 ms 后删除 Guard。
- 6 秒观察窗口内没有 mihomo 残留，系统代理最终快照哈希与验收前基线一致。

## 阻断缺陷

### PAC 与自动检测恢复失败

复现步骤：

1. 在真实用户 Internet Settings 中设置本机占位 PAC URL，并设置 `AutoDetect=1`，保持手动代理关闭。
2. 从 clashT 启用系统代理。
3. 观察启用后的读回与自动恢复。

实际结果：

- Proxy Guard 正确保存了原始 PAC 和 `AutoDetect=true`，应用快照也保留这些字段。
- Windows 刷新后，真实注册表中的 `AutoDetect` 值消失。
- clashT 读回发现当前值与应用快照不一致，尝试恢复；恢复后再次读回仍缺少 `AutoDetect`，Guard 卡在 `restoring`。
- 页面显示“无法恢复启用 clashT 前的系统代理。请检查 Windows 代理设置。”

期望结果：

- PAC 与自动检测状态在接管、读回和恢复后保持一致；Guard 能完成恢复并删除。

清理结果：

- 已停止测试进程，删除仅本次测试创建的占位 PAC、`AutoDetect` 和卡住的 Guard。
- `ProxyEnable=0`，clashT 与 mihomo 均未运行，最终代理快照 SHA-256 与验收前基线一致。

该问题影响阶段 3 的真实 Windows 初始状态恢复要求，在修复并回归前，阶段 3 不能标记为完全通过。

## 仍待人工执行

- 含 Unicode 和长绕过列表的真实 Internet Settings 往返，以及超限写入前拒绝。
- 代理受管期间的物理 Wi-Fi/有线切换。
- Windows 睡眠与恢复后的立即对账。
- 原生 Release 托盘中的节点、模式、系统代理快捷操作，以及中英文、浅色和深色复核。
