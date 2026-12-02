<script lang="ts">
  import { onMount, tick } from 'svelte'
  import MdxFrame from './MdxFrame.svelte'
  import { codeRows } from './codelines'
  import { languageFor } from './highlight'
  import { comparableField, descriptor, diff, directory, documentNode, externalNode, fieldLine, load, referencePath, render, renderChanged, schemaNode, submit, type Field, type File, type Item, type KnowledgeChange, type NavNode, type Range, type SchemaField, type Side, type View } from './reader'

  let { onhome }: { onhome?: () => void } = $props()
  let view = $state.raw<View>()
  let side = $state<Side>('target')
  let selected = $state('')
  let base = $state('auto')
  let target = $state('HEAD')
  let pending = $state(false)
  let error = $state('')
  let article = $state<HTMLElement>()
  let dialog: HTMLDialogElement
  let panel = $state<{ type: 'changes' | 'settings' | 'checks' | 'object' | 'external' | 'mdx' | 'code' | 'reverse' | 'file' | 'diff' | 'link' | 'help' | 'files' | 'field' | 'document-comparison'; path?: string; line?: number; range?: Range | null; oldRange?: Range | null; scoped?: boolean; fileSide?: Side; text?: string; record?: Field[]; previous?: Field[]; whole?: boolean; raw?: boolean }>()
  let requestId = 0
  let changeCursor = ''
  const backStack = $state<{ panel: NonNullable<typeof panel>; scroll: number }[]>([])
  let content = $state<HTMLDivElement>()
  const model = $derived(view?.model)
  const workspace = $derived(side === 'base' ? model?.baseline_workspace : model?.workspace)
  const object = $derived(workspace?.objects[selected])
  const otherWorkspace = $derived(side === 'base' ? model?.workspace : model?.baseline_workspace)
  const otherObject = $derived(otherWorkspace?.objects[selected])
  const branches = $derived(directory(workspace))
  const expanded = $state<Record<string, boolean>>({})
  const activeDocument = $derived(workspace?.schema?.documents?.find(doc => documentNode(doc.path) === selected))
  const activeExternal = $derived(selected.startsWith('external:') ? workspace?.schema?.external[selected.slice(9)] : undefined)
  const order = $derived(selected === schemaNode || selected.startsWith('document:')
    ? branches[0]?.children.map(node => node.id) ?? [] : selected.startsWith('external:')
      ? branches[2]?.children.map(node => node.id) ?? [] : workspace?.order ?? [])
  const checkGroups = {
    structure: '结构与引用', reading_chain: '阅读链', file_coverage: '文件覆盖',
    code_coverage: '代码覆盖', dependency: '依赖一致性', changes: '变更完整性',
  }
  const checkLabels = { passed: '通过', not_run: '未执行', error: '错误', warning: '警告', unknown: '未知' }
  const levels = { error: '错误', warning: '警告', unknown: '未知', design: '设计提示' }
  const index = $derived(order.indexOf(selected))
  const files = $derived(new Map(model?.files.map(file => [file.path, file])))
  const changesByPath = $derived.by(() => {
    const groups = new Map<string, NonNullable<typeof model>['changes']>()
    for (const change of model?.changes ?? []) {
      const group = groups.get(change.path) ?? []
      group.push(change)
      groups.set(change.path, group)
    }
    return groups
  })
  const changeLabels = { added: '新增', removed: '删除', modified: '修改' }
  const changeCategories = { associated: '已关联', unassociated: '未关联', excluded: '明确排除' }
  const changedNodes = $derived(new Map(model?.knowledge_changes?.map(change => [changeNode(change), change.status])))
  function changeNode(change: KnowledgeChange) {
    return change.kind === 'object' ? change.key : change.kind === 'schema' ? schemaNode :
      change.kind === 'document' ? documentNode(change.key) : externalNode(change.key)
  }
  function openChange(change: KnowledgeChange) {
    const useSide = change.status === 'removed' ? 'base' : change.status === 'added' ? 'target' : side
    choose(changeNode(change), useSide)
  }
  const objectChanges = $derived(model?.changes.filter(change => change.objects.includes(selected)) ?? [])

  function restore() {
    const hash = new URLSearchParams(window.location.hash.slice(1))
    side = hash.get('side') === 'base' && !!view?.model.base ? 'base' : 'target'
    const path = hash.get('object')
    const ws = side === 'target' ? view?.model.workspace : view?.model.baseline_workspace
    selected = path ?? ws?.order[0] ?? (ws?.schema ? schemaNode : '')
    reveal()
  }
  onMount(() => { void load().then(next => {
    view = next
    base = next.model.base_selection
    target = next.model.target_selection
    restore()
  }).catch(reason => error = String(reason)) })

  async function update(action: 'compare' | 'refresh' | 'inspect') {
    if (!view || pending) return
    pending = true
    error = ''
    try {
      const next = await submit(view.token, action === 'compare' ? { action, base, target } : { action })
      view = next
      if (action !== 'inspect') restore()
    } catch (reason) { error = String(reason) }
    finally { pending = false }
  }
  function choose(path: string, useSide: Side = side) {
    const ws = useSide === 'target' ? model?.workspace : model?.baseline_workspace
    selected = path || ws?.order[0] || ''
    side = useSide
    reveal()
    history.pushState(null, '', '#' + new URLSearchParams({ object: selected, side }))
    article?.scrollTo({ top: 0 })
    if (dialog?.open) dialog.close()
  }
  function move(amount: number, onlyChanges = false) {
    if (onlyChanges) {
      const places = [...changesByPath.keys()]
      const current = changeCursor ? places.indexOf(changeCursor) : places.findIndex(path => changesByPath.get(path)?.some(change => change.objects.includes(selected)))
      const next = places[current < 0 && amount < 0 ? places.length - 1 : current + amount]
      if (next) { changeCursor = next; selectChange(next) }
      return
    }
    changeCursor = ''
    const positions = amount > 0 ? order.slice(index + 1) : order.slice(0, Math.max(0, index)).reverse()
    const path = positions[0]
    if (path) choose(path)
  }
  function key(event: KeyboardEvent) {
    if (dialog?.open || event.defaultPrevented || event.altKey || event.metaKey || event.ctrlKey ||
      (event.target instanceof HTMLElement && event.target.closest('input, textarea, select, a, iframe, .code-window, [contenteditable]'))) return
    if (event.key !== 'ArrowLeft' && event.key !== 'ArrowRight') return
    event.preventDefault()
    move(event.key === 'ArrowRight' ? 1 : -1, event.shiftKey)
  }
  function reveal() {
    function ancestors(nodes: NavNode[]): boolean {
      for (const node of nodes) {
        if (node.id === selected) return true
        if (ancestors(node.children)) {
          expanded[node.id] = true
          return true
        }
      }
      return false
    }
    ancestors(branches)
    void tick().then(() => document.querySelector('.knowledge-directory [aria-current="page"]')?.scrollIntoView({ block: 'nearest' }))
  }
  function toggle(id: string) { expanded[id] = !expanded[id] }
  function pathDiff(path: string, item: Extract<Item, { type: 'file' }>, field: Field) {
    const matches = otherObject?.fields.flatMap(function flatten(value): Field[] {
      return [value, ...value.items.flatMap(i => i.type === 'record' ? i.fields.flatMap(flatten) : [])]
    }).filter(value => value.name === field.name && value.kind === field.kind)
      .flatMap(value => value.items).filter((other): other is Extract<Item, { type: 'file' }> =>
        other.type === 'file' && other.path === item.path) ?? []
    const exact = matches.filter(other => other.selector === item.selector)
    const counterpart = exact.length === 1 ? exact[0] : matches.length === 1 ? matches[0] : undefined
    const alternate = counterpart?.range
    const target = side === 'target' ? item.range : alternate
    const base = side === 'base' ? item.range : alternate
    void showDiff(path, target, base, true)
  }
  async function show(value: NonNullable<typeof panel>) {
    if (dialog?.open && panel) backStack.push({ panel: $state.snapshot(panel), scroll: content?.scrollTop ?? 0 })
    panel = value
    await tick()
    if (content) content.scrollTop = 0
    if (value.line !== undefined) content?.querySelector('[data-line="' + value.line + '"]')?.scrollIntoView({ block: 'center' })
    if (!dialog?.open) dialog?.showModal()
  }
  async function back() {
    const previous = backStack.pop()
    if (!previous) return
    requestId++
    panel = previous.panel
    await tick()
    if (content) content.scrollTop = previous.scroll
  }
  async function showDiff(path?: string, range?: Range | null, oldRange?: Range | null, scoped = false) {
    if (!view) return
    const request = ++requestId
    await show({ type: 'diff', path, range, oldRange, scoped, text: '正在读取差异…' })
    try {
      const patch = await diff(view, path ?? null)
      if (request === requestId && panel?.type === 'diff') panel.text = patch || '此范围没有可展示的差异。'
    } catch (reason) { if (request === requestId && panel?.type === 'diff') panel.text = String(reason) }
  }
  function source(path: string, useSide: Side = side) { const file = files.get(path); return (useSide === 'base' ? file?.before : file?.after) ?? undefined }
  function image(path: string, useSide: Side = side) { const file = files.get(path); return (useSide === 'base' ? file?.image_before : file?.image_after) ?? undefined }
  function frameUrl(path: string) {
    const key = view?.mdx?.[path]?.[side]
    const fingerprint = side === 'base' ? model?.base_fingerprint : model?.fingerprint
    if (!key || !fingerprint) return undefined
    return view?.static_site ? `./mdx/${side}/${key}.json` : `./api/mdx-frame/${side}/${fingerprint}/${key}`
  }
  function renderDocument(path: string) {
    const resolveImage = (raw: string) => {
      const target = referencePath(path, raw)?.path
      if (path.startsWith('repo:/') && !workspace?.schema?.documents?.find(doc => doc.path === path)?.resources?.includes(target ?? '')) return undefined
      return target ? image(target) : undefined
    }
    const current = source(path) ?? ''
    const previous = source(path, side === 'base' ? 'target' : 'base')
    const html = previous !== undefined && current !== previous
      ? renderChanged(current, previous, resolveImage) : render(current, resolveImage)
    const rendered = new DOMParser().parseFromString(html, 'text/html').body
    if (rendered.firstElementChild?.tagName === 'H1' &&
      rendered.firstElementChild.textContent?.trim() === object?.title) {
      rendered.firstElementChild.remove()
    }
    return rendered.innerHTML
  }
  function usesExternal(fields: Field[], id: string): boolean {
    return fields.some(field => field.items.some(item => item.type === 'external' && item.id === id ||
      item.type === 'record' && usesExternal(item.fields, id)))
  }
  function nativeLink(document: string, raw: string) {
    if (/^https?:\/\//i.test(raw)) { void show({ type: 'link', path: raw }); return }
    const ref = referencePath(document, raw)
    if (!ref) return
    const declared = workspace?.schema?.documents?.find(doc => doc.path === ref.path && source(doc.path) !== undefined)
    if (declared) { choose(documentNode(declared.path)); return }
    if (document.startsWith('repo:/')) {
      if (workspace?.schema?.documents?.find(doc => doc.path === document)?.resources?.includes(ref.path)) {
        void show({ type: 'file', path: ref.path })
      }
      return
    }
    const coverage = workspace?.coverage[ref.path]
    if (!coverage || coverage.category === 'ignored') return
    const range = ref.label ? (side === 'base' ? model?.base_labels : model?.labels)?.[ref.path + '#' + ref.label] : undefined
    void show(range ? { type: 'code', path: ref.path, range } : { type: 'file', path: ref.path })
  }
  function code(file: File, range: Range | null | undefined, useSide = side) {
    const changes = changesByPath.get(file.path) ?? []
    return codeRows(file, changes, (rowSide, number) => rowSide === useSide &&
      (!range || (range.start <= number && number <= range.end)), useSide === 'base').filter(row => row.side === useSide && (!range || (range.start <= row.number && row.number <= range.end)))
  }
  function symbol(path: string, word: string, useSide: Side) {
    const definitions = useSide === 'base' ? model?.base_definitions : model?.definitions
    const workspace = useSide === 'base' ? model?.baseline_workspace : model?.workspace
    const local = definitions?.[path]?.filter(definition => definition.name === word) ?? []
    if (local.length === 1) return local[0]
    if (local.length > 1) return undefined
    const uses = new Set(workspace?.dependencies.filter(dep => dep.source === path && dep.target && dep.status !== 'reexport').map(dep => dep.target!))
    const possible = [...uses].flatMap(target => definitions?.[target]?.filter(definition => definition.name === word) ?? [])
    return possible.length === 1 ? possible[0] : undefined
  }
  function selectChange(path: string) {
    const entries = changesByPath.get(path) ?? []
    const knowledge = model?.knowledge_changes?.find(change => change.key === path && change.kind !== 'object')
    if (knowledge) { openChange(knowledge); return }
    if (entries.every(change => change.category === 'excluded')) {
      void show({ type: 'changes' })
      return
    }
    const related = entries.flatMap(change => change.objects).find(path => workspace?.objects[path])
    if (related) { choose(related); return }
    const alternate = side === 'base' ? model?.workspace : model?.baseline_workspace
    const historical = entries.flatMap(change => change.objects).find(path => alternate?.objects[path])
    if (historical) { choose(historical, side === 'base' ? 'target' : 'base'); return }
    void showDiff(path)
  }
</script>

<svelte:window onhashchange={restore} onpopstate={restore} onkeydown={key} />

{#if view && model}
  <header class="reader-bar">
    {#if onhome}<button onclick={onhome} aria-label="启动首页">‹ 首页</button>{/if}
    <strong>Claristruct</strong><span class="project-name">{model.title}</span>
    <span class="bar-spacer"></span>
    {#if !view.static_site}
      <form class="comparison" onsubmit={event => { event.preventDefault(); void update('compare') }}>
        <label>基准 <input aria-label="基准版本" list="versions" bind:value={base} required /></label>
        <label>目标 <input aria-label="目标版本" list="versions" bind:value={target} required /></label>
        <button class="accent" disabled={pending}>比较</button>
        <datalist id="versions"><option value="HEAD"></option><option value="auto"></option><option value="empty"></option>
          {#each model.refs as ref}<option value={ref.id}>{ref.names || ref.subject}</option>{/each}
        </datalist>
      </form>
    {/if}
  </header>
  <div class="reading-tools">
    <span class="versions" title={`${model.base ?? 'empty'} → ${model.target ?? model.fingerprint}`}>
      {#if view.static_site}静态快照 {/if}<code>{model.base?.slice(0, 8) ?? '空基准'}</code> → <code>{model.target?.slice(0, 8) ?? '未知提交'}</code>
    </span>
    <span class="bar-spacer"></span>
    <button aria-pressed={side === 'base'} disabled={!model.base} onclick={() => choose(selected, side === 'base' ? 'target' : 'base')}>{side === 'base' ? '目标知识' : '基准知识'}</button>
    <button onclick={() => show({ type: 'changes' })}>变更索引 · {model.changes.length}</button>
    <button onclick={() => show({ type: 'settings' })}>工作区规范</button>
    <button onclick={() => show({ type: 'files' })}>原始文件</button>
    <button onclick={() => show({ type: 'help' })}>帮助</button>
    <button onclick={() => show({ type: 'checks' })}>检查 · {workspace?.diagnostics.length ?? 0}</button>
    {#if !view.static_site}<button onclick={() => update('inspect')} disabled={pending}>检查快照</button><button onclick={() => update('refresh')} disabled={pending}>刷新</button>{/if}
  </div>
  {#if error}<p class="message error" role="alert">{error}</p>{/if}
  {#if view.changed}<p class="message" role="status">Git 引用已变化，当前仍显示原提交快照。<button onclick={() => update('refresh')}>刷新快照</button></p>{/if}
  <main class="knowledge-workspace">
    <nav class="knowledge-directory" aria-label="知识目录">
      <h2>知识目录</h2>
      {#if workspace && !workspace.order_valid && workspace.schema}<p class="message">阅读链无效。以下按目录位置展示。</p>{/if}
      {@render navigation(branches)}
    </nav>
    <article class="knowledge-page manuscript" aria-label="知识对象" bind:this={article}>
      <div class="knowledge-sheet">
        {#if object}
          <div class="object-location"><code>{selected}</code><button onclick={() => show({ type: 'file', path: descriptor(selected) })}>原文</button>{#if objectChanges.length}<button onclick={() => show({ type: 'changes', path: selected })}>此对象变更 · {objectChanges.length}</button>{/if}</div>
          <h1>{object.title}</h1>
          {@render fieldList(object.fields)}
          {#each otherObject?.fields.filter(field => field.display && field.kind !== 'next' && !object?.fields.some(current => current.name === field.name)) ?? [] as removed}
            <button class="field-change" onclick={() => show({ type: 'field', path: removed.name, record: [], previous: [removed] })}>{removed.label} · 此版本缺少</button>
          {/each}
        {:else if selected === schemaNode && workspace?.schema}
          {@render schemaPage()}
        {:else if activeDocument}
          <h1>{activeDocument.title}</h1>
          {#if source(activeDocument.path) === undefined}<p>此快照中没有可读取的文档。</p>{:else}{@render documentBody(activeDocument.path)}{/if}
        {:else if activeExternal}
          <h1>{activeExternal.title}</h1>
          {@render externalPage(selected.slice(9))}
        {:else}
          <h1>{workspace?.schema ? (selected ? '此快照中没有对应节点' : '工作区暂无可阅读对象') : '此快照缺少有效知识工作区'}</h1>
          <p>可通过检查和原始差异查看当前可用信息。</p>
          <button onclick={() => showDiff()}>完整 Diff</button>
        {/if}
        {#if workspace?.schema}
          <footer class="page-controls">
            <button onclick={() => move(-1)} disabled={index <= 0}>← 上一对象</button>
            <button onclick={() => move(1)} disabled={index < 0 || index >= order.length - 1}>下一对象 →</button>
            <span class="bar-spacer"></span>
            <button onclick={() => move(-1, true)} disabled={!changesByPath.size}>上一变更</button>
            <button onclick={() => move(1, true)} disabled={!changesByPath.size}>下一变更</button>
          </footer>
        {/if}
      </div>
    </article>
  </main>
{:else if error}
  <p class="message error" role="alert">{error}</p>
{:else}
  <p class="message" role="status">正在读取 Git 快照…</p>
{/if}

<dialog class="knowledge-dialog" bind:this={dialog} onclose={() => { panel = undefined; backStack.length = 0; requestId++ }}>
  {#if panel}
    <header class="dialog-bar"><strong>
      {#if panel.type === 'changes'}变更索引
      {:else if panel.type === 'settings'}工作区规范
      {:else if panel.type === 'checks'}完整性检查
      {:else if panel.type === 'files'}原始文件
      {:else if panel.type === 'help'}阅读帮助
      {:else if panel.type === 'reverse'}反向关联
      {:else if panel.type === 'object' && panel.path}{workspace?.objects[panel.path]?.title ?? panel.path}
      {:else if panel.type === 'external' && panel.path}{workspace?.schema?.external[panel.path]?.title ?? panel.path}
      {:else}{panel.path ?? '完整 Diff'}{/if}
    </strong><span class="bar-spacer"></span>{#if backStack.length}<button onclick={back}>返回</button>{/if}<button onclick={() => dialog.close()}>关闭</button></header>
    <div class="dialog-content" bind:this={content}>
      {#if panel.type === 'changes'}
        {#if !panel.path}
          <h2>知识变更 · {model?.knowledge_changes?.length ?? 0}</h2>
          {#each model?.knowledge_changes ?? [] as change}
            <div class="index-file">
              <button onclick={() => openChange(change)}>{change.title}</button><small>{changeLabels[change.status]}</small>
              {#if change.fields.length}<small>{change.fields.join('、')}</small>{/if}
              {#if change.kind === 'object'}<button onclick={() => show({ type: 'changes', path: change.key })}>关联变更</button>{/if}
            </div>
          {:else}<p>没有知识层变更。</p>{/each}
          <h2>Git 文件 · {changesByPath.size} · 差异条目 {model?.changes.length ?? 0}</h2>
        {/if}
        <button onclick={() => showDiff()}>完整 Diff</button>
        {#each [...changesByPath] as [path, entries]}
          {@const selectedChanges = panel.path ? entries.filter(change => change.objects.includes(panel?.path ?? '')) : entries}
          {#if selectedChanges.length}
            <div class="index-file">
              <button onclick={() => selectChange(path)}>{path}</button>
              <small>{[...new Set(selectedChanges.map(change => changeCategories[change.category]))].join(' · ')} · {selectedChanges.length}</small>
              {#if selectedChanges.some(change => change.category !== 'excluded')}<button onclick={() => showDiff(path)}>文件 Diff</button>{/if}
              {#each model?.renames.filter(([from, to]) => from === path || to === path) ?? [] as [from, to]}<small>Git 重命名候选 {from} → {to}</small>{/each}
            </div>
          {/if}
        {/each}
      {:else if panel.type === 'help'}
        <p><kbd>←</kbd> / <kbd>→</kbd> 翻页</p><p><kbd>Shift</kbd> + <kbd>←</kbd> / <kbd>→</kbd> 浏览变更</p><p><kbd>Esc</kbd> 关闭弹窗</p>
      {:else if panel.type === 'files'}
        {#each Object.entries(workspace?.coverage ?? {}) as [path, record]}
          <div class="index-file">
            {#if record.category === 'ignored' || !files.has(path)}<code>{path}</code>{:else}<button onclick={() => show({ type: 'file', path })}>{path}</button>{/if}
            <small>{record.category}{record.via ? ' · ' + record.via : ''}</small>
            {#if record.owner}<button onclick={() => choose(record.owner!)}>{workspace?.objects[record.owner]?.title ?? record.owner}</button>{/if}
            {#if changesByPath.get(path)?.some(change => change.category !== 'excluded')}<button onclick={() => showDiff(path)}>Diff</button>{/if}
          </div>
        {/each}
      {:else if panel.type === 'settings'}
        {@render schemaPage()}
      {:else if panel.type === 'checks'}
        <p><code>{(side === 'base' ? model?.base : model?.target)?.slice(0, 12)}</code></p>
        <h2>{workspace?.diagnostics.some(item => item.level === 'error') ? '检查发现错误' : workspace?.diagnostics.some(item => item.level === 'unknown') ? '部分检查结果未知' : workspace?.diagnostics.some(item => item.level === 'warning') ? '检查有警告' : workspace?.schema ? '已执行检查未报告异常' : '无法执行完整检查'}</h2>
        {#each Object.entries(checkGroups) as [category, label]}
          {@const issues = workspace?.diagnostics.filter(item => (item.category ?? 'structure') === category) ?? []}
          <details open={issues.length > 0}>
            <summary>{label} · {checkLabels[workspace?.checks?.[category] ?? 'not_run']}{issues.length ? ' · ' + issues.length + ' 项' : ''}</summary>
            {#each issues as item}
              <div class="index-file"><strong>{levels[item.level]}</strong>
                <button onclick={() => show({ type: 'file', path: item.path, line: item.focus ?? fieldLine(source(item.path), item.field ?? undefined) })}>{item.path}{item.field ? ' · ' + item.field : ''}{item.focus ? ':' + item.focus : ''}</button>
                <p>{item.detail}</p>
                {#if item.category === 'file_coverage'}<p>确认是否需要实际知识关联、迁移或删除旧文档，或精确排除无关配置。</p>{/if}
              </div>
            {/each}
          </details>
        {/each}
      {:else if panel.type === 'object' && panel.path}
        {@const related = workspace?.objects[panel.path]}
        <div class="prose">{@html render(related?.interface ?? '对象未声明接口。')}</div>
        {#if related}<button onclick={() => show({ type: 'file', path: descriptor(related.path), line: fieldLine(source(descriptor(related.path)), related.fields.find(field => field.kind === 'interface')?.name) })}>接口原文</button>{/if}
        {#if related}<button onclick={() => choose(related.path)}>打开知识对象</button>{/if}
      {:else if panel.type === 'external' && panel.path}
        {@render externalPage(panel.path)}
        <button onclick={() => choose(externalNode(panel!.path!))}>打开外部知识</button>
      {:else if panel.type === 'link' && panel.path}
        <a href={panel.path} target="_blank" rel="noreferrer noopener">在新标签页打开</a>
      {:else if panel.type === 'mdx' && panel.path}
        {@const url = frameUrl(panel.path)}
        {#if url && view}
          {#key url}<MdxFrame {url} packaged={view.static_site} title={panel.path} jump={0} marks={[]} onfocus={() => {}} onlink={href => nativeLink(panel?.path ?? '', href)} />{/key}
        {:else}
          <p>此快照暂无可用构建。用 <code>claristruct mdx --help</code> 查看授权构建命令。</p>
          {@render sourceCode(panel.path, null, undefined, true)}
        {/if}
      {:else if panel.type === 'reverse' && panel.path}
        {#each ((panel.fileSide === 'base' ? model?.baseline_workspace : panel.fileSide === 'target' ? model?.workspace : workspace)?.references[panel.path] ?? []).filter(use => panel?.line === undefined || !use.range || (use.range.start <= panel.line && panel.line <= use.range.end)) as use}
          <p><button onclick={() => choose(use.object, panel?.fileSide ?? side)}>{(panel.fileSide === 'base' ? model?.baseline_workspace : model?.workspace)?.objects[use.object]?.title ?? use.object}</button> · {use.field}</p>
        {:else}<p>暂无此文件的显式知识引用。</p>{/each}
      {:else if panel.type === 'code' && panel.path}
        {#if panel.record}{@render fieldList(panel.record.filter(field => field.kind !== 'code'), true)}{/if}
        {#if panel.range}<button onclick={() => { if (panel) panel.whole = !panel.whole }}>{panel.whole ? '回到引用范围' : '扩大到整文件'}</button>{/if}
        {@render sourceCode(panel.path, panel.whole ? null : panel.range, undefined, true, undefined, panel.fileSide ?? side)}
      {:else if panel.type === 'file' && panel.path}
        {@const useSide = panel.fileSide ?? side}
        {#if model?.base}<button onclick={() => { if (panel) panel.fileSide = useSide === 'base' ? 'target' : 'base' }}>{useSide === 'base' ? '查看目标原文' : '查看基准原文'}</button>{/if}
        {#if image(panel.path, useSide)}<img src={image(panel.path, useSide)} alt={panel.path} />
        {:else}{@render sourceCode(panel.path, null, undefined, true, undefined, useSide)}{/if}
      {:else if panel.type === 'document-comparison' && panel.path}
        <h2>基准文档</h2>
        {#if source(panel.path, 'base') !== undefined}<div class="prose">{@html render(source(panel.path, 'base') ?? '')}</div>{:else}<p>基准快照缺少文档。</p>{/if}
        <h2>目标文档</h2>
        {#if source(panel.path, 'target') !== undefined}<div class="prose">{@html render(source(panel.path, 'target') ?? '')}</div>{:else}<p>目标快照缺少文档。</p>{/if}
      {:else if panel.type === 'field'}
        <h2>{side === 'target' ? '当前字段' : '基准字段'}</h2>
        {@render fieldSummary(panel.record ?? [])}
        <h2>{side === 'target' ? '基准字段' : '当前字段'}</h2>
        {@render fieldSummary(panel.previous ?? [])}
      {:else if panel.type === 'diff'}
        {#if panel.path && files.get(panel.path) && !panel.raw}
          {@const file = files.get(panel.path)!}
          {#if panel.scoped}<p>基准范围 {panel.oldRange ? panel.oldRange.start + '–' + panel.oldRange.end : panel.oldRange === null ? '整文件' : '无唯一对应引用'} · 目标范围 {panel.range ? panel.range.start + '–' + panel.range.end : panel.range === null ? '整文件' : '无唯一对应引用'}</p>{/if}
          <div class="source-path"><code>{file.present_before ? '基准' : '新增'} → {file.present_after ? '目标' : '删除'}</code>
            <button onclick={() => { if (panel) panel.whole = !panel.whole }}>{panel.whole ? '仅显示变更' : '展开上下文'}</button>
            <button onclick={() => { if (panel) panel.raw = true }}>原始 patch</button>
          </div>
          {#each [codeRows(file, changesByPath.get(file.path) ?? [], (rowSide, number) => {
            const range = rowSide === 'base' ? panel?.oldRange : panel?.range
            return panel?.whole || !panel?.scoped || range === null || (!!range && range.start <= number && number <= range.end)
          }, false)] as rows}
            {@render codeLines(file.path, panel.whole ? rows : rows.filter(row => row.change), true)}
            {#if !rows.some(row => row.change)}<p>{file.identity || '所选范围无行级变化。'}</p>{/if}
          {/each}
        {:else}
          {#if panel.path}<button onclick={() => { if (panel) panel.raw = false }}>结构化差异</button>{/if}
          <button onclick={() => navigator.clipboard.writeText(panel?.text ?? '')}>复制 patch</button>
          <pre class="raw-diff">{panel.text}</pre>
        {/if}
      {/if}
    </div>
  {/if}
</dialog>

{#snippet fieldList(fields: Field[], expanded = false)}
  {#each fields.filter(field => field.display && !['title', 'next'].includes(field.kind)) as field}
    {@const opposite = otherObject?.fields.find(other => other.name === field.name)}
    {@const changed = !expanded && !!model?.base && (!opposite || comparableField(opposite) !== comparableField(field))}
    {#if changed}<button class="field-change" onclick={() => show({ type: 'field', path: field.name, record: [field], previous: opposite ? [opposite] : [] })}>{field.label} · 有变更</button>{/if}
    {#each field.items as item, position}
      {#if item.type === 'text'}
        {#if field.label !== field.name}<h3 class="field-label">{field.label}</h3>{/if}
        {#if field.kind === 'interface' || expanded}<button class="field-source" onclick={() => show({ type: 'file', path: descriptor(selected), line: fieldLine(source(descriptor(selected)), field.name) })}>字段原文</button>{/if}
        <div class="prose" class:object-interface={field.kind === 'interface'}>{@html changed && opposite?.items[position]?.type === 'text' ? renderChanged(item.text, opposite.items[position].text) : render(item.text)}</div>
      {:else if item.type === 'object'}
        <button class="knowledge-link" onclick={() => show({ type: 'object', path: item.path })}>{workspace?.objects[item.path]?.title ?? item.path} ↗</button>
      {:else if item.type === 'external'}
        <button class="knowledge-link" onclick={() => show({ type: 'external', path: item.id })}>{workspace?.schema?.external[item.id]?.title ?? item.id} ↗</button>
      {:else if item.type === 'record'}
        <section class="knowledge-record" aria-label={field.label}>
          {#if field.label !== field.name}<h2>{field.label}</h2>{/if}
          {@render fieldList(item.fields, expanded)}
        </section>
      {:else if field.kind === 'code'}
        {@render sourceCode(item.path, item.range, fields, expanded, () => pathDiff(item.path, item, field))}
      {:else if field.kind === 'interactive' || item.path.toLowerCase().endsWith('.mdx')}
        <p><button class="accent" onclick={() => show({ type: 'mdx', path: item.path })}>{field.label} · {item.path.split('/').at(-1)}</button>
          <button onclick={() => show({ type: 'file', path: item.path })}>MDX 原文</button></p>
      {:else if field.kind === 'document'}
        {@render documentBody(item.path)}
      {:else if image(item.path)}
        <figure><img src={image(item.path)} alt={field.label} /></figure>
      {:else}
        <p><button onclick={() => show({ type: 'file', path: item.path })}>{field.label} · {item.path}</button></p>
      {/if}
    {/each}
  {/each}
{/snippet}

{#snippet sourceCode(path: string, range?: Range | null, fields?: Field[], expanded = false, compare?: () => void, useSide = side)}
  {@const file = files.get(path)}
  <section class="source-file knowledge-source" aria-label={path}>
    <div class="source-path">
      <code>{path}{range ? ':' + range.start + '–' + range.end : ''}</code>
      {#if (changesByPath.get(path) ?? []).some(change => change.category !== 'excluded')}
        <button onclick={compare ?? (() => showDiff(path))}>Diff</button>
      {/if}
      {#if !expanded}<button onclick={() => show({ type: 'code', path, range, record: fields })}>深入阅读</button>{/if}
    </div>
    {#if source(path, useSide) !== undefined && file}
      <div class="source-path">
        {#if !languageFor(path)}<small>纯文本</small>{/if}
        <button onclick={() => navigator.clipboard.writeText(range ? code(file, range, useSide).map(row => row.fragments.map(token => token.text).join('')).join('\n') : source(path, useSide) ?? '')}>复制源码</button>
      </div>
      {@render codeLines(path, code(file, range, useSide))}
    {:else}<p>{file?.identity ?? '当前快照无可显示内容。'}</p>{/if}
  </section>
{/snippet}

{#snippet codeLines(path: string, rows: ReturnType<typeof codeRows>, comparison = false)}
  <div class="code-window">
    {#each rows as row (row.side + ':' + row.number)}
      <div class="code-line" class:comparison-line={comparison} data-line={row.number} data-side={row.side} class:diff-add={row.change && row.side === 'target'} class:diff-remove={row.change && row.side === 'base'}>
        <span class="sign">{row.change ? row.side === 'target' ? '+' : '−' : ''}</span>
        {#if comparison}<span class="line-number" aria-label="基准行号">{row.side === 'base' ? row.number : row.oldNumber ?? ''}</span>{/if}
        <button class="line-number" aria-label={'反向关联，第 ' + row.number + ' 行'} onclick={() => show({ type: 'reverse', path, line: row.number, fileSide: row.side })}>{comparison && row.side === 'base' ? '' : row.number}</button>
        <code>{#each row.fragments as token}<span class={token.kind} class:edited={token.edited}>{#if path.endsWith('.py') && !token.opaque && !token.edited}{#each token.text.split(/([A-Za-z_][A-Za-z_0-9]*)/g) as word, part}{@const definition = part % 2 ? symbol(path, word, row.side) : undefined}{#if definition}<button class="symbol" onclick={() => show({ type: 'code', path: definition.path, range: definition, fileSide: row.side })}>{word}</button>{:else}{word}{/if}{/each}{:else}{token.text}{/if}</span>{/each}</code>
      </div>
    {/each}
  </div>
{/snippet}

{#snippet navigation(nodes: NavNode[])}
  <ul class="navigation-tree">
    {#each nodes as node (node.id)}
      <li>
        <div class="navigation-node">
          {#if node.children.length}
            <button class="tree-toggle" aria-expanded={!!expanded[node.id]} aria-label={(expanded[node.id] ? '折叠 ' : '展开 ') + node.title} onclick={() => toggle(node.id)}>{expanded[node.id] ? '▾' : '▸'}</button>
          {/if}
          {#if node.id.startsWith('branch:')}
            <button class="tree-heading" onclick={() => toggle(node.id)}>{node.title}</button>
          {:else}
            <button class:current={selected === node.id} aria-current={selected === node.id ? 'page' : undefined} onclick={() => choose(node.id)}>
              {#if changedNodes.has(node.id)}<span class="change-dot" title={changeLabels[changedNodes.get(node.id)!]} aria-hidden="true"></span>{/if}{node.title}
            </button>
          {/if}
        </div>
        {#if expanded[node.id] && node.children.length}{@render navigation(node.children)}{/if}
      </li>
    {/each}
  </ul>
{/snippet}

{#snippet documentBody(path: string)}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="prose" onclick={event => {
    const link = (event.target as HTMLElement).closest<HTMLAnchorElement>('a[data-reference]')
    if (link) { event.preventDefault(); nativeLink(path, link.dataset.reference ?? '') }
  }}>
    {@html renderDocument(path)}
  </div>
  <div class="source-path">
    <button onclick={() => show({ type: 'file', path })}>Markdown 原文</button>
    {#if changesByPath.has(path)}
      <button onclick={() => show({ type: 'document-comparison', path })}>文档对照</button>
      <button onclick={() => showDiff(path)}>文档 Diff</button>
    {/if}
  </div>
{/snippet}

{#snippet schemaPage()}
  <h1>工作区规范</h1>
  {#if workspace?.schema}
    <p>字段按此顺序阅读。对象归属、完整性和依赖的实际结果见原始文件和检查。</p>
    <button onclick={() => show({ type: 'file', path: 'claristruct.toml' })}>Schema 原文</button>
    {#if source('.claristructignore') !== undefined}<button onclick={() => show({ type: 'file', path: '.claristructignore' })}>忽略规则原文</button>{/if}
    {@render schemaFields(workspace.schema.fields)}
  {:else}<p>此提交缺少有效的工作区规范。</p>{/if}
{/snippet}

{#snippet schemaFields(fields: SchemaField[])}
  <dl class="schema-fields">
    {#each fields as field}
      <dt><strong>{field.label ?? field.name}</strong> <code>{field.name}</code></dt>
      <dd><small>{field.type} · {field.required ? '必填' : '可选'} · {field.multiple ? '多值' : '单值'} · {field.display ? '显示' : '隐藏'}</small>
        {#if field.description}<div class="prose">{@html render(field.description)}</div>{/if}
        {#if field.fields.length}{@render schemaFields(field.fields)}{/if}
      </dd>
    {/each}
  </dl>
{/snippet}

{#snippet externalPage(id: string)}
  {@const external = workspace?.schema?.external[id]}
  {#if external}
    <div class="prose">{@html render(external.scope)}</div>
    {#if external.source}<a href={external.source} target="_blank" rel="noreferrer noopener">{external.source}</a>{/if}
    <h2>依赖此知识的对象</h2>
    {#each Object.values(workspace?.objects ?? {}).filter(object => usesExternal(object.fields, id)) as entry}
      <p><button onclick={() => choose(entry.path)}>{entry.title}</button></p>
    {:else}<p>当前快照没有声明依赖此知识的对象。</p>{/each}
  {/if}
{/snippet}

{#snippet fieldSummary(fields: Field[])}
  {#each fields as field}
    <h3>{field.label}</h3>
    {#each field.items as item}
      {#if item.type === 'text'}<div class="prose">{@html render(item.text)}</div>
      {:else if item.type === 'file'}<p><code>{item.path}{item.selector ? '#' + item.selector : ''}</code></p>
      {:else if item.type === 'object'}<p><code>{item.path}</code></p>
      {:else if item.type === 'external'}<p><code>{item.id}</code></p>
      {:else}{@render fieldSummary(item.fields)}{/if}
    {/each}
  {:else}<p>此版本没有该字段。</p>{/each}
{/snippet}
