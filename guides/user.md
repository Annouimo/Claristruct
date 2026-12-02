# Claristruct 用户指南

- 项目目录包含 claristruct.toml 与各对象的 knowledge.toml。示例和协议见项目的 WORKSPACE-MIGRATION.md。
- 启动 claristruct，选择工作区，或直接运行 claristruct serve --project PATH。
- 目录打开单个对象。J/K 可翻页，Shift+J/K 跳到下一处或上一处对象变更。目标和基准按钮切换完整知识快照。变更索引可查文件 Diff。
- 对象链接先看接口；代码旁的深入阅读提供上下文，点击源码行号可查询反向关联。
- 使用 claristruct check --project PATH 查结构、引用、文件覆盖、Python 行为与依赖。分析未知时返回 2。
- 只有显式执行 mdx --allow-build 才会调用已安装的 Node/Astro 工具。构建进程使用本机权限，仅用于可信工程。
- 使用 build --scope . 导出选定工作区。审查并明确许可后可加 --include-mdx 携带预构建互动内容。

构建与阅读服务默认固定在 HEAD。维护命令默认读取当前磁盘，传 --target 可复现提交。需要 Git 2.34 或更新版本。

- 左侧浏览研究知识。工作区入口提供辅助文档、规范与外部知识。方向键左右翻页，Shift 加方向键左右浏览变更，Esc 关闭弹窗。触屏可用固定翻页按钮。
- 工作区规范可读字段顺序与说明。原始文件和检查入口提供实际覆盖、问题定位与文件 Diff。用基准知识按钮切换整个快照。

第二轮起，运行 `claristruct` 打开首页。选定工作区和提交后，程序构建并托管固定阅读页。阅读页可切换已打包基准。研究对象目录与标题使用派生编号，工作区入口集中查询规范、文档及外部知识。`read`、`check`、`self-check` 默认读取磁盘，传 `--target` 复现提交。
