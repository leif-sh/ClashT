# Development Progress Documentation Sync Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Execute this documentation-only plan inline. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Make the roadmap, stage plans, and validation summaries consistently describe the implementation state as of 2026-07-19 without claiming unfinished Windows or GitHub release validation has passed.

**Architecture:** Treat committed implementation and recorded local validation as completed work, while keeping external GitHub release validation and the stage 3 Windows manual matrix as explicit gates. Update only status metadata and progress summaries; do not rewrite historical acceptance evidence.

**Tech Stack:** Markdown, Git

## Global Constraints

- Preserve the stage 3 PAC/AutoDetect restoration blocker and remaining manual Windows checks.
- Preserve the stage 6 remote GitHub Release and real application-upgrade gate.
- Do not mark experimental TUN or cross-platform work as started.
- Validate formatting and cross-document status wording before committing.

---

### Task 1: Synchronize Stage Statuses

**Files:**

- Modify: `docs/clasht-development-plan.md`
- Modify: `docs/stage-3-node-mode-system-proxy-plan.md`
- Modify: `docs/stage-4-monitoring-diagnostics-plan.md`
- Modify: `docs/stage-6-release-update-plan.md`

**Interfaces:**

- Consumes: acceptance conclusions under `docs/validation/stage-3/`, `stage-4/`, and `stage-6/`
- Produces: one consistent high-level status for each implemented stage

- [ ] **Step 1: Update stage 3 and stage 4 plan headers**

Record stage 3 as implementation complete but conditionally accepted because of the Windows matrix blocker. Record stage 4 as completed and accepted.

- [ ] **Step 2: Update stage 6 plan and roadmap status**

Record the updater, release workflow, and signed Windows build as implemented while leaving the tag-triggered remote release and real upgrade loop pending.

- [ ] **Step 3: Update roadmap acceptance summaries**

Add concise stage 3, stage 4, and stage 6 conclusions that point readers to the remaining gates.

### Task 2: Remove Stale Stage 6 Next-Step Wording

**Files:**

- Modify: `docs/validation/stage-6/verification.md`
- Modify: `docs/validation/stage-6/summary.md`

**Interfaces:**

- Consumes: committed stage 6 implementation and local signed-build evidence
- Produces: current instructions whose next action is creating `v0.1.0-1`, not committing already-completed work

- [ ] **Step 1: Rewrite the remote-loop prerequisite**

State that the implementation is already on `master` and the next release step is the `v0.1.0-1` tag and remote workflow validation.

- [ ] **Step 2: Preserve unfinished validation gates**

Keep Draft/Prerelease/beta-channel checks and real update installation as pending work.

### Task 3: Validate and Commit

**Files:**

- Test: all Markdown files modified by Tasks 1 and 2

**Interfaces:**

- Consumes: synchronized documentation
- Produces: a formatting-clean, reviewable documentation commit

- [ ] **Step 1: Run formatting validation**

Run: `npx prettier --check` with the exact modified Markdown paths.

Expected: every file reports formatted successfully.

- [ ] **Step 2: Scan status language**

Run targeted `rg` checks for stale `待开发` and `提交并推送本阶段实现后` wording.

Expected: no stale wording remains in the updated stage status locations.

- [ ] **Step 3: Review the diff**

Run: `git diff --check` and `git diff -- <task-owned paths>`.

Expected: no whitespace errors and no unrelated changes included.

- [ ] **Step 4: Commit task-owned files**

Stage only the files listed in this plan and create a Conventional Commit with message `docs: sync development progress`.
