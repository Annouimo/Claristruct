<script lang="ts">
  import MdxFrame from './MdxFrame.svelte'
  import { onMount, tick } from 'svelte'
  import { codeRows } from './codelines'
  import { diff, load, render, renderChanged, referencePath, submit, tree, type Folder, type Annotation, type Change, type File, type Focus, type Range, type View } from './reader'

  let { onhome }: { onhome?: () => void } = $props()
  let view = $state.raw<View>()
  let active = $state<number | undefined>()
  let exploration = $state<Range & { side?: 'base'; name?: string }>()
  let error = $state('')
  let pending = $state(false)
  let base = $state('auto')
  let target = $state('worktree')
  let showOriginal = $state(false)
  let fullFiles = $state(false)
  let allNotes = $state(false)
  let overview = $state(false)
  let narrowPane = $state<'reader' | 'source'>('reader')
  let share = $state('')
  let notice = $state('')
  let outsideLink = $state('')
  let diffText = $state<string>()
  let diffTitle = $state('')
  let requestId = 0
  let sourceOffset = 0
  let mdxMode = $state<Record<string, 'target' | 'base' | 'source'>>({})
  let mdxJump = $state(0)
  let split = $state(49)
  let reader = $state<HTMLElement>()
  let source = $state<HTMLElement>()
  let workspace = $state<HTMLElement>()

  const model = $derived(view?.model)
  const changes = $derived(new Map(model?.changes.map(change => [change.id, change])))
  const files = $derived(new Map(model?.files.filter(file => !file.excluded).map(file => [file.path, file])))
  const focus = $derived(model?.foci.find(item => item.id === active) ?? model?.historical_mdx?.find(item => item.id === active))
  const changed = $derived(model?.foci.filter(item => item.changes.length) ?? [])
  const documentGroups = $derived.by(() => {
    const docs = new Map<string, Focus[]>()
    for (const item of model?.foci ?? []) {
      if (!item.document) continue
      const group = docs.get(item.document) ?? []
      group.push(item)
      docs.set(item.document, group)
    }
    return [...docs.entries()]
  })
  const indexed = $derived.by(() => {
    const index = new Map<string, Focus[]>()
    for (const item of model?.foci ?? []) {
      if (item.document) continue
      const path = changes.get(item.changes[0])?.path ?? item.title
      const group = index.get(path) ?? []
      group.push(item)
      index.set(path, group)
    }
    return [...index.entries()]
  })
  const fileStats = $derived.by(() => {
    const stats = new Map<string, { added: number; removed: number; other: number }>()
    for (const item of model?.changes ?? []) {
      const stat = stats.get(item.path) ?? { added: 0, removed: 0, other: 0 }
      if (item.side === 'target') stat.added++
      else if (item.side === 'base') stat.removed++
      else stat.other++
      stats.set(item.path, stat)
    }
    return stats
  })
  const panorama = $derived(tree([...files.values()]))
  const focusChanges = $derived(focus?.changes.map(id => changes.get(id)!).filter(Boolean) ?? [])
  const sourcePaths = $derived(exploration ? [exploration.path] : [...new Set([
    ...(focus?.ranges.map(range => range.path) ?? []), ...focusChanges.map(change => change.path),
  ])].filter(path => !isDocument(path) && files.has(path)))
  const nextIndex = $derived(changed.findIndex(item => item.id === active))
  const refKey = $derived(view && `claristruct:position:${view.repository}:${model?.base_selection}:${model?.target_selection}`)

  function isDocument(path: string) { return /\.(md|markdown|mdx)$/i.test(path) }
  function savePosition() {
    if (!refKey) return
    try {
      sessionStorage.setItem(refKey, JSON.stringify({ scroll: reader?.scrollTop ?? 0, active, split }))
    } catch { /* Browser storage is optional. */ }
  }
  async function setView(next: View, retain: boolean) {
    const previous = retain && focus ? { path: focus.document, title: focus.title, line: focus.document_range?.[0], deleted: focus.deleted } : null
    const offset = retain ? reader?.scrollTop ?? 0 : 0
    view = next
    base = next.model.base_selection
    target = next.model.target_selection
    exploration = undefined
    diffText = undefined
    if (!retain) mdxMode = {}
    active = next.model.foci.find(item => previous && item.document === previous.path && item.title === previous.title
      && item.document_range?.[0] === previous.line && item.deleted === previous.deleted)?.id ??
      next.model.foci.find(item => !item.deleted && item.document)?.id ?? next.model.foci[0]?.id
    await tick()
    if (retain) {
      if (reader) reader.scrollTop = offset
    } else if (refKey) {
      try {
        const saved = JSON.parse(sessionStorage.getItem(refKey) ?? 'null')
        if (saved) {
          if (next.model.foci.some(item => item.id === saved.active)) active = saved.active
          if (Number.isFinite(saved.split)) split = Math.max(28, Math.min(72, saved.split))
          await tick()
          if (reader) reader.scrollTop = saved.scroll
        }
      } catch { /* Browser storage is optional. */ }
    }
  }
  onMount(() => { void load().then(next => setView(next, false)).catch(reason => error = reason.message) })

  async function operation(action: 'inspect' | 'refresh' | 'compare') {
    if (!view || pending) return
    pending = true
    error = ''
    try {
      const next = await submit(view.token, action === 'compare' ? { action, base, target } : { action })
      if (action === 'inspect') view = next
      else await setView(next, action === 'refresh')
    } catch (reason) { error = String(reason) }
    finally { pending = false }
  }
  async function select(item: Focus, scroll = false) {
    active = item.id
    sourceOffset = 0
    exploration = undefined
    diffText = undefined
    share = ''
    if (source) source.scrollTop = 0
    await tick()
    if (scroll && item.mdx_kind && item.document) {
      const side = item.deleted ? 'base' : 'target'
      if (mdxMode[item.document] !== 'source') mdxMode[item.document] = frameUrl(item.document, side) ? side : 'source'
      await tick()
      const destination = document.getElementById('focus-' + item.id)
      if (destination) destination.scrollIntoView({ block: 'start' })
      else {
        document.getElementById('mdx-' + item.document)?.scrollIntoView({ block: 'start' })
        mdxJump++
      }
    } else if (scroll) document.getElementById('focus-' + item.id)?.scrollIntoView({ block: 'start' })
    savePosition()
  }
  function move(direction: number) {
    const ordered = direction < 0 ? [...changed].reverse() : changed
    const item = ordered.find(item => direction < 0 ? item.id < (active ?? Infinity) : item.id > (active ?? -1))
    if (item) void select(item, true)
  }
  function shortcuts(event: KeyboardEvent) {
    if (event.altKey || event.ctrlKey || event.metaKey || event.defaultPrevented || diffText !== undefined ||
      (event.target instanceof HTMLElement && event.target.closest('input, textarea, select, button, a, [contenteditable]'))) return
    if (event.key === 'j' || event.key === 'k') {
      event.preventDefault()
      move(event.key === 'j' ? 1 : -1)
    }
  }
  function explore(range: Range & { side?: 'base'; name?: string }) {
    if (!exploration && diffText === undefined) sourceOffset = source?.scrollTop ?? 0
    exploration = range
    fullFiles = false
    diffText = undefined
    narrowPane = 'source'
    if (source) source.scrollTop = 0
  }
  function returnToSource() {
    exploration = undefined
    fullFiles = false
    diffText = undefined
    void tick().then(() => { if (source) source.scrollTop = sourceOffset })
  }
  function linkClick(event: MouseEvent, item: Focus) {
    const link = (event.target as HTMLElement).closest<HTMLAnchorElement>('a[data-reference]')
    if (!link || !item.document) return
    event.preventDefault()
    followLink(item, link.dataset.reference ?? '')
  }
  function followLink(item: Focus, href: string) {
    if (/^https?:\/\//i.test(href)) {
      outsideLink = href
      notice = '讲义中的外部链接'
      return
    }
    if (!item.document) return
    const ref = referencePath(item.document, href)
    if (!ref || !files.has(ref.path)) { notice = '此引用在当前范围内不可用。'; return }
    if (isDocument(ref.path)) {
      const doc = documentGroups.find(([path]) => path === ref.path)?.[1].filter(block => !block.deleted)
      const withHeading = ref.label && doc?.find(block => block.title.toLowerCase().replace(/[\s]+/g, '-') === ref.label)
      const first = withHeading || doc?.[0]
      if (first) void select(first, true)
    } else {
      const range = (item.deleted ? model?.base_labels : model?.labels)?.[ref.path + '#' + ref.label]
      if (item.id !== active) void select(item)
      explore({ ...(range ?? { path: ref.path, start: 1, end: Infinity }), side: item.deleted ? 'base' : undefined })
    }
  }
  function frameUrl(path: string, side: 'target' | 'base') {
    const key = view?.mdx?.[path]?.[side]
    const snapshot = side === 'base' ? model?.base_fingerprint : model?.fingerprint
    if (!key || !snapshot) return undefined
    return view?.static_site ? `./mdx/${side}/${key}.json` : `./api/mdx-frame/${side}/${snapshot}/${key}`
  }
  function frameFocus(blocks: Focus[], side: 'target' | 'base', line: number) {
    const containsLine = (block: Focus) => block.document_range &&
      block.document_range[0] <= line && block.document_range[1] >= line
    if (side === 'target') return blocks.find(block => !block.deleted && containsLine(block))
    return blocks.find(block => block.deleted && containsLine(block)) ??
      model?.historical_mdx?.find(block => block.document === blocks[0]?.document && containsLine(block))
  }

  function mdxMarks(blocks: Focus[], side: 'base' | 'target') {
    const marks: [number, 'document' | 'linked' | 'deleted'][] = []
    for (const block of blocks) {
      if (block.deleted !== (side === 'base') || !block.document_range) continue
      if (matches(block, change => change.path === block.document)) {
        marks.push([block.document_range[0], block.deleted ? 'deleted' : 'document'])
      } else if (matches(block, change => change.path !== block.document)) {
        marks.push([block.document_range[0], 'linked'])
      }
    }
    return marks
  }

  function matches(item: Focus, predicate: (change: Change) => boolean) {
    return item.changes.some(id => { const item = changes.get(id); return item !== undefined && predicate(item) })
  }
  function annotationKey(path: string, side: string, note: Annotation) {
    return `${path}:${side}:${note.span.line}:${note.span.end_line}`
  }
  const notesByFocus = $derived.by(() => {
    const result = new Map<number, { path: string; side: 'base' | 'target'; note: Annotation; change: boolean }[]>()
    const assigned = new Set<string>()
    for (const item of model?.foci ?? []) {
      const items = item.changes.flatMap(id => changes.get(id) ?? [])
      const paths = new Set([...item.ranges.map(range => range.path), ...items.map(change => change.path)])
      const notes = []
      for (const path of paths) for (const side of ['base', 'target'] as const) {
        if (item.deleted && side === 'target') continue
        const facts = model?.source_analysis[side][path]
        if (!facts?.complete) continue
        for (const note of facts.annotations) {
          if (!['comment', 'docstring'].includes(note.kind)) continue
          const inSpan = (line: number) => note.span.line <= line && line <= note.span.end_line
          const change = items.some(item => item.path === path && item.side === side && item.line !== null && inSpan(item.line))
          const associated = (side === (item.deleted ? 'base' : 'target')) && item.ranges.some(range => range.path === path &&
            ((note.owner_line !== null && range.start <= note.owner_line && note.owner_line <= range.end) ||
              (range.start <= note.span.end_line && note.span.line <= range.end)))
          const context = side === 'target' && (model?.context[item.id] ?? []).some(fact => fact.kind === 'local contract' &&
            fact.range.path === path && inSpan(fact.range.start))
          const key = annotationKey(path, side, note)
          if ((!change && !associated && !context) || (allNotes && assigned.has(key))) continue
          assigned.add(key)
          notes.push({ path, side, note, change })
        }
      }
      if (notes.length) result.set(item.id, notes)
    }
    return result
  })
  const displayedNotes = $derived(new Set([...notesByFocus.values()].flatMap(list => list.map(({path, side, note}) => annotationKey(path, side, note)))))
  function rowsFor(file: File) {
    const itemChanges = focusChanges.filter(item => item.path === file.path)
    const oldFocus = exploration ? exploration.side === 'base' : Boolean(focus?.deleted || !file.present_after)
    let ranges = exploration ? [exploration] : focus?.ranges.filter(range => range.path === file.path) ?? []
    if (!exploration && !oldFocus && focus) ranges = [...ranges, ...(model?.context[focus.id] ?? [])
      .filter(fact => fact.range.path === file.path).map(fact => fact.range)]
    if (!exploration && !ranges.length) {
      ranges = itemChanges.flatMap(change => {
        const anchor = oldFocus ? change.line : change.target_anchor
        return anchor === null ? [] : [{ path: file.path, start: Math.max(1, anchor - 2), end: anchor + 2 }]
      })
    }
    const old = itemChanges.filter(item => item.side === 'base')
    const sourceRows = { base: file.before?.split('\n'), target: file.after?.split('\n') }
    const shown = (side: 'base' | 'target', line: number) => {
      if (!showOriginal) {
        const facts = model?.source_analysis[side][file.path]
        if (facts?.complete && facts.annotations.some(note => note.span.line <= line && line <= note.span.end_line &&
          (note.kind === 'label' || (displayedNotes.has(annotationKey(file.path, side, note)) &&
            (note.kind === 'docstring' || sourceRows[side]?.[line - 1]?.trimStart().startsWith('#')))))) return false
      }
      if (fullFiles || exploration?.end === Infinity) return true
      if (side === 'base') return old.some(change => change.line === line) ||
        Boolean(oldFocus && ranges.some(range => range.start <= line && range.end >= line))
      return ranges.some(range => range.start <= line && range.end >= line) ||
        itemChanges.some(change => change.side === 'target' && change.line === line ||
          change.side === 'base' && Math.abs((change.target_anchor ?? 0) - line) <= 2)
    }
    return codeRows(file, exploration ? [] : itemChanges, shown, oldFocus)
  }
  function symbol(path: string, name: string, side: 'base' | 'target') {
    const definitionsByPath = side === 'base' ? model?.base_definitions : model?.definitions
    const importsByPath = side === 'base' ? model?.base_imports : model?.imports
    const local = definitionsByPath?.[path]?.filter(definition => definition.name === name) ?? []
    if (local.length === 1) return local[0]
    if (local.length > 1) return undefined
    const candidates = importsByPath?.[path]?.[name] ?? []
    const definitions = candidates.flatMap(candidate => definitionsByPath?.[candidate]?.filter(definition => definition.name === name) ?? [])
    return definitions.length === 1 ? definitions[0] : undefined
  }
  async function showDiff(path: string | null) {
    if (!view) return
    if (!exploration && diffText === undefined) sourceOffset = source?.scrollTop ?? 0
    const version = ++requestId
    diffTitle = path ?? '完整 Diff'
    diffText = '正在读取差异…'
    narrowPane = 'source'
    try {
      const result = await diff(view, path)
      if (requestId === version && diffText !== undefined) diffText = result || '该范围没有差异。'
    } catch (reason) { if (requestId === version && diffText !== undefined) diffText = String(reason) }
  }
  async function copyReference(path?: string) {
    if (!view || !model) return
    const ranges = exploration ? [exploration] : focus?.ranges.filter(r => !path || path === r.path) ?? []
    const locations = ranges.map(r => `${exploration?.name ? exploration.name + ' · ' : ''}${r.path}:${r.start}${Number.isFinite(r.end) ? '–' + r.end : ''}`)
    if (!locations.length && path) {
      const source = focusChanges.filter(change => change.path === path && change.line !== null)
      for (const side of ['base', 'target']) {
        const lines = source.filter(change => change.side === side).map(change => change.line!)
        if (lines.length) locations.push(`${path}:${Math.min(...lines)}–${Math.max(...lines)} (${side})`)
      }
      if (!locations.length) locations.push(path)
    }
    if (focus?.document) locations.push(`文档 ${focus.document}:${focus.document_range?.join('–') ?? ''}${focus.deleted ? ' (base)' : ''}`)
    const comparison = `${model.base ?? 'empty'} → ${model.target ?? 'worktree@' + model.fingerprint}`
    share = [view.repository, comparison, ...locations].join('\n')
    try { await navigator.clipboard.writeText(share); notice = '已复制引用'; share = '' }
    catch { notice = '请手动复制引用'; await tick(); document.querySelector<HTMLTextAreaElement>('#reference-text')?.select() }
  }
  function displayPath(path: string) {
    const rename = model?.renames.find(([, to]) => to === path)
    return rename ? `${rename[0]} → ${path}` : path
  }
  function resize(event: PointerEvent) {
    if (!workspace) return
    const handle = event.currentTarget as HTMLElement
    handle.setPointerCapture(event.pointerId)
    const update = (move: PointerEvent) => {
      const area = workspace!.getBoundingClientRect()
      split = Math.max(28, Math.min(72, (move.clientX - area.left) / area.width * 100))
    }
    const stop = () => {
      handle.removeEventListener('pointermove', update)
      savePosition()
    }
    handle.addEventListener('pointermove', update)
    handle.addEventListener('lostpointercapture', stop, { once: true })
  }

  function renderPassage(item: Focus, blocks: Focus[]) {
    const position = blocks.indexOf(item)
    const other = item.deleted ? blocks.slice(position + 1).find(block => !block.deleted)
      : position > 0 && blocks[position - 1].deleted ? blocks[position - 1] : undefined
    if (!other || !item.document_range || !other.document_range || !matches(item, change => change.path === item.document)
      || !matches(other, change => change.path === item.document)) return render(item.markdown)
    const [old, current] = item.deleted ? [item, other] : [other, item]
    const anchor = changes.get(old.changes[0])?.target_anchor
    if (anchor === null || anchor === undefined || anchor < current.document_range![0] || anchor > current.document_range![1]) return render(item.markdown)
    return renderChanged(item.markdown, other.markdown)
  }
