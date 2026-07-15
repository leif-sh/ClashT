# clashT 阶段 2：订阅与 Profile 详细开发计划

> 文档版本：0.3
> 更新日期：2026-07-15
> 上级规划：`docs/clasht-development-plan.md`
> 设计规格：`docs/superpowers/specs/2026-06-14-stage-2-subscription-profile-design.md`
> 前置阶段：`docs/stage-1-application-foundation-plan.md`
> 阶段目标：完成从订阅或本地 YAML 到已校验运行配置、Profile 切换、失败回滚和自动更新的完整闭环
> 阶段状态：已完成（2026-07-15）

## 0. 开发进度

| 关卡 | 状态 | 完成日期 | 验证文档 |
|---|---|---|---|
| 一：核心配置边界与路径基础 | 已完成 | 2026-06-14 | `docs/validation/stage-2/core-config-boundary.md` |
| 二：Profile 模型、仓储与敏感存储 | 已完成 | 2026-06-14 | `docs/validation/stage-2/profile-storage.md` |
| 三：订阅下载、响应头与本地导入 | 已完成 | 2026-06-14 | `docs/validation/stage-2/subscription-import.md` |
| 四：配置生成、校验与事务提交 | 已完成 | 2026-06-14 | `docs/validation/stage-2/config-generation-validation.md` |
| 五：Profile Commands、Events 与管理界面 | 已完成 | 2026-07-15 | `docs/validation/stage-2/profile-ui.md` |
| 六：Profile 切换、热加载与失败回滚 | 已完成 | 2026-07-15 | `docs/validation/stage-2/profile-switching-rollback.md` |
| 七：自动更新、持久化恢复与指数退避 | 已完成 | 2026-07-15 | `docs/validation/stage-2/automatic-updates.md` |
| 八：安全、稳定性、真实样本与阶段收口 | 已完成 | 2026-07-15 | `docs/validation/stage-2/completion.md` |

> 关卡五建立并验证 Profile 管理命令、事件和页面；关卡六已在活动配置事务与回滚边界完成后启用 `switch_profile`、`profile://active-changed` 和切换确认交互。

## 1. 阶段目标

阶段 2 将阶段 1 的固定空白运行配置替换为正式 Profile 驱动的配置流程。完成后，用户可以添加订阅、导入本地 YAML、更新和管理 Profile，并在不破坏现有可运行配置的前提下切换运行配置。

本阶段完整实现应用运行期间的自动更新调度、持久化恢复和指数退避。应用关闭后不执行后台更新，也不引入 Windows Service 或系统定时任务。

### 1.1 必须完成

- 建立 Profile 领域模型、仓储、目录和版本化索引。
- 支持订阅添加、编辑、删除、重命名、手动更新和自动更新。
- 支持本地 YAML 导入，导入后由 clashT 独立管理。
- 解析订阅流量、总量、到期时间等响应头。
- 生成由 clashT 控制安全字段的运行配置。
- 在替换当前配置前完成 YAML 解析和真实 mihomo 配置测试。
- 通过原子写入保护当前和上一份可运行配置。
- 支持核心停止时切换待启动配置。
- 支持核心运行时热加载，并在失败时恢复切换前配置。
- 持久化自动更新计划，应用重启后恢复调度。
- 对可恢复失败执行有上限的指数退避和随机抖动。
- 确保完整订阅 URL、Token、节点凭据和配置正文不进入前端、普通日志或验收记录。
- 建立阶段 2 自动化测试、真实 Sidecar 验收和证据目录。

### 1.2 用户可见能力

- 用户可以在 Profile 页面添加订阅或导入 YAML。
- 用户可以查看 Profile 来源、状态、更新时间、流量和到期时间。
- 用户可以编辑订阅地址和更新间隔。
- 用户可以手动更新、重命名、删除和切换 Profile。
- 用户可以区分下载、解析、校验、保存、热加载和回滚状态。
- 自动更新失败不会中断当前代理连接。
- 核心运行时切换成功后无需重新启动核心。
- 核心停止时切换 Profile 不会自动启动核心。

### 1.3 不在本阶段实现

- 节点列表、策略组、节点选择和测速。
- Rule、Global 和 Direct 模式切换。
- Windows 系统代理开启、关闭和恢复。
- 局域网连接开关。
- 规则编辑器和完整配置版本历史。
- 系统级后台更新、休眠唤醒保证或 Windows 定时任务。
- 持续监听本地 YAML 原文件。
- 主密码、Windows Credential Manager 或额外加密层。
- macOS、Linux 和 ARM64 专项验收。

## 2. 前置条件与现状约束

阶段 1 已于 2026-06-14 验收通过，当前基础包括：

- Rust Command、Event、DTO 和统一错误模型。
- 应用路径、设置仓储和 Controller Secret。
- mihomo 启动、停止、重启、健康检查和异常恢复。
- 单实例、窗口状态、托盘、国际化和主题。
- 固定 mihomo `v1.19.27` Sidecar 与 x64 Release 构建。

开始阶段 2 时必须正视以下现状：

