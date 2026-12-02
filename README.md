# Claristruct

通过结构获得理解（Clarity through structure）。

Claristruct 是一个阅读优先的仓库浏览器。继承成熟代码编辑器的阅读与导航能力，以结构化知识展示、源码关联和 Git 版本比较增强复杂工程的理解、讨论与审核体验。

## 原则

- **服务人的真实需求**：让人方便理解工程全貌、深入相关实现、定位反馈对象并比较修改效果；AI 自主阅读、搜索和维护仓库，不重复建设它已擅长的能力。
- **持续积累与精炼**：新认识优先修订、合并、抽象、删除旧内容，而非机械追加。当前知识维护当前认识，Git 保存历史；工具、提示词及流程同样持续精炼。不以历史投入、功能数量或检查结果作为保留理由。
- **结构增强而非约束**：仓库目录及原生文件是基础，结构化知识保存有独立价值的设计认识及其关系，按需加入；无需所有文件成为知识对象或满足覆盖要求。知识组织和研究质量由人与 AI 判断。
- **成熟、轻量、流畅**：复用成熟交互和基础设施；只在真实需求上创新。构建时准备阅读所需的静态信息，运行时轻量，交互时连续。以真实使用效果而非代理指标验证设计。
- **确定性与边界**：阅读与构建不依赖模型推理；明确快照、来源及发布范围。不执行未经授权的工程代码，不将工具诊断或测试结果视为研究正确性的证明。

## 入口

- [当前产品设计](PRODUCT.md)
- [Alpha 7 实施交接](HANDOFF.md)
- [仓库阅读器实验 Demo](https://demo.annouimo.com/claristruct/repository/)
- [实践经验](EXPERIENCE.md)（历史经验按当前原则理解）
- [已发布版本](https://github.com/Annouimo/Claristruct/releases)

实际研究案例：[electric-propulsion-lab](https://github.com/Annouimo/electric-propulsion-lab) 的一维 PIC 仿真。先让工具顺手，再回到实际研究。知识工程方法可以继续探索，不把整个研究路线强加给软件。

## 启动与构建

需要 Git、稳定版 Rust 和 Node.js 24。在 Claristruct 源码目录执行：

```sh
npm ci --prefix frontend
npm run build --prefix frontend
cargo build --locked --release --features embedded-ui
```

```sh
target/release/claristruct serve --project /path/to/repo --target HEAD --port 4173
target/release/claristruct build --project /path/to/repo --base BASE_SHA --target TARGET_SHA --scope . --output ./site
python3 -m http.server 4173 --directory ./site
```

本地打开 `http://127.0.0.1:4173/`。省略 `--base` 可阅读单个快照。指定仓库子目录可以收窄阅读或发布范围。发布前请检查静态输出：其文件包含范围内的新旧快照和阅读所需数据。查看[知识协议](KNOWLEDGE-WORKSPACE.md)、[阅读指南](guides/user.md)和[开发与验收](DEVELOPMENT.md)。
