# Claristruct 首版开发说明

## 本地启动

需要 Rust stable、C 编译器、Node.js 24 LTS 或其他受 Vite 8 支持的版本、npm，以及支持 `git --no-lazy-fetch` 的 Git。以下命令在 Claristruct 的开发分支根目录执行。

```sh
npm --prefix frontend ci
npm --prefix frontend run build

PIC=../electric-propulsion-lab
A=190207d2233d368e546e29a8efe38755bfe1aefd
B=706ed1b2d616d074146ad3e925bb39bdb7388a3b
# 有本地仓库时可直接设置 PIC 指向它。只在新路径执行 clone。
git clone --no-checkout https://github.com/Annouimo/electric-propulsion-lab.git "$PIC"
git -C "$PIC" fetch origin refs/heads/dev/1d-pic-walking-skeleton

cargo run --locked --features embedded-ui -- server --project "$PIC" --ref "$B" --port 4173 --read-only
```

在系统浏览器打开 [http://127.0.0.1:4173/](http://127.0.0.1:4173/)。默认项目是当前目录，默认版本是 `HEAD`。端口为 `0` 时，CLI 打印系统分配的地址。版本栏的 **Open** 可打开仓库已有的其他 commit 或 ref，当前页面的旧资源地址随之失效。

`embedded-ui` 构建会嵌入当前 Vite 产物，修改前端后需先重建前端再编译 Rust。普通 `cargo run` 默认服务本工程的 `frontend/dist`，适合本地迭代，也可使用 `--assets` 指定另一份生产前端目录。用下面的命令构建含 UI 的生产二进制。

```sh
cargo build --locked --release --features embedded-ui
```

## 探索与审阅

1. 在知识图进入 **projects/1d-pic**，读就近的 `DESIGN.md`，沿显式链接打开 `ARCHITECTURE.md`。进入 **src/pic1d** 后，在选择任何文件前观察 `Simulation`、`Particles`、`drift`、`Recorder` 和 `Result`。短函数直接展示真实实现，类先展示方法签名。
2. 选择 `Particles.advance`，看其源码与导入位置，跟随候选关系到 `drift`。带问号的连线及导航是仓库内候选。**Full original** 展示模块级原文，**Download** 保存原始字节。面包屑改变观察范围，焦点可保留。在类旁使用进入按钮可查看该类的成员空间。
3. 若想体验写入流程，在独立副本中启动服务。运行上述启动命令时传入副本路径、设 `--ref "$A"`，并去掉 `--read-only`。
4. 在 **Reading** 面板看全部剩余内容。**Confirm definition** 只确认该定义。文件可通过顶层定义和其余区间逐项覆盖，也可直接 **Confirm full original**。在目录观察范围可一次确认该范围内的全部应读原文。删除与移出范围有独立确认项。满足覆盖后，再用 **Advance baseline** 明确写入项目基准。
5. 使用 **Open** 打开 B，查看同一空间中的 **Before / Target**，以及文件的 **Changes**。B 的 `drift` 原地更新位置，旧源码仍可打开。`result.py` 增加 `Result` 类，`load_result` 的接口发生变化。确认后，当前比较仍保留，直到显式打开另一个版本。

用于体验阅读写入的独立副本示例：

```sh
git clone --no-checkout "$PIC" ../electric-propulsion-lab-review
cargo run --locked --features embedded-ui -- server \
  --project ../electric-propulsion-lab-review --ref "$A" --port 4174
```

## 静态构建

```sh
cargo run --locked --features embedded-ui -- build \
  --project "$PIC" --ref "$B" --base "$A" \
  --scope projects/1d-pic --output ../claristruct-pic-publication
python3 -m http.server 4175 --bind 127.0.0.1 --directory ../claristruct-pic-publication
```

在 [http://127.0.0.1:4175/](http://127.0.0.1:4175/) 打开。产物可放在带尾斜杠的站点子路径。静态宿主需按常规媒体类型提供 Vite 资源，原始文件以 `.bin` 提供，建议静态宿主为其配置 `application/octet-stream` 和 `X-Content-Type-Options: nosniff`。

`--scope` 必须是目标版本中的路径，或显式使用 `.` 纳入整个目标。路径外只保留必要的祖先目录。只有明确给出 `--base` 才会输出允许公开的旧结构、旧原文和差异。跨发布边界的移动只输出可发布一侧的增删，超出范围的文档链接无法打开对应仓库文件，私有阅读记录不会导出。输出路径必须是目标仓库外尚不存在的目录，父目录须已存在。部署前应检查输出文件和授权范围。

## 数据契约与记录

- Git CLI 把 ref 解析为 commit，使用 NUL 分隔树、原始路径字节和受限的 blob ID。所有知识及差异来源于固定 commit。树清单在启动或切换时读取，Python 索引和 Markdown 摘要由观察范围按需加载。
- `api/snapshot.json` 是入口。原文、解析、差异和写操作都带有快照令牌和适用版本。server 每次启动、显式切换目标都会生成新令牌，请求覆盖下载，旧令牌返回 HTTP 409。静态产物使用同样的只读资源路径，发布原字节和必要派生索引。
- Python 对象采用 UTF-8 字节半开区间 `[start, end)` 和 1 起始行号。语法对象按基准和目标两侧的唯一名字、类型和归属比较接口和内容，重名不强行配对。文件移动只认 Git 检测到、两侧 Git 对象与模式相同且唯一的结果。可依据包标记定位的相对 import 有单独标注，绝对 import 始终是仓库候选，调用表达式只提供语法与位置。
- 项目根路径下的 `.claristruct-reading.json` 是可选择纳入 Git 的长期记录。格式 1 记录完整 commit SHA，当时的阅读范围由该 commit 中的 `.readignore` 和格式 1 的范围规则复现。Git 元数据目录的 `claristruct-progress.json` 保存临时确认，以基准、原始路径、文件模式、blob 和区间为身份。打开新目标时，仅有效的同基准、同内容确认继续适用。推进后旧临时确认退出当前轮。
- 写入需显式操作。服务验证回环 Host、请求 Origin、会话令牌和当前基准。写入通过 Git 元数据目录下的 `claristruct-write.lock` 排斥并发，并使用同目录临时文件同步后原子替换记录。非普通文件与符号链接会拒绝读写。如果进程意外退出并留下锁，确认所有写入实例均已停止后可删除这个锁文件。记录损坏或缺失基准对象会明确报错。
- `.readignore` 从提交中获取，支持嵌套，并按 gitignore 风格处理目录、通配和否定规则。每份规则文件本身都需读，工具的长期记录不计入阅读范围，临时记录由 Git 元数据目录保存。目标工作区和暂存区无论是否干净，始终不参与内容读取。

## 验证命令

```sh
cargo fmt --check
cargo check --locked
cargo test --locked
cargo build --locked
npm --prefix frontend run check
npm --prefix frontend run build
cargo build --locked --features embedded-ui

cd frontend
npx playwright install chromium
CLARISTRUCT_EMBEDDED=1 PIC_PROJECT="$(cd ../../electric-propulsion-lab && pwd)" npm run test:e2e
```

可使用 `CHROMIUM=/usr/bin/chromium` 指定已安装的系统 Chromium。传入 `CLARISTRUCT_EVIDENCE=/absolute/path` 可让浏览器用例保存真实截图。不设置 `PIC_PROJECT` 时跳过依赖真实仓库的场景。写入验收使用隔离副本和临时仓库，真实 PIC 仅读取。

实际验收环境为 Debian 13.7 Linux x86_64、Rust 1.100.1、Git 2.56.1、Node.js 24.22.3、npm 11.19.1、Chromium 156。

- `cargo fmt --check`、`cargo check --locked`、`cargo build --locked` 及 `cargo build --locked --release --features embedded-ui` 通过。6 项 Rust 测试通过。
- `npm ci`、Svelte 类型检查（0 错误、0 警告）及 Vite 生产构建通过。使用内嵌前端的 release 程序运行全部 6 项 Chromium 测试，均通过。
- 真实 PIC B 在无焦点状态展示五个模块、类接口与 `drift` 原地更新源码。进入局部、跟随关系、查看设计与完整文件、切换范围和清除焦点均已验证，B 的五个指定文件与 Git 逐字节核对。
- 隔离副本验证 A 首读、局部确认恢复、拒绝提前推进、人工更新基准、切换 B 和完成增量复核。独立夹具覆盖删除、移动歧义、变更后的关系、规则范围扩大/缩小、无效基准、旧请求和 symlink 写入。
- 静态 PIC A/B 产物从普通静态 HTTP 宿主的子路径打开。浏览器请求限于本产物目录，输出检查验证私人状态和未公开的移动端点未进入发布资源。

## 已知限制

- 相对 import 的解析依赖可见的包标记和唯一仓库路径，Python 安装环境、动态导入、运行时重导出和调用绑定无法判定。跨版本重名定义不匹配，移动加编辑按新增和删除呈现。
- 原文单个 blob 上限为 2 MiB，超限与 Git 对象缺失会阻止其阅读确认。LFS 提供指针，symlink 提供目标字节，submodule 提供 gitlink，均不递归获取其外部内容。非 UTF-8 路径可按条目 ID 访问原始字节，文本链接对这种路径停用。
- Markdown 的公式以 MathML 渲染，图片仅显示替代文字。标题锚点采用简化规则。静态发布从带尾斜杠的普通 HTTP 站点打开。
- 图形在当前可见包之间显示焦点连线，窄视口及很长的图保留文字关系入口。旧结构通过显式 **Before** 切换访问。当前未实现移动动画或静态项目写入。
- 尚未验证 macOS arm64、Windows x64、Firefox、Safari 和超大型仓库。
