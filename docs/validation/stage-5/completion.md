# Stage 5 completion decision

Date: 2026-07-22

## Scope completed

- Authenticated, replay-resistant IPC and a per-machine privileged Windows service enforce the privilege boundary without elevating the desktop application.
- The fixed mihomo/Wintun supply-chain contract, strict TUN configuration, single-owner transition transaction, persisted startup recovery, bounded lease ledger, and network/power reconciliation are implemented and covered by failure-injection tests.
- Settings exposes the experimental feature with two-step confirmation, state-specific actions, failure-closed component checks, and responsive dark-theme layouts at 720, 960, and 1440 pixels.
- Diagnostic export uses three fixed TUN entries with typed allowlisted fields and rejects secret, SID, path, subscription, proxy, DNS, adapter, firewall, URL, and IP patterns.
- NSIS and MSI include elevation/bootstrap, rollback, ordered cleanup, and failure propagation. Both packages were rebuilt successfully from locked assets.

## Final automated quality evidence

| Area                     | Result                                                                                               |
| ------------------------ | ---------------------------------------------------------------------------------------------------- |
| TUN protocol             | fmt and clippy passed; 7 tests passed                                                                |
| Privileged service       | fmt and clippy passed; 65 tests passed                                                               |
| Desktop Rust application | fmt and clippy passed; 177 unit tests, 1 SID bootstrap, 3 sidecar, and 1 hot-reload test passed      |
| Repeated transitions     | 100 deterministic enable/disable transactions ended disabled; every ownership/core action counted    |
| Frontend                 | ESLint passed; 11 files / 32 tests passed; TypeScript and Vite production build passed               |
| Release contract         | 24 tests and locked TUN asset validation passed                                                      |
| Final package build      | Tauri release build produced both NSIS and MSI; WiX ICE validation ran outside the workspace sandbox |
| Changed-file formatting  | Rust fmt, scoped Prettier, and `git diff --check` passed                                             |

`cargo deny` is not installed in this environment. The repository-wide Prettier command is also not a clean signal in the current worktree because four pre-existing, out-of-scope API files fail its check; the files changed for this closeout pass their scoped format checks. Neither limitation is recorded as a product pass.

## Built artifacts

| Package                        |             Size | SHA-256                                                            |
| ------------------------------ | ---------------: | ------------------------------------------------------------------ |
| `clashT_0.1.0-1_x64-setup.exe` | 18,186,452 bytes | `2F8F7FF5673C920138FFBE8B01D2785C52506EEA585C7D7E0B806E6A85A56E52` |
| `clashT_0.1.0-1_x64_en-US.msi` | 25,890,816 bytes | `DF8B8FA8BFD0F84B6B6C2DAB0A4227F68B7773981EA00F12158A591E26297C27` |

## Blocking release gates

- Clean Windows 10 22H2 and Windows 11 23H2/24H2 VM runs for NSIS/MSI install, repair, upgrade, uninstall, UAC cancellation, over-the-shoulder elevation, injected cleanup failures, and exact return codes.
- App/service/mihomo forced termination, Wi-Fi/wired changes, disconnect/reconnect, sleep/standby/hibernate, and zero managed network residue after each case.
- 100 real ordinary/TUN switches and a 60-minute real TUN residency run with single-core, route, DNS, firewall, adapter, CPU, memory, and handle evidence.
- Packaged WebView2 light/dark, Chinese/English, keyboard traversal, 720/960/1440 widths, 200% display scaling, and reduced-motion checks.
- The inherited stage 3 PAC/AutoDetect restoration gate remains open and is not overridden by stage 5 evidence.

## Unique decision

**有条件通过：完成列明的网络、电源或安装器整改后开放实验性 TUN**

This decision means implementation is complete, but the experimental feature must remain release-gated until every isolated-Windows item above has evidence and no high-severity network residue or dual-core defect is found.
