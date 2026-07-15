# Repository workflow

## Automatic commits

- After completing and verifying a user-requested code, configuration, or documentation change, automatically create a Git commit for that completed requirement.
- Stage only files that belong to the current requirement. Preserve and exclude unrelated pre-existing changes unless the user explicitly asks to commit all current changes.
- Use a concise Conventional Commit message that describes the requirement.
- Do not amend an existing commit unless the user explicitly requests it.
- Do not push commits or create pull requests unless the user explicitly requests it.
- If the user explicitly asks not to commit a change, follow that instruction for the current requirement.
- If verification cannot be completed or the implementation remains incomplete, report the blocker instead of creating a misleading completion commit.
