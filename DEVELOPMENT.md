# Claristruct 工程阅读器

当前产品和视觉规范以 [HANDOFF-NEXT.md](HANDOFF-NEXT.md) 为准。旧审核版验收和原型可通过 Git 历史查阅。

## 编译与运行

源码构建需要 Rust stable、C 编译器和 Node.js 24 LTS。macOS 可通过 `xcode-select --install` 获取本机编译工具。运行内嵌前端的二进制仅需 Git 2.45 或更新版本与浏览器。原生工具链构建时 Cargo 选择本机 CPU 架构。

```sh
npm --prefix frontend ci
npm --prefix frontend run build
cargo build --locked --release --features embedded-ui
target/release/claristruct doctor
target/release/claristruct
```

也可直接指定工程。默认比较本地 main（不存在时尝试 origin/main）与当前目标的 Git merge-base，目标默认为当前工作区。缺少可用基准时以空树比较。实际基准和目标会显示在界面中。工作区读取磁盘上当前生效的文件，包括已跟踪文件及 Git 未忽略的新文件。若同一文件暂存后又有未暂存编辑，工作区展示最终内容。它不会创建提交或写入索引。

```sh
PIC=../electric-propulsion-lab
BASE=c4ff41a08a996b140e131190b313508b04611a46
TARGET=706ed1b2d616d074146ad3e925bb39bdb7388a3b
target/release/claristruct serve --project "$PIC" --base "$BASE" --target "$TARGET" --port 4173
```

源仓库须已有这两个提交。跨文件知识关联用单独 clone 验收，脚本只向指定的新目录写入，并保留 PIC 实现与测试。Python 3 仅用于该脚本和静态 HTTP 示例。

```sh
python3 scripts/pic-fixture.py "$PIC" ../claristruct-pic-exercise
target/release/claristruct serve --project ../claristruct-pic-exercise --base "$BASE" --target HEAD
```

## 阅读与版本

- 左栏依照配置顺序渲染完整 Markdown。点击段落或 J/K 切换焦点，普通滚动只移动视口。右栏显示关联实现和必要上下文。实现未关联到正文时，在左栏变更索引中按路径定位。
- 文档变化和关联实现变化用独立标记。简单单行段落提供行内差异，公式、表格及其他复杂块保留完整的新旧渲染。未显示在渲染块中的原始 Markdown 变化仍进索引。同一源码变更可以通过多个正文位置到达，覆盖检查确保无遗漏。
- 局部知识来自对应版本的 Python 语法。隐藏已移至左栏的独立注释、docstring 和机器标签时保留实际源码行号，选中“原始源码”可恢复。同行注释会保留实现语句。语法不完整时保留源码原样。
- 工程全景可展开查看路径、变更数量与当前定位。直接跳文件或符号只改变右栏，返回时恢复关联实现。通过工程全景的变更计数可跳转到该文件在左侧的首处变更。
- 工作区或空基准的完整 Diff 由固定快照生成。已提交两侧的本地比较优先通过 Git 输出原始 patch，并显示 Git 检出的重命名。工作区新增和移除以各自路径展示。静态构建输出固定文件差异。没有变化时仍支持全文与全景探索。
- 阅读位置保存在当前浏览器会话，按项目与比较设置隔离。遗留 `.git/claristruct-progress.json` 和 `claristruct/reviewed/*` 标签从阅读流程退出，原样保留。兼容旧脚本的 `serve --read-only` 不再影响行为。

## CLI 与静态构建

