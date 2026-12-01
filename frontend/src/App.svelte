<script lang="ts">
  import { highlightedRows } from './highlight'
  import { onMount, tick } from 'svelte'
  import { contains, load, referencePath, render, rows, submit, tree } from './review'
  import type { Action, File, Focus, Folder, Obligation, Range, View } from './review'

  let { onhome }: { onhome?: () => void } = $props()
  let view = $state<View>()
  let active = $state(0)
  let manual = $state<Range>()
  let extras = $state<Range[]>([])
  let expandedLists = $state<string[]>([])
  let follow = $state(true)
  let motion = $state(true)
  let busy = $state(false)
  let issue = $state('')
  let targetRef = $state('')
  let showWork = $state(false)
  let viewport = $state<HTMLElement>()
  let content = $state<HTMLElement>()
  let reader = $state<HTMLElement>()
  let overflow = $state(false)
  let timer: ReturnType<typeof setTimeout>
  let followAfter = 0

  const model = $derived(view?.model)
  const focuses = $derived(model?.foci ?? [])
  const selected = $derived(focuses[active])
  const accepted = $derived(new Set(view?.accepted ?? []))
  const obligations = $derived(new Map(model?.obligations.map(item => [item.id, item]) ?? []))
  const pending = $derived(view?.static_site ? [] : (model?.obligations.filter(item => !accepted.has(item.id)) ?? []))
  const root = $derived(tree(model?.files ?? []))
  const ranges = $derived([...(manual ? [manual] : selected?.ranges ?? []), ...extras])
  const selectedObligations = $derived(manual ? [] : (selected?.obligations.map(id => obligations.get(id)).filter(item => item !== undefined) ?? []))
  const activeFiles = $derived(new Set([...ranges.map(range => range.path), ...selectedObligations.map(item => item.path)]))
  const byPath = $derived.by(() => {
    const result = new Map<string, Obligation[]>()
    for (const item of model?.obligations ?? []) {
      const entries = result.get(item.path) ?? []
      entries.push(item)
      result.set(item.path, entries)
    }
    return result
  })
  const currentIssues = $derived(model?.diagnostics.filter(item => item.focus === active) ?? [])
  const work = $derived(model?.work_record)
  const integrity = $derived(model?.diagnostics.some(item => item.level === 'error'))
  const workMissing = $derived(!work || !work.check || !work.self_check)
  const selectedCount = $derived(selectedObligations.filter(item => !accepted.has(item.id)).length)

  onMount(() => {
    load().then(result => {
      view = result
      active = result.model.foci.find(focus => focus.ranges.length)?.id ?? result.model.foci[0]?.id ?? 0
    }).catch(error => issue = error.message)
    return () => clearTimeout(timer)
  })

  $effect(() => {
    const area = viewport
    const stack = content
    if (!area || !stack) return
    const observer = new ResizeObserver(() => overflow = stack.scrollHeight > area.clientHeight + 1)
    observer.observe(area)
    observer.observe(stack)
    return () => observer.disconnect()
  })

  function choose(focus: Focus, scroll = false) {
    clearTimeout(timer)
    followAfter = Date.now() + 350
    active = focus.id
    manual = undefined
    extras = []
    expandedLists = []
    if (viewport) viewport.scrollTop = 0
    if (scroll) {
      followAfter = Date.now() + 900
      document.getElementById('focus-' + focus.id)?.scrollIntoView({ behavior: motion ? 'smooth' : 'instant', block: 'start' })
    }
  }

  function next(focus: Focus) {
    if (view?.static_site) return undefined
    return focuses.slice(focus.id + 1).find(item => item.obligations.some(id => !accepted.has(id)))
  }

  function watchScroll() {
    clearTimeout(timer)
    if (!follow || Date.now() < followAfter) return
    timer = setTimeout(() => {
      const top = (reader?.getBoundingClientRect().top ?? 0) + 75
      const item = [...(reader?.querySelectorAll<HTMLElement>('[data-focus]') ?? [])].find(element => element.getBoundingClientRect().bottom > top)
      const focus = focuses[Number(item?.dataset.focus)]
      if (focus && focus.id !== active && (focus.ranges.length || !focus.document)) choose(focus)
    }, 170)
  }

  function navigate(file: File, line: number) {
    manual = { path: file.path, start: Math.max(1, line - 2), end: Math.min(Math.max(1, rows(file.after ?? file.before).length), line + 4) }
    extras = []
    follow = false
    void tick().then(() => {
      const node = [...(content?.querySelectorAll<HTMLElement>('[data-path]') ?? [])].find(node => node.dataset.path === file.path)
      if (node && viewport && node.getBoundingClientRect().bottom > viewport.getBoundingClientRect().bottom) viewport.scrollTop = node.offsetTop
    })
  }

  function restore() {
    follow = true
    if (selected) choose(selected)
  }

  function reference(event: MouseEvent, focus: Focus) {
    const link = (event.target as HTMLElement).closest<HTMLAnchorElement>('a[data-reference]')
    if (!link || !focus.document) return
    event.preventDefault()
    const target = referencePath(focus.document, link.dataset.reference ?? '')
    if (!target) { issue = '链接超出项目范围。'; return }
    if (target.path.endsWith('.py') && target.label) {
      if (model?.labels[target.path + '#' + target.label]) choose(focus)
      else issue = '该源码标签在当前快照不可用。'
    } else {
      const slug = (title: string) => title.toLowerCase().replace(/[^\p{L}\p{N} _-]/gu, '').trim().replace(/\s+/g, '-')
      const documents = focuses.filter(focus => focus.document === target.path)
      const document = (target.label && documents.find(focus => slug(focus.title) === target.label)) || documents[0]
      if (document) choose(document, true)
      else {
        const file = model?.files.find(file => file.path === target.path)
        if (file) navigate(file, 1)
        else issue = '该文件在当前快照或发布范围内不可用。'
      }
    }
  }

  async function write(action: Action) {
    if (!view || busy) return
    busy = true
    issue = ''
    try {
      view = await submit(view.token, action)
      if (action.action === 'open' || action.action === 'refresh') {
        const first = view.model.foci.find(focus => focus.ranges.length) ?? view.model.foci[0]
        if (first) choose(first, true)
        else { active = 0; manual = undefined; extras = [] }
        targetRef = ''
      }
    } catch (error) { issue = (error as Error).message }
    finally { busy = false }
  }

  function confirmFocus() {
    const ids = selectedObligations.filter(item => !accepted.has(item.id)).map(item => item.id)
    if (ids.length && window.confirm('确认已人工审核当前焦点的全部待审变更？')) void write({ action: 'mark', ids, accepted: true })
  }

  function finish() {
    const commit = model?.target
    if (commit && window.confirm('为这个确定的提交创建本地人工审核标签？')) void write({ action: 'finish', commit })
  }

  function pathItems(path: string, directory = false) {
    if (!directory) return byPath.get(path) ?? []
    return [...byPath].filter(([key]) => key.startsWith(path + '/')).flatMap(([, items]) => items)
  }

  function relevantRows(file: File) {
    const local = ranges.filter(range => range.path === file.path)
    const result = new Set<number>()
    for (const range of local) {
      for (let i = range.start; i <= range.end; i++) result.add(i)
      const definition = model?.definitions[file.path]?.filter(d => d.start <= range.start && d.end >= range.end)
        .sort((a, b) => (a.end - a.start) - (b.end - b.start))[0]
      if (definition) for (let offset = 0; offset < definition.signature.split('\n').length; offset++) result.add(definition.start + offset)
    }
    return result
  }

  function chunks(file: File) {
    const visible = relevantRows(file)
    const result: { start: number; lines: string[]; open: boolean }[] = []
    rows(file.after ?? file.before).forEach((line, index) => {
      const open = visible.has(index + 1)
      const previous = result.at(-1)
      if (!open && previous && !previous.open) previous.lines.push(line)
      else result.push({ start: index + 1, lines: [line], open })
    })
    return result
  }

  function definition(path: string, word: string, line: number) {
    const symbols = model?.definitions[path]?.filter(symbol => symbol.name === word && symbol.start !== line)
    // Local syntactic names are navigation candidates. Dynamic Python binding is unverified.
    if (symbols?.length === 1) return symbols[0]
    const cross = (model?.imports[path]?.[word] ?? []).flatMap(imported => model?.definitions[imported] ?? []).filter(symbol => symbol.name === word)
    return cross.length === 1 && !symbols?.length ? cross[0] : undefined
  }

  const sourceTokens = new WeakMap<File, Partial<Record<'target' | 'base', ReturnType<typeof highlightedRows>>>>()
  const filesByPath = $derived(new Map((model?.files ?? []).map(file => [file.path,file])))
  function tokens(path: string, side: 'target' | 'base', line: number, original: string) {
    const file = filesByPath.get(path)
    let result: ReturnType<typeof highlightedRows>[number] | undefined
    if (file) {
      const cached = sourceTokens.get(file) ?? {}
      sourceTokens.set(file,cached)
      cached[side] ??= highlightedRows((side === 'target' ? file.after : file.before) ?? '',path)
      result = cached[side][line - 1]
    }
    return result && result.map(item => item.text).join('') === original ? result : [{ text: original, kind: '', opaque: !path.endsWith('.py') }]
  }
  function allowMark() { return Boolean(view?.writable && !view?.tag && !busy) }
