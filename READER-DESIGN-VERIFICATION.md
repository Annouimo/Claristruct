# 阅读器设计完善与验收

基线为 Alpha 6 和设计提交 `b485360`。实施保留设计分支的侧栏、正文布置、标题、低饱和变化色和紧凑菜单，工程修改落在现有组件。

- 源码与 Markdown 用有界的字符差异生成多个局部高亮。保持相同 Markdown 块的原样。无法可靠配对的结构、公式、表格或链接按块标记，原文件及两侧版本可核对。
- 同组版本切换使用现有 Rust 比较事实映射对象内阅读位置。跨基准把位置转换成固定目标的锚点，再映射到新基准。找不到可靠对应时保持对象并尝试原滚动偏移。浏览器前进后退恢复当前会话中的位置。变更快捷键先经过当前对象内的具体变化，再进入其他索引项。
- 修正窄屏依赖、工作区菜单关闭与键盘焦点。共用现有弹窗和源码视图。

## 真实 PIC 与预算

验证基准 `da36773ab17a6a30f86d240364022fb5339296a3`、目标 `730d667bd9524b17d27252811c0f79129f05f7ac`，另包基准 `bd0d3b8`。独立核对旧回归 `82ce4883 → bd0d3b8`，前五条原设计无误标，第六条仍显示新增。

Chromium 1440×900 下，正文滚动区 854 px，排版区域宽 1120 px，所测段落宽约 807 px。将估算正文宽度调至 94 个等效字符，并保留固定间距和排版余量。690 px 检查门槛保持。下表记录校准后实际值。

| 对象 | 实测 CSS px | 估算 px |
| --- | ---: | ---: |
| 研究总览 | 302 | 363 |
| 粒子 | 144 | 157 |
| 状态表示 | 482 | 520 |
| 现有状态初始化 | 583 | 601 |
| 旧回归的粒子长页 | 891 | 1061 |

额外核对了 390×844 暗色窄屏，并保留截图。未运行 Safari 或 WebKit，本机使用 Linux Chromium。大规模复杂结构仍按块提示，报告并保留原文入口。Vite 有默认的主包尺寸提示，产物离线阅读。

```sh
npm --prefix frontend run check
npm --prefix frontend run build
cargo test --locked --release --features embedded-ui
cargo build --locked --release --features embedded-ui
python3 scripts/test-committed-snapshots.py target/release/claristruct
python3 scripts/test-maintenance-gate.py target/release/claristruct
target/release/claristruct build --project /path/to/PIC/projects/1d-pic \
  --base da36773 --target 730d667 --compare-base bd0d3b8 --scope . --output /tmp/pic-reader
```

浏览器命令复用历次 PIC、原则与 MDX 夹具。新增 `PIC_LATEST_FIXTURE` 指向带 project、base、target 的 JSON。未修改 PIC 知识或物理代码，未接入部署。

最终版本通过 18 项 Rust 测试、12 项 Chromium 测试、Svelte 检查、生产构建、两项 CLI 回归。真实 PIC 迁移目标 `730d667` 的 `check` 返回 0，保留 1 项有效暂缓。
