# Packet contributor instructions

## Development logs

- Keep one file per milestone in `dev-logs/`. Match the number in `DEVELOPMENT_PLAN.md` and use `NN-short-name.md`, for example `01-first-demo.md`.
- Update the existing file as work progresses. Use `Planned`, `In progress`, or `Completed`. Mark a milestone completed only after verifying its exit criteria.
- Write in plain language. Describe the problem in one sentence and the decision in one sentence. Add another pair only when there is a distinct decision worth keeping.
- Include relevant log updates in the commit that implements the decision. Leave routine edits and command output out of the log.

Example:

```md
# 01 — First demo

Status: In progress

**Problem:** Switching payloads can lose unsaved edits.

**Decision:** Keep a separate editor buffer for each payload.
```

## Atomic commits

- Make small commits as you develop. Commit each complete, verified change before moving to the next independent task. A milestone can span several commits.
- Give each commit one purpose so it can be reviewed and reverted on its own. Keep related code, tests and documentation together. Separate unrelated cleanup and formatting.
- Run checks relevant to the change. Stage only the files or hunks you intended to change, review `git diff --cached`, and leave unrelated user changes untouched.
- Write the subject as **`Verb + x`**: start with a capitalized imperative verb, then name what changed. The `+` means a space. Keep the subject short and omit the trailing period.

Examples:

- `Add payload tabs`
- `Preserve cursor position when switching payloads`
- `Fix duplicate query parameters`
