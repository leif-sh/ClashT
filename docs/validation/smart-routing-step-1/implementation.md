# 智能分流步骤 1 实现记录

日期：2026-08-06

## 已实现

- TUN 规则按“程序 bypass → 订阅非终结规则 → 局域网/CN 直连基线 → 订阅首个 MATCH 及尾部”的顺序物化。
- 固定基线包含 4 条 IPv4、2 条 IPv6、`GEOSITE,CN` 与 `GEOIP,CN`；IP 规则均带 `no-resolve`。
- 等价规则比较忽略规则类型与 `CN` 的 ASCII 大小写；订阅 `MATCH` 后内容原样保留。
- TUN 显式设置 `geo-auto-update: false`，不允许发布构建静默依赖首次在线下载。
- 打包 MetaCubeX meta-rules-dat `2026-08-06.0728` 的 `GeoSite.dat` 与 `Country.mmdb`，清单固定 release id、asset id、commit、大小、SHA-256 与 GPL-3.0-only 许可证。
- 桌面端启用前验证打包资产并返回稳定错误 `routing_assets_invalid`。
- 特权服务从 Program Files 固定目录二次验证资产，拒绝符号链接/reparse point，并提交到 `%ProgramData%\clashT\runtime`；替换时保留上一完整文件。
- TUN 面板显示“国内直连”的等待、启用和规则数据不可用状态，以及真实规则版本。

## 前端设计自检

- 复用现有 `.panel`、状态胶囊、间距与主题令牌，没有新增独立页面或装饰图表。
- 正常状态只使用薄荷青绿，资产错误使用真实错误色；状态同时包含文字。
- 摘要使用自适应网格，窄窗口改为单列，不以固定宽度截断中英文说明。
- 已对照 `design/clashT主界面设计风格.png` 检查深海军蓝表面、细描边、克制发光与信息密度。

## 尚待人工验证

- Windows 10 22H2、Windows 11 23H2/24H2 的真实 TUN 联网矩阵。
- MSI/NSIS 安装、修复、升级与卸载的实际机器操作。
- 百度、哔哩哔哩、国内纯 IP、Google、GitHub、局域网设备、TCP/UDP/QUIC/DNS 的连接页规则与链路检查。
