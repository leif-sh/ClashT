# clashT

[简体中文](README.md) | [English](README.en.md)

clashT is a Windows desktop proxy client built with Tauri 2, React, TypeScript, Rust, and mihomo. It runs mihomo as a controlled sidecar and keeps privileged operations—including configuration, system proxy, TUN, updates, and diagnostics—inside a Rust security boundary.

> Current version: `0.1.0-21`. The project is still in Beta and primarily targets Windows 10/11 x64. Validate TUN, installers, and in-app updates in a non-production environment first.

## Highlights

- **Profile management:** Import local Clash/Mihomo YAML files, manage subscriptions, combine multiple profiles, and roll back failed updates or switches.
- **Smart routing:** Choose smart, profile-defined, global proxy, or direct routing; define custom rules and policy groups; preview matches; and update signed geographic data.
- **Proxies and chains:** Browse proxy groups, switch nodes, run individual or batch latency tests, and configure proxy chains.
- **Windows integration:** Manage the system proxy, bypass list, LAN access, autostart, system tray, and single-instance behavior.
- **Experimental TUN:** Control TUN through an on-demand privileged Windows service, with exclusion rules, recovery, and sanitized diagnostics.
- **Monitoring:** Inspect real-time traffic, resource usage, active connections, and core logs, and close connections when needed.
- **Backup and restore:** Create encrypted local backups or store backups through WebDAV while keeping secrets inside the controlled boundary.
- **Secure updates:** Check, download, and install signed Beta updates after safely shutting down the core, system proxy, and TUN state.
- **Desktop experience:** Use light and dark themes, Chinese or English UI, persistent window state, and controlled deep-link imports.

## Quick Start

### Requirements

- Windows 10/11 x64
- Node.js 24 and npm 11, or newer versions compatible with the lockfile
- Rust stable with the `x86_64-pc-windows-msvc` toolchain
- Visual Studio 2022 Build Tools with the Desktop development with C++ workload and a Windows SDK
- Microsoft Edge WebView2 Runtime

Windows x64 and ARM64 sidecars for mihomo `v1.19.30` are pinned in the repository, so the proxy core normally does not need to be installed separately. The ARM64 sidecar is included, but the complete ARM64 build and runtime workflow has not yet been accepted.

### Install and run

```powershell
npm install
npm run tauri dev
```

For frontend-only development, run:

```powershell
npm run dev
```

Vite listens on `http://localhost:1420` by default. Browser mode does not provide Tauri commands, system proxy integration, TUN, or sidecar functionality.

## Verification and Builds

### Frontend checks

```powershell
npm run check
```

This runs the Prettier check, ESLint, Vitest, and the production build in sequence.

### Rust checks

The three Rust workspaces live in `src-tauri`, `crates/tun-protocol`, and `src-service`. Run the following commands for each manifest:

```powershell
cargo fmt --manifest-path <path-to-Cargo.toml> -- --check
cargo clippy --manifest-path <path-to-Cargo.toml> --all-targets --all-features -- -D warnings
cargo test --manifest-path <path-to-Cargo.toml>
```

For example, the desktop manifest is `src-tauri/Cargo.toml`.

### Build

```powershell
# Build frontend assets only
npm run build

# Build the Windows x64 executable without installers
npm run tauri build -- --target x86_64-pc-windows-msvc --no-bundle

# Build MSI and NSIS installers
npm run tauri build -- --target x86_64-pc-windows-msvc
```

The executable is written to `src-tauri/target/release/`; installers are placed in its `bundle/` subdirectory.

## Architecture

```text
React + TypeScript UI
          │
   Tauri Commands / Events
          │
Rust application services and security boundary
  ├─ Profiles, subscriptions, composition, and backups
  ├─ Core lifecycle, proxies, routing, and system proxy
  ├─ Monitoring, logs, diagnostics, and updates
  └─ TUN orchestration and safe recovery
          │
 mihomo Controller (REST / WebSocket) or authenticated IPC
          │
 Local mihomo sidecar / privileged Windows service + mihomo
```

The frontend cannot start processes, modify system settings, or access the mihomo Controller directly. The Controller Secret, full subscription URLs, configuration contents, and backup keys remain under Rust management and are not exposed to ordinary frontend logs.

## Repository Layout

```text
clashT/
├─ src/                       # React pages, feature modules, and shared code
├─ src-tauri/                 # Tauri/Rust desktop app, sidecars, resources, and integration tests
├─ crates/tun-protocol/       # Authenticated IPC shared by the app and privileged service
├─ src-service/               # Privileged Windows service for experimental TUN
├─ scripts/                   # Release, versioning, and TUN asset scripts
├─ design/                    # Frontend visual guidelines and reference image
└─ docs/                      # Designs, implementation plans, and validation records
```

## Documentation

- [Overall development plan](docs/clasht-development-plan.md)
- [Proxy capability optimization plan](docs/proxy-capability-optimization-master-plan.md)
- [Smart routing: bundled geographic data](docs/smart-routing-step-1-cn-direct-plan.md)
- [Smart routing: policy model](docs/smart-routing-step-2-policy-model-plan.md)
- [Smart routing: rulesets, DNS, and observability](docs/smart-routing-step-3-ruleset-dns-observability-plan.md)
- [Rust backend development guidelines](docs/rust-backend-development-guidelines.md)
- [Release runbook](docs/validation/stage-6/release-runbook.md)
- [Validation records](docs/validation/)

## Security and Privacy

- The mihomo Controller listens only on loopback and uses a random secret generated during installation.
- The frontend cannot read the Controller Secret, access arbitrary files, or run arbitrary commands.
- Subscription URLs, tokens, proxy credentials, and configuration contents are excluded from ordinary logs.
- System proxy and TUN changes include state backup, startup recovery, and shutdown cleanup.
- Privileged TUN operations are protected by restricted ACLs, HMAC, replay prevention, and a fixed command protocol.
- Diagnostic bundles use an allowlist and sensitive-data scanning and exclude raw subscriptions and complete proxy configurations.

Use this project only in compliance with applicable laws, service terms, and network policies.

## License

clashT is licensed under [GPL-3.0-only](LICENSE). Binary distributions must also comply with the licenses of mihomo and other third-party dependencies.
