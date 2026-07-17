# clashT 数字 Beta 版本契约设计

> 日期：2026-07-18
> 状态：已批准，等待文档复核

## 背景

clashT 阶段六原计划使用 `0.1.0-beta.1`。真实 Windows x64 签名构建证明，Tauri 的 MSI/WiX 打包器要求可选预发布标识只能包含不大于 `65535` 的数字，因此该版本能生成 NSIS，却无法生成 MSI。

## 决策

所有发布版本统一采用 `MAJOR.MINOR.PATCH-N`，首个 Beta 为 `0.1.0-1`，Git 标签为 `v0.1.0-1`。后续 Beta 依次使用 `0.1.0-2`、`0.1.0-3`。GitHub Release 继续标记为 Prerelease，展示名称继续包含 `Beta`，滚动更新通道继续使用 `beta-channel`。

`N` 必须满足以下约束：

- 十进制正整数，范围为 `1` 至 `65535`。
- 不允许前导零。
- 同一 `MAJOR.MINOR.PATCH` 下必须严格递增。

## 同步范围

以下版本源必须完全一致：

- `package.json`
- `package-lock.json` 根包
- `src-tauri/Cargo.toml`
- `src-tauri/Cargo.lock` 中的 clashT 根包
- `src-tauri/tauri.conf.json`

标签触发器接受候选 `v*-*`，随后由版本契约脚本严格验证 `vMAJOR.MINOR.PATCH-N`；无前导 `v`、缺失数字预发布段、`N` 为零、带前导零、超出 MSI 上限或与任一版本源不一致时，发布必须在构建前失败。

## 发布与更新行为

- MSI、NSIS、updater 压缩包、签名和 `latest.json` 使用同一个应用版本，不设置独立 WiX 版本映射。
- `latest.json.version` 保持 `MAJOR.MINOR.PATCH-N`，由 Tauri Updater 按 SemVer 比较。
- 固定端点仍为 `https://github.com/leif-sh/clashT/releases/download/beta-channel/latest.json`。
- 版本化 Release 仍为 GitHub Prerelease；`beta-channel` 仍只承载滚动更新清单。

## 错误处理

- 版本契约失败时不创建 Draft Release。
- MSI 不可接受的版本必须由本地脚本和 CI 校验提前拒绝，不能等到 WiX 打包阶段。
- 不允许为绕过 MSI 限制而取消 MSI、改用独立安装器版本或跳过版本一致性检查。

## 验证

- 为合法的 `v0.1.0-1`、后续递增版本和五方一致性添加测试。
- 为旧格式 `v0.1.0-beta.1`、零、前导零、超过 `65535`、缺失 `v` 和版本不一致添加拒绝测试。
- 更新发布资产与 `latest.json` 测试夹具。
- 执行前端检查、Node 发布契约、Rust 检查和 GitHub Actions 语义检查。
- 使用真实 Tauri 私钥完成 Windows x64 签名构建，要求 MSI、NSIS、两个 updater 归档及对应 `.sig` 均存在。
