# clashT 阶段 6：Windows x64 Beta 发布与更新详细开发计划

> 文档版本：0.1
> 更新日期：2026-07-19
> 上级规划：`docs/clasht-development-plan.md`
> 已批准规格：`docs/superpowers/specs/2026-07-17-stage-6-windows-beta-release-design.md`
> 前置阶段：`docs/stage-4-monitoring-diagnostics-plan.md`
> 前端规范：`design/FRONTEND_DESIGN_PROMPT.md`
> 阶段目标：以 Git 标签为唯一发布入口，完成可签名验证、可追溯、可安全失败的 Windows x64 Beta 安装与应用内更新闭环
> 阶段状态：客户端更新、发布流水线与真实 Windows x64 签名构建完成；等待 `v0.1.0-1` 远端发布和应用内升级闭环验收

## 0. 设计结论

阶段 6 首个增量采用以下关键方案：

1. 首个发布版本为 `0.1.0-1`，标签格式固定为 `vMAJOR.MINOR.PATCH-N`。标签、`package.json`、`src-tauri/Cargo.toml` 和 `src-tauri/tauri.conf.json` 的版本必须完全一致。
2. GitHub Actions 只由 `v*-*` 标签触发发布，不提供会绕过标签与版本校验的手动发布入口。
3. 每个 Beta 版本先创建 GitHub Draft Release，在所有资产和清单校验通过后再公开为 Prerelease；不允许不完整资产先对客户端可见。
4. 每个版本使用不可变的版本化 Prerelease。另建永久 `beta-channel` Prerelease，仅托管滚动 `latest.json`，解决 GitHub `releases/latest` 不选择 Prerelease 的通道发现问题。
5. Tauri Updater 端点固定为 `https://github.com/leif-sh/clashT/releases/download/beta-channel/latest.json`。客户端不接受用户输入、Profile 数据或运行时参数提供的更新地址。
6. 使用官方 Tauri Updater。NSIS 与 MSI 均发布并签名，但单架构 `latest.json` 固定引用 NSIS，避免同一平台键产生歧义。
7. updater Ed25519 私钥只保存于 GitHub `beta-release` Environment Secrets；公钥内容直接写入 `tauri.conf.json`。签名验证不可关闭，也不允许 HTTP 回退。
8. Beta 安装包暂不做 Windows Authenticode。设置页和发布说明必须明确 Windows 可能显示未知发布者警告，不能把 updater 签名描述成 Authenticode。
9. 前端通过独立 `updates` 模块管理检查、下载、确认和安装状态。页面不保存原始插件对象，不直接拼接下载地址，也不使用 `dangerouslySetInnerHTML` 渲染发布说明。
10. 一次会话自动检查最多一次；设置页可手动检查。自动检查失败不弹阻塞对话框，不影响 mihomo、Profile 或系统代理。
11. 下载和安装拆为两个用户动作。用户先确认下载；下载完成后再次确认“安装并重启”。不授予 `updater:allow-download-and-install`，避免绕过第二次确认。
12. 安装前由 Rust 的 `UpdateInstallGuard` 串行阻止新的核心、Profile、节点、模式和系统代理写操作，然后恢复受管系统代理、停止 mihomo、停止实时监控并记录安全关闭结果。
13. Windows updater 执行安装时会自动退出应用。`ExitRequested` 必须识别已经准备完成的更新安装，避免再次执行会清除恢复意图或覆盖错误的普通退出流程。
14. 若安装调用在应用仍存活时失败，前端调用 `abort_update_install`；Rust 根据准备快照尝试恢复核心与系统代理意图并解除写操作门禁。
15. 发布流水线同时生成 SHA-256、前端和 Rust SBOM、第三方许可证材料、固定 mihomo 元数据及源码获取说明。
16. 阶段 3 的真实 Windows 网络矩阵仍是 Beta 对外测试前的阻断条件。阶段 6 自动化不能替代、跳过或误标该人工证据。

## 1. 阶段目标

阶段 6 将当前可本地构建的 Windows 客户端转化为可重复发布和安全升级的 Beta 产品。完成后，维护者只需准备一致的版本号并推送合法标签，CI 即可生成内容完整的 GitHub Prerelease；用户可以在设置页发现更新、查看发布信息、下载、确认安装，并在安装前安全退出代理运行状态。

本阶段不是简单添加一个“检查更新”按钮。发布、签名、清单、应用生命周期、供应链材料和人工升级验证必须形成同一闭环，避免以下问题：

- 标签与应用内版本不一致，导致 updater 重复提示、拒绝升级或发布错误资产。
- GitHub Prerelease 无法通过 `/releases/latest/` 被 Beta 客户端发现。
- Release 已公开但安装包、签名、`latest.json` 或合规材料缺失。
- 更新私钥进入仓库、缓存、构建日志或可下载的 workflow artifact。
- 前端直接调用 `downloadAndInstall`，绕过二次确认和系统代理恢复。
- Windows 安装器自动退出时，现有 `ExitRequested` 再次执行普通停止并吞掉错误。
- 更新失败后核心、系统代理或全局写操作门禁无法恢复。
- 发布说明以 HTML 注入页面，或超大正文阻塞设置页。
- GitHub Action 使用移动标签且权限过宽，扩大供应链风险。
- SBOM、许可证、源码标签和固定 mihomo 元数据无法对应到同一构建。

### 1.1 必须完成

- `0.1.0-1` 版本基线及五方版本一致性校验。
- Tauri Updater、Process 插件、固定 Beta 端点、公钥和最小 Capability。
- `UpdateInstallGuard`、安装前安全关闭和失败恢复命令。
- 会话级更新状态机、自动检查、手动检查、下载进度和两次确认。
- Settings 更新面板、中英文、键盘、深浅主题和窄窗口适配。
- 标签触发的 Windows x64 CI、Draft Release、资产校验和 Prerelease 发布。
- 永久 `beta-channel/latest.json` 发布与完整性验证。
- 作为 Tauri v2 updater 载荷的 MSI、NSIS、各自同名 `.sig`、SHA-256、SBOM、许可证和源码追溯材料。
- 从上一测试 Beta 到当前 Beta 的真实应用内升级验证。
- 阶段 3 人工网络矩阵、安装、升级、卸载和安全失败证据归档。

### 1.2 用户可见能力

- 用户可在设置页查看当前应用版本和 Beta 状态。
- 应用启动完成后静默检查一次更新，不中断代理主流程。
- 用户可手动检查并看到“已是最新版本”“发现更新”或可重试错误。
- 发现更新后展示目标版本、发布日期、纯文本发布说明和下载信息。
- 用户确认后开始下载，并看到确定进度或不确定进度状态。
- 下载完成后，用户再次确认安装并重启。
- 系统代理无法安全恢复时，安装被拒绝并显示明确处理建议。
- 更新失败后，用户可以重试，现有 Profile 和设置不被破坏。

### 1.3 不在首个 Beta 增量实现

- Windows Authenticode、EV 证书或 SmartScreen 信誉建设。
- Stable、Nightly、自定义通道或用户切换更新源。
- Windows ARM64、macOS、Linux 构建与更新。
- 正式 `1.0.0`、强制更新、灰度比例或服务端动态发布策略。
- mihomo 独立在线更新、降级或多版本回滚。
- 差分更新、P2P 下载、后台预下载或静默强制安装。
- 自定义更新服务器、遥测、崩溃上传或自动回传安装结果。
- 实验性 TUN、Windows Service 及其卸载清理。