- `read` 支持 `--document PATH`、`--label 'path.py#label'`、`--changes`、`--json`。`status` 输出比较基准、目标、指纹、变更数量及可用工作记录。
- `check --json` 提供确定性完整性检查和与工程结构相关的提示。错误返回非零。`self-check` 输出待判断的问题，`self-check --submit` 接受带指纹与任务集合的 JSON 答案。通过 `guide --agent` 查看输入示例。
- 查询默认只读，`--record` 或提交自查时才写入旧路径 `.claristruct/review.json`。记录独立于阅读和工程认可，静态导出会排除该文件。原有记录兼容 schema 1。配置、初始化和工作记录写入经排他锁及原子替换。
- `claristruct.toml` 支持 `title`、有序 `documents` 和 `design_feedback = false`。没有文档列表时按路径发现 Markdown。标签仍支持 `# @label name` 绑定下一节点及 `# @begin name` / `# @end name` 区间。相对链接例如 `[位置更新](../src/kernel.py#update)`。
- 根级 `.claristructignore` 控制项目范围，比较时考虑两侧。空文件、非文本和模式变化保留文件级入口。HTTP 只绑定回环，检查 Host、Origin 及比较操作的会话令牌。Markdown 禁止原生 HTML，数学渲染和 Python 高亮随程序离线交付。

```sh
target/release/claristruct build \
  --project ../claristruct-pic-exercise --target HEAD --base "$BASE" \
  --scope projects/1d-pic --output ../claristruct-pic-site
python3 -m http.server 4175 --bind 127.0.0.1 --directory ../claristruct-pic-site
```

静态产物可以放在带末尾斜杠的 HTTP 子路径。输出使用工程外的新目录，`--scope .` 显式选择整仓。固定快照不发起本地比较、启动器或写入请求。

### 启动、诊断和接入

- 直接运行二进制进入本地首页并尝试打开浏览器。无可用桌面时，运行 `claristruct launcher --no-browser --port 0`，打开打印的回环地址。首页支持绝对路径、原生选择器（macOS 的 osascript、Windows 的 PowerShell/Windows Forms，Linux 有桌面及 zenity 时）、最近路径和单工程切换。找不到仓库时可修正路径或移除最近记录。
- `claristruct doctor [--project PATH] [--json]` 与首页使用同一诊断内核。必要错误返回非零，缺少可选能力仅报告降级。Git、回环端口及前端经过探测。浏览器启动、目录权限和写入可用性分别报告未实测或只读权限检查。导出不含路径、源码、环境变量或凭据。诊断不联网、不写工作记录。
- `claristruct init --project PATH --preview --agents` 预览配置、空排除规则和可选的 AI 区块。CLI 去掉 `--preview` 为显式执行；Web 另需确认，并核对预览内容的指纹。每个文件单独原子替换；若后续文件写入失败，可重新预览并完成剩余项。曾由工具写入的旧版区块可更新，用户已改写或标记冲突的区块保留并报告。
- `claristruct agents status|update|remove --project PATH` 默认显示状态或变更预览；更新和解除加 `--apply` 执行。区块外内容原样保留。可通过 `claristruct guide` 和 `claristruct guide --agent` 获取嵌入二进制的离线指南。命令详见 `--help`。
- `claristruct config --show` 显示平台标准用户目录的 settings.json 路径及生效值。支持 schema 1、最近路径、浏览器开关、端口、stable/preview 更新渠道及预留 LSP 路径。CLI 端口覆盖用户端口；LSP 路径暂未启用。配置异常时首页报告问题并可按默认值打开，保留原文件；先修复或移走原文件才能重新记录最近路径。

### 分发和卸载

- `.github/workflows/distribution.yml` 为 Linux x64 musl、macOS arm64、Windows x64 构建嵌入 UI 的程序并打包，验证版本和 doctor，输出 target triple 命名的归档、二进制和 SHA256 清单。手动运行仅生成构建产物；发布需要明确创建对应版本标签。本轮未创建标签或 Releases。
- 官方发布后，macOS/Linux 可用 `sh scripts/install.sh [版本]`，Windows 可用 `powershell -File scripts/install.ps1 -Version 版本`。脚本核对官方 SHA256、探测新程序能否启动，并拒绝覆盖未管理的同名程序。直接下载的官方二进制可用 `update --adopt` 按官方校验和验证后登记。
- `update --check` 明确查询官方版本，`update --version VERSION` 可安装指定版本，降级需 `--allow-downgrade`。普通命令不发起更新。更新限已登记程序；校验和或启动验证失败时保留旧版，替换后的烟测失败尝试回滚。记录目录和项目标签独立于安装。
- `uninstall --yes` 仅移除登记的程序和登记标记。默认保留用户设置、最近打开和全部工程记录。当前没有持久下载缓存；`clean` 列出设置位置，`clean --settings --yes` 才删除用户设置。指定锁残留时先检查有无运行中的安装进程。


