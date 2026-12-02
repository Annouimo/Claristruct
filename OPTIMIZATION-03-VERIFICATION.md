# 覆盖规则和暂缓修复验收

基线 v0.2.0-alpha.5 / `77bbbcda80aa361b0b4c9f79adf90b50fb85210d`。实施分支 `dev/coverage-maintenance`。冻结交接 `17dc9d0df2eccdb86746504d280a73a03b5035fa`。

有效暂缓继续分析并报告未覆盖行。完整覆盖的文件会要求清理对应条目。保留坏引用、未确定依赖和语法未知。精确 SHA 门禁比较同一配置路径的有效路径集合，允许缩减，也允许删除整个清单。其他受信策略继续按 Git 路径、模式和对象标识保护。Python 规则集中在 `src/analysis/python_rules.rs`。无装饰器、类型参数、显式基类及元类的普通类声明外壳无需独立知识关联；同行语句和类体仍按原规则检查。

## 实际验证

- Linux x86_64，Git 2.56.1。Svelte 检查、生产构建、18 项 Rust 测试、提交快照和维护门禁 CLI 回归均通过。Rust 反例包括同行代码、装饰器、类继承和类别参数、默认参数及 f-string。CLI 验证了初始及部分暂缓、过早删除、失效清理、全删、替换、重复、符号链接、坏引用、语法未知和磁盘/提交一致性。
- 下载的 Alpha 5 对 PIC 拟合并目标 `4825d6863a1ea3d76ce2370e9028ae012b69bfc8` 返回 1，正好复现交接的两项错误。Alpha 6 在同一提交和候选 head `a4a488a0636300344e22f91a51e4c62ca80aa5d6` 均返回 0、9 项有效暂缓、无分析未知。六个文件的剩余 Python 覆盖缺口仍作为警告显示。
- 以 PIC 旧研究基准 `bd0d3b8196c306d174bca1d6a8a6e7318e2420b9` 运行同一拟合并目标的 `--gate-base`，如预期拒绝候选策略变更。未修改 PIC、保护规则或 Cloudflare。未重新运行浏览器套件和其他系统，本次没有 UI 改动。

```sh
npm --prefix frontend run check
npm --prefix frontend run build
cargo test --locked --release --features embedded-ui
cargo build --locked --release --features embedded-ui
python3 scripts/test-committed-snapshots.py target/release/claristruct
python3 scripts/test-maintenance-gate.py target/release/claristruct
target/release/claristruct check --project /path/to/PIC/projects/1d-pic \
  --target 4825d6863a1ea3d76ce2370e9028ae012b69bfc8
```
