# Codex 交接：仅提交快照与 Git 兼容性

## 背景和目标

PIC 的 Workers Builds 已正常接收 GitHub push、克隆仓库、下载并校验 v0.2.0-alpha.1。实际构建 1bd75dcf-8a89-4d03-ae2b-2ea2c5a5f02f（PIC 48028c9）在 check/build 时失败：git rev-parse failed: unknown option: --no-lazy-fetch。实际 Git 版本未记录，不应假定为某一具体版本。该参数从 Git 2.45 引入。Ubuntu 22.04 的系统 Git 基线为 2.34.1，Debian 12 为 2.39 系列，Ubuntu 24.04 为 2.43 系列。应优先兼容这些常见环境，不要求云构建自行升级 Git。

研究者已决定删除动态工作区快照：Git commit 是唯一知识版本来源，不继续支持未提交修改的读取、比较、验证或构建。不保留旧模式开关。本任务以 release/v0.2.0-alpha.1 的 a3a9706c70e748dc15a4c72837b921cfb6e53831 为基线，独立 dev/committed-snapshots 分支，不修改 main，不扩大知识协议与 UI 功能。

## 一、统一提交快照

- 所有 read/check/serve/build/mdx 及启动器、阅读器的目标默认 HEAD；指定提交或可解析为提交的 Git ref 仍支持。入口处解析到实际 SHA，一次操作固定快照。empty 仅可作比较基准；保留两提交比较与既有基准规则，默认无须引入新设置。
- 删除 --worktree、--target worktree 的旧模式及其磁盘有效内容模型、分支路径、缓存标识和相关 UI/测试；拒绝旧模式并给出简短迁移提示（先提交，再读取），不要默默读取 HEAD 来冒充用户指定的 worktree。打开或重新加载时可显式重新解析 HEAD，不做实时文件监听/自动同步。
- 内容、schema、归属、文件覆盖、引用、依赖、源码、交互构建输入均来自所选提交树，不能通过磁盘读取未提交的 claristruct.toml、.claristructignore、正文、代码、构建配置或未跟踪文件污染结果。工作目录仅用于定位仓库与所选工作区路径；检查历史工作区定位是否受当前磁盘存在性影响。允许现有 CLI 显式授权的外部构建工具/依赖环境，但不得误当作知识快照。
- 首选删除旧工作区实现而非并存两套架构。检查 src/main.rs（Input、目标解析、启动器、命令默认值、输出）、src/project.rs、src/git.rs、src/mdx.rs、src/reader.rs、frontend、guides、DEVELOPMENT.md、WORKSPACE-MIGRATION.md、测试及脚本中所有 worktree 语义。静态输出和本地阅读保持一致；未提交的新文件、修改、删除、暂存内容都不改变所选提交的展示与诊断。保留已有 Git 版本比较、原始历史变更回退、人工审核边界与文件覆盖严格性。

## 二、降低 Git 版本要求

- src/git.rs 的统一 git() 无条件传 --no-lazy-fetch，src/setup.rs 的 doctor 也依赖该参数。移除对新全局参数的硬依赖；保留 --no-replace-objects、--literal-pathspecs、禁用 fsmonitor、隔离仓库定位环境等原有保障，核查所有 Git 调用实际选项的最低版本。
- 简化支持范围：只读本地已有完整对象；不负责联网 fetch、补全 partial clone 或缺失历史，不增加自动下载机制。浅克隆只要选定提交及所需对象完整即可；缺少比较基准则明确报错，提示由用户自行 fetch。区分 shallow clone（历史截断）和 partial clone（对象可缺失）。
- 不把仅提交快照误认为已经禁止 lazy fetch。旧 Git 可在读取已提交树中的缺失 promisor 对象时自动联网。采用最小可靠保障：对读取子进程禁用所有 Git 传输协议（例如显式设置空 GIT_ALLOW_PROTOCOL 并实测），或在可靠识别后拒绝不支持的 partial clone。若仅拒绝 partial clone，必须考虑 promisor 配置和 pack 标识，不能以不可靠的配置检查宣称绝不联网。对缺失对象 fail closed，不自动重试允许网络。无需复杂的功能探测与版本分支。选择一种简单有效的实现并说明理由。
- doctor 使用普通 git --version 和必要能力/最低版本校验，给出清晰提示。目标最低支持 Git 2.34 系列（Ubuntu 22.04），必须通过真实测试才能宣布；如果其他不可替换的操作要求更高版本，报告实际原因与已验证的最低版本，不虚报支持。更新所有文档与安装提示。

## 三、验收

1. 在真实 Git 2.34.x、2.39.x、2.43.x 与至少一个 >=2.45 的版本上运行 Rust 测试及 CLI check/build/read 代表用例；版本矩阵可用发行版容器或已有 Git 二进制，记录精确版本与平台。无法获得某版本则如实标记未验证，不用模拟代替实际验收。
2. 在一个提交后改正文、schema、代码，暂存部分修改，新增未跟踪对象及删除已跟踪文件；默认 HEAD 和显式 SHA 的阅读、检查及静态输出不受影响（可忽略非语义构建时间等元数据）。新 commit 后按新 SHA 正确变化；同一对提交的 diff 一致。旧 worktree 参数清晰失败。
3. 完整克隆、拥有所需对象的 shallow clone、缺失基准、含缺失 promisor blob 的 partial clone 分别验证；使用可观测的本地测试远端或传输探针证明读取阶段不尝试获取缺失对象，不执行项目代码。保留替换对象、路径、外部 diff 等已有测试；验证历史对象独立解析和不完整知识可阅读规则。
4. 使用真实 PIC 当前开发分支的已提交快照复现 Cloudflare 失败路径，先在 Git 2.43.x 环境运行 check/build，检查结果非零不必等于静态构建失败；不修改 PIC 核心代码，不伪造关联。验证静态页面及 base/target 元数据。Cloudflare 实际 Git 版本仍需在下一次构建日志打印确认。
5. 更新 CLI、指南、安装/doctor 及版本说明，移除旧行为文档，注明本次兼容范围。保留既有发行工作流，测试完成后准备 v0.2.0-alpha.2（Cargo.toml 与 Cargo.lock 同步）。未经额外确认不要合并 main；报告发行 tag/资产实际状态，不能将准备发行说成已发布。发行成功后 PIC 只需调整 preview.toml 的固定版本，随后通过现有自动构建验收，不应安装新版 Git 作为长期 workaround。

## 参考资料

- Git 2.45 release notes: https://github.com/git/git/blob/v2.45.0/Documentation/RelNotes/2.45.0.txt
- Git 环境变量与协议限制: https://git-scm.com/docs/git/2.34.0
- Partial clone: https://git-scm.com/docs/partial-clone
- Cloudflare 构建环境: https://developers.cloudflare.com/workers/ci-cd/builds/build-image/

交付时说明删除的旧机制、最低已验证 Git 版本、离线保证及局限、测试结果、PIC 复现结果和是否需要额外部署调整。优先缩减复杂度，不借此机会扩展产品。