</script>

{#snippet bar(items: Obligation[])}
  {@const done = items.filter(item => accepted.has(item.id)).length}
  <span class="bar" title={items.length ? (items.length - done) + ' 待审 · ' + done + ' 已确认' : '无应审变更'} aria-hidden="true">
    {#if items.length > done}<i style:flex={items.length - done}></i>{/if}
    {#if done}<i class="confirmed" style:flex={done}></i>{/if}
  </span>
{/snippet}

{#snippet line(file: File, number: number, text: string)}
  {@const item = byPath.get(file.path)?.find(item => item.side === 'target' && item.line === number)}
  <div class="line" class:hit={ranges.some(range => range.path === file.path && contains(range, number))} class:pending={item && !accepted.has(item.id)} class:confirmed={item && accepted.has(item.id)}>
    {#if item && allowMark()}
      <button class="num" aria-label={'确认或撤销第 ' + number + ' 行'} aria-pressed={accepted.has(item.id)} onclick={() => write({ action:'mark',ids:[item.id],accepted:!accepted.has(item.id) })}>{number}</button>
    {:else}<span class="num">{number}</span>{/if}
    <code class="src">{#each tokens(file.path, file.after === null ? 'base' : 'target', number, text) as token}<span class={token.kind}>{#each token.text.split(/([\p{ID_Start}_][\p{ID_Continue}_]*)/gu) as fragment, index}{@const target = !token.opaque && index % 2 ? definition(file.path, fragment, number) : undefined}{#if target}<button class="symbol" title="查看同名语法定义（候选）" onclick={() => {
      extras = [...extras.filter(range => range.path !== target.path || range.start !== target.start), { path: target.path, start: target.start, end: target.start + target.signature.split('\n').length - 1 }]
    }}>{fragment}</button>{:else}{fragment}{/if}{/each}</span>{/each}</code>
  </div>
{/snippet}

{#snippet fileBranch(file: File)}
  {@const items = pathItems(file.path)}
  {@const open = activeFiles.has(file.path)}
  <div class="file" data-path={file.path} class:open>
    <button class="filehead" onclick={() => navigate(file, 1)}>
      <span>{file.path.split('/').at(-1)}</span>{@render bar(items)}
      {#if !view?.static_site && file.excluded}<small>排除范围</small>{:else if !view?.static_site && items.some(item => !accepted.has(item.id))}<small>待审</small>{/if}
    </button>
    <div class="collapse" class:open><div>
      {#if open}
        {#if file.after !== null || file.before !== null}
          {#each chunks(file) as chunk (chunk.start)}
            {#if chunk.open}
              {@render line(file, chunk.start, chunk.lines[0])}
            {:else}
              <button class="gap" title={'展开第 ' + chunk.start + ' 行附近'} aria-label={'展开第 ' + chunk.start + ' 行附近'} onclick={() => navigate(file, chunk.start)}>
                {#each chunk.lines.slice(0, 7) as text}
                  <span style:--ink-length={Math.min(70, Math.max(8, text.trim().length)) + '%'}></span>
                {/each}
              </button>
            {/if}
          {/each}
        {/if}
        {#each items.filter(item => item.side !== 'target' && (manual || selectedObligations.some(selected => selected.id === item.id))) as item (item.id)}
          <div class="line old" class:confirmed={accepted.has(item.id)}>
            {#if allowMark()}
              <button class="num" aria-label={'确认或撤销' + (item.line ? '删除行 ' + item.line : '文件变化')} aria-pressed={accepted.has(item.id)} onclick={() => write({ action:'mark',ids:[item.id],accepted:!accepted.has(item.id) })}>{item.line ?? '·'}</button>
            {:else}<span class="num">{item.line ?? '·'}</span>{/if}
            <code class="src">{#if item.side === 'base' && item.line !== null}− {#each tokens(item.path, 'base', item.line, item.text) as fragment}<span class={fragment.kind}>{fragment.text}</span>{/each}{:else}{item.text}{/if}</code>
          </div>
        {/each}
        {#if file.before === null && file.after === null && !items.length}<p class="identity">{file.identity}</p>{/if}
      {/if}
    </div></div>
  </div>
{/snippet}

{#snippet branches(folder: Folder)}
  {#each folder.folders as child (child.path)}
    {@const items = pathItems(child.path, true)}
    {@const open = [...activeFiles].some(path => path.startsWith(child.path + '/'))}
    <div class="folder">
      <button class="fh" aria-expanded={open} onclick={() => {
        const file = model?.files.find(file => file.path.startsWith(child.path + '/'))
        if (file) navigate(file, 1)
      }}><span>{child.name}/</span>{@render bar(items)}{#if !view?.static_site && items.some(item => !accepted.has(item.id))}<small>待审</small>{/if}</button>
      <div class="collapse" class:open><div>{#if open}{@render branches(child)}{/if}</div></div>
    </div>
  {/each}
  {@const compact = folder.files.filter(file => !activeFiles.has(file.path))}
  {#each folder.files.filter(file => activeFiles.has(file.path) || compact.length < 3 || expandedLists.includes(folder.path)) as file (file.path)}
    {@render fileBranch(file)}
  {/each}
  {#if compact.length >= 3}
    <button class="filehead other" aria-expanded={expandedLists.includes(folder.path)} onclick={() => {
      expandedLists = expandedLists.includes(folder.path) ? expandedLists.filter(path => path !== folder.path) : [...expandedLists, folder.path]
    }}>
      <span>{expandedLists.includes(folder.path) ? '收起其余文件' : '其余 ' + compact.length + ' 个文件'}</span>
      {@render bar(compact.flatMap(file => pathItems(file.path)))}
    </button>
  {/if}
{/snippet}

<header class="top">
  <b>Claristruct / 审核文稿</b>
  {#if onhome}<button onclick={onhome}>首页</button>{/if}
  {#if model && view}
    <code title={(model.base ?? '首次审核') + ' → ' + (model.target ?? model.fingerprint)}>{model.base?.slice(0, 7) ?? '首次审核'} → {model.target?.slice(0, 7) ?? '工作区'}</code>
    {#if model.base && !view.base_trusted && !view.static_site}<small>比较基准尚无审核标签</small>{/if}
    {#if view.static_site}<small>静态阅读</small>{/if}
    <span class="spacer"></span>
    {#if !view.static_site}
      <form onsubmit={(event) => { event.preventDefault(); void write({ action:'open',target:targetRef,worktree:false }) }}>
        <input aria-label="目标提交或引用" placeholder="目标提交或引用" bind:value={targetRef}>
        <button disabled={busy || !targetRef.trim()}>打开</button>
      </form>
      <button disabled={busy} onclick={() => write({ action:'open',target:'',worktree:true })}>工作区</button>
      <button disabled={busy} onclick={() => write({ action: view?.changed ? 'refresh' : 'inspect' })}>{view.changed ? '刷新快照' : '检查快照'}</button>
      <button aria-expanded={showWork} onclick={() => showWork = !showWork}>AI 工作概览</button>
      {#if view.tag}<small role="status">{view.tag}</small>
      {:else if view.writable}<button disabled={busy || !!pending.length || integrity || !model.target || !view.base_trusted} onclick={finish}>确认完成</button>{/if}
    {/if}
  {/if}
</header>

{#if view?.changed}<p class="failure" role="status">来源已变化。当前快照可继续只读查看，刷新后可恢复仍有效的确认。</p>{/if}
{#if issue}<div class="failure" role="alert">{issue}</div>{/if}
{#if view && model}
  <main class="layout" class:nomotion={!motion}>
    <article class="reader" bind:this={reader} onscroll={watchScroll} aria-label="连续审核讲义">
      <h1>{model.title}</h1>
      {#if showWork}
        <section class="work">
          <h2>AI 工作概览</h2>
          <p>{!work ? '当前快照没有 AI 工作记录。' : workMissing ? '检查或自查回应缺失。' : '记录已随项目提供。'}</p>
          {#if work?.check}<p>检查{work.check.tool_version === view.tool_version && work.check.fingerprint === model.fingerprint && work.base === model.base ? '对应当前快照' : '已过期'}</p>{/if}
          {#if work?.self_check}
            <p>自查{work.self_check.tool_version === view.tool_version && work.self_check.fingerprint === model.fingerprint && work.base === model.base ? '对应当前快照' : '已过期'}</p>
            {#each Object.values(work.self_check.responses ?? {}) as answer}
              <p>{answer.handoff ? '待人工判断 · ' : ''}{answer.response}</p>
            {/each}
          {/if}
          {#each work?.calls?.slice(-8).reverse() ?? [] as call}<p><code>{call.tool}</code> · {call.scope} · {new Date(call.unix_seconds * 1000).toISOString()}</p>{/each}
          {#each model.diagnostics as diagnostic}<p class="diagnostic"><b>{diagnostic.level}</b> · {diagnostic.path} · {diagnostic.detail}</p>{/each}
        </section>
      {/if}
      {#if !focuses.length}<p>当前范围没有可呈现的讲义或变更。</p>{/if}
      {#each focuses as focus, index (focus.id)}
        {#if !focus.document && (index === 0 || focuses[index - 1].document)}
          <h2 class="ordinary">其余工程实现</h2>
        {/if}
        <section id={'focus-' + focus.id} data-focus={focus.id} class="unit" class:active={focus.id === active}>
          {#if !focus.document}
            <h3><button onclick={() => choose(focus)}>{focus.title}</button></h3>
          {:else if focus.ranges.length}
            <button class="focus-control" aria-pressed={focus.id === active} onclick={() => choose(focus)}>查看关联源码</button>
          {/if}
          {#if focus.markdown}
            <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions (native links handle keyboard activation) -->
            <div class="prose" onclick={(event) => reference(event, focus)}>{@html render(focus.markdown)}</div>
          {/if}
          {#if !view.static_site && (focus.ranges.length || !focus.document) && (focus.obligations.length || next(focus))}
            <div class="next">
              <small>{focus.obligations.filter(id => !accepted.has(id)).length ? '有待审变更' : focus.obligations.length ? '已确认' : '无待审变更'}</small>
              {#if next(focus)}<button onclick={() => choose(next(focus)!, true)}>下一处待审 ↓</button>{/if}
            </div>
          {/if}
        </section>
      {/each}
    </article>
    <section class="right" aria-label="递归源码空间">
      <div class="tools">
        <label><input type="checkbox" bind:checked={follow}> 跟随正文</label>
        <button onclick={restore}>回到正文焦点</button>
        <span class="spacer"></span>
        <label><input type="checkbox" bind:checked={motion}> 动画</label>
      </div>
      {#if overflow}<div class="overflow" role="status">当前焦点超出一屏。已保留完整内容，可滚动查看。</div>{/if}
      <div class="space" class:overflowing={overflow} bind:this={viewport} aria-label="源码">
        <div class="stack" bind:this={content}>{@render branches(root)}</div>
      </div>
      <div class="foot">
        <small>{manual ? '手动定位' : selected?.estimate ? '估算 ' + selected.estimate + ' / ' + model.budget + ' px' : '源码空间'}</small>
        <span class="spacer"></span>
        {#if view.writable && !view.tag}<button disabled={busy || !selectedCount || !!manual} onclick={confirmFocus}>确认关联变更</button>{/if}
        {#if !view.static_site}<span class="legend"><i></i>待审 <i></i>已确认 <i></i>未变更</span>{/if}
      </div>
      {#if currentIssues.length}
        <div class="focus-issues">{#each currentIssues as item}<p>{item.detail}</p>{/each}</div>
      {/if}
      {#if selected && work?.self_check}
        {#each Object.values(work.self_check.responses ?? {}).filter(answer => answer.handoff && answer.path &&
          (selected!.document === answer.path || selected!.ranges.some(range => range.path === answer.path) ||
            selectedObligations.some(item => item.path === answer.path))) as answer}
          <div class="focus-issues">待人工判断 · {answer.response}</div>
        {/each}
      {/if}
    </section>
  </main>
{:else if !issue}<p role="status">正在读取 Git 快照…</p>{/if}
