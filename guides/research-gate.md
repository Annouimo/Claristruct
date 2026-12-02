> **Alpha 7 说明：** 此门禁方案已退出 Claristruct 的产品方向，仅作为 Alpha 6 历史参考，不要求新版本保留。真实项目的既有 CI 不由本轮擅自修改。见 [HANDOFF.md](../HANDOFF.md)。

# 研究候选校验

使用受信发布版本的 Claristruct 和已核验的 SHA-256。把检查脚本、下载版本、校验和及授权策略保存在候选无法修改的工作流中。准备 Git 仓库后，对最终拟接受的完整提交执行：

```sh
sh /path/to/trusted/verify-research-candidate.sh /path/to/verified/claristruct \
  /path/to/repository/projects/1d-pic "$TRUSTED_BASE_SHA" "$CANDIDATE_SHA"
```

两参数需为完整 Git 提交 SHA。退出 1 拒绝错误、输入失败及未授权的策略文件变化。退出 2 拒绝必要的分析未知。普通候选可缩减现有暂缓列表或删除整份列表，仍需通过覆盖检查。新增或扩大暂缓须先取得研究者授权。获研究者批准的策略更新应先在受保护流程中单独确认，才可作为新的信任基准。避免让普通写入身份绕过必需检查。

## GitHub 接入

采用受信检查器或组织要求的独立工作流。对 API 写入、网页 PR 和合入队列使用同一检查，必须绑定最终合入候选 SHA。检查身份只允许写检查结果，候选内容只作为 Git 数据读入，不能运行其脚本、工作流或 MDX。若用 `pull_request_target` 调度，事件默认运行在基准分支，需通过受信 GitHub App 把检查结果明确发布到候选 SHA。不要将基准分支上的绿灯当作候选检查。将受信应用的检查设为保护规则中的 required check，禁止研究代理直接推送或绕过。策略更新另用受信研究者权限审批。

静态诊断产物可以公开到已审查的测试范围。生产预览应在同一固定候选审核成功后才构建及发布。这里提供了本地验证入口，PIC 生产保护规则、检查应用及 Cloudflare 发布门禁尚未启用。
