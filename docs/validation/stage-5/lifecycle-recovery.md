# Stage 5 lifecycle and recovery validation

Date: 2026-07-22

## Automated coverage

- The service ledger rejects checksum corruption, unknown fields, oversized files, directories, hard links, zero PIDs, invalid object identities, and mismatched lease IDs.
- Repeated ledger clearing is idempotent and atomic replacement preserves the latest complete payload.
- Before/after inventory diff records only newly created stable identities. Cleanup intersects the lease inventory with the current inventory, so externally added or replaced routes are preserved.
- Network changes use a two-second debounce and exact one-, three-, and ten-second retry delays. A healthy core does not restart; three failed recoveries stop the core, clean lease objects, and enter `recovery_required`.
- Recovery attempt persistence and cleanup failures remain fail-closed. Manual repair is idempotent after a successful retry.
- Windows-only tests round-trip IPv4/IPv6 route identities, enumerate bounded route state, and verify non-zero adapter GUID/LUID identities.
- SCM resume and IP interface notifications are cancellable and feed the same independent recovery worker.

`cargo test --manifest-path src-service/Cargo.toml` passed 65 tests on Windows x64 after the ordered uninstall and fixed-data cleanup cases were added.

## Locked service asset

The release service was rebuilt with `cargo build --release --locked --target x86_64-pc-windows-msvc --manifest-path src-service/Cargo.toml`.

- Size: 1,144,832 bytes
- SHA-256: `A1716C0E57AE47F129CA7600F6174936EBFFFAE19E66A848A53F989F10568C7B`

The hash and size are locked in `src-tauri/binaries/manifest.json` and checked by `scripts/tun/prepare-assets.ps1`.

## Remaining manual gates

- Run the service/mihomo/app forced-termination matrix in isolated Windows 10 and Windows 11 VMs.
- Exercise Wi-Fi/wired switching, disconnect/reconnect, sleep, and Modern Standby on real hardware or a suitable VM host.
- Confirm no managed adapter, route, DNS entry, or firewall rule remains after every case.
