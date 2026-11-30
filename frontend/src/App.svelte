<script lang="ts">
  import { onMount, tick, untrack } from 'svelte'
  import { SvelteMap } from 'svelte/reactivity'
  import Knowledge from './Knowledge.svelte'
  import ConnectionLines from './ConnectionLines.svelte'
  import { blob, documentPreview, headingSlug, patch, rawUrl, renderMarkdown, snapshot, sourceSlice, structure, symbolKey, update } from './reader'
  import type { Action, BlobInfo, Change, Entry, Side, Snapshot, Structure, SymbolInfo } from './reader'

  let space = $state<Snapshot>()
  let side = $state<Side>('target')
  let scope = $state<{ id: number; symbol?: number }>()
  let focus = $state<{ side: Side; entry: Entry; symbol?: number }>()
  let tab = $state<'context' | 'original' | 'diff'>('context')
  let startupError = $state('')
  let actionError = $state('')
  let busy = $state(false)
  let reviewOpen = $state(false)
  let reference = $state('')
  let raw = $state<BlobInfo>()
  let rawError = $state('')
  let readingBlob = $state(false)
  let diffText = $state<string>()
  let diffError = $state('')
  let chosenChange = $state<number>()
  let surface = $state<HTMLElement>()
  let doc = $state<HTMLElement>()
  let panel = $state<HTMLElement>()
  let panelBody = $state<HTMLElement>()
  let sequence = 0
  let diffSequence = 0

  const indexes = new SvelteMap<string, Structure>()
  const previews = new SvelteMap<string, ReturnType<typeof documentPreview>>()
  const errors = new SvelteMap<string, string>()
  const inflight = new Set<string>()

  const key = (token: string, version: Side, id: number) => token + '/' + version + '/' + id
  const markdown = (entry: Entry) => entry.kind === 'file' && /\.(md|markdown)$/i.test(entry.name)
  const python = (entry: Entry) => entry.kind === 'file' && entry.name.endsWith('.py')

  onMount(() => {
    snapshot().then(data => { space = data }).catch(reason => startupError = reason.message)
  })

  const targetEntries = $derived(space?.entries ?? [])
  const baseEntries = $derived(space?.base?.entries ?? [])
  const entries = $derived(side === 'target' ? targetEntries : baseEntries)
  const targetMap = $derived(new Map(targetEntries.map(entry => [entry.id, entry])))
  const baseMap = $derived(new Map(baseEntries.map(entry => [entry.id, entry])))
  const map = $derived(side === 'target' ? targetMap : baseMap)
  const children = $derived.by(() => {
    const tree = new Map<number | null, Entry[]>()
    for (const entry of entries) {
      const items = tree.get(entry.parent) ?? []
      items.push(entry)
      tree.set(entry.parent, items)
    }
    return tree
  })
  const getChildren = (id: number | null) => children.get(id) ?? []
  const current = $derived(scope ? map.get(scope.id) : undefined)
  const scopeIndex = $derived(current && space ? indexes.get(key(space.token, side, current.id)) : undefined)
  const scopeSymbol = $derived(scope?.symbol !== undefined ? scopeIndex?.symbols[scope.symbol] : undefined)

  const breadcrumbs = $derived.by(() => {
    const chain: Entry[] = []
    let item = current
    while (item) {
      chain.unshift(item)
      item = item.parent === null ? undefined : map.get(item.parent)
    }
    return chain
  })

  function group(entry: Entry) {
    let last = entry
    let name = entry.name
    while (true) {
      const items = getChildren(last.id)
      if (items.length !== 1 || items[0].kind !== 'directory') break
      last = items[0]
      name += '/' + last.name
    }
    return { entry: last, name, children: getChildren(last.id) }
  }

  const direct = $derived(current?.kind === 'file' ? [current] : getChildren(current?.id ?? null))
  const groups = $derived(direct.filter(entry => entry.kind === 'directory').map(group))
  const local = $derived(direct.filter(entry => entry.kind !== 'directory'))
  const visible = $derived([...local, ...groups.flatMap(group => group.children.filter(entry => entry.kind !== 'directory'))])
  const review = $derived(space?.reading)
  const pending = $derived(new Set(review?.pending ?? []))
  const excluded = $derived(new Set(review?.excluded ?? []))
  const pendingEvents = $derived(new Set(review?.events ?? []))
  const visibleChanges = $derived((space?.changes ?? []).filter(([, change]) => {
    const previous = change.old === null ? undefined : baseMap.get(change.old)
    const target = change.new === null ? undefined : targetMap.get(change.new)
    const here = (item: Entry | undefined) => item && (!current || item.path === current.path || item.path.startsWith(current.path + '/'))
    return side === 'base' ? here(previous) : here(target) || here(previous)
  }))
  const removed = $derived(side === 'target' ? visibleChanges.filter(([, change]) => change.new === null || change.kind === 'excluded' || change.kind === 'moved' && change.old !== null &&
    (current === undefined || baseMap.get(change.old)?.path.startsWith(current.path + '/'))) : [])
  const focusIndex = $derived(space && focus ? indexes.get(key(space.token, focus.side, focus.entry.id)) : undefined)
  const focusIndexError = $derived(space && focus ? errors.get(key(space.token, focus.side, focus.entry.id)) : undefined)
  const symbol = $derived(focus?.symbol !== undefined ? focusIndex?.symbols[focus.symbol] : undefined)
  const edges = $derived.by(() => {
    if (focus?.side !== side || !focusIndex) return []
    const files = new Map<number, boolean>()
    for (const item of focusIndex.imports) for (const target of item.targets) {
      files.set(target.file, files.get(target.file) !== false && target.evidence === 'repository candidate')
    }
    return [...files].map(([file, candidate]) => ({ file, candidate }))
  })
  const links = $derived(new Set(edges.map(edge => edge.file)))
  const focusChanges = $derived((space?.changes ?? []).filter(([, change]) =>
    focus && (focus.side === 'target' ? change.new : change.old) === focus.entry.id))
  const targetPaths = $derived(new Map(targetEntries.filter(entry => entry.valid_path).map(entry => [entry.path, entry])))
  const basePaths = $derived(new Map(baseEntries.filter(entry => entry.valid_path).map(entry => [entry.path, entry])))
  const byFile = $derived.by(() => {
    const changes = new Map<number, string[]>()
    for (const [, change] of space?.changes ?? []) {
      const id = side === 'target' ? change.new : change.old
      if (id !== null) changes.set(id, [...(changes.get(id) ?? []), change.kind])
    }
    return changes
  })
  const selectedChange = $derived(focusChanges.find(([id]) => id === chosenChange) ?? focusChanges[0])
  const beforeId = $derived(selectedChange?.[1].old)
  const afterId = $derived(selectedChange?.[1].new)
  const before = $derived(space && beforeId != null ? indexes.get(key(space.token, 'base', beforeId)) : undefined)
  const after = $derived(space && afterId != null ? indexes.get(key(space.token, 'target', afterId)) : undefined)
  const scopePending = $derived(targetEntries.filter(entry => pending.has(entry.id) && (!current || entry.path === current.path || entry.path.startsWith(current.path + '/'))))

  function loadIndex(project: Snapshot, version: Side, entry: Entry) {
    const id = key(project.token, version, entry.id)
    if (!python(entry) || indexes.has(id) || errors.has(id) || inflight.has(id)) return
    inflight.add(id)
    void structure(project.token, version, entry.id).then(value => {
      if (space?.token === project.token) indexes.set(id, value)
    }).catch(reason => {
      if (space?.token === project.token) errors.set(id, reason.message)
    }).finally(() => inflight.delete(id))
  }

  $effect(() => {
    const project = space
    const version = side
    const files = visible
    if (!project) return
    untrack(() => {
      for (const entry of files) {
        loadIndex(project, version, entry)
        if (version === 'target' && project.base && python(entry) && entry.valid_path) {
          const previous = basePaths.get(entry.path)
          if (previous) loadIndex(project, 'base', previous)
        }
        if (!markdown(entry)) continue
        const id = key(project.token, version, entry.id)
        if (inflight.has(id) || previews.has(id) || errors.has(id)) continue
        inflight.add(id)
        void blob(project, version, entry).then(value => {
          if (space?.token === project.token && value.kind === 'text') previews.set(id, documentPreview(value.text))
        }).catch(reason => {
          if (space?.token === project.token) errors.set(id, reason.message)
        }).finally(() => inflight.delete(id))
      }
    })
  })

  function changeSide(version: Side) {
    const oldPath = current?.path
    side = version
    const replacement = (version === 'target' ? targetEntries : baseEntries).find(entry => entry.path === oldPath)
    scope = replacement ? { id: replacement.id } : undefined
  }

  function enter(entry: Entry, object?: SymbolInfo) {
    scope = { id: entry.id, symbol: object?.id }
  }

  function clear() {
    sequence++
    diffSequence++
    focus = undefined
    raw = undefined
    diffText = undefined
    chosenChange = undefined
  }

  async function select(entry: Entry, object?: SymbolInfo, version: Side = side, name?: string | null, fragment?: string) {
    const project = space
    if (!project) return
    const id = ++sequence
    diffSequence++
    focus = { side: version, entry, symbol: object?.id }
    tab = 'context'
    raw = undefined
    rawError = ''
    diffText = undefined
    diffError = ''
    chosenChange = undefined
    readingBlob = false
    await tick()
    if (id !== sequence) return
    panelBody?.scrollTo(0, 0)
    if (matchMedia('(max-width: 980px)').matches) panel?.scrollIntoView({ block: 'start' })
    if (python(entry)) {
      loadIndex(project, version, entry)
      if (version === 'target' && project.base && entry.valid_path) {
        const previous = basePaths.get(entry.path)
        if (previous) loadIndex(project, 'base', previous)
      }
    }
    if (name && python(entry)) {
      try {
        const source = indexes.get(key(project.token, version, entry.id)) ?? await structure(project.token, version, entry.id)
        if (id !== sequence || space?.token !== project.token) return
        indexes.set(key(project.token, version, entry.id), source)
        const matches = source.symbols.filter(symbol => symbol.parent === null && symbol.name === name)
        if (!source.partial && matches.length === 1) focus = { side: version, entry, symbol: matches[0].id }
      } catch {
        // The index loader reports the error and original bytes remain accessible.
      }
    }
    if (entry.kind !== 'directory' && entry.kind !== 'submodule') await readOriginal(id, project, version, entry)
    if (fragment && id === sequence) {
      await tick()
      const headings = Array.from(doc?.querySelectorAll('h1,h2,h3,h4,h5,h6') ?? [])
      headings.find(heading => headingSlug(heading.textContent ?? '') === fragment)?.scrollIntoView({ block: 'nearest' })
    }
  }

  async function readOriginal(id: number, project: Snapshot, version: Side, entry: Entry) {
    readingBlob = true
    try {
      const result = await blob(project, version, entry)
      if (id === sequence && space?.token === project.token) raw = result
    } catch (error) {
      if (id === sequence) rawError = (error as Error).message
    } finally {
      if (id === sequence) readingBlob = false
    }
  }

  function linkedFile(id: number, name: string | null, version: Side = side) {
    const entry = (version === 'target' ? targetMap : baseMap).get(id)
    if (entry) void select(entry, undefined, version, name)
  }

  function showOriginal(id: number, version: Side) {
    linkedFile(id, null, version)
    tab = 'original'
  }

  async function openDiff(id: number, change: Change) {
    const project = space
    if (!project) return
    const sequence = ++diffSequence
    chosenChange = id
    tab = 'diff'
    diffText = undefined
    diffError = ''
    if (change.old !== null) {
      const entry = baseMap.get(change.old)
      if (entry) loadIndex(project, 'base', entry)
    }
    if (change.new !== null) {
      const entry = targetMap.get(change.new)
      if (entry) loadIndex(project, 'target', entry)
    }
    try {
      const text = await patch(project.token, id)
      if (sequence === diffSequence) diffText = text
    } catch (error) {
      if (sequence === diffSequence) diffError = (error as Error).message
    }
  }

  function jumpChange(id: number, change: Change) {
    const entry = change.new === null ? (change.old === null ? undefined : baseMap.get(change.old)) : targetMap.get(change.new)
    if (!entry) return
    void select(entry, undefined, change.new === null ? 'base' : 'target')
    void openDiff(id, change)
  }

  function followDocument(event: MouseEvent) {
    const link = (event.target as HTMLElement).closest<HTMLAnchorElement>('a')
    if (!link || !focus) return
    if (link.getAttribute('aria-disabled') === 'true') event.preventDefault()
    if (link.dataset.entry !== undefined) {
      event.preventDefault()
      const entry = (focus.side === 'target' ? targetMap : baseMap).get(Number(link.dataset.entry))
      if (entry) void select(entry, undefined, focus.side, null, link.dataset.fragment)
    }
  }

  async function write(action: Action) {
    if (!space || busy) return
    busy = true
    actionError = ''
    try {
      const path = current?.path
      const next = await update(space.token, action)
      if (space.token !== next.token) {
        clear()
        indexes.clear()
        previews.clear()
        errors.clear()
        side = 'target'
        const replacement = next.entries.find(entry => entry.path === path)
        scope = replacement ? { id: replacement.id } : undefined
      }
      space = next
      if (action.action === 'open') reference = ''
    } catch (error) {
      actionError = (error as Error).message
    } finally {
      busy = false
    }
  }

  function confirmScope() {
    if (window.confirm('Confirm that you reviewed the entire original content of every pending file in this scope?')) {
      void write({ action: 'confirm_scope', directory: current?.kind === 'directory' ? current.id : null })
    }
  }

  function advance() {
    if (window.confirm('Save this commit as the project reading baseline?')) void write({ action: 'advance' })
  }

  const part = (s: SymbolInfo) => s.span.start + ':' + s.span.end
  const confirmed = $derived(focus?.side === 'target' ? review?.parts[focus.entry.id] ?? [] : [])
  const focusInMap = $derived(focus?.side === side && visible.some(entry => entry.id === focus!.entry.id))
  const symbolPresent = $derived(symbol && focusInMap && symbol.preview && (scope?.symbol === symbol.parent || symbol.parent === null))

  function relationsFor(entry: Entry) {
    if (!space?.base || !entry.valid_path) return []
    const previous = basePaths.get(entry.path)
    const target = targetPaths.get(entry.path)
    if (!previous || !target) return []
    const a = indexes.get(key(space.token, 'base', previous.id))
    const b = indexes.get(key(space.token, 'target', target.id))
    return a && b ? relationDelta(a, b) : []
  }

  function semanticDelta() {
    const previous = beforeId == null ? undefined : baseMap.get(beforeId)
    const target = afterId == null ? undefined : targetMap.get(afterId)
    if ((previous && python(previous) && !before) || (target && python(target) && !after)) return []
    if (!before && !after) return []
    if (before?.partial || after?.partial) return ['Partial syntax. Use the original and text patch for comparison.']
    const results: string[] = []
    const old = before?.symbols ?? []
    const next = after?.symbols ?? []
    const ids = [...new Set([...old.map(s => symbolKey(before!, s)), ...next.map(s => symbolKey(after!, s))])]
    for (const name of ids) {
      const a = old.filter(s => symbolKey(before!, s) === name)
      const b = next.filter(s => symbolKey(after!, s) === name)
      if (a.length > 1 || b.length > 1) {
        results.push('Ambiguous definitions · ' + name)
      } else if (!a.length) {
        results.push('Added · ' + name)
      } else if (!b.length) {
        results.push('Removed · ' + name)
      } else if (a[0].signature !== b[0].signature || a[0].decorators.join('\n') !== b[0].decorators.join('\n')) {
        results.push('Interface changed · ' + name)
      } else if (a[0].digest !== b[0].digest) {
        results.push('Content changed · ' + name)
      }
    }
    return [...results, ...relationDelta(before, after)]
  }

  function relationDelta(before?: Structure, after?: Structure) {
    if ((!before && !after) || before?.partial || after?.partial) return []
    const results: string[] = []
    const refs = (index: Structure | undefined, map: Map<number, Entry>) => new Set(index?.imports.flatMap(item => [
      item.statement,
      ...item.targets.map(target => item.statement + ' → ' + (map.get(target.file)?.path ?? 'unavailable') + ' (' + target.evidence + ')'),
    ]))
    const oldRefs = refs(before, baseMap)
    const newRefs = refs(after, targetMap)
    for (const item of oldRefs) if (!newRefs.has(item)) results.push('Import removed · ' + item)
    for (const item of newRefs) if (!oldRefs.has(item)) results.push('Import added · ' + item)
    return results
  }