## 2. 当前基线与约束

### 2.1 仓库现状

阶段 6 开始时的事实基线：

- `package.json`、`src-tauri/Cargo.toml` 和 `src-tauri/tauri.conf.json` 均为 `0.0.1`。
- Rust `get_app_info` 返回 `stage_4`，TypeScript `AppInfo.stage` 仍错误限定为 `stage_2`。
- 仓库没有 `.github/workflows/`，也没有 `scripts/` 发布工具目录。
- `tauri.conf.json` 只配置通用 bundle 和 mihomo Sidecar，没有 updater、公钥、端点或签名更新安装器配置。
- `Cargo.toml` 和前端依赖均没有 updater/process 插件。
- `capabilities/default.json` 只有 `core:default` 与文件对话框权限。
- `src-tauri/src/lib.rs` 的 `ExitRequested` 直接调用 `run_from_app(...Stop)` 并忽略结果。
- 托盘退出和前端 `quit_app` 都只调用 `app.exit(0)`，最终依赖 `ExitRequested` 清理。
- `run_from_app(...Stop)` 会取消测速、恢复系统代理、停止核心、停止监控并发出状态事件，可作为更新安全关闭的基础，但其普通停止语义会清除系统代理意图，不能原样用于可失败的安装准备。
- `ProfileScheduler` 只有 Drop 取消，没有运行时暂停；诊断导出注册表只有单任务取消，没有取消全部或等待收口能力。
- 固定 Sidecar 为 mihomo `v1.19.27`，x64 二进制 SHA-256 已记录于 `src-tauri/binaries/manifest.json`。
- Git 远端为 `https://github.com/leif-sh/clashT.git`。

### 2.2 外部约束

- Tauri updater 更新签名不可关闭；构建时必须提供 `TAURI_SIGNING_PRIVATE_KEY`，可选密码由 `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` 提供。
- Windows 执行 updater 安装步骤时应用会自动退出，安全关闭不能延后到安装调用之后。
- GitHub 普通 Latest Release 语义不包含 Prerelease，因此 Beta 客户端需要独立稳定通道指针。
- GitHub-hosted `windows-latest` 的具体 Windows Server 镜像可变化，工作流必须记录 Runner 镜像和工具版本，不能把 Runner 名称当成产品支持矩阵证明。
- Beta 不做 Authenticode，真实用户安装会遇到发布者警告；这属于已接受限制，不得在验收中误报为签名缺失。
- 发布私钥与 GitHub 仓库管理是外部部署输入；计划实现必须提供检查和文档，但不能把真实私钥写入测试夹具或仓库。

### 2.3 阶段 3 遗留条件

- `docs/validation/stage-3/completion.md` 保持真实状态。
- 对外 Beta 前必须完成真实系统代理初始状态恢复、真实代理流量、Wi-Fi/有线切换、睡眠恢复和原生 Release 托盘复核。
- 阶段 6 修改退出与系统代理恢复路径后，必须重跑阶段 3 的相关自动化，并执行人工矩阵，不能只复用旧证据。

## 3. 成功条件与不变量

### 3.1 可验证成功条件

- 合法标签 `v0.1.0-1` 与五方版本一致时，流水线完成；任一版本不一致时在构建前失败。
- 非 Beta 标签、无效 SemVer、非 `master` 可达提交或已存在冲突 Release 时拒绝发布。
- Release 公开前，MSI、NSIS、各自同名 `.sig`、`latest.json`、SHA-256、SBOM、许可证和源码说明全部存在并通过校验。
- `beta-channel/latest.json` 的版本、URL 和签名与刚公开的版本化 Prerelease 完全一致。
- 启动自动检查一次会话最多发起一次网络请求；手动检查可在完成后再次发起。
- 同一时刻最多有一个检查、下载或安装任务。
- 更新清单不可达、超时或无更新时，核心与系统代理保持当前状态。
- 发布说明最多接收 16 KiB 纯文本，超出部分截断并显示说明，不解析 HTML。
- 下载进度采用累计字节并做饱和运算；未知总长度时不显示虚假百分比。
- 下载完成前不能进入安装准备；安装准备完成前不能调用 updater `install`。
- 系统代理恢复失败时 updater 安装调用次数为零。
- 安装调用失败且应用仍存活时，`abort_update_install` 可以解除写门禁，并按准备快照恢复可恢复状态。
- 从上一测试 Beta 经应用内更新后，新版本启动、Profile、设置、日志和系统代理状态符合预期。

### 3.2 不变量

1. 更新端点、公钥和安装模式只能来自编译时受控配置，不来自用户输入或远端 Profile。
2. 私钥、私钥密码和完整 GitHub Token 不进入仓库、日志、缓存、诊断包或普通 workflow artifact。
3. 前端不持有更新签名信任决策；签名验证由 Tauri Updater 执行。
4. 不允许降级或同版本安装；使用 Tauri 默认 `update.version > current.version` 比较。
5. 自动检查失败不得改变核心、Profile、网络或系统代理状态。
6. 下载不自动触发安装；安装必须经过独立用户确认。
7. `updater:allow-download-and-install` 不进入 Capability。
8. 更新安装准备期间，所有会修改核心、Profile、节点选择、运行模式、LAN 或系统代理的入口必须被统一门禁拒绝。
9. 安装准备不得在持有 `CoreManager`、Profile 仓储或系统代理锁时等待网络下载。
10. Proxy Guard 恢复失败必须阻止安装，不得清除或伪造恢复证据。
11. `ExitRequested` 的更新安装路径和普通退出路径必须幂等，不能重复恢复系统代理或启动第二次停止。
12. Release 公开与 `beta-channel` 更新按顺序执行；通道指针不能先于版本资产公开。
13. Release 资产 URL 必须指向当前仓库、当前版本标签和 HTTPS，不允许外部任意下载域名。
14. 发布失败不得修改旧的 `beta-channel/latest.json`；旧客户端继续看到最后一个完整 Beta。
15. 阶段 6 证据不包含私钥、公钥私密备份位置、用户目录、订阅 URL、Controller Secret、节点凭据或真实系统代理原值。

## 4. 总体架构

```text
AppProviders
    |
UpdateProvider ---------------- Settings / UpdatePanel
    |                                  |
    | check / download / install       | state + confirmations
    v                                  v
Tauri Updater Plugin            shared/api/update.ts
    |                                  |
    | HTTPS + Ed25519                   | prepare / abort
    v                                  v
beta-channel/latest.json       Rust UpdateInstallGuard
    |                                  |
    | versioned asset URL               +-- mutation gate
    v                                  +-- ProfileScheduler pause
v0.1.0-N Prerelease               +-- diagnostics cancel
  MSI / NSIS / same-name sig            +-- Proxy Guard restore
  hashes / SBOM / licenses              +-- CoreManager stop
                                       +-- Monitoring unavailable

Git tag v*-*
    |
GitHub Actions
    +-- version + quality gates
    +-- Draft Release build/sign
    +-- compliance + asset validation
    +-- publish versioned Prerelease
    +-- replace beta-channel/latest.json
```

