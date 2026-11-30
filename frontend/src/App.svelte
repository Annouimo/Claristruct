<script lang="ts">
  import { onMount, tick } from 'svelte'
  import { blob, headingSlug, renderMarkdown, snapshot, sourceSlice, structure } from './reader'
  import type { BlobInfo, Entry, Snapshot, Span, Structure } from './reader'

  let repository = $state<Snapshot>()
  let startupError = $state('')
  let scope = $state<number | null>(null)
  let selected = $state<Entry>()
  let content = $state<BlobInfo>()
  let index = $state<Structure>()
  let object = $state<number | null>(null)
  let mode = $state<'inspect' | 'source'>('inspect')
  let loading = $state(false)
  let error = $state('')
  let indexError = $state('')
  let documentPanel = $state<HTMLElement>()
  let readerBody = $state<HTMLElement>()
  let readerPanel = $state<HTMLElement>()
  let requestId = 0

  onMount(() => {
    snapshot().then(value => repository = value).catch(reason => startupError = String(reason))
  })

  const entries = $derived(repository?.entries ?? [])
  const children = $derived.by(() => {
    const grouped = new Map<number | null, Entry[]>()
    for (const entry of entries) {
      const siblings = grouped.get(entry.parent) ?? []
      siblings.push(entry)
      grouped.set(entry.parent, siblings)
    }
    return grouped
  })

  function contents(id: number | null) {
    return children.get(id) ?? []
  }

  function compact(entry: Entry) {
    let last = entry
    let label = entry.name
    while (last.kind === 'directory') {
      const files = contents(last.id)
      const directories = files.filter(child => child.kind === 'directory')
      // Package markers stay listed in the expanded group.
      if (directories.length !== 1 || files.some(child => child.kind !== 'directory')) break
      last = directories[0]
      label += '/' + last.name
    }
    return { entry: last, label }
  }

  const ancestors = $derived.by(() => {
    const result: Entry[] = []
    let id = scope
    while (id !== null) {
      const entry = entries[id]
      result.unshift(entry)
      id = entry.parent
    }
    return result
  })
  const groups = $derived(contents(scope).filter(entry => entry.kind === 'directory').map(compact))
  const files = $derived(contents(scope).filter(entry => entry.kind !== 'directory'))
  const active = $derived(index?.symbols.find(symbol => symbol.id === object))
  const shownSymbols = $derived(index?.symbols.filter(symbol => symbol.parent === object) ?? [])
  const markdown = $derived(Boolean(selected?.name.match(/\.(md|markdown)$/i) && content?.kind === 'text'))
  const design = $derived(files.find(entry => /^design\.md$/i.test(entry.name)))
  const linked = $derived(new Set(index?.imports.flatMap(item => item.targets.map(target => target.file)) ?? []))

  function enter(entry: Entry) {
    scope = entry.id
    if (selected?.kind === 'directory') void select(entry)
  }

  async function select(entry: Entry, name?: string | null, fragment?: string) {
    const id = ++requestId
    selected = entry
    object = null
    content = undefined
    index = undefined
    error = ''
    indexError = ''
    mode = 'inspect'
    if (readerBody) readerBody.scrollTop = 0
    if (matchMedia('(max-width: 820px)').matches) readerPanel?.scrollIntoView({ block: 'start' })
    loading = entry.kind === 'file' || entry.kind === 'symlink'
    if (!loading) return
    const raw = blob(entry.id).then(value => {
      if (id === requestId) content = value
    }).catch(reason => {
      if (id === requestId) error = reason.message
    }).finally(() => {
      if (id === requestId) loading = false
    })
    const syntax = entry.kind === 'file' && entry.name.endsWith('.py')
      ? structure(entry.id).then(value => {
          if (id !== requestId) return
          index = value
          const matches = value.symbols.filter(symbol => symbol.parent === null && symbol.name === name)
          if (!value.partial && matches.length === 1) object = matches[0].id
        }).catch(reason => {
          if (id === requestId) indexError = reason.message
        })
      : undefined
    await Promise.all([raw, syntax])
    if (fragment && id === requestId) {
      await tick()
      const headings = Array.from(documentPanel?.querySelectorAll('h1,h2,h3,h4,h5,h6') ?? [])
      headings.find(heading => headingSlug(heading.textContent ?? '') === fragment)?.scrollIntoView({ block: 'nearest' })
    }
  }

  function followDocument(event: MouseEvent) {
    const link = (event.target as HTMLElement).closest<HTMLAnchorElement>('a')
    if (!link) return
    if (link.getAttribute('aria-disabled') === 'true') event.preventDefault()
    if (link.dataset.entry !== undefined) {
      event.preventDefault()
      void select(entries[Number(link.dataset.entry)], null, link.dataset.fragment)
    }
  }

  function lines(text: string, span?: Span) {
    return text.split('\n').map((value, offset) => ({ value, number: (span?.line ?? 1) + offset }))
  }
