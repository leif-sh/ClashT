# clashT 智能分流步骤 1：TUN 国内直连最小升级计划

> 文档版本：0.1
>
> 日期：2026-08-06
>
> 上级规划：`docs/clasht-development-plan.md`
>
> 后续步骤：`docs/smart-routing-step-2-policy-model-plan.md`
>
> 前端规范：`design/FRONTEND_DESIGN_PROMPT.md`
>
> 状态：自动化实现与安装包构建完成，待 Windows 手工矩阵

## 1. 目标

在不改变系统代理模式、不引入完整规则编辑器的前提下，为 Windows TUN 增加稳定、可离线工作的“中国大陆域名与 IP 直连”能力。

完成后应满足：

- TUN 仍捕获系统流量，但命中中国大陆规则的连接经 Mihomo `DIRECT` 出口，不经过代理节点。
- 订阅中已有的广告拦截、流媒体或用户显式规则保持更高优先级。
- 未命中国内规则的连接继续使用订阅原有的终结规则；订阅没有终结规则时使用 `MATCH,GLOBAL`。
- 新安装在断网环境中也能加载随包提供的地理数据，不依赖首次启动在线下载。
- 关闭 TUN 后的系统代理路径完全保持现状。

## 2. 当前基线

当前 `RuntimeMaterializer` 在 TUN 开启时会：

1. 强制 `mode: rule`。
2. 从空白映射重建受管 TUN 与 DNS 字段。
3. 把 `NetworkSettings.bypass` 转换为 `DIRECT` 规则并放在订阅规则之前。
4. 保留订阅原有 `rules`。
5. 仅当订阅没有 `MATCH` 时追加 `MATCH,GLOBAL`。

默认 bypass 只有 `localhost`、`127.*` 和 `<local>`，不能代表完整的国内分流。因此当前国内网站是否直连取决于订阅内容，不同订阅的行为可能不同。

主要基线文件：

- `src-tauri/src/runtime/materializer.rs`
- `src-tauri/src/runtime/model.rs`
- `src-tauri/src/profile/generator.rs`
- `src-tauri/src/commands/tun.rs`
- `src-service/src/core.rs`
- `src-service/src/runtime.rs`

## 3. 范围与非目标

### 3.1 本步骤必须完成

- 随安装包固定提供 `GeoSite.dat` 与 `Country.mmdb`，记录版本、来源、许可证和 SHA-256。
- 普通侧配置测试和特权服务运行使用同一版本的地理数据。
- 在 TUN 规则的终结规则之前注入局域网、中国域名和中国 IP 直连规则。
- 识别已有等价规则，避免重复注入。
- 保留订阅显式规则的顺序和优先级。
- 增加 Rust 单元测试、真实 mihomo 配置测试和 Windows 手工验证矩阵。
- 在现有 TUN 设置区域显示只读状态：“国内直连：已启用”和规则数据版本。

### 3.2 本步骤不实现

- 系统代理模式的智能分流。
- “智能分流 / 跟随订阅 / 全局代理 / 全局直连”产品模式。
- 在线更新地理数据。
- 自定义规则编辑器、规则订阅或规则命中检测器。
- 按进程、应用包、端口或地区进行高级分流。
- 把全部中国 IP 从 TUN 路由表排除。
- 按直连/代理出口拆分流量统计。

## 4. 核心设计决策

### 4.1 捕获与出口分离

TUN 的职责是捕获流量，`DIRECT` 或代理组决定出口。本步骤不使用 `route-exclude-address` 绕开 TUN：中国流量仍进入 Mihomo，以便保留域名规则、连接记录和临时覆写能力，但 `DIRECT` 出口不会使用代理节点。

### 4.2 订阅显式规则优先

规则按以下层级物化：

```text
程序/用户 bypass DIRECT
        ↓
订阅原有的非终结规则（顺序不变）
        ↓
clashT 局域网与中国大陆 DIRECT 基线
        ↓
订阅原有的第一个终结规则及其后内容
        ↓
没有终结规则时追加 MATCH,GLOBAL
```

这使订阅明确声明的流媒体、广告拦截或特殊代理规则优先于国内默认值。例如订阅要求某个中国域名走代理时，该规则不会被 `GEOSITE,CN,DIRECT` 抢先匹配。

### 4.3 不依赖首次在线下载

单独写入 `GEOSITE,CN` 和 `GEOIP,CN` 而不提供数据库，会让干净机器的行为依赖网络和 Mihomo 的隐式下载。本步骤必须把固定版本的 `GeoSite.dat`、`Country.mmdb` 作为发布资产处理：