1. `src-tauri/src/core/process.rs` 每次启动都会生成空白直连 JSON 配置。
2. `CoreManager` 没有稳定运行配置路径、配置测试和热加载接口。
3. 当前没有 Profile 模块、仓储、Commands、Events 或页面。
4. `AppPaths` 还没有 Profile 目录和活动配置文件方法。
5. 敏感文件权限收紧逻辑只服务于 Controller Secret，尚未形成可复用接口。
6. Rust 依赖中尚无 YAML、UUID、时间、URL、哈希和异步调度所需库。
7. 前端仅有 Dashboard 和 Settings 路由。

阶段 2 起，没有有效当前 Profile 时，启动核心必须返回稳定的 `profile_required` 错误，不再生成空白直连配置。该行为需要同步更新 Dashboard 提示、托盘操作反馈和自动启动逻辑。

## 3. 执行原则

1. 每项业务先补失败测试，再实现最小通过代码。
2. 下载、解析、生成、校验、保存和切换保持独立边界。
3. Tauri Command 只做参数边界、状态调用和 DTO 转换。
4. 前端不直接读取 YAML、私有记录或任意文件路径。
5. 候选配置验证成功前不得修改 `runtime/active.yaml`。
6. Profile 级锁负责同一 Profile 操作串行化；核心配置切换另设全局串行边界。
7. 自动任务和手动任务调用同一个 `ProfileService` 更新入口。
8. 所有公共错误在进入 Event、Command 或日志前完成脱敏。
9. 配置更新成功和运行时切换成功是两个独立结果。
10. 每个关卡完成时同步写入 `docs/validation/stage-2/`，不在阶段末补写历史。

## 4. 目标模块与文件

```text
src/
  app/
    App.tsx
  pages/
    profiles/
      ProfilesPage.tsx
  features/
    profiles/
      ProfileList.tsx
      ProfileForm.tsx
      ProfileDetails.tsx
      ProfileOperationStatus.tsx
      useProfiles.ts
  shared/
    api/
      profiles.ts
    i18n/locales/
      en.json
      zh-CN.json

src-tauri/src/
  commands/
    profile.rs
  core/
    adapter.rs
    process.rs
    state.rs
  profile/
    mod.rs
    model.rs
    repository.rs
    storage.rs
    redaction.rs
    subscription.rs
    importer.rs
    generator.rs
    validator.rs
    switcher.rs
    scheduler.rs
    service.rs
  paths/
    mod.rs
  security/
    controller_secret.rs
    permissions.rs
  error.rs
  lib.rs
```

文件可按实现过程微调，但必须保留以下职责：

| 模块 | 负责 | 不负责 |
|---|---|---|
| `profile::repository` | Profile 索引和文件持久化 | HTTP、核心控制 |
| `profile::subscription` | 下载和响应头解析 | 写入活动配置 |
| `profile::generator` | YAML 变换和安全覆盖 | 启动或热加载核心 |
| `profile::validator` | 候选配置检查 | Profile 状态持久化 |
| `profile::switcher` | 活动配置和回滚快照 | 下载订阅 |
| `profile::scheduler` | 计划恢复、触发、退避 | 独立实现更新逻辑 |
| `profile::service` | 跨模块业务编排和锁 | Tauri 参数解析 |
| `commands::profile` | Command、Event 和 DTO 边界 | 文件与网络细节 |
| `core::adapter` | mihomo 配置测试和热加载 | Profile 元数据 |

## 5. 数据与目录约定

### 5.1 目录

```text
<app-data>/
  data/
    profiles/
      index.json
      <profile-id>/
        source.yaml
        generated.yaml
        previous.yaml
        private.json
  runtime/
    active.yaml
    previous-active.yaml
```

### 5.2 公共 Profile 字段

- `id`
- `name`
- `source_kind`
- `status`
- `created_at`
- `updated_at`
- `last_success_at`
- `masked_source_url`
- `update_interval_minutes`
- `next_update_at`
- `consecutive_failures`
- `last_error`
- `subscription_usage`
- `config_version`
- `config_hash`
- `is_active`

### 5.3 私有字段

- 完整订阅 URL。
- 私有模型允许通过版本迁移新增自定义请求头，但阶段 2 不提供该功能。
- 其他下载所需且不得返回前端的凭据。

### 5.4 版本规则

- `index.json` 使用独立 `schema_version`，初始值为 `1`。
- Profile 配置版本只在候选配置完整验证并提交成功后递增。
- `config_hash` 对生成后的配置字节计算 SHA-256。
- 时间统一持久化为 UTC RFC 3339，前端负责本地化展示。
- 当前阶段不保留多版本历史，仅保留当前和上一份可运行配置。

## 6. 关卡一：核心配置边界与路径基础

### 6.1 目标

让现有核心生命周期从“启动时生成空白配置”切换为“只使用已校验的稳定活动配置”，并提供配置测试和热加载能力。

### 6.2 主要文件

