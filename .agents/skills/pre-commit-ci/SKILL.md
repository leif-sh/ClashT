---
name: pre-commit-ci
description: Run the clashT repository's GitHub Actions CI checks locally, diagnose failures, repair their root causes, and re-run the complete gate before committing. Use whenever Codex is about to create a Git commit in this repository or is asked to investigate or prevent CI failures.
---

# Pre-commit CI

## Required workflow

1. Read `.github/workflows/ci.yml` and compare it with `scripts/verify-ci.ps1`. Update the script first if CI steps, arguments, runtime targets, or ordering changed.
2. Run the complete gate from the repository root immediately before staging or committing:

   ```powershell
   pwsh -NoProfile -File .agents/skills/pre-commit-ci/scripts/verify-ci.ps1
   ```

3. Preserve every command's real exit code. Never use wrappers or pipelines that mask a failure.
4. If a step fails, do not commit. Re-run that exact command directly, capture its error, and determine whether the cause is code, generated assets, formatting, lockfiles, checkout normalization, or the local environment.
5. Fix the smallest root cause in scope. Add or tighten a regression check when practical. Do not weaken, skip, or delete a legitimate CI check merely to obtain a pass.
6. Re-run the failed command, then re-run the complete gate. Continue the diagnose-fix-verify loop autonomously until it passes.
7. Inspect `git status` and the final diff. Stage only files belonging to the current request, then commit.

## Failure handling

- Treat the first failing step as the initial diagnostic boundary; later steps may not have run.
- Compare behavior with a clean Git checkout when line endings, ignored files, generated files, or local caches could affect the result.
- On restricted Windows sandboxes, if the isolated HKCU system-proxy test fails with Win32 access denied, request approval to re-run the test and complete gate outside the sandbox. Do not alter or skip the test.
- Stop without committing only when an external prerequisite cannot be reproduced locally, such as unavailable credentials or a hosted service. Report the exact blocked step and evidence.
- Do not claim GitHub CI itself passed unless a hosted run completed successfully. Report the script result as a local CI-equivalent pass.

Keep `scripts/verify-ci.ps1` aligned exactly with the `windows-x64` job. The workflow file remains authoritative.
