# 知识工作区协议

普通 Git 仓库直接可读。用 `claristruct.toml` 定义阅读字段，用目录中的 `knowledge.toml` 补充设计、接口、理论、实现和验证之间的关系。真实目录负责组织，正文和源码仍由各自的原生工具维护。

```toml
title = "研究工作区"

[[fields]]
name = "title"
type = "title"

[[fields]]
name = "summary"
type = "interface"

[[fields]]
name = "design"
type = "record"
multiple = true
fields = [
  { name = "reason", type = "text" },
  { name = "implementation", type = "code" },
]
```

对应目录的 `knowledge.toml` 可以省略任何字段。描述文件本身始终可从文件树打开。

```toml
title = "粒子状态"
summary = "声明粒子数据的表示和约束。"

[[design]]
reason = "file:representation.md"
implementation = "../../src/pic/particles.py#symbol:Particles"
```

- `title` 提供名称，缺省时显示目录名。`text` 和 `interface` 支持内嵌 Markdown 或 `file:相对路径.md`。兼容旧 `document` 的直接文件路径。
- `code` 支持整文件、`#L12-L20`、`#symbol:Particles.weights` 和 `#label:名称`。每个快照独立解析。符号不唯一时可提供限定名或显式范围。
- `reference` 指向相关知识对象。`import` 表达已有对象或通过 `[external.<id>]` 声明的外部接口（`external:<id>`）。`resource` 用于本地图片及其他资源。`interactive` 引用隔离提供的 MDX。
- 有序 `[[fields]]` 定义展示顺序。`label` 设置展示名，`multiple` 表示数组，`display = false` 隐藏该字段的默认展示。`record` 有一层内嵌字段，保留相关内容的绑定。
- 兼容旧描述中的 `required` 和 `next`。它们不产生覆盖义务、必填限制或阅读顺序。
- 路径解析只使用各自的已提交快照和授权范围。描述错误可在 `claristruct check` 中定位，文件树仍提供原文。已批准的 MDX 预构建与静态包含是独立步骤。