- 修改 `src-tauri/src/paths/mod.rs`
- 新增 `src-tauri/src/core/adapter.rs`
- 修改 `src-tauri/src/core/mod.rs`
- 修改 `src-tauri/src/core/process.rs`
- 修改 `src-tauri/src/core/state.rs`
- 修改 `src-tauri/src/commands/core.rs`
- 修改 `src-tauri/src/error.rs`
- 修改 `src-tauri/src/lib.rs`
- 修改 `src/features/core-status/CoreStatusCard.tsx`
- 修改中英文翻译文件

### 6.3 实施步骤

1. 在 `AppPaths` 增加 Profile 根目录、索引、活动配置和回滚配置路径方法。
2. 为新增目录补创建、目录类型和路径确定性测试。
3. 定义最小 `CoreAdapter`，至少包含：
   - `test_config(path)`
   - `reload_config(path)`
   - `is_running()`
4. 将 Sidecar 配置测试实现为受控命令：
   - 使用固定 `mihomo` Sidecar。
   - 参数只来自 Rust 生成的受控路径。
   - 使用独立测试工作目录。
   - 捕获退出码和有限长度错误输出。
5. 删除 `write_runtime_config` 空白配置生成逻辑。
6. `CoreProcess::spawn` 改为接收 `runtime/active.yaml`。
7. 活动配置不存在或不可读时返回 `ProfileRequired`。
8. 在 `CoreProcess` 或适配器中保存 Controller URL 与 Secret，并实现 Controller 配置热加载。
9. 热加载请求只传递 Rust 选定的活动配置路径，设置超时并验证 HTTP 状态。
10. `CoreManager` 暴露受控的配置测试与热加载入口，避免 Profile 模块访问进程内部字段。
11. 自动启动遇到 `ProfileRequired` 时保持核心停止，不进入自动恢复循环。
12. Dashboard 和托盘操作显示“请先添加或导入 Profile”，不显示内部路径。

### 6.4 先写测试

- `AppPaths` 能稳定生成所有 Profile 和运行时路径。
- 活动配置不存在时核心启动返回 `profile_required`。
- 配置测试参数不能被 Profile 名称或 URL 注入。
- 配置测试成功和失败映射到稳定错误码。
- 核心停止时调用热加载返回明确错误。
- `ProfileRequired` 不增加自动恢复次数。
- 前端能正确展示 `profile_required`。

### 6.5 验证命令

```powershell
npm test
npm run build
cargo test --manifest-path src-tauri/Cargo.toml
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
```

### 6.6 完成条件

- 核心不再生成空白配置。
- 无 Profile 时无法启动核心，错误可被用户理解。
- 测试配置不会影响当前运行配置。
- 热加载接口可以被后续关卡通过稳定边界调用。
- 证据写入 `docs/validation/stage-2/core-config-boundary.md`。

## 7. 关卡二：Profile 模型、仓储与敏感存储

### 7.1 目标

建立可恢复、可迁移、可原子写入的 Profile 仓储，并确保完整订阅 URL 只存在于 Rust 私有存储。

### 7.2 主要文件

- 新增 `src-tauri/src/profile/mod.rs`
- 新增 `src-tauri/src/profile/model.rs`
- 新增 `src-tauri/src/profile/storage.rs`
- 新增 `src-tauri/src/profile/repository.rs`
- 新增 `src-tauri/src/profile/redaction.rs`
- 新增 `src-tauri/src/profile/service.rs`
- 新增 `src-tauri/src/security/permissions.rs`
- 修改 `src-tauri/src/security/controller_secret.rs`
- 修改 `src-tauri/src/error.rs`
- 修改 `src-tauri/src/lib.rs`
- 修改 `src-tauri/Cargo.toml`

### 7.3 依赖

加入以下用途的 Rust 依赖，并锁定到 `Cargo.lock`：

- `serde_yaml_ng`：YAML 解析和生成。
- `uuid`：稳定 Profile ID。
- `chrono`：UTC 时间和 RFC 3339。
- `sha2`：配置内容哈希。
- `url`：URL 解析和脱敏。
- `tokio`：调度计时、取消和异步同步原语。
- 测试使用 `tempfile`；HTTP 测试工具在关卡三引入。

### 7.4 实施步骤

1. 定义 `ProfileSourceKind`、`ProfileStatus`、`ProfileSummary`、`ProfileRecord`、`PrivateProfileRecord`、`SubscriptionUsage` 和 `UpdateSchedule`。
2. 为所有持久化类型启用严格默认值和显式版本字段。
3. 定义公共 DTO 转换，保证私有字段无法被序列化进入 Command 返回值。
4. 抽取敏感文件权限收紧为 `security::permissions`，由 Secret 和 `private.json` 共用。
5. 实现仓储初始化：
   - 创建目录。
   - 缺少索引时创建空索引。
   - 索引损坏时备份并返回可操作错误，不静默删除 Profile。
6. 实现通用原子写入：
   - 同目录临时文件。
   - 写入、`sync_all`、替换。
   - 替换失败时恢复旧文件。
