> **Alpha 7 说明：** 本文记录 Alpha 6 的旧操作方式；不再规定新版本 AI 的工作过程。当前实施以 [HANDOFF.md](../HANDOFF.md) 为准，旧检查和自查要求不再有效。实施时将本指南精简为实际工具说明。

# Claristruct Agent Guide

1. Run claristruct doctor --project PATH. Check the selected workspace, not only the Git root.
2. Read the object list with claristruct read --project PATH --json. Use claristruct read --project PATH --target SHA --object OBJECT --context for committed field rules, declared maintenance documents, the current object, parent and direct children summaries, direct interfaces, relevant diagnostics and changes. Ask for additional objects as needed. Use --changes for Git changes and --document PATH for original Markdown or MDX.
3. Work within the repository's authorized scope. Choose the owner before changing content. Preserve the native tools and authoritative object, code, and test sources. Check that interfaces and bodies do not repeat material, and add resource links only where they help someone understand the object.
4. Run claristruct check --project PATH --json. Exit 1 denotes an error. Exit 2 means analysis was incomplete and did not establish full coverage. Review the specific source, ownership, and dependency diagnostics.
5. Run self-check for optional engineering questions. Queries are read-only by default. Use --record or submit reports only when authorized.
6. Building interactive MDX executes project code with local user permissions. Ask for explicit authorization before using mdx --allow-build, installing dependencies, or sharing static output. Never infer permission from an external knowledge declaration.

Build, Serve, and MDX default to committed HEAD. Read, Check, and Self-check can inspect local edits before committing. Git 2.34 or newer is required.

For local maintenance, read, check and self-check capture the current directory when --target is omitted. Check the files again after staging if they changed. Before accepting a research candidate, check its exact SHA using a trusted binary and trusted base. See research-gate.md for review of policy changes, explicit deferrals and reading-height exceptions.

Remove a deferral once the file is fully covered, then run check again. Ask the researcher before adding a deferral or relaxing trusted policy. You may propose coherent changes across knowledge fields. Raise important uncertainties and leave final semantic and core-code review to the researcher.