### 4.1 责任边界

| 单元                 | 责任                                            | 不负责                                   |
| -------------------- | ----------------------------------------------- | ---------------------------------------- |
| `UpdateProvider`     | 会话去重、状态机、自动/手动检查、下载与安装编排 | 修改系统代理、停止核心、决定签名是否可信 |
| `UpdatePanel`        | 展示真实状态、获取两次确认、提供重试            | 直接调用插件、拼接 URL、持久化更新对象   |
| Tauri Updater        | 获取固定清单、版本比较、签名验证、下载和安装    | clashT 业务安全关闭                      |
| `UpdateInstallGuard` | 写门禁、准备快照、安装前安全关闭、失败恢复      | 网络下载、Release 选择                   |
| 发布脚本             | 版本、资产、清单、哈希、元数据验证              | 访问运行时用户数据                       |
| GitHub Actions       | 质量链、签名构建、Draft/Prerelease 和通道发布   | 生成或长期保存私钥                       |

## 5. 版本、标签与 Beta 通道契约

### 5.1 版本来源

首个实现提交把以下文件统一到 `0.1.0-1`：

- `package.json`
- `package-lock.json` 根包版本
- `src-tauri/Cargo.toml`
- `src-tauri/Cargo.lock` 中 clashT 根包版本
- `src-tauri/tauri.conf.json`

版本校验脚本读取前三个声明源和锁文件派生值，不修改文件。脚本必须对缺失字段、非字符串、前导/尾随空白和不合法 SemVer 明确失败。

`src-tauri/tauri.conf.json` 作为 Tauri bundle 的运行版本来源，但不把其默认为“唯一事实来源”；发布前必须验证所有生态文件一致，避免 npm、Cargo 和安装器元数据分叉。

### 5.2 标签规则

- 接受：`v0.1.0-1`、`v0.1.0-2`、`v0.2.0-1`。
- 拒绝：`0.1.0-1`、`v0.1.0`、`v0.1-1`、`v0.1.0-0`、`v0.1.0-01`、`v0.1.0-65536`、`v0.1.0-beta.1`。
- `N` 为 `1` 至 `65535` 范围内、无前导零的正整数，以满足 MSI ProductVersion 约束。
- 标签去掉前导 `v` 后必须与应用版本完全一致。
- 发布提交必须可从 `origin/master` 到达；工作流使用完整历史验证祖先关系。

### 5.3 版本化 Release

- Release 标签与触发标签相同。
- 标题为 `clashT <version> Beta`。
- 先创建 Draft，资产校验通过后设置 `draft=false`、`prerelease=true`。
- 已存在同标签的公开 Release 时拒绝覆盖。
- 已存在同标签 Draft 时，只允许同一 commit 的幂等重跑；不得把不同 commit 资产混入同一 Release。

### 5.4 `beta-channel` Release

`beta-channel` 是固定通道指针，不是用户安装版本：

- 首次发布时自动创建永久 Prerelease `beta-channel`。
- 只托管当前有效的 `latest.json` 和可选的 `channel-metadata.json`，不复制安装包。
- `latest.json` 内 URL 指向版本化 Prerelease 的不可变资产。
- 只有版本化 Release 公开并再次远程验证后，才使用 `--clobber` 替换通道清单。
- 替换失败时工作流失败，但保留旧通道清单；提供只重试通道发布步骤的幂等脚本，不重新签名或重建资产。

## 6. Tauri 配置、依赖与权限

### 6.1 依赖

增加并锁定兼容版本：

- Rust：`tauri-plugin-updater >= 2.10.0, < 3`
- Rust：`tauri-plugin-process` 与当前 Tauri 2 主版本一致
- 前端：`@tauri-apps/plugin-updater` 与 Rust 插件兼容
- 前端：`@tauri-apps/plugin-process` 与当前 Tauri 2 主版本一致

新增依赖必须记录准确版本、来源和许可证，更新 `Cargo.lock`、`package-lock.json`，并进入 cargo/npm 许可证和 SBOM 输出。

### 6.2 `tauri.conf.json`

配置：

- `bundle.targets`: 明确为 `['nsis', 'msi']`，不再用含义过宽的 `all`。
- `bundle.createUpdaterArtifacts`: `true`，因为项目没有 Tauri v1 updater 迁移用户。
- `plugins.updater.pubkey`: Tauri signer 生成的完整公钥内容，不是路径。
- `plugins.updater.endpoints`: 只包含 `https://github.com/leif-sh/clashT/releases/download/beta-channel/latest.json`。
- `plugins.updater.windows.installMode`: `passive`，保留安装进度并避免无反馈 quiet 模式。
- `dangerousInsecureTransportProtocol`: 不设置或显式为 `false`。

Tauri updater 的网络由原生插件执行，不扩大 WebView `connect-src` 到 GitHub；CSP 保持现有最小边界。

### 6.3 密钥生成与保管

- 维护者在仓库外执行 Tauri CLI `signer generate`，私钥保存在受控密码库并有离线恢复副本。
- 将公钥内容提交到 `tauri.conf.json`。
- 将私钥内容配置为 GitHub `beta-release` Environment Secret：`TAURI_SIGNING_PRIVATE_KEY`。
- 将密码配置为 `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`；即使采用空密码，也不把该值写入 workflow 正文。
- CI 在构建前只检查 Secret 是否非空，不回显长度、摘要或内容。
- 测试使用专用临时测试密钥，测试密钥明确标识且绝不用于正式 Beta。

### 6.4 Capability

`src-tauri/capabilities/default.json` 只新增：

- `updater:allow-check`
- `updater:allow-download`
- `updater:allow-install`
- `process:allow-restart`

不使用 `updater:default`，不授予 `updater:allow-download-and-install`，不加入动态 shell、文件系统或 HTTP 权限。

## 7. 更新状态模型与前端服务

### 7.1 文件边界

新增：

```text
src/features/updates/
  updateMachine.ts
  updateMachine.test.ts
  updateService.ts
  UpdateProvider.tsx
  UpdateProvider.test.tsx
  UpdatePanel.tsx
  UpdatePanel.test.tsx
src/shared/api/update.ts
```

修改：

- `src/app/providers.tsx`：在主题和设置就绪后挂载 `UpdateProvider`。
- `src/pages/settings/SettingsPage.tsx`：挂载 `UpdatePanel`。
- `src/shared/i18n/locales/zh-CN.json`、`en.json`：新增完整更新文案。
- `src/styles.css`：只增加复用现有语义令牌的更新状态、进度和确认样式。
- `src/shared/api/app.ts`：修复阶段类型并与 Rust `stage_6` 对齐。

### 7.2 状态机

状态使用可判别联合，而不是多个可能互相矛盾的布尔值：

```text
idle
checking(source: automatic | manual)
current(checkedAt)
available(metadata)
downloading(metadata, downloaded, total?)
ready(metadata)
preparing(metadata)
installing(metadata)
error(operation, publicCode, retryTarget, metadata?)
```

规则：

