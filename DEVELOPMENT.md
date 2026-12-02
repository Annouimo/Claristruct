# 开发与验收

当前仓库阅读器以 [HANDOFF.md](HANDOFF.md) 和 [PRODUCT.md](PRODUCT.md) 为准。旧版覆盖、门禁、必填、阅读高度、defer、AI 自查及 AGENTS 自动管理均已退出。使用旧选项的外部 CI 升级时需迁移到仓库原生验证；薄层 `check` 只报告描述的解析和引用错误。

## 本地开发

```sh
npm ci --prefix frontend
npm run check --prefix frontend
npm run build --prefix frontend
cargo test --locked --release --features embedded-ui
cargo build --locked --release --features embedded-ui
python3 scripts/test-committed-snapshots.py target/release/claristruct
```

`read`、`check`、`serve` 和 `build` 从 Git 读取固定提交，默认目标是 HEAD。普通 Git 仓库可以直接打开。传 `--base empty` 比较空树。额外基准通过重复的 `--compare-base` 显式打包。文件正文和原始差异以各自的 JSON 文件按需访问。

## 真实 PIC 快照

在独立的 PIC 副本中准备两个提交后运行：

```sh
BIN="$PWD/target/release/claristruct"
PIC=/path/to/electric-propulsion-lab/projects/1d-pic
"$BIN" serve --project "$PIC" --base da36773ab17a6a30f86d240364022fb5339296a3 --target 730d667bd9524b17d27252811c0f79129f05f7ac
"$BIN" build --project "$PIC" --base da36773 --target 730d667 --scope . --output /tmp/pic-reader
printf '{"project":"%s","base":"da36773","target":"730d667"}\n' "$PIC" > /tmp/pic-reader.json
CLARISTRUCT_BIN="$BIN" CHROMIUM=/usr/bin/chromium PIC_LATEST_FIXTURE=/tmp/pic-reader.json npm --prefix frontend run test:e2e
```

可通过 `PIC_REVIEW_FIXTURE` 指向 `82ce4883` 到 `bd0d3b8` 的相同 JSON 结构，包含五条设计记录无变化的回归。使用 `CLARISTRUCT_EVIDENCE` 设置截图目录。

## 可选交互与发布

```sh
npm ci --prefix mdx-builder
"$BIN" mdx --project "$PIC" --target HEAD --builder ./mdx-builder --allow-build
"$BIN" build --project "$PIC" --target HEAD --scope . --include-mdx --output /tmp/pic-interactive
python3 -m http.server 4175 --bind 127.0.0.1 --directory /tmp/pic-interactive
```

MDX 预构建使用临时提交快照，以本机用户权限执行获准的工程代码。需要先审查目标内容。静态页通过无同源权限的 iframe 按需运行明确包含的交互。MDX 子路径测试读取 `PIC_WORKSPACE_FIXTURE` 和 `WORKSPACE_STATIC_SITE`。

Alpha 标签仅构建 Linux x86_64 musl。工作流对照 Cargo 和标签版本，发布二进制、压缩包和 SHA256SUMS。只为本地预览时可使用 [README 的构建命令](README.md)。