7. 实现 Profile 创建、读取、列表、更新元数据、重命名和删除。
8. 私有记录与公共索引分开提交；任一步失败时不得留下半创建 Profile。
9. 实现 URL 脱敏：
   - 用户信息、查询 Token 和敏感路径段不返回。
   - 无法安全脱敏时仅返回主机或固定占位文本。
10. 删除操作只接受 UUID，并校验目标目录位于 Profile 根目录内。
11. 创建 `ProfileService` 编排骨架，持有仓储句柄和后续网络、校验、切换组件的注入位置；本关卡只开放仓储 CRUD。

### 7.5 先写测试

- 空仓储初始化和重复加载。
- 模型序列化往返和未知版本拒绝。
- 创建 Profile 后公共索引不含完整 URL。
- `private.json` 权限收紧失败时创建失败且无半成品。
- 原子写入在替换失败时保留旧数据。
- 损坏索引备份且错误码稳定。
- 路径穿越、非法 UUID 和重复名称策略。
- URL 用户名、密码、查询 Token 和路径 Token 脱敏。
- 删除失败不会删除根目录外文件。

### 7.6 完成条件

- 仓储可以在临时目录完成完整 CRUD。
- 公共 DTO、Debug 输出和序列化快照不含完整订阅 URL。
- 敏感文件权限策略与 Controller Secret 一致。
- 证据写入 `docs/validation/stage-2/profile-storage.md`。

## 8. 关卡三：订阅下载、响应头与本地导入

### 8.1 目标

安全获取订阅内容，解析标准元数据，并将本地 YAML 复制进应用仓储。

### 8.2 主要文件

- 新增 `src-tauri/src/profile/subscription.rs`
- 新增 `src-tauri/src/profile/importer.rs`
- 扩展 `src-tauri/src/profile/redaction.rs`
- 修改 `src-tauri/src/profile/service.rs`
- 修改 `src-tauri/src/error.rs`
- 修改 `src-tauri/Cargo.toml`
- 修改 `src-tauri/src/lib.rs`
- 增加 Tauri Dialog 插件及最小 Capability

### 8.3 网络约束

- 只允许 `http` 和 `https`。
- 默认优先 `https`，`http` 在 UI 中给出明确风险提示。
- 连接、首字节和总请求设置有限超时。
- 限制重定向次数，每次重定向重新验证协议。
- 限制响应正文大小，流式读取时即执行上限。
- 设置受控 User-Agent。
- 不将完整 URL、请求头或响应正文写入日志。

### 8.4 实施步骤

1. 定义 `SubscriptionClient` 和可测试的下载结果模型。
2. 使用独立 HTTP Client，关闭系统代理继承或明确记录选择，避免客户端更新被自身代理状态意外影响。
3. 实现状态码分类：
   - `401/403`：鉴权失败，永久错误。
   - `404/410`：来源失效，永久错误。
   - `408/429/5xx`：可恢复错误。
   - 超时和临时网络错误：可恢复错误。
4. 解析 `subscription-userinfo`：
   - `upload`
   - `download`
   - `total`
   - `expire`
5. 对缺失、未知、重复和畸形字段采用容错解析，不影响正文校验。
6. 解析更新建议响应头时设置允许范围，服务端不能指定无界频率。
7. 本地导入通过原生文件对话框选择 `.yaml` 或 `.yml`。
8. Rust 接收受控选择结果，检查常规文件、大小和可读性。
9. 读取后立即复制到候选区，不保存或持续使用源路径。
10. 下载和导入只产生候选源配置，不在本关卡修改活动配置。

### 8.5 先写测试

- 正常订阅、空正文和超大正文。
- 超时、重定向循环和重定向到非法协议。
- 401、403、429、500 和网络断开分类。
- 响应头正常值、缺失值、乱序值和溢出值。
- 错误和 Debug 输出不含 Token 或响应正文。
- 本地导入扩展名、大小、空文件和读取失败。
- 导入后删除源文件不影响仓储候选文件。

HTTP 测试使用本地测试服务器，不依赖公网订阅。

### 8.6 完成条件

- 下载和本地导入都能产生受大小限制的候选源文件。
- 订阅元数据可结构化保存。
- 所有网络错误进入稳定、已脱敏的错误分类。
- 证据写入 `docs/validation/stage-2/subscription-import.md`。

## 9. 关卡四：配置生成、校验与事务提交

### 9.1 目标

将原始 YAML 转换成受 clashT 控制的运行配置，通过真实 mihomo 验证后原子提交。

### 9.2 主要文件

- 新增 `src-tauri/src/profile/generator.rs`
- 新增 `src-tauri/src/profile/validator.rs`
- 扩展 `src-tauri/src/profile/storage.rs`
- 扩展 `src-tauri/src/profile/repository.rs`
- 扩展 `src-tauri/src/profile/service.rs`
- 修改 `src-tauri/src/core/adapter.rs`
- 修改 `src-tauri/src/error.rs`
- 增加 `src-tauri/tests/profile_pipeline.rs`

### 9.3 clashT 强制覆盖项