- 自动检查由模块级或 Provider 会话标志保证最多一次。
- `checking`、`downloading`、`preparing`、`installing` 不接受第二个同类操作。
- 手动检查只能在 `idle`、`current`、`available` 或可重试 `error` 发起。
- 新检查前关闭并丢弃旧插件 `Update` 对象，防止安装过期目标。
- 下载进度对 `Started`、`Progress`、`Finished` 做穷尽处理。
- `chunkLength` 累计使用安全整数和饱和上限；总长度缺失或为零时显示不确定进度。
- 下载完成才进入 `ready`，不能仅凭累计值等于总长度推断完成。
- 页面卸载不取消全局 Provider 状态；应用退出由 Tauri 生命周期收口。

### 7.3 更新元数据

公开给 UI 的元数据只包含：

- `version`
- `currentVersion`
- `date`
- `body` 的纯文本、最多 16 KiB 截断值
- 可用的 `contentLength`

不展示或记录下载 URL、签名正文、请求 Header、临时文件路径或插件内部错误。

### 7.4 检查与错误映射

- 自动和手动检查均使用 15 秒超时。
- 自动检查失败只更新 Provider 的非阻塞状态并写脱敏结构化日志；不抢占焦点。
- 手动检查失败显示稳定错误码：网络不可用、超时、清单无效、签名/安全错误、平台不支持、未知错误。
- 原始错误只在 Rust/Tauri 安全边界映射；前端不把任意错误字符串直接渲染给用户。
- `check()` 返回空值时进入 `current`，不把无更新当错误。

## 8. 安装前安全关闭与失败恢复

### 8.1 Rust 文件边界

新增：

```text
src-tauri/src/app_update/
  mod.rs
  guard.rs
  lifecycle.rs
src-tauri/src/commands/update.rs
```

修改：

- `src-tauri/src/lib.rs`：注册插件、管理 Guard、注册命令、区分更新安装退出。
- `src-tauri/src/commands/mod.rs`：导出 update 命令。
- `src-tauri/src/commands/core.rs`、`network.rs`、`profile.rs`、`proxy.rs`：所有写命令调用统一门禁。
- `src-tauri/src/profile/scheduler.rs`：增加暂停/恢复接口，并在取得协调锁后再次检查门禁。
- `src-tauri/src/diagnostics/mod.rs`：增加 `cancel_all`、活动计数和有界等待所需状态。
- `src-tauri/src/error.rs`：增加稳定更新错误码。

### 8.2 `UpdateInstallGuard`

Guard 状态：

```text
Idle
Preparing { version }
Prepared { version, core_was_running, proxy_intended }
Recovering { version }
```

`begin_prepare(version)` 使用原子状态转换，只允许 `Idle -> Preparing`。目标版本必须等于当前 Provider 待安装版本在命令参数中的安全副本，并满足高于当前版本的 SemVer；Rust 不据此决定签名，只用于防止错误操作和日志关联。

所有对外写命令在取得业务锁之前调用 `ensure_mutations_allowed()`。读命令、监控快照和诊断查看可继续，但 UI 在 `preparing/installing` 状态统一禁用写控件，后端门禁作为最终保障。

### 8.3 `prepare_update_install`

命令按以下顺序执行：

1. 将 Guard 从 `Idle` 转为 `Preparing`。
2. 获取 `RuntimeCoordinator`，等待当前串行写操作完成，阻止新业务写操作进入。
3. 暂停 `ProfileScheduler`，并在协调锁内二次确认没有新的调度更新开始。
4. 取消所有延迟测试和诊断导出；诊断导出最多等待 5 秒完成临时文件清理，超时则以安全失败结束准备。
5. 读取核心是否运行与系统代理意图快照。
6. 调用 `restore_for_lifecycle(true)` 恢复 clashT 管理的系统代理，同时保留内存中的重新启用意图，供安装失败恢复。
7. 若代理恢复失败，保持核心现状，恢复调度器，Guard 回到 `Idle`，返回 `update_proxy_restore_failed`。
8. 停止 mihomo。若停止失败，尝试按原意图重新启用系统代理、恢复调度器并返回稳定错误。
9. 调用 `MonitoringSupervisor::mark_unavailable`，发出核心和系统代理最新状态事件。
10. 写入结构化 `update_install_prepared` 记录，不包含下载 URL、签名或本地路径。
11. Guard 转为 `Prepared`，返回可安装确认 DTO。

准备命令不执行网络请求，不持有业务锁等待前端确认，也不调用 updater 安装。

### 8.4 调用安装

前端收到 Prepared DTO 后立即调用已下载 `Update.install()`：

- Windows 会由 updater 自动退出应用并启动安装流程。
- 若调用在当前进程中正常返回，调用 process 插件 `relaunch()`。
- `ExitRequested` 检查 Guard：Prepared 状态只记录并跳过普通 `run_from_app(...Stop)`，因为代理与核心已经安全收口。
- 若 Guard 不是 Prepared，保持现有普通退出路径。

### 8.5 `abort_update_install`

当 `install()` 抛错且应用仍存活时：

1. Guard 从 Prepared 转为 Recovering。
2. 获取 `RuntimeCoordinator`。
3. 若准备前核心运行，则启动核心并恢复监控；否则保持停止。
4. 调用 `reenable_if_intended` 恢复准备前的系统代理意图。
5. 恢复 `ProfileScheduler`。
6. 发出最新状态事件并记录稳定恢复结果。
7. 无论恢复是否完全成功，都解除全局写门禁回到 Idle；若恢复不完整，返回明确错误并依赖现有 Proxy Guard/核心恢复入口继续处理。

`abort_update_install` 必须幂等：Idle 返回当前状态，Preparing 拒绝并等待准备结束，Prepared 执行恢复，Recovering 合并到当前恢复结果。

## 9. 设置页更新体验

### 9.1 信息层级

Settings 更新区域使用现有 `panel`、`setting-row`、状态色和按钮体系，不新增顶级页面：

1. 标题与当前版本。
2. Beta 通道与“未做 Windows 代码签名”的琥珀色说明。
3. 当前状态及最近检查时间。
4. 可用版本、发布日期和发布说明。
5. 下载进度。
6. 当前状态允许的单一主操作与次要重试操作。

### 9.2 交互

- `idle/current/error`：显示“检查更新”。
- `checking`：按钮禁用并显示处理中，不改变页面布局。
- `available`：显示“下载更新”；点击本身构成第一次明确确认，并在旁边说明不会立即安装。
- `downloading`：显示字节/总量或不确定进度，不提供重复下载。
- `ready`：显示“安装并重启”；点击后打开可访问确认对话框，说明核心会停止、系统代理会恢复、应用会重启。
- `preparing/installing`：禁用页面写操作并显示明确阶段。
- 安全准备失败：保留已下载更新，可在处理问题后重新点击安装，不强制重新下载。
- 安装调用失败：执行恢复命令后显示“更新未安装，运行状态已恢复”或具体恢复警告。

### 9.3 视觉与可访问性

