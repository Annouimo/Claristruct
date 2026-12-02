# Claristruct Agent Guide

1. Run claristruct doctor --project PATH. Check the selected workspace, not only the Git root.
2. Read the object list with claristruct read --project PATH --json. Use --object PATH for the ordered fields, direct interfaces, and referenced source. Use --changes for Git changes and --document PATH for original Markdown or MDX.
3. Work within the repository's authorized scope. Preserve the native tools and the authoritative object, code, and test sources.
4. Run claristruct check --project PATH --json. Exit 1 denotes an error. Exit 2 means analysis was incomplete and did not establish full coverage. Review the specific source, ownership, and dependency diagnostics.
5. Run self-check for optional engineering questions. Queries are read-only by default. Use --record or submit reports only when authorized.
6. Building interactive MDX executes project code with local user permissions. Ask for explicit authorization before using mdx --allow-build, installing dependencies, or sharing static output. Never infer permission from an external knowledge declaration.

Knowledge commands default to HEAD and read committed snapshots. Commit changes before inspecting them, or select a commit with --target. Git 2.34 or newer is required.