- `external-controller` 只监听回环地址。
- `secret` 使用阶段 1 生成的 Controller Secret。
- 核心工作目录和配置路径由 Rust 决定。
- 阶段 2 不允许订阅自动启用 TUN。
- 阶段 2 不允许订阅改变未开放的局域网监听策略。
- 端口采用应用分配策略；具体端口必须在生成结果和核心状态中保持一致。

### 9.4 实施步骤

1. 使用 YAML Value 或领域结构解析，不通过字符串替换修改配置。
2. 拒绝非映射根节点、空配置和明显不兼容结构。
3. 保留 mihomo 可识别的未知字段，避免无必要丢失订阅能力。
4. 在最后一步写入 clashT 强制覆盖项，确保订阅值无法反向覆盖。
5. 输出确定性 YAML：
   - 相同输入和覆盖项得到相同语义与哈希。
   - 不在生成内容中加入当前时间等不稳定字段。
6. 候选配置写入 Profile 临时目录。
7. 调用 `CoreAdapter::test_config`，限制执行时间和错误输出长度。
8. 将 mihomo 错误转换为脱敏的验证摘要，不返回完整节点行。
9. 验证成功后按事务顺序提交：
   - 当前 `generated.yaml` 移为 `previous.yaml`。
   - 候选源成为 `source.yaml`。
   - 候选运行配置成为 `generated.yaml`。
   - 更新版本、哈希和订阅元数据。
10. 任一步失败时恢复提交前状态。
11. 配置生成和验证成功不等于自动切换；是否切换由服务层根据当前 Profile 状态决定。

### 9.5 先写测试

- YAML 根节点和语法错误。
- 安全覆盖项不可被订阅覆盖。
- TUN 和 LAN 危险字段按阶段策略关闭。
- 未知合法字段得到保留。
- 相同输入生成相同哈希。
- mihomo 验证失败不替换 `generated.yaml`。
- 提交中途失败恢复源文件、生成文件和索引。
- 验证错误不包含代理密码、UUID 或完整配置行。
- 真实 Sidecar 对有效和无效样本的配置测试。

### 9.6 完成条件

- 任意候选配置只有通过真实 mihomo 测试后才能进入可运行状态。
- 配置更新失败不改变当前或上一份可运行配置。
- 强制安全字段具备单元和集成测试。
- 证据写入 `docs/validation/stage-2/config-generation-validation.md`。

## 10. 关卡五：Profile Commands、Events 与管理界面

### 10.1 目标

交付完整的 Profile 管理 UI，并保证前端只能使用公共 DTO 和受控操作。

### 10.2 主要文件

- 新增 `src-tauri/src/commands/profile.rs`
- 修改 `src-tauri/src/commands/mod.rs`
- 修改 `src-tauri/src/lib.rs`
- 新增 `src/shared/api/profiles.ts`
- 新增 `src/features/profiles/useProfiles.ts`
- 新增 Profile 组件
- 新增 `src/pages/profiles/ProfilesPage.tsx`
- 修改 `src/app/App.tsx`
- 修改 `src/features/app-shell/AppShell.tsx`
- 修改 `src/styles.css`
- 修改中英文翻译文件
- 新增对应 Vitest 测试

### 10.3 Commands

```text
list_profiles
get_profile_detail
create_subscription
update_subscription
import_local_profile
rename_profile
delete_profile
refresh_profile
switch_profile
```

### 10.4 Events

```text
profile://list-changed
profile://update-progress
profile://active-changed
profile://operation-failed
```

### 10.5 实施步骤

1. 为每个 Command 定义明确输入 DTO，限制名称长度、更新间隔和 URL 长度。
2. 长操作通过异步 Command 执行，不在 UI 线程运行网络、文件或 Sidecar 验证。
3. Event 只发送 Profile ID、阶段、百分比或离散状态和脱敏摘要。
4. `useProfiles` 负责初次加载、Event 订阅、操作状态和错误归一化。
5. 增加 `/profiles` 路由和侧栏入口。
6. 页面提供：
   - 列表和当前项标识。
   - 添加订阅表单。
   - 编辑名称、URL 和更新间隔。
   - 本地 YAML 导入。
   - 更新、切换和删除。
   - 流量、到期和下次更新展示。
7. 同一 Profile 正在操作时禁用冲突按钮。
8. 删除当前 Profile、覆盖订阅地址和切换 Profile 使用确认交互。
9. 对 `http` 订阅显示非阻断安全警告。
10. 区分“配置已保存”“运行配置已切换”“运行配置已回滚”。
11. 更新应用阶段标识、侧栏说明和 Dashboard 文案为阶段 2。

### 10.6 先写测试

- 公共 DTO 不含 `source_url`、YAML 正文或私有字段。
- Command 参数边界和错误码。
- 列表空状态、加载状态和失败状态。
- 添加、编辑、重命名和删除交互。
- 本地导入取消不产生错误 Profile。
- 操作中冲突按钮禁用。
- Event 到达后列表和操作状态更新。
- 脱敏 URL、流量、到期时间和本地化时间展示。
- 键盘操作、标签关联、焦点和错误提示可访问性。

