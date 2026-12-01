# Claristruct 正式首版

开发入口为 [HANDOFF.md](HANDOFF.md)，产品决策以 [PRODUCT.md](PRODUCT.md#8-当前产品知识驱动的代码审核) 为准。旧原型保留在 `prototype/`。

## 安装与启动

从源码构建需要 Rust stable、C 编译器、Node.js 24 LTS 和 npm。运行内嵌前端的二进制需要 Git 2.45 或更新版本与浏览器，无需 Node.js 或 Python。Python 3 仅用于下面的隔离验收工具和静态 HTTP 示例。

```sh
npm --prefix frontend ci
npm --prefix frontend run build
cargo build --locked --release --features embedded-ui

PIC=../electric-propulsion-lab
BASE=c4ff41a08a996b140e131190b313508b04611a46
TARGET=706ed1b2d616d074146ad3e925bb39bdb7388a3b
target/release/claristruct serve --project "$PIC" --base "$BASE" --target "$TARGET" --read-only
```

打开 CLI 输出的回环地址。上述用例按原始提交比较全部非排除变更。标签和讲义跨文件焦点的演练使用单独 clone，仅新增配置、标记和讲义链接，保留原始 PIC 实现与测试。

```sh
python3 scripts/pic-fixture.py "$PIC" ../claristruct-pic-exercise
target/release/claristruct serve --project ../claristruct-pic-exercise --base "$BASE" --target HEAD --read-only
```

源仓库须已有上述提交。若缺少对象，使用独立 clone 获取 `dev/1d-pic-walking-skeleton` 引用。脚本只向显式的新目录写入，不操作输入仓库。

## 工作流

- `init --project PATH` 生成最小配置。`--agents` 显式授权在现有 `AGENTS.md` 后追加一次工作流说明。
- `read --project PATH` 给出 Markdown 全景。`--document PATH`、`--label 'path.py#name'`、`--changes` 选择查询，`--json` 提供结构。没有 `--target` 时读取工作区。
- `check --project PATH` 执行确定性检查，给出结构与布局估算提示。完整性错误返回非零。报告中的 `design` 是需判断的提示，`unknown` 表示分析能力不足。支持 `--json`。
- `self-check --project PATH` 输出 JSON，包含 `fingerprint`、`task_set`、问题与上下文位置。AI 自行判断后以 `self-check --submit < answers.json` 提交，输入由这两个原值及 `responses`（键为任务 ID，值为 `{"response":"判断或理由","handoff":true}`）组成。所有任务须回应。工程内容变更会拒绝旧任务。`read` 和 `check` 默认记录，可用 `--no-record` 只读运行。
- `serve` 以提交版本为默认目标。左侧按讲义和剩余变更阅读，右侧按真实层级展开关联源码。点击源码行号可确认或撤销，确认关联变更会要求另一次明确操作。工作区可保留临时审核，只有确定 commit 才能生成正式审核标签。
- `status --project PATH` 输出基准、目标、剩余义务和工作记录。使用 `--worktree` 查询工作快照。默认报告当前提交。

配置使用 `claristruct.toml`，支持 `title`、`documents`（按顺序列出项目相对 Markdown 路径）和 `design_feedback = false`（关闭布局与同步提示，完整性规则继续生效）。缺少文档配置时按路径顺序发现 Markdown。

Python 单节点标签使用独占一行的 `# @label name`，绑定同缩进的下一完整 Tree-sitter 节点。连续闭合区域用 `# @begin name` 和同缩进的 `# @end name`。标记自身不属于该区域，仍属于 Git 审核。标签名允许 ASCII 字母、数字、下划线和连字符，在文件内唯一。相对 Markdown 链接如 `[位置更新](../src/kernel.py#update)`。同一文档块聚合全部引用；重复引用共享同一行义务。

## 静态阅读

```sh
target/release/claristruct build \
  --project ../claristruct-pic-exercise --target HEAD --base "$BASE" \
  --scope projects/1d-pic --output ../claristruct-pic-site
python3 -m http.server 4175 --bind 127.0.0.1 --directory ../claristruct-pic-site
```

输出必须是项目外的新目录，可部署到带末尾斜杠的 HTTP 子路径。无 `--base` 时仅导出目标；指定 `--scope .` 才导出完整仓库范围。静态产物不读取私人的工作记录、临时进度或本地 API。原文和必要索引随同站点导出。实际发布前需核对授权内容。

## 审核与安全边界

- 提交内容从 Git 树与 blob 获取。文本行差异使用 Similar 对精确文本进行比较，可能与 Git 的默认 hunk 切分不同；路径、文件模式及两侧身份以 Git 为准。首次纳入全部非排除文件。后续按基准及目标的根级 `.claristructignore` 取并集，取消排除的未改动内容也进入审核。配置、规则文件及工作记录不能通过排除规则隐藏。首版没有固定自动豁免。
- 删除、二进制、空文件、gitlink、模式改变和未知语言均保留义务。非文本及超过 2 MiB 的已提交文件提供 Git 身份及大小供人工辨认。非 UTF-8 路径、缺失对象和不支持的工作区条目会拒绝加载，避免部分覆盖。工作区包含已登记文件及 Git 未忽略的未跟踪文件，取磁盘版本并在写入确认前复核快照。
- 临时确认写入 Git 元数据目录。唯一文本行以原路径、模式及相邻行保持一致为继承条件；重复文本需原文件字节及行号一致。每次明确打开 C/D 后按相同 A 重新核算最终义务，已撤销的中间改动不进入最终范围。证据不足时需重审。
- 正式标签使用 `claristruct/reviewed/<完整 SHA>`。默认选最近可达的已审核祖先；不可比较的多个候选需指定基准。显式未审核基准可用于比较，不能用于创建正式标签。正式确认要求全部义务完成、无完整性错误、目标为提交、基准受信且为祖先。工具不推送标签。标签及临时进度不宣称防篡改。
- AI 工作记录在 `.claristruct/review.json`，临时状态及锁在 Git 元数据目录。工程指纹排除工作记录自身，但该记录仍在人工审核范围。写入以排他锁和原子替换处理冲突。进程意外退出时，确认没有 Claristruct 写入进程后方可清理残留的 `claristruct-write.lock`。
- HTTP 只监听回环，验证 Host、Origin 及会话令牌。原文经 JSON 或 Markdown 安全渲染，禁止原生 HTML 和自动加载图片。历史分析仅使用历史快照，绝对导入及同名符号关联均按实际证据标为候选。

## 验收与限制

```sh
cargo fmt --check
cargo check --locked
cargo test --locked
npm --prefix frontend run check
npm --prefix frontend run build
cargo build --locked --release --features embedded-ui
cd frontend
npx playwright install chromium
PIC_PROJECT="$(cd ../../electric-propulsion-lab && pwd)" \
  CLARISTRUCT_BIN="$(cd .. && pwd)/target/release/claristruct" npm run test:e2e
```

可设 `CHROMIUM=/usr/bin/chromium` 使用系统浏览器，设 `CLARISTRUCT_EVIDENCE=/absolute/path` 保存截图。未设置 PIC 路径时跳过真实 PIC 用例。正式标签测试仅在临时非 PIC 仓库执行。

实际环境为 Debian 13.7（Linux x86_64）、Rust 1.100.1、Git 2.56.1、Node.js 24.22.3、Chromium 156。执行了锁定依赖安装、格式检查、Cargo check、6 项 Rust 测试、前端类型检查（0 错误、0 警告）、Vite 生产构建和内嵌 UI 的 release 构建。用 release 二进制运行全部 4 项端到端用例，均通过。

- 远端 Demo 经 HTTPS 获取的 HTML 与 `cc871b2` 的源码逐字节相同。云端 Chromium 直连遇到证书错误，改在本地 HTTP 中实际操作这份原页，检查正文跟随、下一处及返回焦点。
- 原始 PIC 固定差异为 5 文件、57 行新增和 13 行删除，包含讲义与未被原型覆盖的架构修改，与 Git 核对一致。标注隔离副本另外包含 11 个重点行义务。用实际浏览器验证跨文件关联、公式、共享行身份、右侧自由探索、按正文顺序前进与实际超限提示。
- 独立小型仓库验证首次完整确认、增量继承、删除、重纳入的未改动内容、工作树与提交差异、过期自查及标签精确指向。真实 PIC 源码、PR 与审核标签均未更改。
- 实际 PIC 静态站点从普通 HTTP 子路径打开，范围内 20 个文件，所见 4 个浏览器资源请求均为产物子路径内的 GET。另以含私人记录的临时仓库验证导出隐私边界。

- 布局预算为 690 px 的保守后端估算，包含目录标题、源行折行和上下文余量。实际页面另外测量，超限时显示原因并允许读取完整内容。1440×900 是此次桌面参考。静态阅读和实际浏览器验证与布局估算分开。
- Python 采用 Tree-sitter，同文件语法定义和显式导入候选可追溯。未接入可选 LSP，动态绑定、类型、间接依赖和通用符号分析仍未知。未知语言仍提供文本及完整版本审核。
- 大型仓库会读入较多文本，尚未验证规模上限。交付二进制仅在 Debian x86_64 实测，macOS arm64、Windows x64、其他浏览器、安装器和发行环节未验证。

## 并行实施切片（HANDOFF-NEXT）

### 启动、诊断和接入

- 直接运行二进制进入本地首页并尝试打开浏览器。无可用桌面时，运行 `claristruct launcher --no-browser --port 0`，打开打印的回环地址。首页支持绝对路径、原生选择器（macOS 的 osascript、Windows 的 PowerShell/Windows Forms，Linux 有桌面及 zenity 时）、最近路径和单工程切换。找不到仓库时可修正路径或移除最近记录。
- `claristruct doctor [--project PATH] [--json]` 与首页使用同一诊断内核。必要错误返回非零，缺少可选能力仅报告降级。Git、回环端口及前端经过探测。浏览器启动、目录权限和写入可用性分别报告未实测或只读权限检查。导出不含路径、源码、环境变量或凭据。诊断不联网、不写工作记录。
- `claristruct init --project PATH --preview --agents` 预览配置、空排除规则和可选的 AI 区块。CLI 去掉 `--preview` 为显式执行；Web 另需确认，并核对预览内容的指纹。每个文件单独原子替换；若后续文件写入失败，可重新预览并完成剩余项。曾由工具写入的旧版区块可更新，用户已改写或标记冲突的区块保留并报告。
- `claristruct agents status|update|remove --project PATH` 默认显示状态或变更预览；更新和解除加 `--apply` 执行。区块外内容原样保留。可通过 `claristruct guide` 和 `claristruct guide --agent` 获取嵌入二进制的离线指南。命令详见 `--help`。
- `claristruct config --show` 显示平台标准用户目录的 settings.json 路径及生效值。支持 schema 1、最近路径、浏览器开关、端口、stable/preview 更新渠道及预留 LSP 路径。CLI 端口覆盖用户端口；LSP 路径暂未启用。配置异常时首页报告问题并可按默认值打开，保留原文件；先修复或移走原文件才能重新记录最近路径。
- 阅读页可显式检查快照是否变化，旧内容可继续只读查看。刷新重新解析当前 ref 或工作区，轮换会话令牌并继承仍有效的逐行确认。旧进度和工作记录无 schema 字段时按 schema 1 读取，未知版本报错并保留原文件。锁残留时先确认进程已退出。不带工具版本的旧检查和自查记录显示为过期，保留原记录供查看。

### 普通审核与分析数据

- 普通义务按同文件、目标侧投影位置、临近距离及所属语法边界组合。替换的增删可同组。四行邻近阈值、22 行软预算只影响阅读分组，长连续变更保留并依旧报告超限。删除仍保留旧行号和旧文本，非文本保留文件义务。分组复用已有行 ID 和进度键。
- Python 用随前端打包的 highlight.js grammar 按完整版本文件或完整 Markdown 代码块高亮。旧行使用基准文本，过长或未知内容保留原文。字符串和注释中的单词不生成源码跳转候选。显示不改动行号或确认身份。
- 模型的 `source_analysis` 按 base/target 保存注释原文、纯文本版本、字节/行范围、所属定义和类型。标签、指令、普通注释、docstring 分开。解析不完整标记为未知。模型 `context` 提供签名、候选局部赋值和控制头、局部契约及短定义范围，与界面的默认展开分离。
- `structure` 记录焦点的标注范围、文件与目录数、显式导入候选和关联变更数。设计提示结合实际变更发出，导入候选不代表运行时已解析关系。聚合条统计完整应审集合，调整分组或高亮不计作审核。布局估算仍为保守估算。这轮没有重新设计注释位置、焦点动作或源码空间分配。

### 分发和卸载

- `.github/workflows/distribution.yml` 为 Linux x64 musl、macOS arm64、Windows x64 构建嵌入 UI 的程序并打包，验证版本和 doctor，输出 target triple 命名的归档、二进制和 SHA256 清单。手动运行仅生成构建产物；发布需要明确创建对应版本标签。本轮未创建标签或 Releases。
- 官方发布后，macOS/Linux 可用 `sh scripts/install.sh [版本]`，Windows 可用 `powershell -File scripts/install.ps1 -Version 版本`。脚本核对官方 SHA256、探测新程序能否启动，并拒绝覆盖未管理的同名程序。直接下载的官方二进制可用 `update --adopt` 按官方校验和验证后登记。
- `update --check` 明确查询官方版本，`update --version VERSION` 可安装指定版本，降级需 `--allow-downgrade`。普通命令不发起更新。更新限已登记程序；校验和或启动验证失败时保留旧版，替换后的烟测失败尝试回滚。记录目录和项目标签独立于安装。
- `uninstall --yes` 仅移除登记的程序和登记标记。默认保留用户设置、最近打开和全部工程记录。当前没有持久下载缓存；`clean` 列出设置位置，`clean --settings --yes` 才删除用户设置。指定锁残留时先检查有无运行中的安装进程。

### 本轮实测与待验证项

- Debian x86_64 使用内嵌 UI 的 release 构建。Rust 11 项测试通过，前端类型检查 0 错误、0 警告，Vite 生产构建通过。Chromium 6 项测试通过，包含真实 PIC 固定提交、隔离副本中的讲义、逐行覆盖和增量继承、过期工作记录、启动与工程切换、预览授权和报告脱敏、旧侧及静态高亮。测试只在隔离仓库写入审核状态。
- 可用 `CLARISTRUCT_BIN="$PWD/target/release/claristruct" PIC_PROJECT=/path/to/electric-propulsion-lab CHROMIUM=/usr/bin/chromium CLARISTRUCT_EVIDENCE=/tmp/claristruct-evidence npm --prefix frontend run test:e2e` 复现并输出启动首页、PIC 讲义、历史高亮及静态阅读截图。
- `sh scripts/test-install-linux.sh target/release/claristruct` 用实际构建和本地校验清单验证安装、拒绝覆盖非托管程序、错误校验和保留旧版，以及卸载保留用户和项目文件。Rust 回归用可执行测试件验证替换后启动失败时恢复旧程序，替换步骤使用本地复制注入故障。
- GitHub Releases 列表为空。当前运行环境对官方 API 的证书验证报 UnknownIssuer，已安装程序保持原样。没有验证真实资产下载、跨版本自更新或实际平台回滚。GitHub Actions 发布矩阵尚未运行，Linux musl 打包、macOS ARM64 和 Windows x64 的安装及平台选择器仍待实测。
- 阅读器的注释位置、焦点与探索交互、审核操作布局和动态空间分配沿用现状，等待新 Demo。候选分析仍限 Python 的可靠语法事实和显式导入，预留的可选 LSP 没有接入。