- 延续深海军蓝面板、冷蓝描边和克制状态色；更新区域不是营销横幅。
- 正常/最新使用薄荷青绿，处理中使用电光蓝，未签名 Beta 警告使用琥珀色，安全失败使用珊瑚红。
- 进度条同时提供文本百分比/字节摘要和 `aria-valuenow`；未知总量使用 `aria-busy`，不伪造百分比。
- 确认对话框使用原生 `<dialog>` 或项目内轻量可访问实现，管理初始焦点、Escape、焦点返回和危险操作标签；不引入只为一个对话框服务的大型 UI 依赖。
- 发布说明按纯文本换行，长内容有高度上限和内部滚动；中英文均保留按钮扩展空间。
- 1440×900、960×680、720×520、深色、浅色、中文、英文和 `prefers-reduced-motion` 均能完成检查、下载和安装确认。

### 9.4 前端自检

实现后逐项对照 `design/clashT主界面设计风格.png` 和 `design/FRONTEND_DESIGN_PROMPT.md`：

- 更新面板与现有 Settings、诊断面板保持同一圆角、描边、间距和信息密度。
- 不使用大面积高饱和渐变、营销插画、超大版本号或无功能装饰。
- loading、current、available、downloading、ready、error、disabled 状态完整。
- 不只依赖颜色表达状态，所有操作可由键盘完成。
- 窄窗口不横向滚动，发布说明与长英文不遮挡主操作。

## 10. 发布脚本

新增：

```text
scripts/release/
  version-contract.mjs
  version-contract.test.mjs
  generate-release-metadata.mjs
  generate-release-metadata.test.mjs
  validate-latest-json.mjs
  validate-latest-json.test.mjs
  validate-release-assets.mjs
  validate-release-assets.test.mjs
  generate-npm-notices.mjs
  generate-npm-notices.test.mjs
```

### 10.1 版本校验

`version-contract.mjs`：

- 解析五个版本源和 `GITHUB_REF_NAME`。
- 使用严格 SemVer 解析，不以宽松正则替代完整语义。
- 校验 Beta 标签格式、版本一致性和锁文件根包版本。
- 输出机器可读 JSON 摘要，供后续步骤使用。
- 错误消息只包含文件名和公开版本，不包含环境 Secret。

### 10.2 发布元数据

`generate-release-metadata.mjs` 生成 `release-metadata.json`，字段固定为：

- 应用版本与 Git 标签。
- Git commit SHA。
- UTC 构建时间。
- Rust、Node、npm、Tauri CLI 和 Runner 镜像标识。
- `Cargo.lock`、`package-lock.json` SHA-256。
- mihomo 版本、来源 URL、x64 二进制 SHA-256。
- Release 资产清单与每项 SHA-256。

路径只保存 Release 相对文件名，不保存 Runner 工作目录。

### 10.3 `latest.json` 校验

`validate-latest-json.mjs` 验证：

- `version` 与标签一致且高于基线测试版本。
- `notes` 为字符串且不超过发布脚本上限。
- Windows x64 NSIS 平台项存在且只引用当前版本的 NSIS 安装器。
- 每项 `url` 为 HTTPS、host 为 `github.com`、仓库为 `leif-sh/clashT`、标签为当前版本。
- `signature` 非空且与对应 `.sig` 文件内容一致。
- URL 指向的资产名存在于本地构建清单和远程 Draft Release。
- JSON 不包含本地绝对路径、Token 查询参数或非允许字段。

### 10.4 资产校验

`validate-release-assets.mjs` 从 tauri-action 输出和生成清单建立预期集合，不依赖脆弱的人工文件名猜测。至少要求：

- x64 NSIS 安装包及 updater 签名产物。
- x64 MSI 安装包及 updater 签名产物。
- `latest.json`。
- `SHA256SUMS.txt`。
- `release-metadata.json`。
- 前端与 Rust SBOM。
- Rust 与 npm 第三方许可证材料。
- `LICENSE` 和 `SOURCE.md`。

本地集合、Draft Release 远程集合和 `latest.json` 引用集合必须相互一致。

## 11. GitHub Actions

### 11.1 普通 CI

新增 `.github/workflows/ci.yml`：

- 触发：Pull Request 与 `master` push。
- 顶层 `permissions: contents: read`。
- Node 使用项目固定的 LTS 主版本并启用 npm cache。
- Rust 使用仓库工具链策略并安装 `x86_64-pc-windows-msvc`。
- 运行 `npm ci`、发布脚本单元测试、`npm run check`、Rust fmt/clippy/test。
- 在 Windows 构建 `--no-bundle` Release，验证日常提交没有破坏 Tauri 编译。
- 不注入更新私钥，不生成带 updater 签名的安装器，不创建 Release。

### 11.2 Beta 发布工作流

新增 `.github/workflows/release-beta.yml`：

- 触发仅为 `push.tags: ['v*-*']`。
- `fetch-depth: 0`，校验发布提交可从 `origin/master` 到达。
- 顶层只读；只有发布 Job 设置 `contents: write`。
- 设置 `concurrency: beta-release-${{ github.ref }}`，`cancel-in-progress: false`。
- 使用 `beta-release` GitHub Environment 获取签名 Secrets。
- 第三方 Action 在实现时固定到审计过的 commit SHA，并在注释记录上游版本；不只使用移动主版本标签。

工作流 Job：

1. `validate`：版本、标签、祖先关系、锁文件、格式、lint、前后端测试。
2. `security`：cargo deny、许可证检查、已知敏感模式扫描。
3. `build`：Windows x64，使用 Tauri signing Secrets 构建 NSIS/MSI 及各自同名 updater 签名。
4. `draft-release`：tauri-action 创建同标签 Draft，上传 Tauri 产物和生成的 `latest.json`。
5. `compliance`：生成 SBOM、许可证、SHA-256、`SOURCE.md` 和 `release-metadata.json` 并上传 Draft。
6. `verify-draft`：下载/列举远程资产，验证大小、哈希、签名清单和完整集合。
7. `publish-version`：将 Draft 原子转换为 Prerelease，再从公开 URL 复核关键资产。
8. `publish-channel`：创建或更新 `beta-channel`，仅替换已复核的 `latest.json` 和通道元数据。
9. `verify-channel`：从固定客户端端点下载清单，验证内容哈希与当前构建完全一致。

任一 Job 失败时不得更新 `beta-channel`。Draft 可保留用于诊断，但必须明确为 Draft；清理或重跑不覆盖其他 commit 的 Release。

### 11.3 tauri-action 配置

- `tagName`: 触发标签。
- `releaseName`: `clashT <version> Beta`。
- `releaseDraft`: `true`。
- `prerelease`: `true`。
- `generateReleaseNotes`: `true`，并追加 Beta/无 Authenticode 提示。
- `uploadUpdaterJson`: `true`。
- `uploadUpdaterSignatures`: `true`。
- `updaterJsonPreferNsis`: `true`，让单架构 Windows updater 清单稳定选择 NSIS；MSI 仍作为已签名的独立下载资产发布。
- `args`: `--target x86_64-pc-windows-msvc`。

## 12. SBOM、许可证与源码追溯

### 12.1 SBOM

- 前端：使用锁定 npm 版本的 `npm sbom --sbom-format cyclonedx` 生成 `sbom-npm.cdx.json`。
- Rust：使用固定版本 `cargo-cyclonedx` 生成 `sbom-rust.cdx.json`。
- 两份 SBOM 都校验 JSON、CycloneDX 基本字段、根组件名称/版本和组件数量非零。
- 工具版本写入 `release-metadata.json`，不在每次运行临时安装未固定最新版。

### 12.2 许可证

