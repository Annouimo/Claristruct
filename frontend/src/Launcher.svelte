<script lang="ts">
  import { onMount } from 'svelte'
  type Home = { token: string; recent: string[]; picker: boolean }
  type Reference = { id: string; subject: string; names: string }
  let home = $state<Home>()
  let path = $state('')
  let target = $state('HEAD')
  let bases = $state('')
  let refs = $state<Reference[]>([])
  let busy = $state(false)
  let issue = $state('')
  onMount(() => {
    void fetch('./api/launcher.json').then(response => {
      if (!response.ok) throw new Error('无法打开本地首页')
      return response.json()
    }).then(result => home = result).catch(error => issue = String(error))
  })
  async function request<T>(action: Record<string, unknown>, accept: (result: T) => void) {
    if (!home || busy) return
    busy = true
    issue = ''
    try {
      const response = await fetch('./api/launcher/' + home.token, {
        method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(action),
      })
      if (!response.ok) throw new Error(await response.text())
      accept(await response.json())
    } catch (error) { issue = String(error) }
    finally { busy = false }
  }
  function references() {
    if (path.trim()) void request<Reference[]>({ action:'references', path:path.trim() }, result => refs = result)
  }
</script>

<main class="launcher">
  <header class="launch-head"><h1>Claristruct</h1></header>
  {#if issue}<p role="alert" class="failure">{issue}</p>{/if}
  <form class="repo-form" onsubmit={event => {
    event.preventDefault()
    void request<{url:string}>({action:'build', path:path.trim(), target:target.trim() || 'HEAD',
      bases:bases.split(/[\n,]/).map(value => value.trim()).filter(Boolean)}, result => location.assign(result.url))
  }}>
    <label for="repo">工作区路径</label>
    <input id="repo" bind:value={path} required oninput={() => refs = []} />
    {#if home?.picker}<button type="button" onclick={() => request<{path:string|null}>({action:'pick'}, result => { if (result.path) path = result.path })}>选择目录</button>{/if}
    <label for="target">目标版本</label>
    <input id="target" bind:value={target} list="refs" required />
    <label for="bases">比较基准（以逗号分隔）</label>
    <input id="bases" bind:value={bases} list="refs" placeholder="留空时与空树比较" />
    <datalist id="refs">
      <option value="HEAD"></option><option value="empty"></option>
      {#each refs as ref}<option value={ref.id}>{ref.subject} {ref.names}</option>{/each}
    </datalist>
    <button type="button" disabled={!home || busy || !path.trim()} onclick={references}>查询提交</button>
    <button class="accent" disabled={!home || busy || !path.trim()}>{busy ? '处理中…' : '构建并阅读'}</button>
  </form>
  {#if home?.recent.length}
    <section><h2>最近工作区</h2>
      {#each home.recent as recent}<p><button onclick={() => { path = recent; references() }}>{recent}</button></p>{/each}
    </section>
  {/if}
</main>
