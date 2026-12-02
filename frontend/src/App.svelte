<script lang="ts">
  import { onMount, tick } from 'svelte'
  import RepositoryPane, { type Entry } from './RepositoryPane.svelte'
  import { comparisons, load, loadFile, tree, type CatalogFile, type Comparison, type FilePayload, type Folder, type Side, type View } from './reader'

  let { onhome }: { onhome?: () => void } = $props()
  type Tab = { id:number; entry:Entry; pinned?:Side }
  type Pane = { id:number; active:number; tabs:Tab[] }
  let view = $state.raw<View>()
  let choices = $state<Comparison[]>([])
  let root = $state('./')
  let selectedBase = $state('')
  let side = $state<Side>('target')
  let pendingBase = $state(false)
  let failure = $state('')
  let activity = $state('')
  let focused = $state(1)
  let nextTab = 2
  const panes = $state<Pane[]>([{id:1,active:1,tabs:[{id:1,entry:{kind:'folder',path:''}}]}])
  const expanded = $state<Record<string,boolean>>({'':true})
  let panesElement = $state<HTMLElement>()
  let ratio = $state(50)
  let sidebar = $state(250)
  let explorer = $state(true)
  let query = $state('')
  let searching = $state(false)
  let contentResults = $state<{path:string;line:number;text:string}[]>([])
  let searchGeneration = 0
  const cached = $state<Record<string,FilePayload>>({})
  const requests = new Map<string, Promise<FilePayload>>()
  let comparisonGeneration = 0
  const catalog = $derived(new Map(view?.model.files.map(file => [file.path,file])))
  const workspace = $derived(side === 'base' ? view?.model.baseline_workspace : view?.model.workspace)
  const files = $derived((view?.model.files ?? []).filter(file => side === 'target' ? file.present_after : file.present_before))
  const fileTree = $derived(tree(files))
  const folderMaps = $derived.by(() => {
    function map(node:Folder) {
      const result = new Map<string,Folder>()
      function walk(node:Folder) { result.set(node.path,node); node.folders.forEach(walk) }
      walk(node)
      return result
    }
    const catalog = view?.model.files ?? []
    return {target:map(tree(catalog.filter(file => file.present_after))),base:map(tree(catalog.filter(file => file.present_before)))}
  })
  const current = $derived(panes.find(pane => pane.id === focused)?.tabs.find(tab => tab.id === panes.find(pane => pane.id === focused)?.active)?.entry)
  const pathResults = $derived(query.trim() ? files.filter(file => file.path.toLocaleLowerCase().includes(query.trim().toLocaleLowerCase())).slice(0,50) : [])
  const currentCommit = $derived(side === 'base' ? view?.model.base_commit : view?.model.target_commit)
  const initialBundle = location.pathname.match(/\/comparison-\d+\/$/)?.[0].slice(1,-1) ?? ''
  const bundleRoot = initialBundle ? '../' : './'

  function restore() {
    if (!view) return
    const hash = new URLSearchParams(location.hash.slice(1))
    side = hash.get('side') === 'base' && view.model.base ? 'base' : 'target'
    const legacy = hash.get('object')
    const path = hash.get('path') ?? (legacy === '.' ? '' : legacy) ?? ''
    const kind = hash.get('kind')
    const start = Number(hash.get('line'))
    const end = Number(hash.get('end'))
    open({path,kind:kind === 'file' || kind === 'diff' || kind === 'external' || kind === 'info' ? kind : 'folder',
      reference: hash.get('ref') ?? undefined,
      range: Number.isSafeInteger(start) && start > 0 ? {path,start,end:Number.isSafeInteger(end) && end >= start ? end : start} : undefined},false,focused,false)
  }
  onMount(() => {
    selectedBase = initialBundle
    void Promise.all([load(root),comparisons()]).then(([initial,available]) => {
      view = initial
      choices = available
      restore()
    }).catch(error => failure = String(error))
  })

  function payload(path:string) {
    const file = catalog.get(path)
    return file && cached[root + file.key]
  }
  function ensureFile(path:string) {
    const file = catalog.get(path)
    if (!file || !/^[0-9a-f]{64}$/.test(file.key)) return Promise.resolve(undefined)
    const snapshot = root
    const id = snapshot + file.key
    if (cached[id]) return Promise.resolve(cached[id])
    const current = requests.get(id)
    if (current) return current
    const task = loadFile(snapshot,file.key).then(data => {
      cached[id] = data
      return data
    }).finally(() => requests.delete(id))
    requests.set(id,task)
    return task
  }
  async function contentSearch() {
    const term = query.trim().toLocaleLowerCase()
    const generation = ++searchGeneration
    if (!term) return
    searching = true
    contentResults = []
    let found: typeof contentResults = []
    const candidates = [...files]
    try {
      for (let start = 0; start < candidates.length; start += 8) {
        if (generation !== searchGeneration) return
        const group = await Promise.all(candidates.slice(start,start+8).map(async file => {
          const result = await ensureFile(file.path)
          const text = side === 'base' ? result?.file.before : result?.file.after
          if (!text) return []
          return text.split('\n').flatMap((line,index) => line.toLocaleLowerCase().includes(term)
            ? [{path:file.path,line:index+1,text:line.trim().slice(0,200)}] : []).slice(0,5)
        }))
        if (generation !== searchGeneration) return
        found = [...found,...group.flat()].slice(0,80)
        contentResults = found
        if (found.length >= 80) break
      }
    } catch (error) {
      if (generation === searchGeneration) activity = String(error)
    } finally { if (generation === searchGeneration) searching = false }
  }
  function stopSearch() {
    searchGeneration++
    searching = false
    contentResults = []
  }

  function activate(pane:Pane,tab:Tab,update = true) {
    pane.active = tab.id
    focused = pane.id
    if (update) publishPosition(tab.entry,tab.pinned ?? side)
  }
  function publishPosition(entry:Entry, snapshot = side) {
    const hash = new URLSearchParams({kind:entry.kind,path:entry.path,side:snapshot})
    if (entry.reference) hash.set('ref',entry.reference)
    if (entry.range) { hash.set('line',String(entry.range.start)); hash.set('end',String(entry.range.end)) }
    if ('#' + hash !== location.hash) history.pushState(null,'','#' + hash)
  }
  function open(entry:Entry,other = false,id = focused,update = true,pinned?:Side) {
    if (other && panes.length === 1) panes.push({id:2,active:0,tabs:[]})
    const pane = panes.find(candidate => candidate.id === (other ? id === 1 ? 2 : 1 : id)) ?? panes[0]
    const existing = pane.tabs.find(tab => tab.entry.kind === entry.kind && tab.entry.path === entry.path && tab.pinned === pinned)
    if (existing) {
      if (entry.range || entry.reference) existing.entry = entry
      activate(pane,existing,update)
    } else {
      const tab = {id:nextTab++,entry,pinned}
      pane.tabs.push(tab)
      activate(pane,tab,update)
    }
    let parent = entry.path
    while (parent.includes('/')) {
      parent = parent.slice(0,parent.lastIndexOf('/'))
      expanded[parent] = true
    }
  }
  function close(pane:Pane,id:number) {
    const index = pane.tabs.findIndex(tab => tab.id === id)
    pane.tabs.splice(index,1)
    if (pane.active === id) {
      const next = pane.tabs[Math.max(0,index-1)]
      if (next) activate(pane,next)
      else if (panes.length > 1) {
        panes.splice(panes.indexOf(pane),1)
        const other = panes[0]
        const active = other.tabs.find(tab => tab.id === other.active)
        if (active) activate(other,active)
      } else open({kind:'folder',path:''},false,pane.id)
    }
  }
  function split() {
    if (panes.length === 1) {
      if (current) open({...current},true)
    } else {
      const [first,second] = panes
      const focusedEntry = current
      for (const tab of second.tabs) {
        if (!first.tabs.some(other => other.entry.path === tab.entry.path && other.entry.kind === tab.entry.kind)) first.tabs.push(tab)
      }
      panes.splice(1,1)
      focused = first.id
      if (focusedEntry) open(focusedEntry,false,first.id)
    }
  }
  function toggleSide() {
    if (!view?.model.base) return
    stopSearch()
    side = side === 'target' ? 'base' : 'target'
    if (current) publishPosition(current)
  }
  async function selectBase(path:string) {
    if (!choices.some(choice => choice.path === path)) return
    const nextRoot = bundleRoot + (path ? path + '/' : '')
    const generation = ++comparisonGeneration
    pendingBase = true
    try {
      const next = await load(nextRoot)
      if (generation !== comparisonGeneration) return
      root = nextRoot
      view = next
      selectedBase = path
      if (!next.model.base) side = 'target'
      stopSearch()
      if (current) publishPosition(current)
    } catch (error) {
      if (generation === comparisonGeneration) activity = String(error)
    } finally { if (generation === comparisonGeneration) pendingBase = false }
  }
  async function copy(entry:Entry, current = side) {
    if (!view) return
    const sha = current === 'base' ? view.model.base : view.model.target
    const path = entry.path.startsWith('repo:/') ? entry.path.slice(6) : [view.model.workspace_prefix,entry.path].filter(Boolean).join('/') || '.'
    const value = [view.repository + '@' + sha,path,entry.reference,
      entry.range ? 'L' + entry.range.start + '–L' + entry.range.end : undefined].filter(Boolean).join(' · ')
    try { await navigator.clipboard.writeText(value); activity = '已复制阅读位置' }
    catch { activity = value }
  }
  function resize(event:PointerEvent, kind:'side' | 'split') {
    if (!(event.currentTarget instanceof HTMLElement)) return
    const handle = event.currentTarget
    handle.setPointerCapture(event.pointerId)
    const left = panesElement?.getBoundingClientRect().left ?? 0
    const width = panesElement?.clientWidth ?? 1
    const move = (move:PointerEvent) => {
      if (kind === 'side') sidebar = Math.max(168,Math.min(430,move.clientX))
      else ratio = Math.max(24,Math.min(76,100*(move.clientX-left)/width))
    }
    const finish = () => {
      handle.removeEventListener('pointermove',move)
      handle.removeEventListener('lostpointercapture',finish)
    }
    handle.addEventListener('pointermove',move)
    handle.addEventListener('lostpointercapture',finish)
  }
  function keys(event:KeyboardEvent) {
    if ((event.metaKey || event.ctrlKey) && ['p','k'].includes(event.key.toLowerCase())) {
      event.preventDefault()
      explorer = true
      void tick().then(() => document.getElementById('repository-search')?.focus())
    }
  }
  const label = (entry:Entry) => entry.kind === 'info' ? '工作区' :
    entry.kind === 'external' ? workspace?.schema?.external[entry.path]?.title ?? entry.path :
    entry.kind === 'folder' ? workspace?.objects[entry.path || '.']?.title ?? (entry.path.split('/').at(-1) || view?.model.title || '仓库') :
    (entry.kind === 'diff' ? '差异 · ' : '') + (entry.path.split('/').at(-1) || entry.path)
  const changed = (file:CatalogFile) => view?.model.base && file.changed