- `cargo deny check` 执行允许许可证、漏洞、来源和重复依赖策略。
- `cargo about` 使用仓库内模板生成 Rust 第三方许可证 HTML/文本。
- npm 许可证脚本从 `package-lock.json` 和已安装包元数据生成确定性 `THIRD-PARTY-NPM.json` 与文本摘要。
- 未识别、缺失、`UNLICENSED`、非允许或来源不明依赖阻止发布。
- mihomo 的 GPL-3.0、来源仓库、固定 Release 和哈希单独记录，不能仅依赖 Rust/npm 报告。

### 12.3 源码说明

`SOURCE.md` 包含：

- 当前 tag 与 commit。
- GitHub 自动生成源码归档链接。
- 可复现构建入口和锁文件说明。
- mihomo 对应上游源码 Release 链接。
- GPL-3.0 许可证位置。
- Beta 二进制未做 Authenticode 的声明。

## 13. 日志、错误和诊断

### 13.1 稳定错误码

新增至少以下错误码：

- `update_operation_in_progress`
- `update_not_ready`
- `update_version_invalid`
- `update_proxy_restore_failed`
- `update_core_stop_failed`
- `update_background_task_busy`
- `update_install_failed`
- `update_recovery_partial`

远端检查、清单和签名错误由前端更新服务映射为同等稳定的 UI 码，不显示插件原始 Debug 文本。

### 13.2 结构化日志事件

允许记录：

- `update_check_started/completed/failed`
- `update_download_started/completed/failed`
- `update_install_prepare_started/completed/failed`
- `update_install_aborted`
- `update_runtime_recovered/partial`

字段只包含公开版本、阶段、稳定错误码和结果；禁止 URL、签名、Token、私钥、公钥全文、Release notes、用户目录或安装临时路径。

### 13.3 诊断包

阶段 4 诊断包可以增加公开、安全的应用版本和最后更新阶段摘要，但默认不包含：

- `latest.json` 原文。
- 签名或密钥。
- 下载 URL。
- GitHub Token 或 Actions 日志。
- 安装器临时文件。

## 14. 实施关卡与提交边界

### 14.1 关卡一：版本、依赖与签名基础

主要工作：

- 统一 `0.1.0-1` 版本和 `stage_6` AppInfo。
- 接入 updater/process 插件、Tauri 配置和最小 Capability。
- 生成并提交 Beta 公钥，配置外部 Secrets 清单。
- 增加版本校验脚本和测试。

完成条件：

- 五方版本与 Beta 标签契约测试通过。
- 无私钥即可通过普通 CI 编译；缺少私钥时签名 bundle 构建明确失败。
- 测试密钥可生成 NSIS/MSI updater 签名产物。
- 证据写入 `docs/validation/stage-6/foundation.md` 和 `version-contract.md`。

### 14.2 关卡二：更新检查与有界状态机

主要工作：

- 实现 `updateMachine`、`updateService` 和 `UpdateProvider`。
- 实现会话自动检查、手动检查、元数据限长、进度和错误映射。
- 覆盖并发去重和插件对象生命周期。

完成条件：

- 自动检查单会话最多一次，手动检查可重试。
- 无更新、超时、清单错误和新版本状态可复现。
- 同时最多一个检查或下载任务。
- 证据写入 `docs/validation/stage-6/updater-security.md`。

### 14.3 关卡三：安全安装准备与失败恢复

主要工作：

- 实现 `UpdateInstallGuard`、统一写门禁和准备快照。
- 暂停调度、取消后台任务、恢复系统代理、停止核心和监控。
- 实现 `abort_update_install` 与更新安装 ExitRequested 幂等路径。

完成条件：

- 代理恢复失败时安装调用为零。
- 准备期间所有业务写入口被后端拒绝。
- 安装失败后门禁解除，核心/代理按快照恢复或返回明确部分恢复状态。
- 阶段 1 至阶段 4 生命周期回归通过。
- 证据写入 `docs/validation/stage-6/install-lifecycle.md`。

### 14.4 关卡四：Settings 更新界面

主要工作：

- 实现 UpdatePanel、两次确认、进度、发布说明和 Beta 警告。
- 完成中英文、键盘、焦点、深浅主题和窄窗口。
- 运行前端设计规范和参考图自检。

完成条件：

- 所有状态有真实来源且操作与状态机一致。
- 不能绕过第二次确认进入安装。
- 720×520 下可完成全部关键操作，无横向滚动。
- 证据写入 `docs/validation/stage-6/update-ui.md`。

### 14.5 关卡五：发布脚本与普通 CI

主要工作：

- 实现版本、元数据、`latest.json`、资产和 npm 许可证脚本。
- 增加脚本单元测试与 `.github/workflows/ci.yml`。
- 固定 Action、Node、Rust 和供应链工具版本策略。

完成条件：

- 合法/非法标签、版本分叉、恶意 URL、空签名和缺失资产均有测试。
- PR CI 只读且不接触发布 Secrets。
- 证据写入 `docs/validation/stage-6/release-scripts.md`。

### 14.6 关卡六：Beta Draft、供应链材料与通道发布

主要工作：

- 实现 `release-beta.yml` Draft -> verify -> Prerelease 流程。
- 生成并上传 SBOM、许可证、哈希、源码与 mihomo 元数据。
- 实现 `beta-channel` 幂等更新和远程复核。

完成条件：

- 不完整 Draft 永不更新 Beta 通道。
- 版本化 Release 与通道清单可由同一哈希证明一致。
- 工作流权限和 Secret 日志检查通过。
- 证据写入 `docs/validation/stage-6/release-pipeline.md` 和 `supply-chain.md`。

### 14.7 关卡七：真实 Windows x64 更新闭环

主要工作：

- 发布两个连续测试 Beta，使用前一个版本验证应用内升级。
- 验证 `latest.json` 固定选择 NSIS，并对 MSI 与 NSIS 安装方式分别执行升级兼容性回归。
- 验证无更新、断网、下载中断、错误签名、安装失败和重试。
- 验证安装、启动、退出和卸载残留。

完成条件：

- MSI 与 NSIS 安装来源均能通过固定 NSIS updater 载荷升级。
- 更新前后 Profile、设置、日志、核心和系统代理证据一致。
- 错误签名和代理恢复失败均安全阻断。
- 证据写入 `docs/validation/stage-6/upgrade-matrix.md`。

### 14.8 关卡八：人工网络矩阵与阶段收口

主要工作：

- 执行阶段 3 遗留 Windows 网络矩阵和原生托盘复核。
- 执行完整质量链、敏感扫描、Release 资产审计和最终 x64 构建。
- 汇总已知限制、Beta 风险和阶段退出结论。

完成条件：

- 阶段 3 人工矩阵有真实记录，不再暂缓。
- 阻断和高严重级别问题关闭。
- 证据写入 `docs/validation/stage-6/security-scan.md`、`final-build.md`、`summary.md` 和 `completion.md`。

## 15. 测试策略

### 15.1 Rust 单元测试

