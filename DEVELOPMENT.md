> **Alpha 7 说明：** 当前施工入口是 [HANDOFF.md](HANDOFF.md)。下文记录 Alpha 6 的构建方法、既有行为与历史验收，不要求新版本继续实现旧检查、Agent 自查或门禁。保留适用的构建、安全与发行说明，实施后按实际结果更新。

# Claristruct 知识工作区

开发入口是 [实施交接](HANDOFF-KNOWLEDGE-WORKSPACE.md)。[工作区协议](KNOWLEDGE-WORKSPACE.md)定义产品语义。[改造指南](WORKSPACE-MIGRATION.md)链接两套完整样例。当前分支以 MDX 开发提交 9b27a34e09e72101d8574ae8166ebbef331c0379 为基线。其所含 Git、源码分析、内嵌前端和 MDX 构建能力继续复用。

## 本地构建和运行

    npm --prefix frontend ci
    npm --prefix frontend run check
    npm --prefix frontend run build
    cargo test --locked --release
    cargo build --locked --release --features embedded-ui

Rust stable、C 编译器和 Node.js 24 用于构建 Claristruct。运行内嵌 UI 的普通 Markdown 工作区只需要 Git 2.34+ 和浏览器。以下命令可直接操作本仓库自带的工作区；本地维护默认检查磁盘，构建固定在提交。

    BIN="$PWD/target/release/claristruct"
    "$BIN" check --project examples/workspaces/python --base empty
    "$BIN" read --project examples/workspaces/python --object layers/drift --json
    "$BIN" serve --project examples/workspaces/principles --base empty

工具向上定位 Git 根，从目标提交树中查找指定目录最近的 claristruct.toml。历史快照使用同一工作区位置并独立检查 Schema。通过 --base empty 比较空树，传 Git 引用可比较任意两个提交。阅读和构建目标默认 HEAD，未提交内容仅进入本地维护捕获。读、查和渲染默认不执行工程代码。check 的错误返回 1，单独的分析未知返回 2。可建立可信模型时，serve 和 build 继续提供诊断及可读内容。

## 源码和版本边界

- Python 整文件、限定符号和人工标签使用明确 code 字段。空白、注释、真实 docstring 和普通 import 不计入行为范围。装饰器、声明头、基类、默认参数、常量和测试行为均纳入。间接文件覆盖不替代 code 引用。
- Python 模块从工作区及 src/、lib/ 根和相对导入作唯一静态解析。跨对象静态直接依赖核对 K(A)。公开包入口的成员归属、动态导入、语法错误及不确定模块报告未知，不执行 Python 补全。文件覆盖记录显式起点或实际传播路径。
- 版本树各自独立。路径保持对象身份，Git 重命名只用于辅助。完整差异索引保留排除记录，排除内容、工作区外内容和私人工作记录不会进入静态文件数据。`.claristructignore` 是知识范围控制，发布前仍应审查所有拟分享内容。
- 未迁移的历史版本只显示可得的原始变更和诊断。旧讲义清单协议没有保留。阅读不会维护审批进度或创建 Git 标签。

## 可选交互和静态包

    npm --prefix mdx-builder ci
    "$BIN" mdx --project /path/to/workspace --target HEAD --builder ./mdx-builder --allow-build
    "$BIN" build --project /path/to/workspace --base BASE --target HEAD --scope . --include-mdx --output ../workspace-site
    python3 -m http.server 4175 --bind 127.0.0.1 --directory ../workspace-site

交互字段在打开弹窗时才运行已构建产物。构建需要 Node.js 24 和显式授权，以本机用户权限执行工程代码。临时快照不构成 OS 沙箱。已有 Astro 项目可传 --dependencies PATH --project-config astro.config.mjs，依赖目录的锁文件须匹配对应快照。构建缓存位于用户配置目录的 mdx/ 下，绑定工作区和快照指纹。静态包仅在显式 --include-mdx 时携带交互，并使用无同源权限的框架隔离。导出范围是 --project 所选完整工作区。默认不携带私人工作记录。包支持普通 HTTP 子路径，浏览器无需本地 Claristruct、Git、Python、Rust 或 Node 服务。

## 验收复现

    python3 scripts/workspace-fixtures.py pic /path/to/electric-propulsion-lab /path/to/new-pic-copy > /tmp/pic-workspace.json
    python3 scripts/workspace-fixtures.py principles /path/to/knowledge /path/to/new-knowledge-copy > /tmp/principles-workspace.json

脚本打印实际 project、base 和 target。对 PIC 的两侧分别运行 mdx 命令，再按打印的实际引用导出静态包。两个夹具只用于验收，不改上游项目或改写原实现与正文。PIC 的额外交互页是阅读示意。

    CLARISTRUCT_BIN="$BIN" CHROMIUM=/usr/bin/chromium \
      PIC_WORKSPACE_FIXTURE=/tmp/pic-workspace.json PRINCIPLES_WORKSPACE_FIXTURE=/tmp/principles-workspace.json \
      WORKSPACE_STATIC_SITE=/path/to/workspace-site CLARISTRUCT_EVIDENCE=/tmp/claristruct-workspace-evidence \
      npm --prefix frontend run test:e2e

