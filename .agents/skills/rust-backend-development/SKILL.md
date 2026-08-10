---
name: rust-backend-development
description: Apply the clashT Rust backend architecture, coding, security, recovery, testing, versioning, and verification rules. Use when planning, implementing, fixing, refactoring, or reviewing Rust changes in src-tauri, src-service, or crates/tun-protocol, including Tauri commands, persistence, Windows system integration, TUN lifecycle, privileged service code, and authenticated IPC contracts.
---

# Rust Backend Development

Use the repository's canonical backend standard for every Rust backend task. Keep this skill procedural and keep detailed rules in the document so there is one source of truth.

## Required workflow

1. Read `../../../docs/rust-backend-development-guidelines.md` completely before planning or editing Rust backend code.
2. Read the repository root `AGENTS.md` and the affected manifests, modules, callers, tests, and protocol consumers.
3. Identify whether the change affects `src-tauri`, `src-service`, `crates/tun-protocol`, frontend contracts, persisted state, Windows resources, release assets, or more than one boundary.
4. Apply the document's architecture, validation, security, transaction, recovery, concurrency, and testing rules. Treat its mandatory language as a merge requirement.
5. Use the smallest coherent change and add risk-proportional regression coverage, including failure and recovery behavior for stateful operations.
6. Decide whether the repository's automatic version increment applies. If it applies, complete the synchronized application/service/asset workflow from `AGENTS.md`; if the task is only documentation, tests, refactoring, styling, build, or tooling, do not increment it.
7. Run targeted checks, then use `$pre-commit-ci` and its complete local CI-equivalent gate before committing.
8. Review the standard's final checklist and stage only files belonging to the current task.

## Boundary reminders

- Keep Tauri commands thin, domain behavior in domain modules, persistence in repositories, and process/platform calls behind focused adapters.
- Keep privileged Windows/TUN work in `src-service`; keep shared authenticated wire contracts only in `crates/tun-protocol`.
- Preserve explicit ownership, rollback, idempotency, timeouts, cancellation, redaction, and `RecoveryRequired` semantics for system-changing workflows.
- Never bypass locked-asset hashes, signatures, service/application version parity, protocol authentication, or Windows ownership checks.

## Canonical reference

The single source of truth is `../../../docs/rust-backend-development-guidelines.md`. Update that document first when repository architecture or policy changes, then adjust this workflow only if how agents consume the standard must change.