- Guard 的 Idle/Preparing/Prepared/Recovering 合法与非法转换。
- 并发 prepare 只允许一个成功。
- 所有写命令在 Prepared 状态返回统一门禁错误。
- 代理恢复失败不停止核心、不进入 Prepared。
- 核心停止失败后代理意图和调度器恢复。
- 正常准备按固定顺序取消任务、恢复代理、停止核心、停止监控。
- abort 对核心原运行/原停止、代理原启用/原关闭的组合恢复。
- abort 幂等和部分恢复错误。
- 普通退出与更新安装退出分支。
- ProfileScheduler 暂停后不开始新批次，恢复后继续轮询。
- DiagnosticExportRegistry cancel_all 和有界收口。
- 更新日志字段不接受 URL、路径、签名或任意正文。

### 15.2 前端单元与组件测试

- 状态机每条合法转换和非法事件忽略/报错。
- 自动检查只执行一次，StrictMode 双 effect 不重复请求。
- 手动检查、无更新、新版本、超时、清单错误和重试。
- 发布说明 16 KiB 截断、纯文本渲染和恶意 HTML 不执行。
- 已知/未知下载长度、进度累计、重复 Progress 和 Finished。
- 第一次下载动作与第二次安装对话框边界。
- prepare 失败时不调用 install。
- install 失败后调用 abort 并展示恢复结果。
- Provider 卸载、旧 Update 对象关闭和并发按钮禁用。
- 中文、英文、键盘焦点、dialog Escape/返回焦点和 aria 属性。
- 深浅主题、窄窗口和减少动态效果的结构测试。

### 15.3 发布脚本测试

- 合法 Beta SemVer 与所有非法标签样本。
- 三个声明版本和两个锁文件派生版本的每种分叉。
- 标签与版本不一致、非 master 祖先和重复 Release。
- `latest.json` 缺字段、空签名、HTTP、外部 host、错误仓库、错误 tag、查询 Token 和本地路径。
- 缺少或重复 Windows x64 NSIS 平台键，以及错误引用 MSI 或旧版 ZIP 资产。
- 缺失任一 Release 资产、重复资产、零字节文件和哈希不一致。
- mihomo manifest 缺 x64 项、版本或哈希不合法。
- npm 许可证缺失、未知、拒绝许可证和确定性排序。
- 输出元数据不包含 Runner 绝对路径或 Secret 环境值。

### 15.4 Tauri 与真实 updater 集成

- 测试密钥签署两个递增版本，旧版使用测试 HTTPS/受控 GitHub Release 发现新版。
- 正确签名可以下载和进入安装准备。
- 错误签名、篡改安装器和篡改 `latest.json` 被拒绝。
- 同版本和低版本不返回可安装更新。
- NSIS 与 MSI 安装来源均使用清单固定选择的 NSIS updater，并完成真实升级回归。
- Windows 安装触发自动退出时 Proxy Guard 已清空或处于可证明安全状态，mihomo 无残留。

### 15.5 GitHub Actions 验证

- PR 工作流权限只读，fork PR 不获得任何发布 Secret。
- 标签发布只在完整质量链后访问签名 Secret。
- Draft 资产缺失时不公开、不更新 `beta-channel`。
- 公开版本后通道清单可从固定 URL 下载且哈希一致。
- 同一标签幂等重跑不会混入其他 commit 资产。
- 两个标签并发发布不覆盖较新通道指针；通道脚本比较 SemVer 后只允许前进。
- Actions 日志与下载 artifact 扫描不包含私钥金丝雀。

### 15.6 人工 Windows 矩阵

- Windows 10 x64 与 Windows 11 x64。
- NSIS 全新安装、MSI 全新安装、同类型应用内升级和卸载。
- 普通用户权限运行，记录未知发布者提示。
- 无更新、断网、GitHub 不可达、下载中断和再次重试。
- 更新时核心停止/运行、系统代理关闭/受管的组合。
- 人为制造 Proxy Guard 恢复失败，确认安装未开始。
- 更新后 Profile、订阅元数据、节点选择、模式、设置、诊断和日志可用。
- 卸载前退出应用，确认系统代理恢复、mihomo 无残留、安装目录清理；用户数据保留/删除行为按安装器实际结果记录。
- 阶段 3 的代理初始状态、真实流量、Wi-Fi/有线、睡眠恢复与托盘矩阵。

## 16. 质量命令

```powershell
npm ci
npm run release:test
npm run check
cargo fmt --manifest-path src-tauri/Cargo.toml -- --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml
cargo deny check --manifest-path src-tauri/Cargo.toml
npm run tauri build -- --target x86_64-pc-windows-msvc --no-bundle
```

签名 bundle 验证只在显式注入测试或发布私钥的隔离环境执行：

```powershell
npm run tauri build -- --target x86_64-pc-windows-msvc --bundles nsis,msi
```

SBOM 与许可证工具使用仓库记录的固定版本。命令输出写入隔离构建目录，再由资产脚本复制允许文件；不得把包含环境或绝对路径的原始工具日志直接上传 Release。

## 17. 验证证据目录

```text
docs/validation/stage-6/
  foundation.md
  version-contract.md
  updater-security.md
  install-lifecycle.md
  update-ui.md
  release-scripts.md
  release-pipeline.md
  supply-chain.md
  upgrade-matrix.md
  security-scan.md
  final-build.md
  summary.md
  completion.md
```

证据只记录公开版本、commit、工具版本、资产名、哈希、计数、公开 Release URL 和结论。不得记录私钥、公钥备份位置、Secret 长度、用户目录、订阅 URL、Controller Secret、节点凭据、真实代理原值或安装临时路径。

## 18. 建议提交顺序

1. `build: establish stage 6 beta version contract`
2. `feat: add signed beta update checks`
3. `feat: prepare runtime safely for updates`
4. `feat: add beta update settings panel`
5. `ci: validate release metadata and assets`
6. `ci: publish signed windows beta releases`
7. `docs: record stage 6 upgrade validation`
8. `test: cover stage 6 security and recovery`
9. `docs: complete stage 6 beta release validation`

每个关卡同时提交实现、测试和对应证据。只暂存当前关卡文件，不使用 `git add .` 或 `git add -A`。真实私钥、测试下载缓存、安装器临时目录和本地验证日志必须被排除。

## 19. 阶段总验收清单

### 19.1 版本与签名

- [ ] 应用版本统一为 `0.1.0-1`，AppInfo 阶段统一为 `stage_6`。
- [ ] 标签、npm、Cargo、Tauri 和锁文件版本校验通过。
- [ ] Beta 公钥已提交，私钥仅存在于受控 Secret 与离线备份。
- [ ] 缺失或错误私钥时签名构建安全失败且日志不泄漏。
- [x] 作为 updater 载荷的 MSI、NSIS 及各自同名 `.sig` 均已生成。

### 19.2 更新检查与下载

- [ ] 固定 HTTPS Beta 通道端点，不存在运行时自定义 URL。
- [ ] 自动检查单会话最多一次，手动检查可重试。
- [ ] 无更新、网络错误、清单错误和发现更新状态准确。
- [ ] 发布说明纯文本、限长，不执行 HTML。
- [ ] 下载进度有界、未知长度不伪造百分比。
- [ ] 同时最多一个更新操作。

### 19.3 安装安全

