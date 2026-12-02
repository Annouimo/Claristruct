# 第一轮体验与知识维护优化验收

实施基线为 `v0.2.0-alpha.3` / `5c50fe14d540ab7927b034c897d7dc439b8027ae`，实施分支为 `dev/ux-optimization-01`。PR #5 的 head 为 `dev/knowledge-workspace`，与基线共用知识工作区提交 `7298aaf`。该分支从共同提交以后只有交接和清单变更，实施分支保留冻结交接 `6f2475c`。后续反馈继续留在原分支。冻结条目取自 `1ca29c5`。

## 实际输入与线上核对

公开预览 JSON 报告 `0.2.0-alpha.3` 和目标 `fcb5d5d30080479db3f768013be804cf6fd31b10`。取得同一公开站点的 HTML、JS、CSS 及 JSON，用 Chromium 重放。六个对象的解析结果没有 code 或 record 字段。从 `particles/motion/free_drift/drift.py` 的完整性诊断点击文件，会跳到粒子对象而没有源码查看器。由于该快照无正文代码引用，未复现正文 Python token 渲染后颜色消失的假设。旧版原文件和 patch 纯文本分支在源码中确认。线上维持原部署。

真实 PIC 验收使用隔离克隆。基准为上述 `fcb5d5d`，目标为仅在隔离副本加入文档声明和字段说明的 `be23c5b78ccc445b20368f6592e282a1635c70c3`。只改动了 `projects/1d-pic/claristruct.toml`。AGENTS、LEARNING、ARCHITECTURE、WORKFLOW 原文均来自同一 PIC Git 树。PIC 检查原样返回 1，目标有 30 项错误和 7 项未知诊断。静态构建成功。独立代码、交互和原生测试回归使用既有 PIC 夹具基准 `0b27e0d` 与目标 `6ecc199`，纯原则夹具基准 `e05f3a9` 与目标 `5dc946e`。

## 冻结清单对应

| 冻结节 | 实现及边界 |
| --- | --- |
| 1 工作区规则与检查 | 有序字段及 record 规则页，结构化分类、分组状态、源码行与可唯一定位的 TOML 字段。未执行检查有独立状态。复合数组内同名字段或源文件缺失时回退文件级定位。 |
| 2 导航与帮助 | 浅层初始展开当前对象路径，保留其他分支展开状态。三个顶层分支各自按声明或 next 顺序翻页。方向键支持输入焦点规避、Esc 关闭、触屏固定控制。 |
| 3 原始文件 | 对象和字段可查描述，原文件索引显示归属、覆盖与排除。MDX、Markdown、设置和诊断复用原文组件。文件对话框可查两侧以及 Diff；不提供编辑。 |
| 4 Diff 和版本 | 单一切换同步整棵快照。知识索引含对象、字段列表、规则、文档和外部声明，原始索引保留 Git 文件分类及重命名候选。内联文字只在对应文本结构可靠时标记。引用范围按对应提交解析，找不到唯一对应时显示提示，可切到整文件。采用同一个紧凑统一 Diff；新增、删除、行内、二进制、元数据和 patch 皆可查询。 |
| 5 阅读组件与上下文 | 共用代码行、离线高亮、深读、整文件、范围、反向引用与局部返回。接口复用 Markdown 和公式。MDX 源码按 Markdown 及内嵌标记着色，表达式没有独立 AST 配色。 |
| 6 联合验收 | Rust、CLI、Svelte、Chromium 和独立静态子路径。本轮平台为 Linux x86_64。物理实现、审核状态、远程预览及部署均未改动。 |
| 7.1 知识维护 | 字段 description 与 `read --object … --context`。独立 AI 无历史对话，依据 CLI 输出区分根对象的耦合说明、粒子对象的接口问题和未覆盖的实施/测试。提出分离待研究问题的两处文字建议，没有提交，没有捏造资料关联或断言数值验证。建议稿仍需人工评估。限长度量与语义评分不在本轮范围。 |
| 7.2 辅助文档与外部知识 | 有序 `[[documents]]`、原权威路径、逐侧提交许可、外部范围/来源/反向依赖及回溯入口。显式仓库级图像白名单；任意仓库级链接不会扩大导出。 |

## 复现

```sh
npm --prefix frontend ci
npm --prefix frontend run check
npm --prefix frontend run build
cargo test --locked --release --features embedded-ui
cargo build --locked --release --features embedded-ui
BIN="$PWD/target/release/claristruct"
python3 scripts/test-committed-snapshots.py "$BIN"
```

已拥有隔离 PIC 夹具提交后，构建和查看命令如下。

```sh
"$BIN" build --project /path/to/PIC-copy/projects/1d-pic --scope . \
  --base fcb5d5d30080479db3f768013be804cf6fd31b10 \
  --target be23c5b78ccc445b20368f6592e282a1635c70c3 --output /tmp/pic-optimization-site
python3 -m http.server 4175 --bind 127.0.0.1 --directory /tmp/pic-optimization-site
```

对任意新建隔离副本，也可以在 `fcb5d5d` 上仅为 `claristruct.toml` 加入上表四个 `repo:/` 声明和任意字段说明后提交，并用该副本的提交号作为目标。独立静态站只需要 HTTP 文件服务。授权交互与旧样例的验收方法及环境变量见 DEVELOPMENT.md。还可传 `PIC_OPTIMIZATION_SITE` 指向上述静态站，运行真实 PIC 辅助文档和 Python 显示验收。

平台和版本：Git 2.56.1、Node 24.22.3、Chromium 156.0.8078.79。未验收 Safari、Firefox 和 macOS/Windows 原生运行，本轮无原生平台发行。

### 本轮结果

- Git 2.34.1、2.43.0 与 2.56.1 下各运行 16 项 Rust 测试及提交隔离 CLI 回归，全部通过。CLI 回归含未提交修改、完整和浅克隆，Rust 含禁用缺失 promisor 对象网络传输。
- Svelte 类型检查零错误、零警告；生产构建通过。当前主 JS 为约 513 kB，Vite 发出默认体积提示。没有运行时 CDN 依赖。
- 8 项 Chromium 测试通过。涵盖独立 HTTP 子路径、Server/静态模型一致、亮暗计算颜色、代码空白、注释和多行字符串、数值行内 Diff、两侧符号范围迁移、目录 35 个子节点、输入焦点、窄屏以及既有授权 MDX 交互。
- 实际静态包 `pic-static-site.tar.gz` 的 SHA-256 为 `d5cac0df0daacb9e0783fa5a82491ee552b13cb50ff720c15333f3d17c8d7532`。本地证据包括 `real-pic-source.png`、`real-pic-workspace.png` 和 `workspace-pic-narrow-dark.png`。未部署此静态包。
