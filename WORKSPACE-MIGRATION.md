# 改造为 Claristruct 知识工作区

[工作区协议](KNOWLEDGE-WORKSPACE.md)定义字段和作用域。[含 Python 的完整示例](examples/workspaces/python)含根对象、透明目录、内部与外部依赖、标签和测试。[纯知识示例](examples/workspaces/principles)使用虚拟根，演示自定义字段名和外部采用声明。同一 Git 仓库可以包含两个独立配置。

1. 在项目范围根建 claristruct.toml。用有序的 [[fields]] 描述对象，声明一个必填单值 title。按实际需要添加 interface、document、interactive、code、resource、reference、import、next 和 record。
2. 以能独立解释的问题划分对象。在对应目录建立 knowledge.toml。中间目录只用于组织。保留 Markdown、Python、测试和组件的原有文件与原生工具链。
3. 为可复用结论编写独立接口。内部 import 指向对象目录。以 external:<id> 引用工作区声明，记录采用范围。按同层叙述顺序填写 next，末对象省略。
4. 以显式 code 引用关联实现和测试，可用文件、#symbol:Class.method 或 #label:name。用 record 保留设计、实现和证据的对应关系。没有知识用途的工作区文件可明确列入根级 .claristructignore。发布另行检查可分享范围。
5. 运行 claristruct check --project PATH 查看错误与分析未知。可用 serve 阅读部分可得内容。以 read --object PATH --json 获取对象及直接接口依赖。历史提交缺少 Schema 时使用差异索引和原始 Git Diff。

可先用 read/check 检查磁盘草稿。serve、mdx 和 build 固定读取提交，默认 HEAD；历史比较可指定 --base 和 --target。

使用 `[[documents]]` 声明有独立阅读价值的现有 Markdown，保留其原路径。用 `repo:/AGENTS.md` 等路径明确许可需要展示的仓库级文档。只在 `description` 记录字段应该承载什么。维护前运行 `claristruct read --project PATH --target SHA --object OBJECT --context`，先核对规则、父子作用域和直接依赖。覆盖错误应按文件目的处理。