## 本轮验证复现

```sh
cargo fmt --check
cargo test --locked --release
npm --prefix frontend run check
npm --prefix frontend run build
cargo build --locked --release --features embedded-ui
CLARISTRUCT_BIN="$PWD/target/release/claristruct" \
PIC_PROJECT=/path/to/electric-propulsion-lab \
CHROMIUM=/usr/bin/chromium CLARISTRUCT_EVIDENCE=/tmp/claristruct-evidence \
npm --prefix frontend run test:e2e
sh scripts/test-install-linux.sh target/release/claristruct
```

可以用 `cd frontend && npx playwright install chromium` 安装测试浏览器，省略 CHROMIUM。先获取 PIC 固定提交再跑真实工程用例。

### 实际结果

- Debian x86_64，Git 2.56.1 与 Chromium 156。Rust 测试 11 项通过，Svelte 检查 0 错误、0 警告，Vite 生产构建、内嵌 UI 的 release 构建及 Linux 安装／卸载回归均通过。
- Playwright 5 项全部通过。真实 PIC 固定比较核对了 57 行新增与 13 行删除。隔离标注副本验证了完整讲义、MathML、显式焦点与普通滚动、多文件源码、原始标签开关、局部知识、复制引用、全景跳转与探索返回，以及亮暗和窄屏界面。
- 隔离小仓库验证了简单文档行内变化、复杂公式新旧对照、纯文档空态、历史删除与高亮、Git 重命名、空文件、非文本、空基准、无变化、工作区刷新，以及未关联变更的可达性。旧进度文件及旧标签保持原样。CLI 和静态包验证了私有 AI 记录排除。
- 实际 PIC 静态包包含 20 个文件路径和 76 条可达变更。在普通 HTTP 子路径用 Chromium 验证公式、源码关联和完整 Diff，浏览器只发出包内 GET 请求。
- macOS Apple Silicon 包由 Linux 交叉编译至 `aarch64-apple-darwin`，静态检查了 Mach-O 架构、ad hoc 签名段、内嵌前端和归档 SHA256。未进行 Apple 公证，未在 macOS 真机运行，未构建 Intel Mac 版。

### 已知限制

- HTML 文档差异在渲染结构一致时尽量标识变化文本。数学、代码块或结构变化保留完整新旧块。源码行内差异显示共同前后缀之间的范围，复杂改动仍需看完整 Diff。Git 重命名提示仅用于两侧都有提交的比较。
- 有效工作区按最终文件内容采样，暂存后再次编辑时可通过 Git 单独查看暂存内容。大于 2 MiB 的工作区文件和不支持的工作区条目会明确报错，可比较提交快照读取文件身份。大仓库比较与多浏览器性能尚未验收。
- 可靠语法关联限 Python。显式导入符号只作为候选，LSP 仍未接入。AI 工作记录继续可选持久化，后续格式和生命周期仍待决定。

## MDX 开发分支

Markdown 与 MDX 共用 documents 的顺序和 Git 比较。MDX 的 YAML、正文、模块声明和组件由 Rust 静态划分，定位使用原始行号。read --document PATH 输出源码，加 --json 可获得区块范围及静态可解析的 Markdown 知识链接。动态表达式由 Astro 构建。静态解析不完整时仍可查看原文和完整 Diff。

### 默认环境

    npm --prefix mdx-builder ci
    claristruct mdx --project /path/to/repo --target HEAD --builder ./mdx-builder --allow-build
    claristruct serve --project /path/to/repo --target HEAD

构建器需要 Node.js 24，构建脚本和锁文件必须与 Claristruct 源码匹配。mdx 默认目标为有效工作区，历史目标可传 Git 引用。分别构建基准与目标后，阅读页可切换两侧。网页刷新只读取快照和已有缓存。读取源码、查询和普通 Markdown 运行均无需 Node.js。

