# Stage 5 TUN settings UI validation

Date: 2026-07-22

## Implemented states

- The Settings page places `Experimental TUN` after Network and before Diagnostics.
- The panel consumes the aggregated Rust `TunStatusDto`; it does not invent adapter names, IP addresses, DNS servers, route counts, or health timestamps.
- Component unavailable and version mismatch states fail closed and direct the user to the complete installer without offering an in-app download or privileged file action.
- Enable requires two explicit keyboard-accessible dialog steps. The second step records the system-proxy fallback choice; strict route remains an off-state-only advanced option.
- Running, recovering, and recovery-required states expose only actions valid for that state. Repair invokes the authenticated service cleanup and local-runtime restoration transaction.

## Automated evidence

- `pnpm run lint`: passed.
- `pnpm test`: 11 files / 32 tests passed, including confirmation cancellation and rollback, two-step enable, running, recovering, install damage, version mismatch, and repair-required cases.
- `pnpm run build`: TypeScript and Vite production build passed.
- `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings`: passed.
- `cargo test --manifest-path src-tauri/Cargo.toml`: 177 unit tests, 3 sidecar tests, and 1 profile hot-reload test passed.

## Render checks

The local Settings route was rendered in the in-app browser against the repository Vite build and compared with `design/clashT主界面设计风格.png`.

| Viewport   | Document measurement                                            | Result                                                                                                                                                       |
| ---------- | --------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| 1440 × 960 | `scrollWidth = 1440`, `scrollHeight = 2507`                     | No horizontal overflow. The desktop navigation, content column, and card hierarchy retain the reference design's deep-navy visual language.                  |
| 960 × 960  | `scrollWidth = 960`, `scrollHeight = 2478`                      | No horizontal overflow.                                                                                                                                      |
| 720 × 960  | `scrollWidth = 720`, `scrollHeight = 2691`, `clientWidth = 720` | No horizontal overflow. The sidebar collapses to its compact icon treatment and the content remains readable without clipping; the screenshot was inspected. |

The direct browser preview has no Tauri bridge. This was used to verify the required failure-closed presentation: the panel showed `Install damaged`, hid `Enable TUN`, and retained installer repair guidance.

This render evidence is deliberately limited to the dark-theme responsive layout. The preview rolled theme persistence back when the missing Tauri bridge rejected the command, browser zoom did not alter the emulated device scale, and synthetic Tab presses did not establish a page focus trail. Those results are not treated as passes.

## Remaining manual visual gates

- Windows WebView2 at 200% display scaling.
- `prefers-reduced-motion` verification in the packaged desktop app.
- Light-theme comparison at 720/960/1440 widths.
- Keyboard focus traversal in the packaged desktop app.
