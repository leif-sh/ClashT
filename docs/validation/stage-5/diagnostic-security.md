# Stage 5 diagnostic security validation

Date: 2026-07-22

## Fixed TUN allowlist

The diagnostic exporter generates three stage 5 entries from the typed aggregate status snapshot:

- `tun/status.json`: phase, core owner, strict-route and fallback flags, and the last healthy timestamp.
- `tun/component.json`: component state, service version, and protocol version.
- `tun/recovery-summary.json`: recovery phase, bounded attempt count, and generation timestamp.

No diagnostic path accepts a caller-provided entry name or reads the service data directory. The exporter does not copy the ProgramData ledger, `service.secret`, `active.yaml`, complete service logs, interface names, IP/DNS values, SIDs, or firewall rule bodies. The preview and post-write archive rescan use the same exact entry allowlist.

## Failure-closed scanning

Automated cases require export rejection for:

- the known Controller secret and HMAC/secret markers;
- Windows SIDs and Program Files, Users, or clashT ProgramData paths;
- subscription fields, URLs, token/username/password/UUID fields, and raw proxy YAML markers;
- `service.secret`, `active.yaml`, DNS/interface/firewall fields, and IPv4 addresses.

The generated TUN documents have exact-key schema assertions and pass the same scanner used before and after ZIP creation. Cancellation, destination overwrite refusal, and exact archive allowlist regression tests remain active.

## Verification

- `cargo test --manifest-path src-tauri/Cargo.toml diagnostics --lib`: 5 passed.
- `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings`: passed.

The complete Rust, frontend, release, formatting, and asset validation chain is recorded separately in the final stage 5 completion evidence.