</script>

{#snippet code(text: string, start = 1)}
  <!-- svelte-ignore a11y_no_noninteractive_tabindex (keyboard scrolling) -->
  <div class="code" tabindex="0" role="region" aria-label="Source code">
    <pre>{#each text.split('\n') as line, i}<span class="line"><span class="line-number" aria-hidden="true">{start + i}</span><span>{line}</span></span>{/each}</pre>
  </div>
{/snippet}

{#snippet knowledge(entry: Entry)}
  {@const id = key(space!.token, side, entry.id)}
  <Knowledge {entry} index={indexes.get(id)} document={previews.get(id)} error={errors.get(id)}
    selected={focus?.side === side && focus.entry.id === entry.id} linked={links.has(entry.id)}
    pending={side === 'target' && pending.has(entry.id)} excluded={side === 'target' && excluded.has(entry.id)}
    confirmed={side === 'target' && !!review?.parts[entry.id]?.includes('file')}
    changes={[...(byFile.get(entry.id) ?? []), ...(side === 'target' && relationsFor(entry).length ? ['imports changed'] : [])]}
    select={(entry, object) => { void select(entry, object) }} {enter} relation={linkedFile}
    label={id => map.get(id)?.name ?? 'Module'} />
{/snippet}

<header class="top">
  <div class="brand"><span class="brand-icon" aria-hidden="true">└┤</span>Claristruct</div>
  {#if space}
    <div class="versions">
      <span>{space.project}</span>
      <div class="version-buttons" aria-label="Compared versions">
        {#if space.base}
          <button class:active={side === 'base'} aria-pressed={side === 'base'} onclick={() => changeSide('base')} title={space.base.commit}>Before <code>{space.base.commit.slice(0, 7)}</code></button>
          <span aria-hidden="true">→</span>
        {/if}
        <button class:active={side === 'target'} aria-pressed={side === 'target'} onclick={() => changeSide('target')} title={space.commit}>Target <code>{space.commit.slice(0, 7)}</code></button>
      </div>
    </div>
    {#if !space.static_view}
      <form class="version-form" onsubmit={(event) => { event.preventDefault(); void write({ action: 'open', reference }) }}>
        <input aria-label="Commit or ref" placeholder="Commit or ref" maxlength="200" bind:value={reference}>
        <button disabled={busy || !reference.trim()}>Open</button>
      </form>
      {#if review}<button class="review-toggle" aria-expanded={reviewOpen} onclick={() => reviewOpen = !reviewOpen}>Reading</button>{/if}
    {:else}
      <span class="publication">Static publication</span>
    {/if}
  {/if}
</header>

{#if startupError}
  <p class="alert" role="alert">{startupError}</p>
{:else if !space}
  <p class="notice" role="status">Loading Git snapshot…</p>
{:else}
  {#if space.baseline_error}<div class="alert" role="alert">{space.baseline_error}</div>{/if}
  {#if actionError}<div class="alert" role="alert">{actionError}</div>{/if}
  {#if review && reviewOpen}
    <section class="review-panel" aria-label="Reading review">
      <div class="review-summary">
        <div><strong>{review.baseline ? 'Reading baseline ' + review.baseline.slice(0, 7) : 'First reading'}</strong>
          <p>{review.advanced ? 'Baseline saved.' : review.pending.length || review.events.length ? 'Review the remaining originals and changes.' : 'Ready to save this commit as the baseline.'}</p>
        </div>
        {#if review.writable && !review.advanced}
          {#if side === 'target' && scopePending.length && (!current || current.kind === 'directory')}<button class="action" disabled={busy} onclick={confirmScope}>Confirm whole scope</button>{/if}
          <button class="action" disabled={busy || !!review.pending.length || !!review.events.length} onclick={advance}>Advance baseline</button>
        {/if}
      </div>
      {#if review.pending.length || review.events.length}
        <details>
          <summary>Remaining originals and changes</summary>
          <div class="pending-list">
            {#each review.pending as id}
              {@const entry = targetMap.get(id)}
              {#if entry}<button onclick={() => select(entry, undefined, 'target')}>{entry.path}</button>{/if}
            {/each}
            {#each space.changes.filter(([id]) => pendingEvents.has(id)) as [id, change]}
              <button onclick={() => jumpChange(id, change)}>{change.kind} · {change.old === null ? '' : baseMap.get(change.old)?.path}</button>
            {/each}
          </div>
        </details>
      {/if}
    </section>
  {/if}

  <div class="workspace" class:with-focus={!!focus}>
    <main class="map" bind:this={surface}>
      <nav aria-label="Observation scope">
        <button onclick={() => scope = undefined}>{space.project}</button>
        {#each breadcrumbs as item}
          <span aria-hidden="true">/</span><button onclick={() => enter(item)}>{item.name}</button>
        {/each}
        {#if scopeSymbol}<span aria-hidden="true">/</span><span>{scopeSymbol.name}</span>{/if}
      </nav>
      <div class="map-head">
        <div><div class="caption">{side === 'base' ? 'Before' : 'Observation scope'}</div>
          <h1>{scopeSymbol?.name ?? current?.name ?? space.project}</h1></div>
        {#if current?.kind === 'file'}<button class="action" onclick={() => showOriginal(current!.id, side)}>Read original</button>{/if}
      </div>

      {#if scopeSymbol && scopeIndex && current}
        <section class="class-scope">
          <pre class="signature">{scopeSymbol.signature}</pre>
          {#if scopeSymbol.docstring}<p class="contract">{scopeSymbol.docstring}</p>{/if}
          {#each scopeIndex.symbols.filter(s => s.parent === scopeSymbol.id) as member}
            <article class="member">
              <button onclick={() => select(current!, member)}><code>{member.signature}</code></button>
              {#if member.preview}<pre class="short-source">{member.preview}</pre>{/if}
            </article>
          {/each}
        </section>
      {:else}
        {#if groups.length}
          <div class="groups">
            {#each groups as group (group.entry.id)}
              <section class="group">
                <button class="group-head" aria-label={'Enter ' + group.name} onclick={() => enter(group.entry)}>
                  <span>{group.name}</span><span aria-hidden="true">›</span>
                </button>
                <div class="group-content">
                  {#each group.children.filter(entry => entry.kind === 'directory') as child}
                    <button class="subgroup" onclick={() => enter(child)}>› {child.name}</button>
                  {/each}
                  {#each group.children.filter(entry => entry.kind !== 'directory').sort((a, b) => Number(a.size === 0) - Number(b.size === 0)) as entry (entry.id)}
                    {@render knowledge(entry)}
                  {/each}
                </div>
              </section>
            {/each}
          </div>
        {/if}
        {#if local.length}<div class="local" aria-label="Files in scope">
          {#each local as entry (entry.id)}{@render knowledge(entry)}{/each}
        </div>{/if}
        {#if !groups.length && !local.length}<p class="notice">This scope has no published content.</p>{/if}
      {/if}

      {#if surface && focus?.side === side && edges.length}
        {#key scope?.id + ':' + visible.map(entry => entry.id).join(',')}
          <ConnectionLines {surface} source={focus.entry.id} targets={edges} />
        {/key}
      {/if}

      {#if removed.length}
        <section class="prior" aria-label="Prior content and scope changes">
          <h2>Prior content and scope changes</h2>
          {#each removed as [id, change]}
            <button class="prior-item" onclick={() => jumpChange(id, change)}>
              <span class="change" data-change={change.kind}>{change.kind}</span>
              {change.old !== null ? baseMap.get(change.old)?.path : ''}
              {#if pendingEvents.has(id)}<span class="unread">Review change</span>{/if}
            </button>
          {/each}
        </section>
      {/if}
    </main>

    {#if focus}
      <aside class="reader" aria-label="Reading panel" bind:this={panel}>
        <header class="reader-top"><div class="caption">{focus.side === 'base' ? 'Before' : 'Focus'}</div>
          <button class="clear" aria-label="Clear focus" onclick={clear}>×</button></header>
        <div class="reader-title">
          <h2>{symbol?.name ?? focus.entry.name}</h2>
          <div class="path">{focus.entry.path}{#if symbol} · lines {symbol.span.line}–{symbol.span.end_line}{/if}</div>
          <div class="tabs" aria-label="Reading view">
            <button aria-pressed={tab === 'context'} onclick={() => tab = 'context'}>{markdown(focus.entry) ? 'Document' : 'Context'}</button>
            {#if focus.entry.kind !== 'submodule' && focus.entry.kind !== 'directory'}
              <button aria-pressed={tab === 'original'} onclick={() => tab = 'original'}>Full original</button>
            {/if}
            {#if selectedChange}<button aria-pressed={tab === 'diff'} onclick={() => openDiff(...selectedChange!)}>Changes</button>{/if}
            {#if raw}<a href={rawUrl(space.token, focus.side, focus.entry.id)} download={focus.entry.name}>Download</a>{/if}
          </div>
        </div>
        <div class="reader-body" bind:this={panelBody}>
          {#if tab === 'diff'}
            {#if selectedChange}
              {@const [id, change] = selectedChange}
              <div class="diff-nav">
                {#each focusChanges as [other, item]}
                  <button class="change" data-change={item.kind} aria-pressed={id === other} onclick={() => openDiff(other, item)}>{item.kind}</button>
                {/each}
                {#if change.old !== null}<button onclick={() => showOriginal(change.old!, 'base')}>Before original</button>{/if}
                {#if change.new !== null && focus.side === 'base'}<button onclick={() => showOriginal(change.new!, 'target')}>Target original</button>{/if}
              </div>
              {#if change.kind === 'excluded'}<p class="notice">This file leaves the reading scope under the target rules.</p>{/if}
              {#if change.kind === 'included'}<p class="notice">This file enters the reading scope under the target rules.</p>{/if}
              {#if change.kind === 'moved'}<p class="notice">{baseMap.get(change.old!)?.path} → {targetMap.get(change.new!)?.path}</p>{/if}
              {#if semanticDelta().length}<ul class="delta">{#each semanticDelta() as item}<li>{item}</li>{/each}</ul>{/if}
              {#if diffError}<p class="alert">{diffError}</p>
              {:else if diffText === undefined}<p role="status">Reading Git diff…</p>
              {:else if diffText}<pre class="patch">{#each diffText.split('\n') as line}<span class:inserted={line.startsWith('+')} class:deleted={line.startsWith('-')}>{line}{'\n'}</span>{/each}</pre>
              {:else}<p class="notice">The original bytes are unchanged.</p>{/if}
              {#if review?.writable && pendingEvents.has(id)}
                <button class="action" disabled={busy} onclick={() => write({ action: 'confirm_event', change: id })}>Confirm {change.kind} change</button>
              {/if}
            {/if}
          {:else}
            {#if readingBlob}<p role="status">Reading committed content…</p>{/if}
            {#if rawError}<p class="alert" role="alert">{rawError}</p>{/if}
            {#if focus.entry.kind === 'submodule'}<p class="notice">Git submodule · mode {focus.entry.mode}. Only the gitlink belongs to this tree. <code>{focus.entry.link_commit}</code></p>{/if}
            {#if !focus.entry.valid_path}<p class="notice">This path contains non-UTF-8 bytes. The original remains addressable by its entry ID.</p>{/if}
            {#if raw?.kind === 'binary'}
              <p class="notice">Binary or non-UTF-8 original. Use Download to open the committed bytes.</p>
            {:else if raw}
              {#if raw.bytes.length === 0}<p class="notice">Empty committed file.</p>{/if}
              {#if raw.kind === 'symlink'}<p class="notice">Git symlink target text</p>{/if}
              {#if raw.kind === 'lfs'}<p class="notice">Git LFS pointer text</p>{/if}
              {#if tab === 'original' || !python(focus.entry) && !markdown(focus.entry)}
                {@render code(raw.text)}
              {:else if markdown(focus.entry)}
                <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions (delegated native links) -->
                <div class="prose" bind:this={doc} onclick={followDocument}>{@html renderMarkdown(raw.text, focus.entry, focus.side === 'target' ? targetEntries : baseEntries)}</div>
              {:else if symbol && !symbolPresent}
                {@render code(sourceSlice(raw, symbol.span), symbol.span.line)}
              {/if}
            {/if}
            {#if tab === 'context' && python(focus.entry)}
              {#if focusIndexError}<p class="alert">{focusIndexError} · use Full original.</p>{/if}
              {#if focusIndex?.partial}<p class="alert">Partial Python syntax · use Full original.</p>{/if}
              {#if focus.side === 'base' || focus.entry.id !== current?.id}
                <button class="text-link" onclick={() => { changeSide(focus!.side); enter(focus!.entry, symbol?.kind === 'class' ? symbol : undefined) }}>Observe {symbol?.kind === 'class' ? symbol.name : focus.entry.name}</button>
              {/if}
              {#if focusIndex && !symbol && !focusInMap}
                <div class="context-symbols">
                  {#each focusIndex.symbols.filter(item => item.parent === null) as item}
                    <button onclick={() => select(focus!.entry, item, focus!.side)}><code>{item.signature}</code></button>
                  {/each}
                </div>
              {/if}
              {#if focus.side === 'target' && relationsFor(focus.entry).length}
                <details open class="imports"><summary>Import changes</summary>
                  <ul class="delta">{#each relationsFor(focus.entry) as item}<li>{item}</li>{/each}</ul>
                </details>
              {/if}
              {#if focusIndex?.imports.length}
                <details class="imports" open>
                  <summary>Imports</summary>
                  {#each focusIndex.imports as item}
                    <div class="reference">
                      <code>{item.statement}</code><small>line {item.span.line}</small>
                      {#each item.targets as target}
                        <button onclick={() => linkedFile(target.file, target.name, focus!.side)}>→ {(focus.side === 'target' ? targetMap : baseMap).get(target.file)?.name}{target.name ? ' · ' + target.name : ''} <small>{target.evidence}</small></button>
                      {:else}<small>Unresolved</small>{/each}
                    </div>
                  {/each}
                </details>
              {/if}
              {#if symbol && focusIndex}
                {@const calls = focusIndex.calls.filter(call => call.span.start >= symbol!.span.start && call.span.end <= symbol!.span.end)}
                {#if calls.length}<details class="imports"><summary>Call expressions</summary>
                  <ul>{#each calls as call}<li><code>{call.expression}</code> · line {call.span.line}</li>{/each}</ul></details>{/if}
              {/if}
            {/if}
            {#if review?.writable && !review.advanced && focus.side === 'target' && pending.has(focus.entry.id)}
              <div class="confirm-actions">
                {#if symbol && !focusIndex?.partial}
                  <button class="action" disabled={busy || confirmed.includes(part(symbol))} onclick={() => write({ action: 'confirm', file: focus!.entry.id, part: part(symbol!) })}>{confirmed.includes(part(symbol)) ? 'Definition confirmed' : 'Confirm definition'}</button>
                {/if}
                {#if raw && tab === 'original' && focusIndex?.symbols.length && !focusIndex.partial}
                  <button class="action" disabled={busy || confirmed.includes('remainder')} onclick={() => write({ action: 'confirm', file: focus!.entry.id, part: 'remainder' })}>{confirmed.includes('remainder') ? 'Other lines confirmed' : 'Confirm lines outside definitions'}</button>
                {/if}
                {#if raw || focus.entry.kind === 'submodule'}
                  <button class="action" disabled={busy} onclick={() => {
                    if (window.confirm('Confirm that you reviewed the entire committed original?')) void write({ action: 'confirm', file: focus!.entry.id })
                  }}>Confirm full original</button>
                {/if}
              </div>
            {/if}
          {/if}
        </div>
      </aside>
    {/if}
  </div>
{/if}
