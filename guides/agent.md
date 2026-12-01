# Claristruct agent guide

Run `claristruct doctor` first. `doctor --project PATH --json` adds a repository check; errors produce a nonzero status, while optional capabilities can report warnings. It never records work.

1. Use `claristruct read --project PATH` for the current worktree. Use `--document PATH`, `--label 'src/kernel.py#update'`, or `--changes` for focused context. Add `--json` for structured output, or `--target REF` for a committed snapshot.
2. Change the authorized project files. Use `claristruct check --project PATH --json` for an array of diagnostics with `level`, `path`, `detail` and optional `focus`. An integrity error produces a nonzero status. Design warnings require judgment; preserve and explain unresolved issues.
3. Run `claristruct self-check --project PATH`. Its JSON contains `fingerprint`, `task_set` and `tasks` with an `id` and question. Send the exact fingerprint and task_set plus `responses`, a mapping from each task ID to `{"response":"reason","handoff":true}`, to `claristruct self-check --project PATH --submit < answers.json`. Dismiss stale inputs by generating fresh tasks after a project change. For an issue resolved without human judgment, use `"handoff":false`.
4. Read and check normally update `.claristruct/review.json`; use `--no-record` for read-only inspection. The record is itself reviewable. It is evidence supplied by the agent, not a human approval.
5. Commit when authorized. Leave formal review to the human in the local app. Review acknowledgements and Git Tags are never created by `check` or `self-check`.

Use `claristruct --help` and per-command `--help` for the installed interface. Keep host repository paths and private records local. Use `init --preview` to inspect planned setup; installation does not grant authority to change project files.