### 10.7 完成条件

- 用户无需接触文件系统即可完成 Profile 管理。
- 前端网络和错误对象中不存在私有字段。
- 页面在中英文、浅色和深色主题下可用。
- 证据写入 `docs/validation/stage-2/profile-ui.md`。

## 11. 关卡六：Profile 切换、热加载与失败回滚

### 11.1 目标

建立不会隐式改变核心启停状态、且能恢复切换前运行配置的切换事务。

### 11.2 主要文件

- 新增 `src-tauri/src/profile/switcher.rs`
- 扩展 `src-tauri/src/profile/service.rs`
- 修改 `src-tauri/src/core/adapter.rs`
- 修改 `src-tauri/src/core/state.rs`
- 修改 `src-tauri/src/commands/profile.rs`
- 修改 `src/shared/api/profiles.ts`
- 修改 Profile 状态组件
- 增加 `src-tauri/tests/profile_switching.rs`

### 11.3 停止状态切换

1. 确认目标 Profile 有有效 `generated.yaml`。
2. 将现有 `active.yaml` 保存为 `previous-active.yaml`。
3. 原子替换 `active.yaml`。
4. 更新当前 Profile 索引。
5. 发出 `active-changed`。
6. 不启动核心。

### 11.4 运行状态切换

1. 获取全局配置切换锁。
2. 记录切换前 Profile ID 和配置哈希。
3. 保存 `previous-active.yaml`。
4. 原子替换 `active.yaml`。
5. 调用 mihomo 热加载。
6. 健康检查确认核心仍可用。
7. 成功后提交当前 Profile 索引。
8. 失败时恢复 `previous-active.yaml` 并再次热加载。
9. 回滚成功则保持旧 Profile 为当前项。
10. 回滚失败则将核心状态置为错误，停止相关自动切换并发出高优先级错误。

### 11.5 并发规则

- 配置切换和核心启动、停止、重启使用一致的串行边界。
- 当前 Profile 更新完成后的自动热加载不能与用户切换并发。
- 用户手动切换优先于尚未开始的自动更新提交。
- 锁内不发送会回调业务层的 Event，避免死锁。

### 11.6 先写测试

- 停止状态切换不启动核心。
- 运行状态切换只更新一次当前索引。
- 热加载失败后恢复切换前 Profile 和配置。
- 跨 Profile 回滚使用 `previous-active.yaml`，不误用目标 Profile 的 `previous.yaml`。
- 回滚失败进入核心错误状态。
- 切换与启动、重启、自动更新并发时结果确定。
- 删除当前 Profile 被拒绝；切换后可以删除旧 Profile。
- Event 顺序与最终仓储状态一致。

### 11.7 完成条件

- 切换事务在停止和运行状态均有真实 Sidecar 验证。
- 任一失败路径不留下“索引指向 A、核心运行 B”的静默不一致。
- 回滚失败会明确暴露，而不是继续自动重试。
- 证据写入 `docs/validation/stage-2/profile-switching-rollback.md`。

## 12. 关卡七：自动更新、持久化恢复与指数退避

### 12.1 目标

完整实现 clashT 运行期间的自动更新，并确保重启恢复、任务去重和失败退避行为可测试。

### 12.2 主要文件

- 新增 `src-tauri/src/profile/scheduler.rs`
- 扩展 `src-tauri/src/profile/service.rs`
- 修改 `src-tauri/src/profile/model.rs`
- 修改 `src-tauri/src/profile/repository.rs`
- 修改 `src-tauri/src/lib.rs`
- 修改 Profile 页面和状态组件
- 增加调度器单元与集成测试

### 12.3 调度规则

- 仅订阅 Profile 参与自动更新。
- 更新间隔设置允许的最小值和最大值。
- `next_update_at`、失败次数、暂停原因持久化。
- 应用启动时加载所有任务。
- 已过期任务分批补执行，避免启动瞬间并发下载。
- 同一 Profile 只允许一个更新任务。
- 手动更新取消或取代尚未开始的计划任务。
- 成功后失败次数清零并计算下一次更新时间。
- 可恢复错误进入指数退避。
- 永久错误暂停自动更新，等待用户编辑或手动重试。

### 12.4 退避建议

基础公式：

```text
delay = min(base × 2^failures, maximum) + jitter
```

要求：

- 使用饱和计算避免溢出。
- 随机抖动有固定比例上限。
- 测试通过注入时钟和随机源得到确定结果。
- `Retry-After` 合法且小于最大间隔时可以提高最低等待时间。
- 手动更新不受当前退避时间阻止。

### 12.5 生命周期

1. `setup` 完成 Profile 仓储后创建调度器。
2. 应用准备完成后启动调度循环。
3. 调度器只持有服务句柄，不长期持有仓储或核心锁。
4. 应用退出时发送取消信号。
5. 未开始任务立即取消。
6. 正在执行的文件事务完成提交或回滚。
7. 不创建脱离应用生命周期的无限线程。

### 12.6 先写测试

