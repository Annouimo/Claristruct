<script lang="ts">
  import { onMount, tick } from 'svelte'
  import MdxFrame from './MdxFrame.svelte'
  import { codeRows } from './codelines'
  import { languageFor } from './highlight'
  import { comparisons, descriptor, diff, directory, documentNode, externalNode, fieldLine, load, referencePath, render, renderChanged, schemaNode, type Comparison, type Field, type File, type Item, type KnowledgeChange, type NavNode, type Range, type SchemaField, type Side, type View } from './reader'

  let { onhome }: { onhome?: () => void } = $props()
  let view = $state.raw<View>()
  let side = $state<Side>('target')
  let selected = $state('')
  let choices = $state<Comparison[]>([])
  const currentFolder = location.pathname.match(/\/comparison-\d+\/$/)?.[0].slice(1, -1) ?? ''
  let error = $state('')
  let article = $state<HTMLElement>()
  let dialog: HTMLDialogElement
  let panel = $state<{ type: 'changes' | 'checks' | 'object' | 'external' | 'mdx' | 'code' | 'file' | 'diff' | 'link' | 'help' | 'files'; path?: string; line?: number; range?: Range | null; oldRange?: Range | null; scoped?: boolean; fileSide?: Side; text?: string; whole?: boolean; raw?: boolean }>()
  let requestId = 0
  let changeCursor = ''
  let leafCursor: {key:string; index:number} | undefined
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
  const order = $derived(workspace?.order ?? [])
  let workspaceMenuOpen = $state(false)
  let workspaceMenu = $state<HTMLDetailsElement>()
  type Anchor = { path: string; offset: number }
  type Position = { anchor?: Anchor; top: number }
  const positions = new Map<string, Position>()
  let activeHash = location.hash
  const currentCommit = $derived(side === 'base' ? model?.base_commit : model?.target_commit)
  const checkState = $derived.by(() => {
    const statuses = Object.values(workspace?.checks ?? {})
    const diagnostics = workspace?.diagnostics ?? []
    if (statuses.includes('error') || diagnostics.some(item => item.level === 'error')) return 'error'
    if (!workspace?.schema || !statuses.length || statuses.some(status => status === 'not_run' || status === 'unknown') || diagnostics.some(item => item.level === 'unknown')) return 'unknown'
    if (statuses.includes('warning') || diagnostics.some(item => item.level === 'warning')) return 'warning'
    return 'passed'
  })
  const checkText = { error: '检查有错误', unknown: '检查未完成', warning: '检查有警告', passed: '检查' }
  let lastResearch = $state('')
  let lastResearchScroll = 0
  const numbers = $derived.by(() => {
    const result = new Map<string, string>()
    function walk(items: NavNode[]) {
      for (const item of items) {
        if (item.number) result.set(item.id, item.number)
        walk(item.children)
      }
    }
    walk(branches)
    return result
  })
  const checkGroups = {
    reading_height: '阅读高度', structure: '结构与引用', reading_chain: '阅读链', file_coverage: '文件覆盖',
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
  const leafSelector = '.change-added, .change-removed, .change-unknown, .change-modified, .diff-add, .diff-remove, .diff-block, .prose mark'
  function changedLeaves() {
    return Array.from(article?.querySelectorAll<HTMLElement>(leafSelector) ?? [])
      .filter(item => !item.querySelector(leafSelector))
  }
  function visitChangeLeaf(amount: number) {
    const key = side + ':' + selected
    const leaves = changedLeaves()
    const previous = leafCursor?.key === key ? leafCursor.index : amount > 0 ? -1 : leaves.length
    const index = previous + amount
    if (!leaves[index]) return false
    leafCursor = {key,index}
    leaves[index].scrollIntoView({block:'center'})
    return true
  }
  function openChange(change: KnowledgeChange, direction = 1) {
    const useSide = change.status === 'removed' ? 'base' : change.status === 'added' ? 'target' : side
    choose(changeNode(change), useSide)
    if (change.kind === 'object') void tick().then(() => visitChangeLeaf(direction))
  }
  const objectChanges = $derived(model?.changes.filter(change => change.objects.includes(selected)) ?? [])

  function restore() {
    if (activeHash !== location.hash && article) positions.set(activeHash, currentPosition())
    activeHash = location.hash
    const hash = new URLSearchParams(activeHash.slice(1))
    side = hash.get('side') === 'base' && !!view?.model.base ? 'base' : 'target'
    const path = hash.get('object')
    const ws = side === 'target' ? view?.model.workspace : view?.model.baseline_workspace
    selected = path === 'workspace:overview' ? (ws?.order[0] ?? schemaNode) : path ?? ws?.order[0] ?? (ws?.schema ? schemaNode : '')
    reveal()
    const position = positions.get(activeHash)
    const anchor = hash.get('anchor')
    const offset = Number(hash.get('offset') ?? 0)
    const mapped = anchor && side === 'base' ? mapReadingPath(anchor, 'target') : anchor
    restorePosition(position ?? {
      anchor: mapped && Number.isFinite(offset) ? {path: mapped, offset} : undefined,
      top: Number(hash.get('scroll') ?? 0),
    })
  }
  onMount(() => {
    void Promise.all([load(), comparisons()]).then(([next, entries]) => {
      view = next
      choices = entries
      restore()
    }).catch(reason => error = String(reason))
  })
  function selectComparison(path: string) {
    const root = currentFolder ? '../' : './'
    const position = currentPosition()
    const anchor = position.anchor && (side === 'target' ? position.anchor.path : mapReadingPath(position.anchor.path, side))
    const hash = new URLSearchParams({object:selected, side, scroll:String(position.top)})
    if (anchor && position.anchor) {
      hash.set('anchor', anchor)
      hash.set('offset', String(position.anchor.offset))
    }
    location.assign(root + (path ? path + '/' : '') + '#' + hash)
  }

  function currentPosition(): Position {
    if (!article) return {top: 0}
    const top = article.getBoundingClientRect().top
    const element = Array.from(article.querySelectorAll<HTMLElement>('[data-item-path]'))
      .find(item => !item.querySelector('[data-item-path]') && item.getBoundingClientRect().bottom > top + 4)
    const path = element?.dataset.itemPath
    return {top: article.scrollTop, anchor: element && path ? {path, offset: element.getBoundingClientRect().top - top} : undefined}
  }
  function mapReadingPath(key: string, from: Side): string | undefined {
    let path: unknown
    try { path = JSON.parse(key) } catch { return }
    if (!Array.isArray(path) || path.length % 2 || !path.every(value => typeof value === 'string')) return
    const matches = model?.item_comparisons?.[from]?.[selected]
    const mapped: string[] = []
    for (let length = 2; length <= path.length; length += 2) {
      const entry = matches?.[JSON.stringify(path.slice(0, length))]
      if (entry?.counterpart == null || entry.status === 'unknown') break
      mapped.push(path[length - 2], String(entry.counterpart))
    }
    return mapped.length ? JSON.stringify(mapped) : undefined
  }
  function restorePosition(position: Position) {
    const hash = activeHash
    void tick().then(() => {
      if (!article || activeHash !== hash) return
      const element = position.anchor && Array.from(article.querySelectorAll<HTMLElement>('[data-item-path]'))
        .find(item => item.dataset.itemPath === position.anchor?.path)
      if (element && position.anchor) article.scrollTop += element.getBoundingClientRect().top - article.getBoundingClientRect().top - position.anchor.offset
      else article.scrollTop = Number.isFinite(position.top) ? position.top : 0
    })
  }
  function choose(path: string, useSide: Side = side) {
    workspaceMenuOpen = false
    leafCursor = undefined
    const ws = useSide === 'target' ? model?.workspace : model?.baseline_workspace
    if (!selected.includes(':') && path.includes(':')) {
      lastResearch = selected
      lastResearchScroll = article?.scrollTop ?? 0
    }
    const switching = useSide !== side && path === selected
    const returning = selected.includes(':') && path === lastResearch
    const position = currentPosition()
    positions.set(activeHash, position)
    const mapped = switching && position.anchor && mapReadingPath(position.anchor.path, side)
    selected = path || ws?.order[0] || ''
    side = useSide
    reveal()
    const hash = '#' + new URLSearchParams({ object: selected, side })
    if (hash !== activeHash) history.pushState(null, '', hash)
    activeHash = hash
    const anchor = mapped && position.anchor ? {...position.anchor, path:mapped} : undefined
    restorePosition(switching ? {...position, anchor} : {top:returning ? lastResearchScroll : 0})
    if (dialog?.open) dialog.close()
  }
  function move(amount: number, onlyChanges = false) {
    if (!onlyChanges && selected.includes(':')) return
    if (onlyChanges) {
      if (!selected.includes(':') && visitChangeLeaf(amount)) return
      const topics = (model?.knowledge_changes ?? []).map(change => ({ id: changeNode(change), open: () => openChange(change, amount) }))
      const files = [...changesByPath].filter(([, changes]) => !changes.some(change => change.objects.length))
        .map(([path]) => ({ id: 'file:' + path, open: () => selectChange(path) }))
      const places = [...topics, ...files]
      const current = places.findIndex(place => place.id === (changeCursor || selected))
      const next = places[current < 0 && amount < 0 ? places.length - 1 : current + amount]
      if (next) { changeCursor = next.id; next.open() }
      return
    }
    changeCursor = ''
    const positions = amount > 0 ? order.slice(index + 1) : order.slice(0, Math.max(0, index)).reverse()
    const path = positions[0]
    if (path) choose(path)
  }
  function key(event: KeyboardEvent) {
    if (event.key === 'Escape' && workspaceMenu?.open) {
      workspaceMenu.open = false
      workspaceMenuOpen = false
      workspaceMenu?.querySelector('summary')?.focus()
      event.preventDefault()
      return
    }
    if (workspaceMenuOpen || dialog?.open || event.defaultPrevented || event.altKey || event.metaKey || event.ctrlKey ||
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
  function pathDiff(item: Extract<Item, { type: 'file' }>, other: Item | undefined) {
    const alternate = other?.type === 'file' && other.path === item.path ? other.range : undefined
    void showDiff(item.path, side === 'target' ? item.range : alternate,
      side === 'base' ? item.range : alternate, true)
  }
  async function show(value: NonNullable<typeof panel>) {
    workspaceMenuOpen = false
    if (dialog?.open && panel) backStack.push({ panel: $state.snapshot(panel), scroll: content?.scrollTop ?? 0 })
    panel = value
    await tick()
    if (!dialog?.open) dialog?.showModal()
    if (content) content.scrollTop = 0
    if (value.line !== undefined) content?.querySelector('[data-line="' + value.line + '"]')?.scrollIntoView({ block: 'center' })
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
      const patch = await diff(path ?? null)
      if (request === requestId && panel?.type === 'diff') panel.text = patch || '此范围没有可展示的差异。'
    } catch (reason) { if (request === requestId && panel?.type === 'diff') panel.text = String(reason) }
  }
  function source(path: string, useSide: Side = side) { const file = files.get(path); return (useSide === 'base' ? file?.before : file?.after) ?? undefined }
  function image(path: string, useSide: Side = side) { const file = files.get(path); return (useSide === 'base' ? file?.image_before : file?.image_after) ?? undefined }
  function frameUrl(path: string) {
    const key = view?.mdx?.[path]?.[side]
    const fingerprint = side === 'base' ? model?.base_fingerprint : model?.fingerprint
    if (!key || !fingerprint) return undefined
    return `./mdx/${side}/${key}.json`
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
      rendered.firstElementChild.textContent?.trim() === (activeDocument?.title ?? object?.title)) {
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
    if (related) {
      choose(related)
      const line = entries.find(item => item.side === side && item.line !== null)?.line
      if (line) void tick().then(() => [...(article?.querySelectorAll<HTMLElement>('.knowledge-source') ?? [])]
        .find(source => source.getAttribute('aria-label') === path)
        ?.querySelector('[data-line="' + line + '"]')?.scrollIntoView({block:'center'}))
      return
    }
    const alternate = side === 'base' ? model?.workspace : model?.baseline_workspace
    const historical = entries.flatMap(change => change.objects).find(path => alternate?.objects[path])
    if (historical) { choose(historical, side === 'base' ? 'target' : 'base'); return }
    void showDiff(path)
  }
</script>

<svelte:window onhashchange={restore} onpopstate={restore} onkeydown={key}
  onpointerdown={event => { if (workspaceMenu?.open && event.target instanceof Node && !workspaceMenu.contains(event.target)) workspaceMenu.open = false }} />

{#if view && model}
  <header class="reader-bar">
    {#if onhome}<button onclick={onhome} aria-label="启动首页">‹ 首页</button>{/if}
    <details class="workspace-menu" bind:open={workspaceMenuOpen} bind:this={workspaceMenu}>
      <summary class="project-name">{model.title}<span class="menu-caret" aria-hidden="true">⌄</span></summary>
      <div class="workspace-menu-content">
        <button onclick={() => choose('workspace:versions')}>版本信息</button>
        <button onclick={() => choose(schemaNode)}>组织规范</button>
        {#each workspace?.schema?.documents ?? [] as doc}
          <button onclick={() => choose(documentNode(doc.path))}>{doc.title}</button>
        {/each}
        {#if Object.keys(workspace?.schema?.external ?? {}).length}
          <p class="menu-heading">外部知识</p>
          {#each Object.entries(workspace?.schema?.external ?? {}) as [id, item]}
            <button onclick={() => choose(externalNode(id))}>{item.title}</button>
          {/each}
        {/if}
        <div class="menu-secondary">
          <button onclick={() => show({type:'files'})}>原始文件</button>
          <button onclick={() => show({type:'help'})}>帮助</button>
        </div>
      </div>
    </details>
    <div class="version-controls">
      <button class="version-title" onclick={() => choose('workspace:versions')} title={currentCommit?.id ?? ''}>
        <span class="version-role" class:base-role={side === 'base'}>{side === 'base' ? '基准' : '目标'}</span>
        <span class="version-subject">{currentCommit?.title ?? (side === 'base' ? '空基准' : '未知提交')}</span>
        <span class="menu-caret" aria-hidden="true">›</span>
      </button>
      {#if choices.length > 1}
        <select aria-label="比较基准" title="切换已构建的比较基准" value={currentFolder} onchange={event => selectComparison(event.currentTarget.value)}>
          {#each choices as choice}<option value={choice.path}>{choice.commit?.title ?? '空基准'}{choice.base ? ' · ' + choice.base.slice(0, 7) : ''}</option>{/each}
        </select>
      {/if}
      {#if model.base}<button class="version-switch" aria-pressed={side === 'base'} onclick={() => choose(selected, side === 'base' ? 'target' : 'base')}>{side === 'base' ? '返回目标' : '查看基准'}</button>{/if}
    </div>
    <span class="bar-spacer"></span>
    <div class="global-actions">
      <button onclick={() => show({ type: 'changes' })}>变更</button>
      <button class="check-status" data-status={checkState} onclick={() => show({ type: 'checks' })}>{checkText[checkState]}</button>
    </div>
  </header>
  {#if error}<p class="message error" role="alert">{error}</p>{/if}
  <main class="knowledge-workspace">
    <nav class="knowledge-directory" aria-label="知识目录">
      {#if workspace && !workspace.order_valid && workspace.schema}<p class="message">阅读链无效。以下按目录位置展示。</p>{/if}
      {@render navigation(branches)}
    </nav>
    <article class="knowledge-page manuscript" class:snapshot-base={side === 'base'} aria-label="知识对象" bind:this={article}>
      <div class="knowledge-sheet">
        {#if object}
          <header class="object-title">
            <h1>{#if numbers.get(selected)}<span class="object-number">{numbers.get(selected)}</span>{/if}{object.title}</h1>
            <button class="quiet-action" onclick={() => show({ type: 'file', path: descriptor(selected) })}>原文</button>
          </header>
          {@render fieldList(object.fields, false, otherObject?.fields)}
        {:else if selected === 'workspace:versions'}
          <button class="return-link" onclick={() => choose(lastResearch || order[0] || '')}>‹ 返回研究知识</button>
          <h1>版本信息</h1>
          <div class="version-details">
            {#each [{label:'目标', commit:model.target_commit, active:side === 'target'}, {label:'基准', commit:model.base_commit, active:side === 'base'}] as version}
              <section class="commit-detail">
                <div class="commit-heading">
                  <span class="version-role">{version.label}</span>
                  {#if version.active}<small class="current-version">当前阅读</small>{/if}
                </div>
                <h2>{version.commit?.title ?? '空基准'}</h2>
                {#if version.commit}
                  <p class="commit-meta">{version.commit.author} · <time>{version.commit.time}</time></p>
                  <pre class="commit-message">{version.commit.message}</pre>
                  <dl class="commit-facts">
                    <dt>SHA</dt><dd><code>{version.commit.id}</code><button class="quiet-action" onclick={() => navigator.clipboard.writeText(version.commit?.id ?? '')}>复制</button></dd>
                    {#if version.commit.tags.length}<dt>标签</dt><dd>{version.commit.tags.join('、')}</dd>{/if}
                    <dt>父提交</dt><dd>{#each version.commit.parents as parent}<code>{parent}</code>{:else}无{/each}</dd>
                  </dl>
                {/if}
              </section>
            {/each}
          </div>
          <p class="commit-meta">Claristruct {view.tool_version} · <button class="quiet-action" onclick={() => show({type:'changes'})}>查看变更</button></p>
        {:else if selected === schemaNode && workspace?.schema}
          <button class="return-link" onclick={() => choose(lastResearch || order[0] || '')}>‹ 返回研究知识</button>
          {@render schemaPage()}
        {:else if activeDocument}
          <button class="return-link" onclick={() => choose(lastResearch || order[0] || '')}>‹ 返回研究知识</button>
          <h1>{activeDocument.title}</h1>
          {#if source(activeDocument.path) === undefined}<p>此快照中没有可读取的文档。</p>{:else}{@render documentBody(activeDocument.path)}{/if}
        {:else if activeExternal}
          <button class="return-link" onclick={() => choose(lastResearch || order[0] || '')}>‹ 返回研究知识</button>
          <h1>{activeExternal.title}</h1>
          {@render externalPage(selected.slice(9))}
        {:else}
          <h1>{workspace?.schema ? (selected ? '此快照中没有对应节点' : '工作区暂无可阅读对象') : '此快照缺少有效知识工作区'}</h1>
          <p>可通过检查和原始差异查看当前可用信息。</p>
          <button onclick={() => showDiff()}>完整 Diff</button>
        {/if}
        {#if workspace?.schema && !selected.includes(':')}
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
      {:else if panel.type === 'checks'}完整性检查
      {:else if panel.type === 'files'}原始文件
      {:else if panel.type === 'help'}阅读帮助
      {:else if panel.type === 'object' && panel.path}{workspace?.objects[panel.path]?.title ?? panel.path}
      {:else if panel.type === 'external' && panel.path}{workspace?.schema?.external[panel.path]?.title ?? panel.path}
      {:else}{panel.path ?? '完整 Diff'}{/if}
    </strong><span class="bar-spacer"></span>{#if backStack.length}<button onclick={back}>返回</button>{/if}<button onclick={() => dialog.close()}>关闭</button></header>
    <div class="dialog-content" class:snapshot-base={side === 'base'} bind:this={content}>
      {#if panel.type === 'changes'}
        {#if !panel.path}
          <h2>知识变更 · {model?.knowledge_changes?.length ?? 0}</h2>
          {#each model?.knowledge_changes ?? [] as change}
            <div class="index-file">
              <button class="index-title" onclick={() => openChange(change)}>{change.title}</button><small class="change-status" data-status={change.status}>{changeLabels[change.status]}</small>
              {#if change.fields.length}<small class="change-field-list">{change.fields.join('、')}</small>{/if}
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
            <small class="index-meta">{record.category}{record.via ? ' · ' + record.via : ''}</small>
            {#if record.owner}<button onclick={() => choose(record.owner!)}>{workspace?.objects[record.owner]?.title ?? record.owner}</button>{/if}
            {#if changesByPath.get(path)?.some(change => change.category !== 'excluded')}<button onclick={() => showDiff(path)}>Diff</button>{/if}
          </div>
        {/each}
      {:else if panel.type === 'checks'}
        <p><code>{(side === 'base' ? model?.base : model?.target)?.slice(0, 12)}</code></p>
        <h2>{workspace?.diagnostics.some(item => item.level === 'error') ? '检查发现错误' : workspace?.diagnostics.some(item => item.level === 'unknown') ? '部分检查结果未知' : workspace?.diagnostics.some(item => item.level === 'warning') ? '检查有警告' : workspace?.schema ? '已执行检查未报告异常' : '无法执行完整检查'}</h2>
        {#each Object.entries(checkGroups) as [category, label]}
          {@const issues = workspace?.diagnostics.filter(item => (item.category ?? 'structure') === category) ?? []}
          <details open={issues.length > 0}>
            <summary>{label} · {checkLabels[workspace?.checks?.[category] ?? 'not_run']}{issues.length ? ' · ' + issues.length + ' 项' : ''}</summary>
            {#each issues as item}
              <div class="index-file"><strong class="diagnostic-level" data-status={item.level}>{levels[item.level]}</strong>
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
          {#key url}<MdxFrame {url} packaged={true} title={panel.path} jump={0} marks={[]} onfocus={() => {}} onlink={href => nativeLink(panel?.path ?? '', href)} />{/key}
        {:else}
          <p>此快照暂无可用构建。用 <code>claristruct mdx --help</code> 查看授权构建命令。</p>
          {@render sourceCode(panel.path, null, true)}
        {/if}
      {:else if panel.type === 'code' && panel.path}
        {#if panel.range}<button onclick={() => { if (panel) panel.whole = !panel.whole }}>{panel.whole ? '回到引用范围' : '扩大到整文件'}</button>{/if}
        {@render sourceCode(panel.path, panel.whole ? null : panel.range, true, undefined, panel.fileSide ?? side)}
      {:else if panel.type === 'file' && panel.path}
        {@const useSide = panel.fileSide ?? side}
        {#if model?.base}<button onclick={() => { if (panel) panel.fileSide = useSide === 'base' ? 'target' : 'base' }}>{useSide === 'base' ? '查看目标原文' : '查看基准原文'}</button>{/if}
        {#if image(panel.path, useSide)}<img src={image(panel.path, useSide)} alt={panel.path} />
        {:else}{@render sourceCode(panel.path, null, true, undefined, useSide)}{/if}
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

{#snippet fieldList(fields: Field[], expanded = false, previous?: Field[], context: string[] = [])}
  {#each fields.filter(field => field.display && !['title', 'next'].includes(field.kind)) as field}
    {@const opposite = previous?.find(other => other.name === field.name)}
    {#if field.kind === 'record' && field.label !== field.name && field.items.length}<h2>{field.label}</h2>{/if}
    {#each field.items as item, position}
      {@const itemPath = [...context, field.name, String(position)]}
      {@const matching = model?.item_comparisons?.[side]?.[selected]?.[JSON.stringify(itemPath)]}
      {@const counterpart = matching?.counterpart == null ? undefined : opposite?.items[matching.counterpart]}
      <div class="field-item" class:field-change={!!matching && matching.status !== 'equal'}
        class:change-added={matching?.status === 'added' && side === 'target'}
        class:change-removed={matching?.status === 'added' && side === 'base'}
        class:change-modified={matching?.status === 'modified'}
        class:change-unknown={matching?.status === 'unknown'}
        data-item-path={JSON.stringify(itemPath)}
        title={matching?.status === 'added' ? (side === 'target' ? '新增' : '仅在基准') : matching?.status === 'modified' ? '修改' : undefined}>
      {#if matching?.status === 'unknown'}<small class="comparison-note">无法唯一匹配 · 请对照完整版本</small>
      {:else if matching?.status === 'added' || matching?.status === 'modified'}
        <span class="sr-only">{matching.status === 'modified' ? '修改' : side === 'target' ? '新增' : '仅在基准'}</span>
      {/if}
      {#if item.type === 'text'}
        {#if field.label !== field.name}<h3 class="field-label">{field.label}</h3>{/if}
        <div class="prose" class:object-interface={field.kind === 'interface'}>{@html matching?.status === 'modified' && counterpart?.type === 'text' ? renderChanged(item.text, counterpart.text) : render(item.text)}</div>
      {:else if item.type === 'object'}
        <button class="knowledge-link" onclick={() => show({ type: 'object', path: item.path })}>{workspace?.objects[item.path]?.title ?? item.path} ↗</button>
      {:else if item.type === 'external'}
        <button class="knowledge-link" onclick={() => show({ type: 'external', path: item.id })}>{workspace?.schema?.external[item.id]?.title ?? item.id} ↗</button>
      {:else if item.type === 'record'}
        <section class="knowledge-record" aria-label={field.label}>
          {@render fieldList(item.fields, expanded, counterpart?.type === 'record' ? counterpart.fields : undefined, itemPath)}
        </section>
      {:else if field.kind === 'code'}
        {@render sourceCode(item.path, item.range, expanded, () => pathDiff(item, counterpart))}
      {:else if field.kind === 'interactive' || item.path.toLowerCase().endsWith('.mdx')}
        <p><button class="accent" onclick={() => show({ type: 'mdx', path: item.path })}>{field.label} · {item.path.split('/').at(-1)}</button>
          <button onclick={() => show({ type: 'file', path: item.path })}>MDX 原文</button></p>
      {:else if field.kind === 'document'}
        {@render documentBody(item.path)}
      {:else if image(item.path)}
        <figure><img src={image(item.path)} alt={field.label} /></figure>
      {:else}
        <p><button class="knowledge-link" onclick={() => show({ type: 'file', path: item.path })}>{field.label} · {item.path}</button></p>
      {/if}
      </div>
    {/each}
  {/each}
{/snippet}

{#snippet sourceCode(path: string, range?: Range | null, expanded = false, compare?: () => void, useSide = side)}
  {@const file = files.get(path)}
  <section class="source-file knowledge-source" aria-label={path}>
    <div class="source-path source-header">
      {#if expanded}<code>{path}{range ? ':' + range.start + '–' + range.end : ''}</code>
      {:else}<button class="source-name" onclick={() => show({ type: 'code', path, range })}><code>{path}{range ? ':' + range.start + '–' + range.end : ''}</code></button>{/if}
      <span class="bar-spacer"></span>
      {#if (changesByPath.get(path) ?? []).some(change => change.category !== 'excluded' &&
          (!range || change.side === 'metadata' || (change.side === useSide && change.line !== null && range.start <= change.line && change.line <= range.end)))}
        <button onclick={compare ?? (() => showDiff(path))}>Diff</button>
      {/if}
      {#if !languageFor(path)}<small>纯文本</small>{/if}
      {#if file && source(path, useSide) !== undefined}
        <button onclick={() => navigator.clipboard.writeText(range ? code(file, range, useSide).map(row => row.fragments.map(token => token.text).join('')).join('\n') : source(path, useSide) ?? '')}>复制</button>
      {/if}
    </div>
    {#if source(path, useSide) !== undefined && file}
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
        <span class="line-number">{comparison && row.side === 'base' ? '' : row.number}</span>
        <code>{#each row.fragments as token}<span class={token.kind} class:edited={token.edited}>{#if path.endsWith('.py') && !token.opaque && !token.edited}{#each token.text.split(/([A-Za-z_][A-Za-z_0-9]*)/g) as word, part}{@const definition = part % 2 ? symbol(path, word, row.side) : undefined}{#if definition}<button class="symbol" onclick={() => show({ type: 'code', path: definition.path, range: definition, fileSide: row.side })}>{word}</button>{:else}{word}{/if}{/each}{:else}{token.text}{/if}</span>{/each}</code>
      </div>
    {/each}
  </div>
{/snippet}

{#snippet navigation(nodes: NavNode[])}
  <ul class="navigation-tree">
    {#each nodes as node (node.id)}
      <li>
        <div class="navigation-node" class:root-node={node.id === '.'} class:top-level={!!node.number && !node.number.includes('.')}>
          {#if node.children.length}
            <button class="tree-toggle" aria-expanded={!!expanded[node.id]} aria-label={(expanded[node.id] ? '折叠 ' : '展开 ') + node.title} onclick={() => toggle(node.id)}>{expanded[node.id] ? '▾' : '▸'}</button>
          {/if}
          {#if !node.children.length}<span class="tree-spacer" aria-hidden="true"></span>{/if}
          <button class="tree-label" class:current={selected === node.id} aria-current={selected === node.id ? 'page' : undefined} onclick={() => choose(node.id)}>
            {#if node.number}<span class="tree-number">{node.number}</span>{/if}
            <span class="tree-title">{node.id === '.' ? '研究总览' : node.title}</span>
            {#if changedNodes.has(node.id)}<span class="change-dot" data-status={changedNodes.get(node.id)} title={changeLabels[changedNodes.get(node.id)!]} aria-label={changeLabels[changedNodes.get(node.id)!]}></span>{/if}
          </button>
        </div>
        {#if expanded[node.id] && node.children.length}{@render navigation(node.children)}{/if}
      </li>
    {/each}
  </ul>
{/snippet}

{#snippet documentBody(path: string)}
  {@const current = source(path)}
  {@const previous = source(path, side === 'base' ? 'target' : 'base')}
  {@const documentChanged = current !== previous && previous !== undefined && current !== undefined}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="prose document-prose" class:document-changed={documentChanged} onclick={event => {
    const link = (event.target as HTMLElement).closest<HTMLAnchorElement>('a[data-reference]')
    if (link) { event.preventDefault(); nativeLink(path, link.dataset.reference ?? '') }
  }}>
    {@html renderDocument(path)}
  </div>
  <div class="document-actions">
    <button class="quiet-action" onclick={() => show({ type: 'file', path })}>原文</button>
    {#if changesByPath.has(path)}
      <button class="quiet-action" onclick={() => showDiff(path)}>Diff</button>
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