- 构建清单记录上游仓库、不可变版本或 commit、文件大小、SHA-256 和许可证。
- Tauri 普通侧测试目录与 LocalSystem 服务运行目录均只能接收校验通过的固定资产。
- 特权服务不得读取或执行用户可写目录中的未校验地理数据。
- 缺失、哈希错误或版本不匹配时拒绝启用 TUN，并返回稳定错误 `routing_assets_invalid`。
- 发布构建不得静默回退到在线下载。

## 5. 规则物化契约

### 5.1 固定基线规则

在订阅终结规则之前插入：

```yaml
rules:
  - IP-CIDR,10.0.0.0/8,DIRECT,no-resolve
  - IP-CIDR,172.16.0.0/12,DIRECT,no-resolve
  - IP-CIDR,192.168.0.0/16,DIRECT,no-resolve
  - IP-CIDR,169.254.0.0/16,DIRECT,no-resolve
  - IP-CIDR6,fc00::/7,DIRECT,no-resolve
  - IP-CIDR6,fe80::/10,DIRECT,no-resolve
  - GEOSITE,CN,DIRECT
  - GEOIP,CN,DIRECT
```

约束：

- `GEOSITE,CN` 必须位于 `GEOIP,CN` 前，优先利用域名信息，减少额外 IP 解析。
- 固定网段规则必须带 `no-resolve`；`GEOIP,CN` 不带该参数，使未收录进 `GEOSITE,CN` 的国内域名仍能通过真实 IP 命中直连。
- 不注入 `MATCH` 之前的重复等价项；比较时忽略规则类型和 `CN` 的 ASCII 大小写，但不尝试重排订阅规则。
- 只把第一个 `MATCH` 视为终结位置；若 `MATCH` 后还有内容，原样保留并记录脱敏警告，不能擅自删除订阅内容。
- `rules` 存在但不是 YAML sequence 时继续返回 `InvalidRuntimeConfig`。
- 本步骤仅在 `CaptureMode::Tun` 时注入；普通系统代理候选保持字节语义不变。

### 5.2 建议的内部函数

在 `src-tauri/src/runtime/materializer.rs` 中把现有规则逻辑拆为可单测的纯函数：

```rust
fn materialize_tun_routing_rules(
    root: &mut Mapping,
    settings: &NetworkSettings,
    tun_settings: &TunSettings,
) -> Result<(), AppError>;

fn insert_before_terminal_match(
    existing: Vec<Value>,
    managed_rules: &[&str],
) -> Result<Vec<Value>, AppError>;

fn is_equivalent_managed_rule(rule: &str, managed: &str) -> bool;
```

不要为任意 Clash 规则实现完整解析器；本步骤只解析识别固定规则所需的逗号字段和 ASCII 大小写。

## 6. 资产与特权边界

### 6.1 建议文件

```text
src-tauri/resources/routing/
  GeoSite.dat
  Country.mmdb
  manifest.json

scripts/routing/
  prepare-routing-assets.ps1

scripts/release/
  validate-routing-assets.mjs
  validate-routing-assets.test.mjs
```

如果二进制资产不纳入 Git，`manifest.json` 必须纳入 Git，并由准备脚本从固定来源取得文件；构建和 CI 在文件缺失时必须失败，不能自动选择“最新版”。

### 6.2 普通侧与服务侧