- 正常到期触发和未到期不触发。
- 应用重启恢复未来任务和过期任务。
- 多个过期任务分批执行。
- 同一 Profile 任务去重。
- 手动更新优先且成功后重置退避。
- 网络错误退避递增并封顶。
- 401、403 和无效配置暂停自动更新。
- 合法与非法 `Retry-After`。
- 注入时钟下的确定性抖动测试。
- 退出取消不会留下临时文件或损坏索引。

### 12.7 完成条件

- 自动更新与手动更新使用相同验证和提交流水线。
- 调度状态在应用重启后可恢复。
- 自动更新失败不改变当前运行配置。
- 证据写入 `docs/validation/stage-2/automatic-updates.md`。

## 13. 关卡八：安全、稳定性、真实样本与阶段收口

### 13.1 目标

覆盖阶段 2 的高风险失败路径，完成真实 Sidecar、Release 构建和阶段退出验收。

### 13.2 稳定性测试

- 连续创建、更新、切换和删除 Profile。
- 手动更新与自动任务竞争。
- 更新期间关闭应用。
- 原子替换前、中、后模拟失败。
- 索引、私有记录、源配置和生成配置分别损坏。
- 核心异常恢复与 Profile 热加载竞争。
- 订阅服务器慢响应、断流、超大正文和频繁失败。
- 长 Profile 名称、Unicode 名称和同名 Profile。

### 13.3 敏感信息扫描

使用专门的测试 Token、节点密码和 UUID 作为金丝雀值，扫描：

- Rust 和前端测试输出。
- `mihomo.log`。
- 应用普通日志。
- Command 和 Event 快照。
- `docs/validation/stage-2/`。
- Release 构建目录中的文本配置。

允许金丝雀值只存在于测试夹具和预期的私有存储测试文件中。

### 13.4 真实样本

- 使用项目负责人可合法使用的脱敏订阅样本。
- 至少覆盖常见 Clash/Mihomo YAML 结构和响应头差异。
- 样本不得提交真实 Token 或节点凭据。
- 可提交结构化、脱敏后的固定夹具。
- 记录不兼容样本、原因和是否阻断阶段退出。

### 13.5 Release 验证

```powershell
npm run check
cargo fmt --manifest-path src-tauri/Cargo.toml -- --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml
cargo test --manifest-path src-tauri/Cargo.toml --test mihomo_sidecar -- --ignored
cargo test --manifest-path src-tauri/Cargo.toml --test profile_pipeline -- --ignored
cargo test --manifest-path src-tauri/Cargo.toml --test profile_switching -- --ignored
npm run tauri build
```

### 13.6 人工验收

- 添加有效订阅并生成 Profile。
- 导入本地 YAML。
- 查看订阅流量和到期时间。
- 手动更新成功和失败。
- 核心停止时切换并确认不自动启动。
- 核心运行时切换并确认无需重启。
- 使用无效候选配置确认当前连接不受影响。
- 模拟热加载失败并确认 UI 报告已回滚。
- 修改自动更新间隔并重启应用，确认计划恢复。
- 删除非当前 Profile，确认当前 Profile 删除受保护。
- 中英文、浅色和深色主题检查。

### 13.7 证据目录

```text
docs/validation/stage-2/
  foundation.md
  core-config-boundary.md
  profile-storage.md
  subscription-import.md
  config-generation-validation.md
  profile-ui.md
  profile-switching-rollback.md
  automatic-updates.md
  security-scan.md
  stability.md
  final-build.md
  summary.md
  completion.md
```

## 14. 建议提交顺序

每个提交只包含一个可验证主题：

1. `refactor: make core use validated active config`
2. `feat: add profile models and repository`
3. `feat: add subscription download and yaml import`
4. `feat: generate and validate mihomo profiles`
5. `feat: add profile commands and management ui`
6. `feat: switch profiles with runtime rollback`
7. `feat: schedule subscription updates with backoff`
8. `test: cover stage 2 security and stability`
9. `docs: complete stage 2 validation`

提交前必须检查暂存文件列表，不使用 `git add .` 或 `git add -A`。

## 15. 阶段总验收清单

### 15.1 核心边界

- [x] 核心只从 `runtime/active.yaml` 启动。
- [x] 无有效 Profile 时返回 `profile_required`。
- [x] 配置测试不修改当前运行配置。
- [x] 热加载接口有超时、鉴权和错误映射。
- [x] `ProfileRequired` 不触发核心自动恢复。

### 15.2 仓储与安全

- [x] Profile 索引具备版本字段和损坏恢复。
- [x] 配置和索引使用原子写入。
- [x] 完整订阅 URL 只存在于私有记录。
- [x] 私有记录权限得到收紧。
- [x] 公共 DTO 和 Debug 输出不含私有字段。
- [x] 删除操作不存在路径穿越。

### 15.3 下载与导入

- [x] HTTP 超时、重定向和正文大小受限。
- [x] 网络错误正确区分可恢复与永久错误。
- [x] 订阅响应头得到容错解析。
- [x] 本地 YAML 导入后不依赖源文件。
- [x] 下载和导入不会直接修改活动配置。