### 已有 Astro 工程

先在已授权的独立依赖目录运行项目自己的 npm ci，再执行：

    claristruct mdx --project /path/to/notes --target HEAD --builder ./mdx-builder \
      --dependencies /path/to/notes --project-config astro.config.mjs --allow-build

项目锁文件须与所选提交字节一致。构建复用 Astro 7、原组件、现有 unified 处理器的 remark/rehype 插件和 Vite 配置。临时入口只渲染所选讲义，移除 Cloudflare 适配器与发布路由，并接入来源定位和 KaTeX 样式。构建命令及依赖环境由本次 CLI 操作明确授权。工具不自动安装依赖。

### 缓存、隔离与静态导出

- --allow-build 授权 Node/Astro 以本机进程权限运行所选工程代码。构建使用临时目录和已安装的依赖目录。项目代码仍具当前用户权限，只在信任项目上使用。
- 缓存位于 config --show 所示用户目录下的 mdx/。缓存按仓库、快照内容、工具脚本和默认锁文件隔离。构建请求还校验 Node 版本、依赖环境、项目配置入口和所选锁文件。更换依赖环境时按诊断移走相应缓存项再构建。失败可继续看原文和 Diff。
- 浏览器通过无同源权限的 iframe 执行组件，只允许打包脚本与内嵌资源。文本位置、高度和链接通过受限消息传递。静态包把编译文档存为 JSON，仅在隔离框架中加载。
- 审查产物后可使用 build --scope . --include-mdx --target HEAD 携带预构建交互。可执行文档可能嵌入跨目录依赖，目前仅允许显式整仓导出。默认排除私人工作记录。发布前应检查工程代码是否自行嵌入了其他私人内容。
- 依赖实时服务、外网请求或其他动态资产的组件可能无法运行。已支持常见内嵌图片、SVG 和字体。现有工程适配已在 Astro 7 的 unified 管线验证，其他处理器及集成私有 MDX 参数仍未覆盖。组件比较以整篇独立新旧构建为单位。

### MDX 验收记录

- why-notes 固定在 6663ae65b38801c4d8668214e37f3ecdf1f3bbf0。独立 clone 只增加 claristruct.toml，依序列出 src/content/notes/maxwell-equations/index.mdx 与 src/content/notes/uniform-continuity/index.mdx。两篇原文、组件及依赖保持原样。浏览器实测 TeachingFigure 图形、麦克斯韦矢量场切换、小框右移、KaTeX 与框架隔离。复现时用本节已有工程命令构建并设置 MDX_NOTES_PROJECT。
- 运行 python3 scripts/mdx-pic-fixture.py /path/to/electric-propulsion-lab /path/to/new-pic-fixture。对隔离副本的 HEAD^ 和 HEAD 分别运行默认 mdx 命令。两个提交的主题正文相同，区别仅为共享数据。设置 MDX_PIC_PROJECT 指向该副本。测试覆盖混排、SVG、表格、公式、组件交互、折叠内容、源码关联、原文和版本选择。
- 用 build --project /path/to/new-pic-fixture --base HEAD^ --target HEAD --scope . --include-mdx --output /path/to/new-static-site 构建静态包。设置 MDX_STATIC_SITE 指向该目录，再与上文的 Playwright 环境变量一起跑 npm --prefix frontend run test:e2e。静态验证在普通 HTTP 子路径完成，互动时仅使用站内 GET。
- Linux x64 上通过 12 项 Rust、8 项 Chromium 测试，前端检查零错误、零警告，生产与内嵌构建、Linux 安装／卸载回归均通过。无 Node 的 PATH 下 Markdown 和 MDX 只读查询正常，未授权构建未写缓存。另验证了工作区构建、缓存命中、故障后原文回退及失败前后 Git 状态一致。
- macOS ARM64 完成 Linux 交叉编译与 Mach-O 格式检查。macOS 和 Windows 的原生运行及 Node 构建验收未完成。
