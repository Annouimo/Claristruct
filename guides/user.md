# Claristruct 用户指南

直接运行 `claristruct` 打开本地首页。选择仓库后，首页仍可用于切换工程。无可用浏览器时，可手动打开终端打印的回环地址。使用 `claristruct launcher --no-browser` 禁止自动启动浏览器。

- 可用 `claristruct doctor` 检查安装环境。`doctor --project PATH --json` 添加脱敏项目诊断。
- `claristruct init --project PATH --preview` 输出配置预览。加 `--agents` 可预览 AI 接入。实际执行去掉 `--preview`。
- `claristruct agents status|update|remove --project PATH` 管理工具区块；更新和解除需传入 `--apply`。先运行不带 `--apply` 的命令查看预览。
- `claristruct config --show` 显示用户配置及来源。配置不会改变工程比较范围。
- `claristruct serve --project PATH --target REF` 直接打开一个工程服务。正式确认由人工完成，只指向 commit。退出前的临时确认保存在工程的 Git 元数据目录。
- `claristruct build --project PATH --target REF --scope . --output OUTPUT` 生成静态站点，默认不包含历史和私人工作记录。

用 `claristruct guide --agent` 查阅 AI 工作流，用 `claristruct <命令> --help` 查询当前参数。遇到残留锁先确认相关进程已退出。工具不会自动清理锁或修复损坏记录。

阅读页可比较 main 的 merge-base、空树、具体引用和工作区。用上一处、下一处或 J/K 跳转变化，普通滚动浏览全文。工程全景、源码符号、完整 Diff 和复制引用位于实现栏；右栏探索后可返回关联位置。静态构建的比较范围固定。

配置的文档列表可以混合 Markdown 和 MDX。构建交互讲义前，通过 claristruct mdx --help 查阅接入方式，并显式授权信任工程。阅读页可切换目标、基准和原文。预构建导出使用 build --include-mdx --scope .。
