<script lang="ts">
  import { onMount, tick } from 'svelte'
  import MdxFrame from './MdxFrame.svelte'
  import { codeRows } from './codelines'
  import { diff, load, referencePath, render, submit, type Field, type File, type Range, type Side, type View } from './reader'

  let { onhome }: { onhome?: () => void } = $props()
  let view = $state.raw<View>()
  let side = $state<Side>('target')
  let selected = $state('')
  let base = $state('auto')
  let target = $state('worktree')
  let pending = $state(false)
  let error = $state('')
  let article = $state<HTMLElement>()
  let dialog: HTMLDialogElement
  let panel = $state<{ type: 'changes' | 'settings' | 'checks' | 'object' | 'external' | 'mdx' | 'code' | 'reverse' | 'file' | 'diff' | 'link'; path?: string; line?: number; range?: Range | null; text?: string; record?: Field[] }>()
  let requestId = 0
  const model = $derived(view?.model)
  const workspace = $derived(side === 'base' ? model?.baseline_workspace : model?.workspace)
  const object = $derived(workspace?.objects[selected])
  const order = $derived(workspace?.order ?? [])
  const index = $derived(order.indexOf(selected))
  const files = $derived(new Map(model?.files.map(file => [file.path, file])))
  const definitions = $derived(side === 'target' ? model?.definitions : model?.base_definitions)
  const changesByPath = $derived.by(() => {
    const groups = new Map<string, NonNullable<typeof model>['changes']>()
    for (const change of model?.changes ?? []) {
      const group = groups.get(change.path) ?? []
      group.push(change)
      groups.set(change.path, group)
    }
    return groups
  })
  const changedObjects = $derived(new Set(model?.changes.flatMap(change => change.objects)))
  const objectChanges = $derived(model?.changes.filter(change => change.objects.includes(selected)) ?? [])

  function restore() {
    const hash = new URLSearchParams(window.location.hash.slice(1))
    side = hash.get('side') === 'base' && !!view?.model.base ? 'base' : 'target'
    const path = hash.get('object')
    const ws = side === 'target' ? view?.model.workspace : view?.model.baseline_workspace
    selected = path && ws?.objects[path] ? path : ws?.order[0] ?? ''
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
    selected = ws?.objects[path] ? path : ws?.order[0] ?? ''
    side = useSide
    history.pushState(null, '', '#' + new URLSearchParams({ object: selected, side }))
    article?.scrollTo({ top: 0 })
    if (dialog?.open) dialog.close()
  }
  function move(amount: number, onlyChanges = false) {
    const positions = amount > 0 ? order.slice(index + 1) : order.slice(0, Math.max(0, index)).reverse()
    const path = onlyChanges ? positions.find(path => changedObjects.has(path)) : positions[0]
    if (path) choose(path)
  }
  function key(event: KeyboardEvent) {
    if (dialog?.open || event.altKey || event.metaKey || event.ctrlKey ||
      (event.target instanceof HTMLElement && event.target.closest('button, input, textarea, select, a, [contenteditable]'))) return
    if (event.key === 'j' || event.key === 'k') move(event.key === 'j' ? 1 : -1, event.shiftKey)
  }
  function depth(path: string) {
    let result = 0
    for (let parent = workspace?.objects[path]?.parent; parent; parent = workspace?.objects[parent]?.parent) result++
    return result
  }
  async function show(value: NonNullable<typeof panel>) {
    panel = value
    await tick()
    if (!dialog?.open) dialog?.showModal()
  }
  async function showDiff(path?: string) {
    if (!view) return
    const request = ++requestId
    await show({ type: 'diff', path, text: '正在读取差异…' })
    try {
      const patch = await diff(view, path ?? null)
      if (request === requestId && panel?.type === 'diff') panel.text = patch || '此范围没有可展示的差异。'
    } catch (reason) { if (request === requestId && panel?.type === 'diff') panel.text = String(reason) }
  }
  function source(path: string) { const file = files.get(path); return (side === 'base' ? file?.before : file?.after) ?? undefined }
  function image(path: string) { const file = files.get(path); return (side === 'base' ? file?.image_before : file?.image_after) ?? undefined }
  function frameUrl(path: string) {
    const key = view?.mdx?.[path]?.[side]
    const fingerprint = side === 'base' ? model?.base_fingerprint : model?.fingerprint
    if (!key || !fingerprint) return undefined
    return view?.static_site ? `./mdx/${side}/${key}.json` : `./api/mdx-frame/${side}/${fingerprint}/${key}`
  }
  function renderDocument(path: string) {
    const html = render(source(path) ?? '', raw => {
      const target = referencePath(path, raw)?.path
      return target ? image(target) : undefined
    })
    const rendered = new DOMParser().parseFromString(html, 'text/html').body
    if (rendered.firstElementChild?.tagName === 'H1' &&
      rendered.firstElementChild.textContent?.trim() === object?.title) {
      rendered.firstElementChild.remove()
    }
    return rendered.innerHTML
  }
  function nativeLink(document: string, raw: string) {
    if (/^https?:\/\//i.test(raw)) { void show({ type: 'link', path: raw }); return }
    const ref = referencePath(document, raw)
    if (!ref) return
    const coverage = workspace?.coverage[ref.path]
    if (!coverage || coverage.category === 'ignored') return
    const range = ref.label ? (side === 'base' ? model?.base_labels : model?.labels)?.[ref.path + '#' + ref.label] : undefined
    void show(range ? { type: 'code', path: ref.path, range } : { type: 'file', path: ref.path })
  }
  function code(file: File, range: Range | null | undefined) {
    const changes = changesByPath.get(file.path) ?? []
    return codeRows(file, changes, (rowSide, number) => rowSide === side &&
      (!range || (range.start <= number && number <= range.end)), side === 'base')
  }
  function symbol(path: string, word: string) {
    const local = definitions?.[path]?.filter(definition => definition.name === word) ?? []
    if (local.length === 1) return local[0]
    if (local.length > 1) return undefined
    const uses = new Set(workspace?.dependencies.filter(dep => dep.source === path && dep.target && dep.status !== 'reexport').map(dep => dep.target!))
    const possible = [...uses].flatMap(target => definitions?.[target]?.filter(definition => definition.name === word) ?? [])
    return possible.length === 1 ? possible[0] : undefined
  }
  function selectChange(path: string) {
    const entries = changesByPath.get(path) ?? []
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
        <datalist id="versions"><option value="HEAD"></option><option value="auto"></option><option value="empty"></option><option value="worktree"></option>
          {#each model.refs as ref}<option value={ref.id}>{ref.names || ref.subject}</option>{/each}
        </datalist>
      </form>
    {/if}
  </header>
  <div class="reading-tools">
    <span class="versions" title={`${model.base ?? 'empty'} → ${model.target ?? model.fingerprint}`}>
      {#if view.static_site}静态快照 {/if}<code>{model.base?.slice(0, 8) ?? '空基准'}</code> → <code>{model.target?.slice(0, 8) ?? '工作区 ' + model.fingerprint.slice(0, 8)}</code>
    </span>
    <span class="bar-spacer"></span>
    <button aria-pressed={side === 'target'} onclick={() => choose(selected, 'target')}>目标知识</button>
    <button aria-pressed={side === 'base'} disabled={!model.base} onclick={() => choose(selected, 'base')}>基准知识</button>
    <button onclick={() => show({ type: 'changes' })}>变更索引 · {model.changes.length}</button>
    <button onclick={() => show({ type: 'settings' })}>工作区规范</button>
    <button onclick={() => show({ type: 'checks' })}>检查 · {workspace?.diagnostics.length ?? 0}</button>
    {#if !view.static_site}<button onclick={() => update('inspect')} disabled={pending}>检查快照</button><button onclick={() => update('refresh')} disabled={pending}>刷新</button>{/if}
  </div>
  {#if error}<p class="message error" role="alert">{error}</p>{/if}
  {#if view.changed}<p class="message" role="status">工作区已变化，当前仍显示固定快照。<button onclick={() => update('refresh')}>刷新快照</button></p>{/if}
  <main class="knowledge-workspace">
    <nav class="knowledge-directory" aria-label="知识目录">
      <h2>知识目录</h2>
      {#if workspace && !workspace.order_valid && workspace.schema}<p class="message">阅读链无效。以下按目录位置展示。</p>{/if}
      {#each order as path (path)}
        <button class:current={selected === path} aria-current={selected === path ? 'page' : undefined}
          style:padding-inline-start={8 + Math.min(depth(path), 8) * 14 + 'px'} onclick={() => choose(path)}>
          {#if changedObjects.has(path)}<span class="change-dot" aria-label="有变更"></span>{/if}
          {workspace?.objects[path]?.title ?? path}
        </button>
      {/each}
    </nav>
    <article class="knowledge-page manuscript" aria-label="知识对象" bind:this={article}>
      <div class="knowledge-sheet">
        {#if object}
          <div class="object-location"><code>{selected}</code>{#if objectChanges.length}<button onclick={() => show({ type: 'changes', path: selected })}>此对象变更 · {objectChanges.length}</button>{/if}</div>
          <h1>{object.title}</h1>
          {@render fieldList(object.fields)}
          <footer class="page-controls">
            <button onclick={() => move(-1)} disabled={index <= 0}>← 上一对象</button>
            <button onclick={() => move(1)} disabled={index < 0 || index >= order.length - 1}>下一对象 →</button>
            <span class="bar-spacer"></span>
            <button onclick={() => move(-1, true)} disabled={!order.slice(0, Math.max(0, index)).some(path => changedObjects.has(path))}>上一变更</button>
            <button onclick={() => move(1, true)} disabled={!order.slice(index + 1).some(path => changedObjects.has(path))}>下一变更</button>
          </footer>
        {:else}
          <h1>{workspace?.schema ? '工作区暂无可阅读对象' : '此快照缺少有效知识工作区'}</h1>
          <p>可通过检查和原始差异查看当前可用信息。</p>
          <button onclick={() => showDiff()}>完整 Diff</button>
        {/if}
      </div>
    </article>
  </main>
{:else if error}
  <p class="message error" role="alert">{error}</p>
{:else}
  <p class="message" role="status">正在读取 Git 快照…</p>
{/if}

<dialog class="knowledge-dialog" bind:this={dialog} onclose={() => { panel = undefined; requestId++ }}>
  {#if panel}
    <header class="dialog-bar"><strong>
      {#if panel.type === 'changes'}变更索引
      {:else if panel.type === 'settings'}工作区规范
      {:else if panel.type === 'checks'}完整性检查
      {:else if panel.type === 'reverse'}反向关联
      {:else if panel.type === 'object' && panel.path}{workspace?.objects[panel.path]?.title ?? panel.path}
      {:else if panel.type === 'external' && panel.path}{workspace?.schema?.external[panel.path]?.title ?? panel.path}
      {:else}{panel.path ?? '完整 Diff'}{/if}
    </strong><span class="bar-spacer"></span><button onclick={() => dialog.close()}>关闭</button></header>
    <div class="dialog-content">
      {#if panel.type === 'changes'}
        <button onclick={() => showDiff()}>完整 Diff</button>
        {#each [...changesByPath] as [path, entries]}
          {@const selectedChanges = panel.path ? entries.filter(change => change.objects.includes(panel?.path ?? '')) : entries}
          {#if selectedChanges.length}
            <div class="index-file">
              <button onclick={() => selectChange(path)}>{path}</button>
              <small>{selectedChanges.map(change => change.category).filter((kind, i, list) => list.indexOf(kind) === i).join(' · ')} · {selectedChanges.length}</small>
              {#if selectedChanges.some(change => change.category !== 'excluded')}<button onclick={() => showDiff(path)}>文件 Diff</button>{/if}
              {#each model?.renames.filter(([from, to]) => from === path || to === path) ?? [] as [from, to]}<small>Git 重命名候选 {from} → {to}</small>{/each}
            </div>
          {/if}
        {/each}
      {:else if panel.type === 'settings'}
        {#each ['claristruct.toml', '.claristructignore', selected === '.' ? 'knowledge.toml' : selected + '/knowledge.toml'] as path}
          {#if source(path) !== undefined}<details><summary>{path}</summary><pre>{source(path)}</pre></details>{/if}
        {/each}
        {#if workspace?.schema}<details><summary>有序 Schema</summary><pre>{JSON.stringify(workspace.schema.fields, null, 2)}</pre></details>{/if}
        <details open><summary>文件归属和覆盖</summary>
          {#each Object.entries(workspace?.coverage ?? {}) as [path, record]}
            <div class="index-file"><code>{path}</code> · {record.category}{#if record.owner}<button onclick={() => choose(record.owner!)}>{record.owner}</button>{/if}{#if record.via}<small> 经 {record.via}</small>{/if}</div>
          {/each}
        </details>
        <details><summary>Python 依赖</summary>
          {#each workspace?.dependencies ?? [] as dependency}
            <p><code>{dependency.source}:{dependency.line}</code> · {dependency.import} · {dependency.status}
              {#if dependency.owner}<button onclick={() => show({ type: 'object', path: dependency.owner! })}>{dependency.owner}</button>{/if}</p>
          {/each}
        </details>
      {:else if panel.type === 'checks'}
        {#each workspace?.diagnostics ?? [] as item}
          <div class="index-file"><strong>{item.level}</strong> · <button onclick={() => {
            const owner = workspace?.coverage[item.path]?.owner
            if (owner) choose(owner)
            else void show({ type: 'file', path: item.path })
          }}>{item.path}</button><p>{item.detail}</p></div>
        {:else}<p>当前快照无已报告诊断。</p>{/each}
      {:else if panel.type === 'object' && panel.path}
        {@const related = workspace?.objects[panel.path]}
        <p>{related?.interface ?? '对象未声明接口。'}</p>
        {#if related}<button onclick={() => choose(related.path)}>打开知识对象</button>{/if}
      {:else if panel.type === 'external' && panel.path}
        {@const external = workspace?.schema?.external[panel.path]}
        <p>{external?.scope}</p>
        {#if external?.source}<a href={external.source} target="_blank" rel="noreferrer noopener">查看来源</a>{/if}
      {:else if panel.type === 'link' && panel.path}
        <a href={panel.path} target="_blank" rel="noreferrer noopener">在新标签页打开</a>
      {:else if panel.type === 'mdx' && panel.path}
        {@const url = frameUrl(panel.path)}
        {#if url && view}
          {#key url}<MdxFrame {url} packaged={view.static_site} title={panel.path} jump={0} marks={[]} onfocus={() => {}} onlink={href => nativeLink(panel?.path ?? '', href)} />{/key}
        {:else}
          <p>此快照暂无可用构建。用 <code>claristruct mdx --help</code> 查看授权构建命令。</p>
          <pre>{source(panel.path)}</pre>
        {/if}
      {:else if panel.type === 'reverse' && panel.path}
        {#each workspace?.references[panel.path] ?? [] as use}
          {#if panel.line === undefined || !use.range || (use.range.start <= panel.line && panel.line <= use.range.end)}
            <p><button onclick={() => choose(use.object)}>{workspace?.objects[use.object]?.title ?? use.object}</button> · {use.field}</p>
          {/if}
        {:else}<p>暂无此文件的显式知识引用。</p>{/each}
      {:else if panel.type === 'code' && panel.path}
        {#if panel.record}
          {@render fieldList(panel.record, true)}
          {@const input = panel.range}
          {#if input}<p>原引用范围 {input.start}–{input.end}</p>{/if}
          {@render sourceCode(panel.path, null, undefined, true)}
        {:else}
          {@const owner = workspace?.coverage[panel.path]?.owner}
          {#if owner}<p>{workspace?.objects[owner]?.interface}</p><button onclick={() => choose(owner)}>打开所属知识对象</button>{/if}
          {@render sourceCode(panel.path, panel.range, undefined, true)}
        {/if}
      {:else if panel.type === 'file' && panel.path}
        {#if image(panel.path)}<img src={image(panel.path)} alt={panel.path} />
        {:else}<pre>{source(panel.path) ?? files.get(panel.path)?.identity ?? '当前快照无可显示内容。'}</pre>{/if}
      {:else if panel.type === 'diff'}
        <pre class="raw-diff">{panel.text}</pre>
      {/if}
    </div>
  {/if}
</dialog>

{#snippet fieldList(fields: Field[], expanded = false)}
  {#each fields.filter(field => field.display && !['title', 'next'].includes(field.kind)) as field}
    {#each field.items as item}
      {#if item.type === 'text'}
        {#if field.label !== field.name}<h3 class="field-label">{field.label}</h3>{/if}
        <div class="prose" class:object-interface={field.kind === 'interface'}>{@html render(item.text)}</div>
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
        {@render sourceCode(item.path, item.range, fields, expanded)}
      {:else if field.kind === 'interactive' || item.path.toLowerCase().endsWith('.mdx')}
        <p><button class="accent" onclick={() => show({ type: 'mdx', path: item.path })}>{field.label} · {item.path.split('/').at(-1)}</button></p>
      {:else if field.kind === 'document'}
        <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
        <div class="prose" onclick={event => {
          const link = (event.target as HTMLElement).closest<HTMLAnchorElement>('a[data-reference]')
          if (link) { event.preventDefault(); nativeLink(item.path, link.dataset.reference ?? '') }
        }}>
          {@html renderDocument(item.path)}
        </div>
      {:else if image(item.path)}
        <figure><img src={image(item.path)} alt={field.label} /></figure>
      {:else}
        <p><button onclick={() => show({ type: 'file', path: item.path })}>{field.label} · {item.path}</button></p>
      {/if}
    {/each}
  {/each}
{/snippet}

{#snippet sourceCode(path: string, range?: Range | null, fields?: Field[], expanded = false)}
  {@const file = files.get(path)}
  <section class="source-file knowledge-source" aria-label={path}>
    <div class="source-path">
      <code>{path}{range ? ':' + range.start + '–' + range.end : ''}</code>
      {#if (changesByPath.get(path) ?? []).some(change => change.category !== 'excluded')}
        <button onclick={() => showDiff(path)}>Diff</button>
      {/if}
      {#if !expanded}<button onclick={() => show({ type: 'code', path, range, record: fields })}>深入阅读</button>{/if}
    </div>
    {#if file}
      <div class="code-window">
        {#each code(file, range) as row (row.number)}
          <div class="code-line" class:diff-add={row.change && row.side === 'target'} class:diff-remove={row.change && row.side === 'base'}>
            <span class="sign">{row.change ? row.side === 'target' ? '+' : '−' : ''}</span>
            <button class="line-number" aria-label={'反向关联，第 ' + row.number + ' 行'} onclick={() => show({ type: 'reverse', path, line: row.number })}>{row.number}</button>
            <code>{#each row.fragments as token}<span class={token.kind} class:edited={token.edited}>{#if !token.opaque && !token.edited}{#each token.text.split(/([A-Za-z_][A-Za-z_0-9]*)/g) as word, part}{@const definition = part % 2 ? symbol(path, word) : undefined}{#if definition}<button class="symbol" onclick={() => show({ type: 'code', path: definition.path, range: definition })}>{word}</button>{:else}{word}{/if}{/each}{:else}{token.text}{/if}</span>{/each}</code>
          </div>
        {/each}
      </div>
    {/if}
  </section>
{/snippet}
