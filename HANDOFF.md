# 当前交接：正式审核工具实施准备

状态：综合前端 Demo 已获研究者基本认可；结束独立产品形态探索，开始讨论工程细节。已确定通用 CLI 形态及静态构建、本地服务、检查共用分析内核；已收敛到讲义为宏观知识源、原生源码为实现源、相对路径加局部标签关联，并增加 AI 阅读方向；已确定 Rust + Svelte + TypeScript + Vite；具体语法、数据格式和实现接口仍待细化。

## 1. 权威设计与前端参考

- [PRODUCT.md 第 8 节](PRODUCT.md#8-当前产品知识驱动的代码审核)：当前已确认的产品与审核规则。长期方向见其余章节及 README。
- [综合审核 Demo](https://demo.annouimo.com/claristruct/review/)；[HTML 源码](prototype/review-reader.html)，原型提交 cc871b2ac94958c1815d552df533660fd2f00163。实施时直接对照可交互 Demo，而非仅依据自然语言重做前端。
- 原型使用固定真实源码与父提交差异，Python 范围内 53 新增行、9 删除行、51 应审项；覆盖检查通过，未做真实浏览器验收。未覆盖文档变更；符号解析为局部模拟，目录浅层，豁免与注释提取简化，审核记录仅会话内，超限仍滚动。这些不是正式要求。
- 保留此前原型用于比较，预览统一使用既有 demo.annouimo.com Worker，不新建 Worker、不覆盖无关路由。原型及当前决策在 dev/knowledge-presentation 分支，未经确认不合并 main。

## 2. 真实研究案例与基准

- [Electric Propulsion Lab](https://github.com/Annouimo/electric-propulsion-lab)：先读 main 上的 README、ROADMAP、LEARNING、ARCHITECTURE、AGENTS，以及 projects/1d-pic 下的 README、DESIGN、HANDOFF，理解整体目标、设计与审核要求。交接时 main 为 [e6f580f](https://github.com/Annouimo/electric-propulsion-lab/tree/e6f580fd479dbf5a207dc4801e784db67c748858)；后续注意核对最新设计与该基准的差异。
- 真实代码不在 main，而在草稿 [PR #1](https://github.com/Annouimo/electric-propulsion-lab/pull/1)。本轮固定采用 [706ed1b](https://github.com/Annouimo/electric-propulsion-lab/tree/706ed1b2d616d074146ad3e925bb39bdb7388a3b/projects/1d-pic)，其中 docs/free-drift.md、src/pic1d/{domain/particles, kernels/drift, application/config, application/simulation, recording/recorder, analysis/result}.py、tests/test_free_drift.py、experiments/free_drift.py 是主要阅读材料。请读取原文，不从名称或聊天摘要猜测实现。
- 现有工程是无场、无边界、无注入的自由漂移骨架（并非完整 PIC）。已实现粒子容器、原地位置推进、时间循环、NPZ 历史记录、结果读取和测试。已有环境与解析解验收主要针对较早提交；最新代码仍待研究者审核，不得声称全量测试或人工审核已通过，不修改或合并 PIC PR。
- Claristruct 旧 [PR #1](https://github.com/Annouimo/Claristruct/pull/1)、[PR #2](https://github.com/Annouimo/Claristruct/pull/2) 已探索 Git 固定版本、Python 结构提取、图形阅读与增量确认。实际体验仍偏文件管理器；本轮不重复以文件树和依赖图为中心的旧设计。可借鉴成果，但无须继承代码或技术栈。


## 3. 待讨论的工程决策

以下是问题清单，不是已确定架构或任务授权。

1. **交付与运行边界**：已确定类似 Hugo 的通用 CLI，首版同时支持静态构建、本地服务与检查。待确定命令参数、仓库读取、分发、个人审核状态持久化、静态分享与私人本地审核边界。
2. **源码分析**：已确定 Tree-sitter + 可选 LSP，基础自包含、语义能力明确降级且不影响审核覆盖（PRODUCT.md 8.9）。首版 Python；待确定 grammar、语言服务器适配、版本、历史快照、安装及安全策略。
3. **知识关联格式**：已确定讲义与原生源码分工、相对路径 + 局部标签。待确定项目入口与讲义顺序、标签绑定范围、多个引用的焦点组织、路径规则、失效诊断；不提前冻结通用语言或复杂表达式选择器。
4. **Git 与审核模型**：已确定默认纳入 Git 变更、独立 gitignore 式显式排除、配置自身必须审核、新旧规则应审范围并集（PRODUCT.md 8.7）。已确定 AE 最终差异、审核中追加 CD 差异、讲义亦须审核、临时进度临时存储、永久记录采用 Git Tag 且仅记录完整通过的 commit（PRODUCT.md 8.8）。待定首次审核、工作区与提交、修改与删除身份及进度映射、固定豁免规则、Git 标签命名、同步与分支策略。
5. **布局与验证**：一屏视口基准、最小字号、长行、必要上下文、递归压缩、手动追溯、保守后端布局估算及可复现诊断；全面检查范围见 PRODUCT.md 8.4，待细化规则、严重级别和机器可读诊断；以前端 Demo 验收而非只检查数据。
6. **AI 阅读与自查**：已确定自由阅读和变更驱动语义自查两种工作方式，共用分析内核，不调用模型、不自动确认人工审核（PRODUCT.md 8.10）。待定命令名称、查询粒度、输出格式、上下文预算及自查任务组织。
7. **工程设计反馈**：已确定工具促进代码、知识及仓库结构改进；关联困难、结构观察及一屏约束应在 AI 必经流程显式提示，默认启用且允许配置关闭设计提示（PRODUCT.md 8.11）。已确定事实触发语义自查、首版基础结构统计、无法合理满足时移交人工（8.12）；待定具体阈值、配置及验收，不以指标代替设计判断。
8. **AI 工作记录**：采用随 Git 提交的当前轮次记录，自动调用证据与 AI 自查回应分离，绑定工程指纹，人工审核展示过期、缺失及遗留问题；不替代人工 Git Tag（PRODUCT.md 8.13）。待定格式、指纹、更新与失效接口。
9. **技术栈与实施切片**：已确定 Rust + Svelte + TypeScript + Vite，后端保守布局估算，不要求无头浏览器（PRODUCT.md 8.14）。待定 CLI 外部接口、配置语法、具体库、分发及最小端到端路径。先完成一次真实 PIC 审核再扩大通用能力。

## 4. 最低实施验收

以固定 Git 基准与目标加载真实工程，呈现一份知识驱动的连续审核文稿和一屏源码空间；能追溯必要定义、按正文顺序完成重点与普通审核，覆盖全部非豁免变更（含删除），对不能解析或超限的关联明确报错；人明确确认后记录正式版本。通过真实使用评估认知成本，不能以原型模拟、测试通过或界面完成代替人工审核。

不要求首版完成通用知识语言、自动证明、代码生成或完整插件系统。先讨论工程边界，再实施；不修改或合并 PIC PR。历史决策由 Git 保留，不维护重复的讨论流水账。
