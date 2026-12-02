# Claristruct 体验优化清单（下一轮）

状态：第三轮迁移阻塞修复已冻结，待 Codex 实施。2026-12-02。
真实体验入口：[1D PIC 工作区](https://propulsion.annouimo.com/)。

## 已冻结的轮次

- 第一轮：[HANDOFF-OPTIMIZATION-01.md](HANDOFF-OPTIMIZATION-01.md)，[冻结清单](https://github.com/Annouimo/Claristruct/blob/1ca29c5558f7c13aa70501fd8ef7ca16abb3a7f0/OPTIMIZATION-BACKLOG.md)。实施版本 alpha.4，真实使用缺口已纳入第二轮。
- 第二轮：[HANDOFF-OPTIMIZATION-02.md](HANDOFF-OPTIMIZATION-02.md)，[冻结清单（2.1–2.8）](https://github.com/Annouimo/Claristruct/blob/d6e21b66962792674f48456cc4dd2835e23d45a0/OPTIMIZATION-BACKLOG.md)。已发布 alpha.5；[第二轮验收报告](https://github.com/Annouimo/Claristruct/blob/v0.2.0-alpha.5/OPTIMIZATION-02-VERIFICATION.md)。

## 本轮收集原则

两个讨论共同追加本文件，记录真实现象、对应版本/页面、已确认决定与候选方案，相同问题合并。前轮未实施/未验收事项先对照对应交接，避免重复维护或自动扩大施工范围。坚持核心低熵、减法优先、真实任务验收、安全边界；Build/Serve 只读提交且同源，本地 Read/Check 默认当前工作区。最新确认的设计优先于历史方案，保留可追溯的取舍。

## 第三轮冻结反馈

最终实施依据：[HANDOFF-OPTIMIZATION-03.md](HANDOFF-OPTIMIZATION-03.md)。以下保留原始问题与复现；最终决定为暂缓完整计算并在完整覆盖后强制清理、门禁允许收缩、Python 规则独立 Rust 模块、AI 保留语义自由。以交接文档覆盖以下初步候选建议。

### 3.1 Alpha.5 文件级暂缓及类源码范围覆盖的实际缺口（迁移阻塞）

**复现**：PIC [候选 PR #3](https://github.com/Annouimo/electric-propulsion-lab/pull/3)，目标 [aa8bbaf](https://github.com/Annouimo/electric-propulsion-lab/commit/aa8bbaf3cf7ac6d5c7499867990ce856980be9d8)，[实际 CI 日志](https://github.com/Annouimo/electric-propulsion-lab/actions/runs/46825993508)。使用正式发行的 v0.2.0-alpha.5，九个文件显式暂缓；没有修改 Python、没有扩大 ignore、没有新增高度豁免。实际依赖未知/错误及文件覆盖问题已消除，仍有两个源码覆盖问题。另一个 702/690px 的实验验证对象高度问题可通过减少重复表达处理，不应视为检查器 bug。

- [ ] **P0：部分关联源码的文件级暂缓**。用户已确认暂缓只有整个文件粒度，允许逐步建立真实关联。test_free_drift.py 已在 .claristructdefer 中，同时已有对 test_kernel 的真实 verification 引用；check 仍报未覆盖行为 22–28、31–46、49–51、53–66、69–76。alpha.5 src/workspace.rs 1274–1278 仅在 ranges.is_none() 且 deferred.contains(path) 时跳过覆盖检查，造成“开始迁移反而不再允许暂缓”。应使有效的文件级暂缓对该文件所有尚未覆盖的行为生效，无论已有零个、一个或多个有效 code 引用；保留已有引用的存在性、范围、类型等正确性检查，保留依赖检查（当前可依据真实代码声明），继续报告暂缓数量。失效/重复/与 ignore 冲突的暂缓仍报错。不引入行级暂缓或强迫先迁移整个文件。回归：完全未关联、部分关联、全部覆盖、移除暂缓后重新报告未覆盖、无效引用、删除文件。
- [ ] **P0：类声明覆盖与方法级阅读粒度冲突**。PIC particles/state/particles.py 的 Particles.__init__、Particles.weights、Particles.advance 已按真实职责分散到三个阅读单元，行为均被关联；check 仅报第 5 行 class Particles: 未覆盖。整个类的引用会把方法源码重复聚合在一个对象；在 alpha.5 的 690px 预算下，原状态对象达 1218px。不要要求为了覆盖简单类声明外壳重新聚合全部实现或修改 Python 加无意义范围标签。候选最小修正：对无装饰器、无显式基类等额外运行行为的简单类声明，若类内实际行为已分别被真实引用，可视其纯结构外壳随子范围覆盖（复杂类声明的装饰器、基类表达式、类属性、实际执行行为仍应独立检查）；也可提供语义明确的类声明范围，但不优先引入新引用语法。先确认 AST 覆盖语义并实测。不得一概豁免类体及装饰器。以真实 Particles 三方法引用和带基类/装饰器/类级行为的反例验收。
- [ ] **迁移验收**：新 alpha 在真实候选提交上运行 check，移除暂缓重新触发适当诊断，验证已有错误引用仍失败。禁止借删除真实验证关联、扩张 ignore 或高度豁免绕过。工具实现与发行仍走独立施工/验收；研究分支门禁、可信检查身份及 Cloudflare 严格发布尚未启用，不将本节记录当成已修复。

本节是第二轮已确认约束的实现缺口，优先于新增功能。实际 PIC 当前候选 CI 仍不合格，正式研究分支未改变。

## 后续交接的发布授权（用户已确认）

今后交接 Codex 实施的已确认轮次，完成必要构建、测试与回归验收后，默认允许直接发布 alpha 预发行版供试用，无需再次请示。版本、实际实施提交、发布资产、校验值、测试结果及已知问题可追溯，不冒充稳定版或隐瞒未测/失败项。不授权直接合并 main、发布稳定版或擅自部署研究项目生产站、改变真实研究仓库门禁。保留独立实施分支与可审查变更。反馈收集阶段仍不直接施工或发布。
