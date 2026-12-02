# 给现有仓库添加知识阅读

先用 `claristruct serve --project PATH --target HEAD` 打开已提交的工程。普通目录、Markdown 和源码可直接阅读。

需要表达设计理由、独立接口或与实现的关系时，在工作区根建立 `claristruct.toml`，在相应目录添 `knowledge.toml`。按 [工作区协议](KNOWLEDGE-WORKSPACE.md) 配置选用的字段，保留原有 Markdown、源码和测试。用 `record` 绑定相互关联的设计、实现与验证，用显式文件路径、符号或标签定位原文。

用 `claristruct check --project PATH --target SHA` 检查已提交描述的格式和引用，用 `serve` 检查实际阅读效果。现有 PIC 描述可以读取，旧 `required` 和 `next` 无须立即迁移。`examples/workspaces` 提供 Python 和纯知识的兼容样例。

构建发布前审查 `--project` 所选目录及其静态输出。通过 `[[documents]]` 可单独授权确有阅读价值的仓库级 Markdown，例如 `repo:/AGENTS.md`。
