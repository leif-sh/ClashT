# 阶段 1：核心自动恢复与日志验证

## 实现状态

- 核心进程异常退出后最多自动恢复 3 次。
- 恢复退避时间依次为 1 秒、2 秒、3 秒。
- 手动启动或重启会重置自动恢复计数。
- 核心标准输出、标准错误和进程错误写入 `logs/mihomo.log`。
- 日志达到 5 MiB 后轮转为 `mihomo.log.1`。
- 写入日志前会脱敏当前 Controller Secret。

## 已完成验证

- Controller Secret 脱敏单元测试通过。
- Rust 单元测试、mihomo Sidecar 集成测试和 Clippy 检查通过。
- 连续 50 次 mihomo 启动、健康检查、停止、进程回收和运行目录清理通过。
- 压力测试结束后未检测到 mihomo 残留进程。
- Windows Job Object 关闭终止子进程单元测试通过。
- 强制终止 clashT 后，受管 mihomo 在 3 秒内退出，残留数量为 0。
- 前端格式检查、ESLint、单元测试和生产构建通过。

## 尚待验证

- Windows 托盘交互、关闭到托盘和窗口状态恢复的人工验证。
- ARM64 目标环境下的编译与运行验证。

## 缺陷修复记录

- 修复前：clashT PID `21092` 被强制终止后，mihomo PID `27524` 仍然存活。
- 修复方式：使用 Windows Job Object 和 `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` 绑定核心生命周期。
- 修复后：clashT PID `18528` 被强制终止后，mihomo PID `27040` 在 3 秒内退出，残留数量为 0。
- 两次测试均已恢复原设置并清理测试进程。

## 结论

阶段 1 的自动恢复、日志和核心进程生命周期保护均已实现。50 轮核心启停压力测试与客户端强制终止测试通过。
