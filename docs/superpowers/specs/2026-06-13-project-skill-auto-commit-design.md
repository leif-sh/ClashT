# Project Skill With Automatic Git Commits

## Goal

Create a repository-local Codex skill for clashT development. The skill must guide
future agents through the project's architecture, validation workflow, and Git
commit policy.

## Location

Place the skill under `.agents/skills/clasht-development/` so it travels with the
repository and remains specific to this project.

The skill contains:

- `SKILL.md` with project workflow and commit rules.
- `agents/openai.yaml` with concise discovery metadata.

No scripts, assets, or reference files are needed initially.

## Commit Policy

Create the repository's first commit from the entire current untracked project,
including this design document.

For every later task:

1. Record the initial Git status before editing.
2. Track files created or modified by the current task.
3. Run the relevant validation commands.
4. Stage only the task-owned files with explicit paths.
5. Inspect the staged diff and staged file list.
6. Commit automatically with a concise conventional message.

Never use `git add -A` or `git add .` after the initial commit. Do not stage
unrelated user changes. If a task-owned file already contains changes of unclear
ownership, inspect it carefully and avoid committing until the task's changes can
be isolated safely.

Do not create an empty commit. If validation fails, report the failure and do not
commit unless the user explicitly requests committing the failing state.

## Project Workflow

The skill should direct agents to:

- Use CodeGraph first when `.codegraph/` exists and code must be located or
  understood.
- Preserve the existing React, TypeScript, Vite, Tauri, and Rust conventions.
- Read package and Cargo metadata before choosing validation commands.
- Scale validation to the change, using focused checks for narrow edits and
  broader checks for shared behavior.
- Inspect `git status` before and after staging.

## Validation

Validate the skill structure with the skill creator's `quick_validate.py`.
Inspect `SKILL.md` and `agents/openai.yaml` for consistency.

Before committing the skill, confirm that the staged file list contains only the
new skill files. The initial repository commit is the sole exception to this
task-only staging rule.

## Success Criteria

- The current project is captured in one initial Git commit.
- The project-local skill passes structural validation.
- The skill clearly requires automatic commits after successful task completion.
- Later commits include only files created or modified for their specific task.