设置 PIC 的原生工具链后，在其隔离副本的 projects/1d-pic 下运行 uv run --locked pytest -q。Linux 安装保护可用 sh scripts/test-install-linux.sh "$BIN" 复现。

### 实际结果与边界

- 两个内置样例与完整原则夹具的 check 均返回 0。原则夹具固定于 Annouimo/knowledge 的 e05f3a9a4093ee245d0cf2aca881f74387ccd2ad，保留主题原文，以新描述建立归属与顺序。它不代表上游正式迁移，也未验证两个真实项目正式采用同一套原则的后续流程。
- PIC 原始基准 c4ff41a08a996b140e131190b313508b04611a46，目标 706ed1b2d616d074146ad3e925bb39bdb7388a3b。独立添加描述形成两个非祖先验收快照，Python 实现与测试字节未改。原生 pytest 11 项通过。目标检查无结构或行为覆盖错误，因 DESIGN.md、README.md 各有一个指向所选工作区外的原始链接返回分析不完整。工作区边界内仍可阅读和构建。
- Linux x64 实测 15 项 Rust、5 项 Chromium 测试，Svelte 零错误零警告，生产构建、内嵌 UI 与安装／卸载保护通过。实际走通目录翻页、依赖和反向关联、局部 Diff、旧协议历史回退、亮暗和窄屏、授权交互弹窗、静态子路径与快照对等。无 Node 的 PATH 下读取结构正常。未授权交互构建会被拒绝。
- macOS ARM64 已交叉编译并检查 Mach-O。macOS 与 Windows 原生运行、其他浏览器和完整的真实仓库迁移未验收。Python 命名空间包、复杂重导出及动态依赖没有完整解析。静态导出目前固定在显式选定的完整工作区，目标来自提交树。

### 提交快照与 Git 兼容性（v0.2.0-alpha.2）

在 Linux x86_64 上实测 Git 2.34.1（Ubuntu 22.04 包）、2.39.5（Debian 12 包）、2.43.0（Ubuntu 24.04 包）和 2.56.1。每个版本均通过 16 项 Rust 测试和以下 CLI 回归。Svelte 类型检查、生产构建及 5 项 Chromium 工作区测试通过。另在 Chromium 中打开本次实际 PIC 构建的 HTTP 子路径，核对了静态阅读界面和两侧提交 SHA。

    cargo test --locked --release --features embedded-ui
    cargo build --locked --release --features embedded-ui
    python3 scripts/test-committed-snapshots.py target/release/claristruct

CLI 回归覆盖修改、暂存、删除、未跟踪文件、在磁盘删除后仍可读取历史工作区、静态数据逐字节对等、两提交比较、完整克隆和浅克隆。读取 Git 子进程禁用全部传输协议。四个版本均通过含缺失 promisor blob 的部分克隆测试，读取报错且 SSH 探针未执行。浅克隆具备所需对象时可以读取，缺少比较历史时自行补齐历史或显式选定已有基准。

PIC 的 `dev/1d-pic-knowledge-migration` 以 `48028c9241c02371a38aebd5aae64f8224748d2b` 为目标、`e20aa4fa6f45714a4a32067c11965f1a5ed09275` 为基准。在真实 Git 2.43.0 下，已发布的 alpha.1 复现了 `unknown option: --no-lazy-fetch`。alpha.2 完成了读取和静态构建，输出元数据匹配两侧 SHA。PIC 的 `check` 返回 1，包含 17 项错误和 10 项未知诊断，例如部分实验源文件缺少覆盖，部分原始链接指向工作区外。PIC 未修改。后续在 PIC 的 `preview.toml` 将 `[tool].version` 更新为 `0.2.0-alpha.3` 即可触发正常的构建验收，并在日志打印 `git --version` 以确认 Cloudflare 实际版本。

### 发行平台

`-alpha` 标签只在 Ubuntu runner 构建 Linux x86_64 musl，提供 Cloudflare Workers Builds 使用的 `claristruct-x86_64-unknown-linux-musl`、其 tar.gz 压缩包和 `SHA256SUMS`。正式版标签、手动运行和针对 main 的 PR 保留 Linux x86_64、macOS ARM64 和 Windows x86_64 的构建矩阵。

第一轮体验优化的基线、数据边界、冻结条目追踪和真实 PIC 静态包复现见 [验收报告](OPTIMIZATION-01-VERIFICATION.md)。

## 本地维护与固定阅读产物

`read`、`check`、`self-check` 默认捕获当前磁盘文件。用 `--target SHA` 复现提交。未传基准的磁盘读取以 HEAD 为比较基准，结果不会冒充提交。捕获是一遍读取，写入期间应重试。常规 `check` 直接分析捕获文件，无需准备基准或阅读产物。

`build`、`serve` 和 MDX 构建仍只读取 Git 提交。运行 `claristruct` 打开本地首页。首页和 `serve` 都以同一静态 Build 函数生成并托管阅读页。通过 `--base` 设置第一组比较，重复使用 `--compare-base` 增加已打包的比较。等价基准按解析后的提交去重。启动器选择工作区绝对路径和目标引用，通过逗号列出基准。

验收见 [第二轮验收](OPTIMIZATION-02-VERIFICATION.md)。受保护研究分支的集成及缺口见 [研究候选门禁](guides/research-gate.md)。