### 15.4 生成与校验

- [x] YAML 使用结构化解析和修改。
- [x] Controller、Secret、TUN 和 LAN 安全字段受控。
- [x] 生成结果确定且可计算稳定哈希。
- [x] 真实 mihomo 配置测试通过后才提交。
- [x] 验证或提交失败保留上一可运行配置。

### 15.5 UI 与契约

- [x] Profile 页面支持所有必选 CRUD 和操作。
- [x] 长操作不阻塞 UI。
- [x] 冲突操作会被禁用。
- [x] URL、错误和订阅元数据正确脱敏和本地化。
- [x] 保存、切换和回滚结果得到区分。
- [x] 中英文和键盘操作通过。

### 15.6 切换与回滚

- [x] 停止状态切换不启动核心。
- [x] 运行状态切换使用热加载。
- [x] 热加载失败恢复 `previous-active.yaml`。
- [x] 回滚失败进入明确错误状态。
- [x] 索引、活动文件和核心运行状态保持一致。
- [x] 当前 Profile 删除受到保护。

### 15.7 自动更新

- [x] 更新计划持久化并在重启后恢复。
- [x] 同一 Profile 任务去重。
- [x] 手动更新优先于计划任务。
- [x] 可恢复错误指数退避并封顶。
- [x] 永久错误暂停自动更新。
- [x] 应用退出可取消调度且不损坏文件。

### 15.8 阶段收口

- [x] 前端质量链通过。
- [x] Rust 格式、Clippy 和测试通过。
- [x] 真实 Sidecar Profile 流水线通过。
- [x] 真实 Sidecar 热加载和回滚通过。
- [x] x64 Release 构建通过。
- [x] 敏感信息扫描通过。
- [x] 所有阻断和高严重级别问题关闭并回归。
- [x] 阶段 2 证据、总结和完成结论归档。

## 16. 风险与应对

| 风险 | 影响 | 应对 |
|---|---|---|
| 当前核心启动逻辑绑定空白配置 | Profile 无法真正驱动核心 | 关卡一先改造稳定活动配置边界 |
| YAML 结构差异较大 | 订阅兼容性不足 | 保留未知字段，真实脱敏样本回归 |
| 订阅覆盖安全字段 | Controller 或网络暴露 | 生成最后阶段强制覆盖并建立测试 |
| 热加载与核心恢复并发 | 状态和配置不一致 | 全局配置切换锁与统一核心操作边界 |
| 更新提交中断 | 文件或索引损坏 | 同目录临时文件、落盘刷新、原子替换 |
| URL 或节点凭据进入错误链 | 敏感信息泄露 | 网络层和验证层先脱敏再构造错误 |
| 自动任务集中触发 | 启动卡顿或请求风暴 | 分批恢复、任务去重、退避和抖动 |
| 回滚文件语义混淆 | 恢复错误 Profile | Profile 内 `previous.yaml` 与运行时 `previous-active.yaml` 分离 |
| 无 Profile 时自动启动 | 重复错误或恢复循环 | `profile_required` 作为非恢复型状态处理 |
| Dialog 权限过宽 | 前端可读取任意文件 | 仅开放选择文件，读取和校验留在 Rust |

## 17. 阶段退出条件

只有同时满足以下条件，阶段 2 才可以标记为完成：

1. 订阅 URL 和本地 YAML 均可生成真实 mihomo 接受的运行配置。
2. Profile 增删改查、手动更新和切换流程完整。
3. 配置下载、解析、生成、验证或提交失败不会破坏当前可运行配置。
4. 核心运行时切换可以热加载，核心停止时切换不会自动启动。
5. 热加载失败能够恢复切换前实际运行的配置。
6. 自动更新、持久化恢复、任务去重和指数退避通过自动化测试。
7. 普通日志、前端 DTO、错误、Events 和验收记录不泄露敏感信息。
8. Windows x64 Release 构建和真实 Sidecar 集成验收通过。
9. 阻断和高严重级别问题全部关闭并回归。
10. 输出阶段 2 总结，并明确给出以下结论之一：
    - `通过：进入阶段 3`
    - `有条件通过：完成列明整改后进入阶段 3`
    - `不通过：调整 Profile 或配置切换方案后重新验证`

## 18. 阶段完成产出

- 正式 Profile 领域模型和仓储。
- 订阅下载、响应头解析和本地 YAML 导入。
- 配置生成、安全覆盖和真实 mihomo 校验。
- 当前和上一份可运行配置的原子保护。
- Profile Commands、Events、DTO 和管理页面。
- 核心停止与运行状态下的 Profile 切换。
- 热加载失败回滚和回滚失败错误状态。
- 应用运行期间自动更新、恢复调度和指数退避。
- 敏感 URL、Token、节点凭据和配置正文脱敏机制。
- Rust、前端和真实 Sidecar 自动化测试。
- Windows x64 Release 构建记录。
- `docs/validation/stage-2/` 完整验收证据。
- 提供给阶段 3 的当前 Profile、活动配置和核心运行边界。
