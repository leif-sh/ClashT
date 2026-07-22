# clashT

[简体中文](README.md) | [English](README.en.md)

clashT is a Windows desktop proxy client built with Tauri 2, React, TypeScript, Rust, and mihomo. It runs mihomo as a controlled sidecar and provides subscription and configuration management, proxy selection, system proxy integration, runtime monitoring, and diagnostics.

> The current version is `0.1.0-1` and is being prepared for a Windows x64 Beta release. Stages 1, 2, and 4 are complete, while stage 3 is conditionally accepted because PAC/AutoDetect restoration and the remaining Windows network matrix are still open. Experimental TUN and the signed update path are implemented and automatically verified, but the isolated-Windows acceptance matrix, remote GitHub Release loop, and real in-app upgrade remain release gates.

## Features

- Manage subscriptions and local Clash/Mihomo YAML profiles, including refresh, switching, and rollback on failure.
- Start, stop, restart, monitor, and recover the mihomo core.
- Browse proxy groups and nodes, switch nodes, and run individual or batch latency tests.
- Switch between Rule, Global, and Direct modes.
- Enable, disable, and restore the Windows system proxy; configure bypass rules and LAN access.
- Monitor real-time traffic, active connections, and core logs, with support for closing connections.
- Export diagnostic bundles protected by an allowlist and sensitive-data scanning.
- Use an on-demand privileged Windows service for experimental TUN, which is disabled by default and supports controlled transitions, recovery, and sanitized diagnostics.
- Check, download, and install Ed25519-signed Beta updates after safely shutting down the core, system proxy, and TUN state.
- Use the system tray, single-instance behavior, window state persistence, light and dark themes, and Chinese or English UI.

## Architecture

```text
React + TypeScript UI
          │
   Tauri Commands / Events
          │
Rust application services and security boundary
  ├─ Profiles and subscriptions
  ├─ Core lifecycle
  ├─ Proxies, modes, and system proxy
  ├─ Monitoring, logs, and diagnostics
  └─ TUN orchestration and update-safe shutdown
          │
 mihomo Controller (REST / WebSocket) or authenticated IPC
          │
 Local mihomo sidecar / privileged Windows service + mihomo
```

The frontend cannot start processes, modify system settings, or access the mihomo Controller directly. The Controller Secret, full subscription URLs, and configuration contents remain within the private boundary managed by Rust.

## Requirements

Development and builds currently target Windows. The recommended environment is:

- Windows 10/11 x64. ARM64 sidecar binaries are included, but full ARM64 build and runtime verification has not been completed.
- Node.js 24 and npm 11, or newer versions compatible with the current lockfile.
- Rust stable with the `x86_64-pc-windows-msvc` toolchain.
- Visual Studio 2022 Build Tools with the Desktop development with C++ workload and a Windows SDK.
- Microsoft Edge WebView2 Runtime.

Windows x64 and ARM64 sidecars for mihomo `v1.19.27` are pinned in `src-tauri/binaries/`, so the proxy core normally does not need to be installed separately.

## Getting Started

Install dependencies:

```powershell
npm install
```

Start the Tauri desktop development environment:

```powershell
npm run tauri dev
```

To work on the frontend only, start Vite:

```powershell
npm run dev
```

The Vite development server runs at `http://localhost:1420` by default. Browser mode does not provide Tauri native commands, system proxy integration, or sidecar functionality.

## Quality Checks

Run the complete frontend check suite:

```powershell
npm run check
```

Run Rust formatting, static analysis, and tests:

```powershell
cargo fmt --manifest-path src-tauri/Cargo.toml -- --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets --all-features -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml
cargo fmt --manifest-path crates/tun-protocol/Cargo.toml -- --check
cargo clippy --manifest-path crates/tun-protocol/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path crates/tun-protocol/Cargo.toml
cargo fmt --manifest-path src-service/Cargo.toml -- --check
cargo clippy --manifest-path src-service/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path src-service/Cargo.toml
```

