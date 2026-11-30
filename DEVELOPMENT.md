# 第一阶段阅读原型

## 启动

验证环境为 Linux x86_64（Debian 13）、Rust 1.100.1、Node.js 24.22.3、npm 11.19.1、Git 2.56.1 和 Chromium 156。需要安装 Rust stable、C 编译器、支持 Vite 8 的 Node.js（建议 24 LTS）、npm，以及支持 `git --no-lazy-fetch` 的 Git。

在 Claristruct 开发分支根目录执行：

```sh
npm --prefix frontend ci
npm --prefix frontend run build
git clone --no-checkout https://github.com/Annouimo/electric-propulsion-lab.git ../electric-propulsion-lab

cargo run --locked -- server --project ../electric-propulsion-lab \
  --ref 706ed1b2d616d074146ad3e925bb39bdb7388a3b --port 4173
```

在系统浏览器打开 [http://127.0.0.1:4173/](http://127.0.0.1:4173/)。使用已有本地仓库时，直接将其路径传给 `--project`。默认项目为当前目录，默认版本为 `HEAD`。`--port 0` 由系统选择端口，CLI 会打印实际地址。`--assets` 可指定 Vite 生产构建目录，默认读取本工程的 `frontend/dist`。修改前端后重新运行构建，刷新页面即可。Rust 代码修改后重启服务。

用另一个端口和 `--ref 190207d2233d368e546e29a8efe38755bfe1aefd` 打开 A。A 与 B 各自使用独立服务进程。

## 体验路线

- 在仓库图中进入 `projects/1d-pic`，打开 `DESIGN.md`，跟随其 Markdown 链接读仓库根目录的 `ARCHITECTURE.md`。
- 进入 `src/pic1d`，同时观察五个包以及各自的 Python 文件。选择 `particles.py`，打开 `Particles` 和 `advance`，再沿模块导入打开 `drift.py` 的 `drift`。当前文件与可见导入目标会在图中用不同描边或底色标出。
- 使用 **Full original** 阅读包含顶层语句和注释的完整文件，使用 **Download** 保存原始字节。查看 `simulation.py` 的 `Simulation.step`、B 的 `result.py` 中的 `Result.__getitem__`，再通过面包屑返回 `1d-pic`。观察范围切换时可以继续读当前文件。

## 信息访问

- 启动时用 Git CLI 将 ref 解析为 commit，再读取 NUL 分隔的树和 blob 大小。路径归属按 Git 原始路径字节建立，每个条目分配一个仅在当前快照有效的数字 ID。
- `GET /api/snapshot` 提供项目、完整 commit 和目录条目。`GET /api/blob/{id}` 按树中记录的 blob ID 读取原始字节。`GET /api/structure/{id}` 从同一提交的 UTF-8 Python blob 提取语法索引。前端仅在打开文件时请求相应原文和结构。
- 结构定位使用 UTF-8 字节半开区间 `[start, end)`，行号从 1 开始，`end_line` 为最后覆盖行。前端从原始字节切片，再解码为 UTF-8。
- 后端绑定 IPv4 loopback，并限制 Host 和跨站请求。原始文本通过纯文本响应提供，二进制以附件提供。Markdown 禁用原始 HTML 和图片加载，配合 CSP 限制浏览器资源请求。内部链接只在固定 Git 树内解析。

## 实际验证

```sh
cargo fmt --check
cargo check --locked
cargo test --locked
cargo build --locked
npm --prefix frontend run check
npm --prefix frontend run build

# 可用 Playwright 下载的 Chromium，或用 CHROMIUM 指定系统浏览器。
cd frontend
npx playwright install chromium
PIC_PROJECT="$(cd ../../electric-propulsion-lab && pwd)" npm run test:e2e
```

要生成真实运行的截图，可给浏览器测试额外传入 `CLARISTRUCT_EVIDENCE=/absolute/path`。在有系统 Chromium 的 Linux 环境，可用 `CHROMIUM=/usr/bin/chromium` 跳过浏览器下载。

Linux 验证结果：

- `cargo fmt --check`、`cargo check --locked`、`cargo build --locked` 均通过。Rust 测试 6 项通过，覆盖提交固定、暂存和工作区隔离、特殊路径与文件模式、无效 ref、缺失对象、文件大小限制、Python 定位与部分解析。移除 PATH 中的 Git 后另行验证了 CLI 报错。
- 前端类型检查通过，0 错误、0 警告。Vite 生产构建通过。
- Playwright 4 项通过。测试使用真实 A/B、两个生产前端实例和临时安全夹具，覆盖 PIC 阅读路线、原始字节核对、窄窗口、Markdown 内容隔离、异常条目及 HTTP 请求边界。
- 在共享 Chrome 另行打开 B，实际点击 `Particles → advance → drift`，确认第 10 行为 `x += v[:, 0] * dt`。A 的源码为 `return x + v[:, 0] * dt`。A 中已有 `analysis/result.py` 和 `load_result(path)`，其中返回字典。B 提供 `Result` 类及 `__getitem__`。

## 已知限制

- Python 导入导航按语法和仓库中唯一匹配的本地模块定位。安装环境、动态导入、重导出和调用绑定可能无法解析。调用表达式保留源码位置。跨文件跳转时，仅在目标文件中存在唯一匹配的顶层定义时深入到该定义。
- Markdown 支持常规文档和同提交相对链接。图片以替代文字呈现，公式保留原文。标题锚点采用简化规则，带特殊锚点的链接可能只定位到文件。非 UTF-8 的路径使用替代字符显示，仍可用条目 ID 访问对应 blob。
- 单个 blob 的在线读取上限为 2 MiB。Git LFS 只读指针、symlink 只读目标文本，Git submodule 保留条目。树清单启动时整体读取，尚未评估超大仓库。
- macOS arm64、Windows x64、Safari 和 Firefox 尚未验证。当前版本在重启时选择 commit，提供固定版本的阅读和探索。