</script>

{#snippet fileButton(entry: Entry)}
  <button class="node file" class:chosen={selected?.id === entry.id} class:linked={linked.has(entry.id)}
    aria-pressed={selected?.id === entry.id} onclick={() => select(entry)}>
    <span class="file-mark" aria-hidden="true">{entry.kind === 'symlink' ? '→' : entry.kind === 'submodule' ? '◇' : entry.name.endsWith('.py') ? 'py' : /\.md$/i.test(entry.name) ? 'md' : '·'}</span>
    <span>{entry.name}</span>
  </button>
{/snippet}

{#snippet source(text: string, span?: Span)}
  <!-- svelte-ignore a11y_no_noninteractive_tabindex (keyboard scrolling) -->
  <div class="code" tabindex="0" role="region" aria-label="Source code">
    <pre>{#each lines(text, span) as row}<span class="line"><span class="line-number" aria-hidden="true">{row.number}</span><span>{row.value}</span></span>{/each}</pre>
  </div>
{/snippet}

<header class="top">
  <div class="brand"><span class="brand-icon" aria-hidden="true">└┤</span>Claristruct</div>
  {#if repository}
    <div class="version"><span>{repository.project}</span><code title={repository.commit}>{repository.commit}</code></div>
  {/if}
</header>

{#if startupError}
  <p class="notice" role="alert">{startupError}</p>
{:else if !repository}
  <p class="notice" role="status">Loading Git snapshot…</p>
{:else}
  <div class="workspace">
    <main class="map">
      <nav aria-label="Observation scope">
        <button onclick={() => scope = null} aria-current={scope === null ? 'location' : undefined}>{repository.project}</button>
        {#each ancestors as ancestor}
          <span aria-hidden="true">/</span>
          <button onclick={() => scope = ancestor.id} aria-current={scope === ancestor.id ? 'location' : undefined}>{ancestor.name}</button>
        {/each}
      </nav>
      <div class="map-head">
        <div>
          <div class="caption">Observation scope</div>
          <h1>{ancestors.at(-1)?.name ?? repository.project}</h1>
        </div>
        {#if design}<button class="action" onclick={() => select(design)}>Read {design.name} →</button>{/if}
      </div>

      {#if groups.length}
        <div class="groups">
          {#each groups as group (group.entry.id)}
            <section class="group" class:group-selected={selected?.id === group.entry.id}>
              <div class="group-head">
                <button class="group-name" aria-pressed={selected?.id === group.entry.id} onclick={() => select(group.entry)}>{group.label}</button>
                <button class="enter" aria-label={'Enter ' + group.label} title={'Enter ' + group.label} onclick={() => enter(group.entry)}>›</button>
              </div>
              <div class="branches">
                {#each contents(group.entry.id).filter(child => child.kind === 'directory').map(compact) as child (child.entry.id)}
                  <button class="node nested" onclick={() => enter(child.entry)}><span aria-hidden="true">›</span> {child.label}</button>
                {/each}
                {#each contents(group.entry.id).filter(child => child.kind !== 'directory') as child (child.id)}
                  {@render fileButton(child)}
                {/each}
              </div>
            </section>
          {/each}
        </div>
      {/if}
      {#if files.length}
        <section class="scope-files" aria-label="Files in observation scope">
          <div class="caption">Files in scope</div>
          <div class="loose-files">{#each files as entry (entry.id)}{@render fileButton(entry)}{/each}</div>
        </section>
      {:else if !groups.length}
        <p class="notice">This committed tree is empty.</p>
      {/if}
    </main>

    <aside class="reader" aria-label="Reading panel" bind:this={readerPanel}>
      <div class="reader-top"><span class="caption">Focus</span>
        {#if selected}<button class="clear" aria-label="Clear focus" onclick={() => { requestId++; selected = undefined }}>×</button>{/if}
      </div>
      {#if selected}
        <div class="reader-title">
          <h2>{selected.name}</h2>
          <div class="path">{selected.path}</div>
          {#if !selected.valid_path}<p class="notice">Non-UTF-8 path shown with replacement characters.</p>{/if}
          {#if selected.kind === 'directory'}
            <button class="action" onclick={() => enter(selected!)}>Enter directory →</button>
          {:else if selected.kind === 'submodule'}
            <p class="notice">Git submodule · mode {selected.mode}. Browse its repository separately.</p>
          {:else}
            <div class="tabs" aria-label="Reading view">
              <button aria-pressed={mode === 'inspect'} onclick={() => mode = 'inspect'}>{markdown ? 'Document' : 'Overview'}</button>
              <button aria-pressed={mode === 'source'} onclick={() => mode = 'source'}>Full original</button>
              {#if content}<a href={'/api/blob/' + selected.id} download={selected.name}>Download ↓</a>{/if}
            </div>
          {/if}
        </div>
        <div class="reader-body" bind:this={readerBody}>
          {#if selected.kind === 'directory'}
            <div class="directory-list">
              {#each contents(selected.id) as child (child.id)}
                {#if child.kind === 'directory'}
                  <button class="node nested" onclick={() => select(child)}>› {child.name}</button>
                {:else}
                  {@render fileButton(child)}
                {/if}
              {/each}
            </div>
          {/if}
          {#if loading}<p role="status">Reading committed blob…</p>{/if}
          {#if error}<p class="warning" role="alert">{error}</p>{/if}
          {#if indexError && !error && mode === 'inspect'}<p class="warning">{indexError}</p>{/if}
          {#if content}
            {#if content.kind === 'binary'}
              <p class="notice">Binary or non-UTF-8 content. Download the original Git blob.</p>
            {:else}
              {#if content.kind === 'symlink'}<p class="notice">Git symlink target text</p>{/if}
              {#if content.kind === 'lfs'}<p class="notice">Git LFS pointer text</p>{/if}
              {#if mode === 'source'}
                {@render source(content.text)}
              {:else if markdown}
                <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions (delegated native links) -->
                <div class="prose" bind:this={documentPanel} onclick={followDocument}>{@html renderMarkdown(content.text, selected, entries)}</div>
              {:else if index}
                {#if index.partial}<p class="warning">Python syntax errors. Structure is partial. Full original is available.</p>{/if}
                {#if active}
                  <button class="back" onclick={() => object = active!.parent}>← {active.parent === null ? 'Module' : index?.symbols[active.parent].name}</button>
                  <h3>{active.name}</h3>
                  <span class="caption">Lines {active.span.line}–{active.span.end_line}</span>
                  {#if active.kind === 'class' && active.docstring}<pre class="docstring">{active.docstring}</pre>{/if}
                {/if}
                {#if shownSymbols.length}
                  <div class="symbols" aria-label="Python definitions">
                    {#each shownSymbols as symbol (symbol.id)}
                      <button class="symbol" onclick={() => object = symbol.id}>
                        <span class="symbol-kind">{symbol.kind}</span>
                        <code>{[...symbol.decorators, symbol.signature].join('\n')}</code>
                        <span aria-hidden="true">›</span>
                      </button>
                    {/each}
                  </div>
                {:else if !active}
                  <p class="notice">No class or function definitions.</p>
                {/if}
                {#if active}
                  {@const calls = index.calls.filter(call => call.span.start >= active!.span.start && call.span.end <= active!.span.end)}
                  {#if active.kind === 'class' && shownSymbols.length}
                    <details class="excerpt" name={'class-' + selected.id}><summary>Class source</summary>
                      {@render source(sourceSlice(content, active.span), active.span)}
                    </details>
                  {:else}
                    <div class="excerpt">{@render source(sourceSlice(content, active.span), active.span)}</div>
                  {/if}
                  {#if calls.length}
                    <details><summary>Call expressions · syntax only</summary>
                      <ul>{#each calls as call}<li><code>{call.expression}</code> · line {call.span.line}</li>{/each}</ul>
                    </details>
                  {/if}
                {/if}
                {#if index.imports.length}
                  <section class="references">
                    <h3>Module imports</h3>
                    {#each index.imports as item}
                      <div class="reference">
                        <code>{item.statement}</code>
                        {#each item.targets as target}
                          <button onclick={() => select(entries[target.file], target.name)}>→ {entries[target.file].name}{target.name ? ' · ' + target.name : ''}</button>
                        {:else}
                          <small>No local target resolved</small>
                        {/each}
                      </div>
                    {/each}
                  </section>
                {/if}
              {:else}
                {@render source(content.text)}
              {/if}
            {/if}
          {/if}
        </div>
      {:else}
        <div class="empty-focus"><span aria-hidden="true">⌖</span><p>Select a file or directory to read it here.</p></div>
      {/if}
    </aside>
  </div>
{/if}