- [ ] 下载和安装经过两次独立确认。
- [ ] Capability 未授予 `download-and-install`。
- [ ] 安装准备期间所有业务写命令被后端门禁。
- [ ] 系统代理恢复失败时安装不开始。
- [ ] 核心、监控、调度和后台任务按固定顺序收口。
- [ ] Windows 自动退出不会重复执行普通停止。
- [ ] 安装失败后 abort 能解除门禁并恢复可恢复状态。

### 19.4 UI 与可访问性

- [ ] Settings 更新面板符合项目视觉规范和现有组件语言。
- [ ] idle、checking、current、available、downloading、ready、preparing、installing、error 状态齐全。
- [ ] 中文、英文、深色、浅色、键盘、焦点和减少动态效果通过。
- [ ] 720×520 无核心操作遮挡或横向滚动。
- [ ] Beta 未做 Authenticode 的限制清晰且未与 updater 签名混淆。

### 19.5 GitHub Release

- [ ] 只由合法 Beta 标签触发。
- [ ] 发布提交可从 master 到达，五方版本一致。
- [ ] Draft 完整校验后才公开为 Prerelease。
- [ ] MSI、NSIS、各自同名 `.sig`、`latest.json`、哈希、SBOM、许可证和源码说明齐全。
- [ ] `beta-channel/latest.json` 只在版本 Release 完整公开后更新。
- [ ] 通道 URL、签名和远程资产复核通过。
- [ ] 工作流最小权限，第三方 Action 固定 commit。

### 19.6 供应链与合规

- [ ] cargo deny、cargo about、npm 许可证检查通过。
- [ ] Rust 与 npm CycloneDX SBOM 有效且版本对应。
- [ ] `release-metadata.json` 记录 commit、锁文件和 mihomo 版本/哈希。
- [ ] GPL-3.0、对应源码和 mihomo 上游源码链接可访问。
- [ ] Release、Actions 日志和 artifact 敏感扫描通过。

### 19.7 真实升级与阶段收口

- [ ] NSIS 和 MSI 路径均完成真实应用内升级。
- [ ] 无更新、断网、取消、错误签名、代理恢复失败和重试通过。
- [ ] 更新前后 Profile、设置、日志、核心和代理状态符合预期。
- [ ] 安装、退出和卸载无 mihomo 或受管系统代理残留。
- [ ] 阶段 3 人工 Windows 网络矩阵完成并归档。
- [ ] 阻断和高严重级别问题关闭。
- [ ] `docs/validation/stage-6/` 证据和完成结论完整。

## 20. 风险与应对

| 风险                              | 影响                               | 应对                                                  |
| --------------------------------- | ---------------------------------- | ----------------------------------------------------- |
| GitHub Latest 不返回 Prerelease   | Beta 客户端永远发现不了更新        | 永久 `beta-channel` Release 托管滚动清单              |
| Draft 未校验就公开                | 用户获取缺失或错误资产             | Draft 构建、三集合校验、再公开、最后更新通道          |
| 私钥泄漏或丢失                    | 攻击者签名或现有客户端无法更新     | Environment Secret、离线备份、日志扫描、禁止 artifact |
| updater 签名被误认为 Authenticode | 用户对 Windows 警告预期错误        | UI/Release 明确区分更新签名与代码签名                 |
| 安装器兼容性回归                  | MSI/NSIS 升级失败或安装状态混乱    | 清单固定 NSIS，两种安装来源执行真实升级测试           |
| Windows 安装自动退出              | 清理尚未完成即终止进程             | 安装前 Rust prepare，Prepared 后才调用 install        |
| ExitRequested 重复清理            | 意图丢失、错误覆盖或死锁           | Guard 分支和幂等退出测试                              |
| prepare 后 install 失败           | 核心停止、代理关闭、操作被永久门禁 | 快照、abort 恢复、最终解除门禁                        |
| 调度任务与更新竞争                | Profile 写入或核心重载发生在安装前 | RuntimeCoordinator、调度暂停和门禁二次检查            |
| 发布说明恶意或过大                | UI 注入、卡顿或布局破坏            | 纯文本、React 转义、16 KiB 上限、内部滚动             |
| 通道并发覆盖新版本                | 客户端回退到较旧 Beta              | 发布并发组、SemVer 只前进、通道远程复核               |
| Action 供应链被替换               | 发布 Secret 或产物被篡改           | 固定 commit、最小权限、工具版本元数据                 |
| SBOM/许可证与产物不对应           | 合规与追溯失真                     | 同一 Job/commit/锁文件生成，元数据哈希绑定            |
| 阶段 3 人工矩阵继续遗漏           | Beta 暴露真实网络恢复风险          | 阶段 6 最终阻断清单与独立证据文件                     |

## 21. 阶段退出条件

只有同时满足以下条件，阶段 6 的 Windows x64 Beta 首个增量才可以标记完成：

1. 标签、版本、质量、签名、资产和通道发布形成无需人工整理文件的自动闭环。
2. 每个公开 Beta 是内容完整、可追溯的版本化 GitHub Prerelease，`beta-channel` 只指向最后一个完整版本。
3. 客户端能自动和手动检查更新，正确处理无更新、错误和并发操作。
4. 下载和安装经过两次确认，签名验证不可绕过，低版本和同版本不安装。
5. 安装前系统代理、核心、监控、调度和后台任务安全收口；安全恢复失败会阻止安装。
6. 安装调用失败时应用恢复到可操作状态，Proxy Guard 和核心生命周期证据可复核。
7. Settings 更新区域通过视觉规范、中英文、主题、键盘和窄窗口验收。
8. Release 包含作为 updater 载荷的 MSI、NSIS、各自同名 `.sig`、哈希、SBOM、许可证和源码追溯材料。
9. Windows 10/11 x64 的 NSIS、MSI 安装与真实应用内升级通过。
10. 阶段 3 的人工 Windows 网络矩阵完成，阻断和高严重级别问题全部关闭。

输出结论只能是以下之一：

- `通过：Windows x64 Beta 发布与更新闭环完成，可进入受控 Beta 测试`
- `有条件通过：完成列明的签名、通道或 Windows 人工矩阵整改后进入 Beta`
- `不通过：修复发布原子性、更新签名或安装安全关闭后重新验证`

## 22. 阶段完成产出

- `0.1.0-1` 统一版本与严格标签契约。
- 官方 Tauri Updater、Ed25519 公钥、固定 Beta 通道和最小 Capability。
- 会话级有界更新状态机、自动/手动检查、下载进度和两次确认。
- `UpdateInstallGuard`、写门禁、安全关闭和失败恢复。
- 符合 clashT 设计规范的 Settings 更新面板。
- 普通只读 CI 与标签触发的 Windows x64 Beta 发布工作流。
- Draft 校验、版本化 Prerelease 和永久 `beta-channel` 清单。
- 作为 updater 载荷的 MSI、NSIS、各自同名 `.sig`、SHA-256、SBOM、许可证和源码追溯资产。
- NSIS/MSI 真实安装与应用内升级矩阵。
- 阶段 3 人工网络矩阵和阶段 6 完整验证证据。

## 23. 主要参考资料

- Tauri Updater：`https://v2.tauri.app/plugin/updater/`
- Tauri GitHub Actions 发布指南：`https://v2.tauri.app/distribute/pipelines/github/`
- tauri-action：`https://github.com/tauri-apps/tauri-action`