- 普通侧 `mihomo -t` 使用只读发布资产或校验后复制到临时测试目录的资产。
- 安装器把固定资产安装到受保护的 Program Files 版本目录。
- `clashTService` 启动或升级时把校验通过的资产原子复制到 `%ProgramData%\clashT\runtime\`，并保持上一版本用于失败回滚。
- 服务二次验证配置时确认地理数据文件位于受管目录、不是 reparse point、大小与哈希匹配。
- 配置和日志不得记录用户目录、SID 或资产下载 URL 中的敏感查询参数。

## 7. 前端改动

在现有 `TunSettingsPanel` 内增加紧凑只读摘要，不新增独立页面：

- 标题：`国内直连`
- 状态：`已启用`、`规则数据不可用` 或 `等待 TUN 启用`
- 辅助信息：规则数据版本和“流量仍由 TUN 捕获，命中后直接连接”
- 资产无效时使用现有错误 callout，并提供“修复客户端安装”，不提供未经校验的应用内下载按钮。

视觉要求：

- 复用现有 `.panel`、状态胶囊、表单间距和语义色。
- 正常状态使用薄荷青绿；资产错误使用真实错误色。
- 不添加大面积高饱和卡片、虚构命中数或装饰图表。
- 覆盖中文、英文、键盘焦点、200% 缩放和窄窗口。

涉及文件预计包括：

- `src-tauri/src/commands/tun.rs`
- `src/shared/api/tun.ts`
- `src/features/tun/TunSettingsPanel.tsx`
- `src/features/tun/TunSettingsPanel.test.tsx`
- `src/shared/i18n/locales/zh-CN.json`
- `src/shared/i18n/locales/en.json`
- `src/index.css`（只有现有样式无法表达状态时才修改）

## 8. 测试计划

### 8.1 Rust 单元测试

- 订阅有 `MATCH,Proxy`：受管规则插入在其之前。
- 订阅没有 `MATCH`：受管规则后追加 `MATCH,GLOBAL`。
- 订阅已有 `GEOSITE,CN,DIRECT`：不重复注入该规则。
- 订阅已有 `GEOIP,cn,DIRECT`：大小写不导致重复。
- 订阅遗留 `GEOIP,cn,DIRECT,no-resolve`：保留订阅规则，并补充托管的可解析 `GEOIP,CN,DIRECT`。
- 订阅显式代理规则保持在国内默认规则之前。
- bypass 规则仍保持最高优先级。
- 非 TUN 配置不注入任何国内规则。
- 非 sequence 的 `rules` 被拒绝。
- `MATCH` 后的订阅内容不丢失。

### 8.2 资产与真实核心测试

- 清空临时 mihomo home，在禁网条件下对生成配置执行 `mihomo -t` 成功。
- GeoSite、MMDB 缺失、截断、哈希错误和版本不匹配均被拒绝。
- 服务资产提交中断后仍可使用上一完整版本。
- x64 与 ARM64 发布清单分别验证，不能交叉接受清单。

### 8.3 前端测试

- TUN 关闭、运行、资产错误三种状态文案正确。
- loading、disabled、error 不产生虚假“已启用”。
- 中英文键存在且不使用固定宽度截断关键说明。

### 8.4 Windows 人工矩阵

- Windows 10 22H2、Windows 11 23H2/24H2。
- 百度、哔哩哔哩、国内软件下载站命中 `GEOSITE(CN)` 并显示 `DIRECT`。
- 仅有 IP 的中国目标命中 `GEOIP(CN)` 并显示 `DIRECT`。
- Google、GitHub 等未命中国内规则的目标走当前代理组。
- 局域网网关、NAS、打印机和本机服务保持可访问。
- TCP、UDP、QUIC、DNS 分别验证。
- 断网启动、资产损坏、服务重启、睡眠恢复后行为稳定。

## 9. 必跑验证

```powershell
cargo fmt --manifest-path src-tauri/Cargo.toml -- --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml runtime::materializer
cargo test --manifest-path src-tauri/Cargo.toml --test mihomo_sidecar

cargo fmt --manifest-path src-service/Cargo.toml -- --check
cargo clippy --manifest-path src-service/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path src-service/Cargo.toml

npm run check
npm run release:test
git diff --check
```

打包资产或安装器发生变化时还必须运行 `npm run tauri build`，并验证 MSI 与 NSIS 安装、修复和卸载。

## 10. 验收标准

- [ ] TUN 下订阅显式规则优先，国内默认规则位于终结规则之前。
- [ ] 国内域名和中国 IP 命中 `DIRECT`，国外未匹配流量走当前代理策略。
- [ ] `DIRECT` 连接不经过代理节点，连接页面能看到实际规则与链路。
- [ ] 普通系统代理生成结果没有语义变化。
- [ ] 干净机器断网时地理规则仍可加载。
- [ ] 资产缺失或损坏时拒绝启用 TUN，不产生虚假运行状态。
- [ ] TUN 关闭、失败回退和卸载不遗留新资产的临时文件。
- [ ] 自动化检查与 Windows 手工矩阵通过，验证证据进入 `docs/validation/smart-routing-step-1/`。

## 11. 风险与回滚

| 风险                       | 影响                   | 应对                                                   |
| -------------------------- | ---------------------- | ------------------------------------------------------ |
| 地理数据陈旧               | 新域名或 IP 被错误分流 | 固定显示版本；步骤 3 增加签名更新与回滚                |
| 国内 CDN 承载海外业务      | 误判为直连             | 订阅显式域名规则优先于 CN 默认值                       |
| MMDB/GeoSite 缺失          | TUN 启动失败           | 随包提供、启动前验签/验哈希、保留上一版本              |
| `MATCH` 位置异常           | 后续规则永不命中       | 不改写订阅内容，记录脱敏诊断警告                       |
| 规则变化导致部分站点不可用 | 用户联网受影响         | 发布开关控制注入；可回滚到上一应用版本，Profile 不迁移 |

## 12. 参考资料

- Mihomo 路由规则：`https://wiki.metacubex.one/en/config/rules/`
- Mihomo TUN：`https://wiki.metacubex.one/en/config/inbound/tun/`
- Clash Verge Rev 自定义规则：`https://www.clashverge.dev/guide/rules.html`
- Karing 分流策略：`https://karing.app/en/tutorial/diversion`
