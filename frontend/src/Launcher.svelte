<script lang="ts">
  type Home = { token: string; project: string | null; recent: string[]; warning: string | null; picker: boolean }
  type Check = { item: string; level: string; detail: string; remedy: string }
  type Plan = { state: string; changes: { file: string; before: string | null; after: string }[]; approval: string }
  let { state: home, onupdate, onread }: { state: Home; onupdate: (state: Home) => void; onread: () => void } = $props()
  let path = $state('')
  let busy = $state(false)
  let issue = $state('')
  let status = $state('')
  let report = $state<Check[]>()
  let preview = $state<Plan>()
  let operation = $state('init')
  let agent = $state(false)
  let previewAgent = $state(false)
  let guide = $state('')
  let closed = $state(false)

  async function request<T>(action: Record<string, unknown>, apply: (result: T) => void) {
    if (busy) return
    busy = true
    issue = ''
    status = ''
    try {
      const response = await fetch('./api/launcher/' + home.token, {
        method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(action),
      })
      if (!response.ok) throw new Error(await response.text())
      apply(await response.json())
    } catch (error) { issue = (error as Error).message }
    finally { busy = false }
  }
  function select(value: string) {
    void request<Home>({ action: 'select', path: value }, home => {
      onupdate(home)
      preview = undefined
      if (!home.warning) onread()
    })
  }
  function plan(value: string) {
    preview = undefined
    operation = value
    previewAgent = agent
    void request<Plan>({ action: 'plan', operation: value, agent: previewAgent }, result => { preview = result })
  }
  async function copy() {
    if (!report) return
    try { await navigator.clipboard.writeText(JSON.stringify(report, null, 2)); status = '已复制诊断报告' }
    catch { issue = '剪贴板不可用，请下载报告。' }
  }
  function download() {
    const url = URL.createObjectURL(new Blob([JSON.stringify(report,null,2)], { type: 'application/json' }))
    const link = document.createElement('a')
    link.href = url
    link.download = 'claristruct-doctor.json'
    link.click()
    setTimeout(() => URL.revokeObjectURL(url),1000)
  }
</script>

<main class="launcher">
  <header class="launch-head"><h1>Claristruct</h1>
    {#if !closed}<button disabled={busy} onclick={() => {
      if (window.confirm('退出 Claristruct 本地服务？')) void request({ action: 'exit' }, () => { closed = true })
    }}>退出服务</button>{/if}
  </header>
  {#if closed}<p role="status">服务已退出，可关闭此页。</p>
  {:else}
    {#if issue}<p role="alert" class="failure">{issue}</p>{/if}
    {#if home.warning}<p class="failure">{home.warning}</p>{/if}
    {#if status || busy}<p role="status">{busy ? '处理中…' : status}</p>{/if}
    <form class="repo-form" onsubmit={event => { event.preventDefault(); select(path.trim()) }}>
      <label for="repo">仓库路径</label>
      <input id="repo" bind:value={path} placeholder="输入绝对路径">
      <button disabled={busy || !path.trim()}>打开仓库</button>
      {#if home.picker}<button type="button" disabled={busy} onclick={() => request<{path:string|null}>({action:'pick'}, value => { if (value.path) path=value.path })}>选择目录</button>{/if}
    </form>
    {#if home.project}
      <section><h2>当前工程</h2><p><code>{home.project}</code></p>
        <button onclick={onread}>返回阅读</button>
        <label><input type="checkbox" bind:checked={agent}> 初始化时接入 AI 工作流</label>
        <button disabled={busy} onclick={() => plan('init')}>初始化预览</button>
        <button disabled={busy} onclick={() => plan('status')}>接入状态</button>
        <button disabled={busy} onclick={() => plan('update')}>更新接入</button>
        <button disabled={busy} onclick={() => plan('remove')}>解除接入</button>
        {#if preview}
          <p>AI 接入状态 <code>{preview.state}</code></p>
          {#each preview.changes as change (change.file)}
            <details open><summary>{change.file}</summary><pre>{change.after}</pre></details>
          {/each}
          {#if preview.changes.length}
            <button disabled={busy} onclick={() => request({action:'apply',operation,agent:previewAgent,approval:preview!.approval}, () => { preview=undefined; status='已应用预览中的文件变更' })}>确认写入预览</button>
          {/if}
        {/if}
      </section>
    {/if}
    {#if home.recent.length}
      <section><h2>最近打开</h2><ul>{#each home.recent as recent (recent)}
        <li><button disabled={busy} onclick={() => select(recent)}>{recent}</button>
        <button disabled={busy} onclick={() => request<Home>({action:'forget',path:recent},onupdate)}>移除记录</button></li>
      {/each}</ul></section>
    {/if}
    <section><h2>环境与帮助</h2>
      <button disabled={busy} onclick={() => request<Check[]>({action:'doctor',project:!!home.project}, value => report=value)}>运行诊断</button>
      <button disabled={busy} onclick={() => request<{text:string}>({action:'guide',agent:false}, value => guide=value.text)}>用户指南</button>
      <button disabled={busy} onclick={() => request<{text:string}>({action:'guide',agent:true}, value => guide=value.text)}>AI 指南</button>
      {#if report}
        <ul>{#each report as check}<li><b>{check.item}</b> · {check.level} · {check.detail} {check.remedy}</li>{/each}</ul>
        <button onclick={copy}>复制脱敏报告</button>
        <button onclick={download}>下载报告</button>
      {/if}
      {#if guide}<pre>{guide}</pre>{/if}
    </section>
  {/if}
</main>

<style>
  .launcher { max-width: 58rem; width:100%; margin:0 auto; padding:2rem 1.25rem 4rem; }
  .launch-head { display:flex; justify-content:space-between; align-items:center; border-bottom:1px solid #dce2e7; }
  .repo-form { display:flex; gap:.5rem; flex-wrap:wrap; align-items:center; margin-top:1.25rem; }
  .repo-form input { flex:1; min-width:10rem; padding:.45rem; }
  section { margin-top:1.4rem; }
  li { overflow-wrap:anywhere; margin:.35rem 0; }
  pre { white-space:pre-wrap; overflow-wrap:anywhere; font-size:.85rem; }
</style>