`npm run check` runs Prettier checks, ESLint, Vitest, and the production build in sequence.

## Building

Build the production frontend assets only:

```powershell
npm run build
```

Build the Windows x64 executable without an installer:

```powershell
npm run tauri build -- --target x86_64-pc-windows-msvc --no-bundle
```

Build MSI and NSIS installers:

```powershell
npm run tauri build -- --target x86_64-pc-windows-msvc
```

Build outputs are written to `src-tauri/target/release/`, with installers in its `bundle/` subdirectory.

## Project Structure

```text
clashT/
├─ src/                       # React frontend
│  ├─ app/                    # Routing and global providers
│  ├─ features/               # Feature components and state logic
│  ├─ pages/                  # Dashboard, profiles, proxies, connections, logs, settings
│  └─ shared/                 # APIs, i18n, theme, and shared settings
├─ src-tauri/
│  ├─ src/                    # Rust services, commands, and desktop integration
│  ├─ binaries/               # Pinned mihomo sidecars and verification manifest
│  ├─ tests/                  # Rust integration and sidecar contract tests
│  └─ tauri.conf.json         # Tauri window, bundle, and security configuration
├─ crates/tun-protocol/       # Authenticated IPC shared by the app and privileged service
├─ src-service/               # Privileged Windows service for experimental TUN
├─ design/                    # Frontend visual guidelines and reference image
└─ docs/                      # Stage plans, designs, and verification records
```

## Development Status

| Stage | Scope                                      | Status                                                                                  |
| ----- | ------------------------------------------ | --------------------------------------------------------------------------------------- |
| 0     | Technical validation                       | Complete                                                                                |
| 1     | Application foundation and core management | Complete                                                                                |
| 2     | Subscriptions and profiles                 | Complete                                                                                |
| 3     | Proxies, modes, and system proxy           | Automated verification complete; manual network matrix pending                          |
| 4     | Monitoring and diagnostics                 | Complete                                                                                |
| 5     | Experimental TUN                           | Implementation and automated verification complete; isolated-Windows acceptance pending |
| 6     | Release and updates                        | Implementation and signed build complete; remote release and real upgrade pending       |
| 7     | macOS and Linux expansion                  | Planned for a later phase                                                               |

See the detailed roadmap and verification records (currently written in Chinese):

- [Overall development plan](docs/clasht-development-plan.md)
- [Stage 3: proxies, modes, and system proxy](docs/stage-3-node-mode-system-proxy-plan.md)
- [Stage 4: monitoring and diagnostics](docs/stage-4-monitoring-diagnostics-plan.md)
- [Stage 4 verification summary](docs/validation/stage-4/summary.md)
- [Stage 5: experimental Windows TUN](docs/stage-5-experimental-tun-plan.md)
- [Stage 5 acceptance decision](docs/validation/stage-5/completion.md)
- [Stage 6: release and updates](docs/stage-6-release-update-plan.md)
- [Stage 6 verification summary](docs/validation/stage-6/summary.md)

## Security and Privacy

- The mihomo Controller listens only on loopback and uses a random Secret generated during installation.
- The frontend cannot read the Controller Secret, access arbitrary files, or execute arbitrary commands.
- Subscription URLs, tokens, proxy credentials, and configuration contents are excluded from regular logs.
- System proxy changes include original-state backup, startup recovery, and exit cleanup.
- Privileged TUN operations run in an on-demand Windows service protected by restricted ACLs, HMAC, replay prevention, and a fixed command protocol.
- Diagnostic bundles exclude raw subscriptions, connection details, full process paths, and sensitive proxy settings by default.

Use this project only in compliance with applicable laws, service terms, and network administration policies.

## License

The Rust package manifest declares this project under [GPL-3.0](https://www.gnu.org/licenses/gpl-3.0.html). Binary distributions must also comply with the licenses of clashT, mihomo, and all other third-party dependencies.
