# 协作定位

拿到阅读器复制的位置后，在对应仓库用完整 Git SHA 和路径打开原文。存在字段、符号或行范围时，以该 SHA 中解析到的位置为准。

```sh
claristruct read --project /path/to/repo --target FULL_SHA --path relative/path
```

按仓库现有约定维护原文件和描述。按需运行项目自己的验证。用 `claristruct check` 诊断描述的解析与引用问题；旧版的覆盖、门禁、阅读高度和 AGENTS 自动管理命令已经退役。
