# 第二轮验收

基线是 `v0.2.0-alpha.4` 的 `d06a0094b71c2e0c281d2bdb53f3f43c0c8574bf`。实施在 `dev/ux-optimization-02`，冻结清单为 `d6e21b66962792674f48456cc4dd2835e23d45a0`。未将需求分支的后续反馈移入实施。

| 冻结项 | 交付与取舍 |
| --- | --- |
| 2.1 | 首页和 Serve 直接调用同一 Build 并提供静态文件。删除动态阅读、比较、检查快照、刷新、Diff 与独立动态 MDX 路由。每次首页构建拥有独立临时目录。保留 MDX 显式授权和异源 sandbox。 |
| 2.2 | Git 提供真实标题、提交消息、作者、时间、父提交、标签及 SHA。版本页可复制 SHA。首页按需查询可用引用，无 GitHub 自动访问。 |
| 2.3 | 一份产物固定目标，`--base` 和重复的 `--compare-base` 指定有序比较。通过规范 SHA 去重，可切换已打包比较。每组单独保存完整数据，尚无跨组存储合并。 |
| 2.4 | Rust 在指定对象、字段、record 内先匹配完全相等项，再以唯一代码引用匹配可能修改。没有可靠对应的记录报告未知。原始对照和旧侧保留删除项。 |
| 2.5 | 本地 Read、Check、Self-check 支持一次捕获磁盘，包括创建初次提交之前。显式目标仍读取提交。未记录的 Check 不准备 Diff、完整阅读模型或渲染资产。Read 的局部上下文继续使用共享比较结果。 |
| 2.6 | 删除独立字段对照、文档对照、对象关联变更列表、逐行反向查询、动态表单和两套交互托管路径。源码路径可直接深读，保留复制、范围、符号、原始 patch。 |
| 2.7 | 加入带分解的保守阅读预算、文件级暂缓、研究者批准的本地例外和精确 SHA 受信门禁。门禁拒绝候选更改 Schema、ignore、例外、暂缓和 Actions。PIC 生产规则未启用。GitHub REST 读取候选 SHA 成功，读取 PIC main 分支保护规则返回 403。实际 required check 注册、合入队列写回及 Cloudflare 接线均未验证。 |
| 2.8 | 侧栏仅含研究对象，实际层级派生编号。工作区资料与外部知识集中入口复用正文。路径和 SHA 仍是身份。 |

## 真实 PIC 复现

基准 `82ce4883946d372ff45208a1d5a20f81d87ec31e`，目标 `bd0d3b8196c306d174bca1d6a8a6e7318e2420b9`。对既有已发布 Alpha 4 和本轮构建分别生成静态页验证。旧版前五项出现 6 处误标。本轮在相同输入下验证前五项与原源码无变更标记，目标第六项显示新增。使用隔离副本，未修改研究记录、代码或审核状态。

以 Chromium 1440×900 做本轮校准。粒子对象实测正文滚动区 846 CSS px，包含长记录和源码的内容高约 1130 CSS px。原始块估算 996 px，增加固定排版余量后维持 690 px 的保守预算；实际 MacBook Air 和 WebKit 未测。估算是必要约束，不能代替测量，包含字体和复杂媒体的对象可能需要按真实布局复核。

```sh
npm --prefix frontend ci
npm --prefix frontend run check
npm --prefix frontend run build
cargo test --locked --release --features embedded-ui
cargo build --locked --release --features embedded-ui
BIN="$PWD/target/release/claristruct"
python3 scripts/test-committed-snapshots.py "$BIN"
python3 scripts/test-maintenance-gate.py "$BIN"
"$BIN" build --project /path/to/PIC/projects/1d-pic --scope . \
  --base 82ce4883946d372ff45208a1d5a20f81d87ec31e \
  --target bd0d3b8196c306d174bca1d6a8a6e7318e2420b9 \
  --compare-base fcb5d5d30080479db3f768013be804cf6fd31b10 \
  --output /tmp/claristruct-review
python3 -m http.server 4175 --bind 127.0.0.1 --directory /tmp/claristruct-review
```

浏览器回归复用第一轮夹具与 MDX 缓存，增加 `PIC_REVIEW_FIXTURE` JSON 文件，其中 `project`、`base`、`target` 为上面的路径和提交。受信候选校验的集成说明见 [研究候选门禁](guides/research-gate.md)。

## 实测结果

- Linux x86_64，Chromium 156.0.8078.79，Node 24.22.3。17 项 Rust、10 项 Chromium、Svelte 类型检查和生产构建通过。Git 2.34.1、2.43.0 的快照 CLI 回归通过。Git 2.56.1 的磁盘捕获、首次提交前检查、合法候选、超限、暂缓、被删文件、例外和擅改策略拒绝通过。
- 固定 PIC 双基准生成耗时约 0.324 秒，静态目录 1,461,724 字节。第二组比较的 reader.json 与独立构建字节相同（使用相同的完整引用）。首页和 CLI Serve 构建的模型一致。独立 HTTP 子路径支持既有 MDX，未请求外部 CDN。
- 隔离 PIC 磁盘检查第 1 次 88.3 ms，五次中位 72.9 ms，固定提交检查中位 156.3 ms，粒子维护上下文中位 160.1 ms。为单机进程启动测量，未清空 OS 缓存。粒子 1147 px 估算、690 px 预算、超出 457 px；真实候选门禁返回 1，诊断阅读仍可用。
- 保存了真实粒子新增记录、辅助文档、高亮源码以及窄屏截图。本轮未运行 Safari/WebKit 和 macOS/Windows 原生程序。局部未知配对可从完整旧版或原始差异核对。独立受信 GitHub 状态发布与仓库保护仍需维护者接线。