</script>

<svelte:window onpopstate={restore} onhashchange={restore} onkeydown={keys}/>
{#if failure}<p role="alert" class="message error">{failure}</p>
{:else if !view}<p role="status" class="message">正在读取仓库目录…</p>
{:else}
  <header class="repository-header">
    {#if onhome}<button onclick={onhome}>首页</button>{/if}
    <button class="repository-identity" onclick={() => open({kind:'info',path:''})}>{view.model.title}</button>
    <span class="bar-spacer"></span>
    <button aria-pressed={explorer} onclick={() => explorer = !explorer}>目录</button>
    {#if choices.length > 1}
      <select aria-label="比较基准" value={selectedBase} onchange={event => selectBase(event.currentTarget.value)}>
        {#each choices as choice}<option value={choice.path}>{choice.commit?.title ?? '空基准'}</option>{/each}
      </select>
    {/if}
    {#if view.model.base}
      <button onclick={toggleSide}>{side === 'base' ? '返回目标' : '查看基准'}</button>
      {#if current && ['file','diff'].includes(current.kind)}<button onclick={() => open({kind:'diff',path:current?.path ?? ''})}>比较</button>
      {:else if current?.kind === 'folder'}<button onclick={() => {
        if (current) open({...current},true,focused,true,side === 'target' ? 'base' : 'target')
      }}>并排阅读</button>{/if}
    {/if}
    <button aria-pressed={panes.length > 1} onclick={split}>分栏</button>
  </header>
  <div class="repository-layout" style:--sidebar={sidebar+'px'}>
    {#if explorer}
      <aside class="repository-sidebar">
        <div class="repository-search">
          <input id="repository-search" aria-label="查找路径" placeholder="查找路径" bind:value={query} oninput={stopSearch} />
          {#if query.trim()}<button onclick={contentSearch} disabled={searching}>{searching ? '搜索中' : '搜索内容'}</button>{/if}
        </div>
        {#if query.trim()}
          <nav aria-label="搜索结果">
            {#each pathResults as file (file.path)}<button class="tree-hit" onclick={() => open({kind:'file',path:file.path})}>{file.path}</button>{/each}
            {#each contentResults as hit}<button class="tree-hit" onclick={() => open({kind:'file',path:hit.path,range:{path:hit.path,start:hit.line,end:hit.line}})}>{hit.path}:{hit.line}<small>{hit.text}</small></button>{/each}
            {#if !pathResults.length && !contentResults.length && !searching}<p>没有匹配路径。</p>{/if}
          </nav>
        {:else}<nav aria-label="仓库文件树">{@render directory(fileTree,0)}</nav>{/if}
      </aside>
      <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
      <div class="repository-divider" role="separator" aria-label="调整目录宽度" aria-orientation="vertical" aria-valuenow={sidebar} tabindex="0"
        onpointerdown={event => resize(event,'side')} onkeydown={event => {
          if (event.key === 'ArrowLeft' || event.key === 'ArrowRight') { event.preventDefault(); sidebar = Math.max(168,Math.min(430,sidebar+(event.key === 'ArrowLeft' ? -16 : 16))) }
        }}></div>
    {/if}
    <main class="repository-panes" bind:this={panesElement}>
      {#each panes as pane, index (pane.id)}
        {#if index}
          <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
      <div class="repository-divider" role="separator" aria-label="调整分栏宽度" aria-orientation="vertical" aria-valuenow={ratio} tabindex="0"
            onpointerdown={event => resize(event,'split')} onkeydown={event => {
              if (event.key === 'ArrowLeft' || event.key === 'ArrowRight') { event.preventDefault(); ratio = Math.max(24,Math.min(76,ratio+(event.key === 'ArrowLeft' ? -5 : 5))) }
            }}></div>
        {/if}
        <section class="repository-pane" aria-label={'阅读栏 ' + (index + 1)} style:flex-grow={panes.length === 1 ? 100 : index === 0 ? ratio : 100-ratio}>
          <div class="repository-tabs" aria-label="阅读标签">
            {#each pane.tabs as tab (tab.id)}
              <div class="repository-tab" class:active={pane.active === tab.id}>
                <button aria-pressed={pane.active === tab.id} title={tab.entry.path} onclick={() => activate(pane,tab)}>{label(tab.entry)}{tab.pinned === 'base' ? ' · 基准' : tab.pinned === 'target' ? ' · 目标' : ''}</button>
                <button aria-label={'关闭 ' + label(tab.entry)} onclick={() => close(pane,tab.id)}>×</button>
              </div>
            {/each}
          </div>
          <div class="repository-tab-stack">
            {#each pane.tabs as tab (tab.id)}
              <div class="repository-tab-page" hidden={pane.active !== tab.id} onfocusin={() => focused=pane.id}>
                <RepositoryPane entry={tab.entry} {view} side={tab.pinned ?? side} {root} folders={folderMaps[tab.pinned ?? side]} {payload} {ensureFile}
                  open={(entry,other) => open(entry,other,pane.id,true,tab.pinned)} copy={entry => copy(entry,tab.pinned ?? side)} active={pane.active === tab.id}/>
              </div>
            {/each}
          </div>
        </section>
      {/each}
    </main>
  </div>
  <footer class="repository-status">
    <span>{side === 'base' ? '基准' : '目标'} · {currentCommit?.title ?? view.model.title} · {currentCommit?.id.slice(0,8) ?? ''}</span>
    <span role="status">{pendingBase ? '正在读取比较基准…' : activity}</span>
  </footer>
{/if}

{#snippet directory(node:Folder, depth:number)}
  <div class="repository-row" style:--depth={depth}>
    <button class="repository-toggle" aria-expanded={!!expanded[node.path]} aria-label={(expanded[node.path] ? '折叠 ' : '展开 ') + (node.path || '仓库')}
      onclick={() => expanded[node.path]=!expanded[node.path]}>{expanded[node.path] ? '▾' : '▸'}</button>
    <button class="repository-tree-name" class:current={current?.kind === 'folder' && current.path === node.path} title={node.path || '.'}
      onclick={() => open({kind:'folder',path:node.path})}>{workspace?.objects[node.path || '.']?.title ?? (node.name || view?.model.title)}</button>
  </div>
  {#if expanded[node.path]}
    {#each node.folders as child (child.path)}{@render directory(child,depth+1)}{/each}
    {#each node.files as file (file.path)}
      <div class="repository-row file-row" style:--depth={depth+1}>
        <button class="repository-tree-name" class:current={current?.kind === 'file' && current.path === file.path}
          title={file.path} onclick={() => open({kind:'file',path:file.path})}>{file.path.split('/').at(-1)}</button>
        {#if changed(file)}<button class="change-dot-button" aria-label={'比较 ' + file.path} onclick={() => open({kind:'diff',path:file.path})}>•</button>{/if}
      </div>
    {/each}
  {/if}
{/snippet}