</script>

<svelte:window onkeydown={shortcuts} />

{#if view && model}
  <header class="reader-bar">
    {#if onhome}<button onclick={onhome} aria-label="启动首页">‹ 首页</button>{/if}
    <strong>Claristruct</strong>
    <span class="project-name">{model.title === 'Claristruct' ? view.repository : model.title}</span>
    <span class="bar-spacer"></span>
    {#if view.static_site}
      <span class="stationary">静态快照 <code>{model.base?.slice(0, 8) ?? '空'} → {model.target?.slice(0, 8)}</code></span>
    {:else}
      <form class="comparison" onsubmit={event => { event.preventDefault(); void operation('compare') }}>
        <label>基准 <input aria-label="基准版本" list="base-versions" bind:value={base} required /></label>
        <span aria-hidden="true">→</span>
        <label>目标 <input aria-label="目标版本" list="target-versions" bind:value={target} required /></label>
        <button class="accent" disabled={pending}>比较</button>
        <datalist id="base-versions"><option value="auto">main 合并基准</option><option value="empty">空基准</option><option value="main"></option><option value="origin/main"></option><option value="HEAD"></option>{#each model.refs as ref}<option value={ref.id}>{ref.names || ref.subject}</option>{/each}</datalist>
        <datalist id="target-versions"><option value="worktree">当前工作区</option><option value="HEAD"></option><option value="main"></option><option value="origin/main"></option>{#each model.refs as ref}<option value={ref.id}>{ref.names || ref.subject}</option>{/each}</datalist>
      </form>
    {/if}
  </header>
  <div class="reading-tools">
    <div class="versions" title={`${model.base ?? 'empty'} → ${model.target ?? 'worktree'}`}>
      <code>{model.base?.slice(0, 8) ?? '空基准'}</code><span>→</span><code>{model.target?.slice(0, 8) ?? '工作区'}</code>
      {#if model.base_strategy === 'main-merge-base'}<small>main 的 merge-base</small>
      {:else if model.base_strategy === 'no-main-merge-base'}<small>无可用 main 合并基准</small>{/if}
    </div>
    <span class="bar-spacer"></span>
    <div class="change-navigation" aria-label="变更导航">
      <button onclick={() => move(-1)} disabled={!changed.some(item => item.id < (active ?? Infinity))} title="快捷键 K" aria-label="上一处变更">↑</button>
      <span>{nextIndex >= 0 ? `${nextIndex + 1} / ${changed.length}` : `${changed.length} 处变更`}</span>
      <button onclick={() => move(1)} disabled={!changed.some(item => item.id > (active ?? -1))} title="快捷键 J" aria-label="下一处变更">↓</button>
    </div>
    <button onclick={() => (allNotes = !allNotes)} aria-pressed={allNotes}>{allNotes ? '恢复局部知识折叠' : '展开全部局部知识'}</button>
    {#if !view.static_site}<button onclick={() => operation('inspect')} disabled={pending}>检查快照</button><button onclick={() => operation('refresh')} disabled={pending}>刷新</button>{/if}
  </div>
  {#if error}<div class="message error" role="alert">{error}</div>{/if}
  {#if view.changed}<div class="message" role="status">比较范围已变化，当前显示上一次快照。<button onclick={() => operation('refresh')}>刷新快照</button></div>{/if}
  {#if notice}<div class="message" role="status">{notice}{#if outsideLink}<a href={outsideLink} target="_blank" rel="noopener noreferrer">在新标签页打开</a>{/if}<button onclick={() => { notice = ''; share = ''; outsideLink = '' }} aria-label="关闭提示">×</button></div>{/if}
  {#if share}<textarea id="reference-text" aria-label="复制引用内容" readonly value={share}></textarea>{/if}
  <div class="pane-picker" aria-label="阅读区域">
    <button onclick={() => narrowPane = 'reader'} aria-pressed={narrowPane === 'reader'}>知识正文</button>
    <button onclick={() => narrowPane = 'source'} aria-pressed={narrowPane === 'source'}>关联实现</button>
  </div>
  <main class="workspace" class:mobile-source={narrowPane === 'source'} bind:this={workspace} style:grid-template-columns={`minmax(0, ${split}fr) 9px minmax(0, ${100 - split}fr)`}>
    <section class="manuscript" aria-label="知识正文" bind:this={reader} onscroll={savePosition}>
      <div class="sheet">
        <h1>{model.title === 'Claristruct' ? view.repository : model.title}</h1>
        {#if documentGroups.length}
          <nav class="contents" aria-label="文档目录">
            {#each documentGroups as [path, blocks]}
              <button onclick={() => select(blocks.find(item => !item.deleted) ?? blocks[0], true)}>{path}</button>
            {/each}
            {#if indexed.length}<a href="#change-index">变更索引</a>{/if}
          </nav>
        {/if}
        {#if !model.changes.length}<p class="no-change">当前比较范围没有变更。可继续阅读全文与源码。</p>{/if}
        {#each documentGroups as [path, blocks] (path)}
          {@const mdx = path.toLowerCase().endsWith('.mdx')}
          {@const mode = mdxMode[path] ?? (blocks.every(item => item.deleted) ? 'base' : 'target')}
          {@const url = mdx && mode !== 'source' ? frameUrl(path, mode) : undefined}
          <section id={mdx ? 'mdx-' + path : undefined} class="document-section" aria-label={path}>
            <div class="document-path"><span>{path}</span>{#if fileStats.has(path)}<button onclick={() => showDiff(path)}>Markdown Diff</button>{/if}</div>
            {#if mdx}
              <div class="mdx-options" aria-label={'MDX 视图 ' + path}>
                <button aria-pressed={mode === 'target'} onclick={() => mdxMode[path] = 'target'}>目标构建</button>
                <button aria-pressed={mode === 'base'} onclick={() => mdxMode[path] = 'base'} disabled={!model.base}>基准构建</button>
                <button aria-pressed={mode === 'source'} onclick={() => mdxMode[path] = 'source'}>原文与变更</button>
              </div>
            {/if}
            {#if url && mode !== 'source'}
              {#key url}
                <MdxFrame {url} packaged={view.static_site} marks={mdxMarks(blocks, mode)} title={path + ' · ' + (mode === 'base' ? '基准' : '目标')}
                  line={focus?.document === path ? focus.document_range?.[0] : undefined} jump={mdxJump}
                  onfocus={line => { const item = frameFocus(blocks, mode, line); if (item) void select(item) }}
                  onlink={(href, line) => { const item = frameFocus(blocks, mode, line); if (item) followLink(item, href) }} />
              {/key}
              {#if focus?.document === path}{@render localNotes(focus)}{/if}
            {:else}
              {#if mdx && mode !== 'source'}
                <p class="no-change">当前版本尚无 MDX 构建。以下显示原文与变更。使用 <code>claristruct mdx --help</code> 查看显式构建命令。</p>
              {/if}
            {#each blocks as item (item.id)}
              {@const ownChange = matches(item, change => change.path === item.document)}
              {@const linkedChange = matches(item, change => change.path !== item.document)}
              <article id={'focus-' + item.id} class="passage" class:selected={active === item.id} class:document-edit={ownChange} class:deletion={item.deleted} class:linked-edit={linkedChange} data-change={item.changes.length ? 'true' : undefined}>
                <button class="passage-select" aria-label={'聚焦 ' + item.title + (item.deleted ? '（旧版）' : '')} aria-pressed={active === item.id} onclick={() => select(item)} title={item.deleted ? '旧版本' : ownChange ? '文档变化' : linkedChange ? '关联实现变化' : '聚焦此段'}>
                  {item.deleted ? '−' : ownChange ? '+' : linkedChange ? '↗' : '·'}
                </button>
                <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
                <div class="prose" onclick={event => {
                  if ((event.target as HTMLElement).closest('a[data-reference]')) linkClick(event, item)
                  else if (!(event.target as HTMLElement).closest('a') && !window.getSelection()?.toString()) void select(item)
                }}>
                  {#if item.mdx_kind && (mode === 'source' || item.mdx_kind !== 'markdown')}
                    <pre><code>{item.markdown}</code></pre>
                  {:else}
                    {@html renderPassage(item, blocks)}
                  {/if}
                </div>
                {@render localNotes(item)}
              </article>
            {/each}
            {/if}
          </section>
        {/each}
        {#if indexed.length}
          <section class="change-index" id="change-index" aria-label="变更索引">
            <h2>变更索引</h2>
            {#each indexed as [path, groups] (path)}
              <section class="index-file">
                <div class="index-heading">
                  <h3 title={path}>{displayPath(path)}</h3>
                  {#if isDocument(path)}<button onclick={() => showDiff(path)}>Markdown Diff</button>{/if}
                </div>
                {#each groups as item (item.id)}
                  {@const entries = item.changes.flatMap(id => changes.get(id) ?? [])}
                  <div id={'focus-' + item.id} class="index-entry" class:selected={active === item.id} data-change="true">
                    <button aria-pressed={active === item.id} onclick={() => select(item)}>
                      {#each ['target', 'base'] as side}
                        {@const lines = entries.filter(change => change.side === side && change.line !== null).map(change => change.line!)}
                        {#if lines.length}<span class:added={side === 'target'} class:removed={side === 'base'}>{side === 'target' ? '+' : '−'}{lines[0]}{lines.length > 1 ? '–' + lines.at(-1) : ''}</span>{/if}
                      {/each}
                      {#if entries.some(change => change.side === 'metadata')}<span>文件变化</span>{/if}
                    </button>
                    {@render localNotes(item)}
                  </div>
                {/each}
              </section>
            {/each}
          </section>
        {/if}
        {#if model.work_record && !view.static_site}
          {@const work = model.work_record}
          <details class="diagnostics">
            <summary>AI 工作记录</summary>
            {#each [{ label: '检查', entry: work.check }, { label: '自查', entry: work.self_check }] as {label, entry}}
              {#if entry}<p>{label}{entry.tool_version === view.tool_version && entry.fingerprint === model.fingerprint && work.base === model.base ? '对应当前快照' : '来自其他快照或版本'}</p>{/if}
            {/each}
            {#each Object.values(work.self_check?.responses ?? {}) as answer}
              <p>{answer.handoff ? '待讨论 · ' : ''}{answer.response}</p>
            {/each}
          </details>
        {/if}
        {#if model.diagnostics.length}
          <details class="diagnostics">
            <summary>工程检查 · {model.diagnostics.length}</summary>
            <ul>{#each model.diagnostics as item}<li><strong>{item.level}</strong> <code>{item.path}</code> {item.detail}</li>{/each}</ul>
          </details>
        {/if}
      </div>
    </section>

    <button class="divider" aria-label="调整分栏宽度" title="拖动调整分栏，方向键微调" onpointerdown={resize} onkeydown={event => {
      if (event.key === 'ArrowLeft' || event.key === 'ArrowRight') {
        event.preventDefault(); split = Math.max(28, Math.min(72, split + (event.key === 'ArrowLeft' ? -3 : 3))); savePosition()
      }
    }}></button>

    <section class="implementation" aria-label="关联实现">
      <div class="source-toolbar">
        <strong>{diffText !== undefined ? diffTitle : exploration ? '源码探索' : '关联实现'}</strong>
        <span class="bar-spacer"></span>
        {#if exploration || diffText !== undefined}<button onclick={returnToSource}>返回关联实现</button>{/if}
        <button onclick={() => showDiff(null)}>完整 Diff</button>
        <button aria-expanded={overview} onclick={() => overview = !overview}>工程全景 {overview ? '▴' : '▾'}</button>
      </div>
      {#if overview}
        <nav class="overview" aria-label="工程全景">
          {@render directory(panorama)}
        </nav>
      {/if}
      {#if diffText === undefined}
        <div class="source-options">
          <label><input type="checkbox" bind:checked={showOriginal} /> 原始源码</label>
          {#if !exploration || exploration.end !== Infinity}<label><input type="checkbox" bind:checked={fullFiles} /> 完整文件</label>{/if}
          {#if focus || exploration}<button onclick={() => copyReference()}>复制引用</button>{/if}
        </div>
      {/if}
      <div class="source-scroll" bind:this={source}>
        {#if diffText !== undefined}
          <pre class="raw-diff">{diffText}</pre>
        {:else if sourcePaths.length}
          {#each sourcePaths as path (path)}
            {@const file = files.get(path)!}
            {@const lines = rowsFor(file)}
            <section class="source-file" aria-label={path}>
              <div class="source-path"><code>{displayPath(path)}</code><button onclick={() => showDiff(path)}>文件 Diff</button><button onclick={() => copyReference(path)}>引用</button></div>
              {#if !lines.length}<p class="empty-source">{file.before === null && file.after === null ? file.identity : '当前范围无可显示源码，可查看原始源码或文件 Diff。'}</p>{/if}
              <div class="code-window">
                {#each lines as row, i (row.side + row.number)}
                  {#if row.side === 'target' && i > 0 && lines[i - 1].side === 'target' && row.number > lines[i - 1].number + 1}<div class="code-gap" aria-label="已折叠非关联上下文">···</div>{/if}
                  <div class="code-line" class:diff-add={row.change && row.side === 'target'} class:diff-remove={row.change && row.side === 'base'} data-side={row.side} data-line={row.number}>
                    <span class="sign" aria-label={row.change ? row.side === 'target' ? '新增' : '删除' : undefined}>{row.change ? row.side === 'target' ? '+' : '−' : ''}</span>
                    <span class="line-number" title={row.side === 'base' ? '基准行号' : '目标行号'}>{row.number}</span>
                    <code>{#each row.fragments as token}<span class={token.kind} class:edited={token.edited}>{#if !token.opaque && !token.edited}{#each token.text.split(/([A-Za-z_][A-Za-z_0-9]*)/g) as word, index}{@const definition = index % 2 ? symbol(path, word, row.side) : undefined}{#if definition}<button class="symbol" onclick={() => explore({ ...definition, side: row.side === 'base' ? 'base' : undefined })} title={definition.path + ':' + definition.start}>{word}</button>{:else}{word}{/if}{/each}{:else}{token.text}{/if}</span>{/each}</code>
                  </div>
                {/each}
              </div>
            </section>
          {/each}
        {:else}
          <p class="empty-source">{focus?.document ? '此段暂无关联实现。' : '在正文或变更索引中选择一个位置。'}</p>
        {/if}
      </div>
    </section>
  </main>
{:else if error}<p class="message error" role="alert">{error}</p>
{:else}<p class="message" role="status">正在读取 Git 快照…</p>{/if}

{#snippet localNotes(item: Focus)}
  {@const notes = notesByFocus.get(item.id) ?? []}
  {#if notes.length && (allNotes || active === item.id)}
    <aside class="local-notes" aria-label="局部知识">
      {#each notes as {path, side, note, change}}
        <div class="knowledge-note" class:diff-add={change && side === 'target'} class:diff-remove={change && side === 'base'}>
          <button onclick={() => { showOriginal = true; explore({ path, start: note.span.line, end: note.span.end_line, side: side === 'base' ? 'base' : undefined }) }}>
            {change ? side === 'base' ? '− ' : '+ ' : ''}{note.kind === 'docstring' ? '契约' : '注释'} · {path.split('/').at(-1)}:{note.span.line}{side === 'base' ? '（旧版）' : ''}
          </button>
          <pre>{note.plain}</pre>
        </div>
      {/each}
    </aside>
  {/if}
{/snippet}

{#snippet directory(folder: Folder)}
  {#each folder.files as file (file.path)}
    {@const stats = fileStats.get(file.path)}
    <div class="overview-file" class:located={sourcePaths.includes(file.path)}>
      <span class="overview-path">
        <button title={file.path} aria-current={sourcePaths.includes(file.path) ? 'location' : undefined} onclick={() => {
          if (isDocument(file.path)) {
            const first = documentGroups.find(([path]) => path === file.path)?.[1]?.[0]
            if (first) { narrowPane = 'reader'; void select(first, true) }
            else void showDiff(file.path)
          } else explore({ path: file.path, start: 1, end: Infinity, side: file.present_after ? undefined : 'base' })
        }}>{file.path.split('/').at(-1)}</button>
      </span>
      {#if stats}
        <button class="distribution" title="跳到此文件的首处变更" onclick={() => {
          const item = changed.find(item => matches(item, change => change.path === file.path))
          if (item) { narrowPane = 'reader'; void select(item, true) }
        }}><span class="added">+{stats.added}</span> <span class="removed">−{stats.removed}</span>{stats.other ? ' · 文件' : ''}</button>
      {/if}
    </div>
  {/each}
  {#each folder.folders as child (child.path)}
    <details class="overview-folder" open={sourcePaths.some(path => path.startsWith(child.path + '/')) ||
      [...fileStats.keys()].some(path => path.startsWith(child.path + '/'))}>
      <summary>{child.name}/</summary>
      <div>{@render directory(child)}</div>
    </details>
  {/each}
{/snippet}
