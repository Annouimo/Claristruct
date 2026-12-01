# Claristruct agent guide

1. Run `claristruct doctor --project PATH`. Use `init --project PATH --preview --agents` to inspect an optional setup. Only apply setup with the repository owner's authorization.
2. Use `claristruct read --project PATH` for the overview. Select `--document docs/design.md`, `--label 'src/module.py#contract'`, or `--changes` to inspect one view. Add `--json` for structured output. Change entries identify the path, the base/target/metadata side, the original line number, and the projected target anchor.
3. The default target is the effective worktree, including non-ignored new files. Use `--target HEAD` or a commit for history, `--base REV` for an explicit baseline, or `--base empty` for the initial tree. The default baseline is main's Git merge-base when available.
4. Modify only the authorized project scope, then run `claristruct check --project PATH --json`. Exit 1 denotes an error, including integrity errors. A design finding is a question for engineering judgment. An unknown finding marks a limit of analysis.
5. Run `claristruct self-check --project PATH` for context-specific questions. To save answers, pass `--submit` and supply a JSON object on standard input with the unchanged `fingerprint` and `task_set` plus `responses`. Use each task's `id` as the response key and `{"response":"reasoned answer","handoff":true}` as the value. A changed snapshot or task set requires a fresh report.
6. `read`, `check`, and `self-check` queries are read-only by default. Use `--record` explicitly to save a work record. Submitting answers also writes the optional schema-1 record at the legacy path `.claristruct/review.json`. Keep private paths and reports local. Static publication omits the work record.
7. Discuss tradeoffs with the maintainer outside Claristruct. Follow the project's normal commit and merge process.

Run `claristruct --help` and individual commands with `--help` for the installed version's interface.

Markdown and MDX may share the same document list. Use read --document PATH for original MDX, and add --json for source ranges and statically known links. Static queries do not execute Node or evaluate expressions. The optional mdx command runs trusted project code with local user permissions. Obtain explicit authorization before using --allow-build or installing its dependencies. Review the compiled payload before exporting it with build --include-mdx --scope .
