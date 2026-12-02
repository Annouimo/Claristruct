<script lang="ts">
  import { tick } from 'svelte'
  import MdxFrame from './MdxFrame.svelte'
  import { codeRows } from './codelines'
  import { descriptor, referencePath, render, renderChanged, rows, type FilePayload, type Field, type Folder, type Range, type Side, type View } from './reader'
  export type Entry = { kind:'folder' | 'file' | 'diff' | 'external' | 'info'; path:string; range?:Range; reference?:string }
  let { entry, view, side, root, folders, payload, ensureFile, open, copy, active }:
   { entry:Entry; view:View; side:Side; root:string; folders:Map<string,Folder>; payload:(path:string)=>FilePayload|undefined;
     ensureFile:(path:string)=>Promise<FilePayload|undefined>; open:(entry:Entry, other?:boolean)=>void;
     copy:(entry:Entry)=>void; active:boolean } = $props()

  const model = $derived(view.model)
  const workspace = $derived(side === 'base' ? model.baseline_workspace : model.workspace)
  const opposite = $derived(side === 'base' ? model.workspace : model.baseline_workspace)
  const object = $derived(workspace?.objects[entry.path || '.'])
  const folder = $derived(folders.get(entry.path))
  const data = $derived(payload(entry.path))
  const candidate = $derived(model.files.some(file => file.path === entry.path))
  const source = (value: FilePayload | undefined, current = side) => current === 'base' ? value?.file.before : value?.file.after
  const image = (value: FilePayload | undefined) => side === 'base' ? value?.file.image_before : value?.file.image_after
  const title = $derived(object?.title ?? (entry.path || model.title))
  const external = $derived(workspace?.schema?.external[entry.path])
  const references = $derived(workspace?.references[entry.path] ?? [])
  const mdx = $derived(view.mdx?.[entry.path]?.[side])
  const resolvedRange = $derived.by(() => {
    if (!entry.reference?.startsWith('symbol:') && !entry.reference?.startsWith('label:')) return entry.range
    if (entry.reference.startsWith('label:')) return (side === 'base' ? model.base_labels : model.labels)[entry.path + '#' + entry.reference.slice(6)]
    const matches = (side === 'base' ? model.base_definitions : model.definitions)[entry.path]?.filter(item => item.qualified_name === entry.reference?.slice(7))
    return matches?.length === 1 ? matches[0] : undefined
  })
  let mode = $state<'preview' | 'source'>('preview')
  let showContext = $state(false)
  const pageSize = 500
  let sourceOffset = $state(0)
  const startLine = $derived(resolvedRange?.start)
  $effect(() => {
    const start = startLine
    if (start) sourceOffset = Math.floor((start - 1) / pageSize) * pageSize
  })
  const totalLines = $derived(rows(source(data) ?? null).length)
  const inPage = (line:number) => line > sourceOffset && line <= sourceOffset + pageSize
  let rawPatch = $state(false)
  let section = $state<HTMLElement>()
  let viewer = $state(false)
  let failure = $state('')
  let pending = 0
  let positioned = ''
  let headings = $state<{ label:string; node:HTMLElement }[]>([])
  let outline = $state(false)

  function markdown(path:string) { return /\.(?:md|markdown)$/i.test(path) }
  function assetLinks(value:FilePayload|undefined,path:string) {
    for (const raw of value?.links[side === 'base' ? 0 : 1] ?? []) {
      const target = referencePath(path,raw)?.path
      if (target && /\.(?:svg|png|jpe?g|gif|webp)$/i.test(target) && resourceAllowed(path,target)) void ensureFile(target).catch(() => {})
    }
  }
  function resourceAllowed(path:string,target:string) {
    return !path.startsWith('repo:/') ||
      workspace?.schema?.documents?.find(doc => doc.path === path)?.resources?.includes(target)
  }
  $effect(() => {
    const request = ++pending
    failure = ''
    if (entry.kind === 'file' || entry.kind === 'diff') {
      void ensureFile(entry.path).catch(error => { if (request === pending) failure = String(error) })
    }
  })
  $effect(() => {
    if (entry.kind === 'file' && mode === 'preview' && markdown(entry.path)) assetLinks(data,entry.path)
  })
  $effect(() => {
    const line = resolvedRange?.start
    const key = [root,side,entry.path,line,entry.reference].join(':')
    if (active && data && section && line && positioned !== key) {
      positioned = key
      const node = section
      void tick().then(() => node.querySelector('[data-line="' + line + '"]')?.scrollIntoView({block:'center'}))
    }
  })
  $effect(() => {
    if (!section || !outline) return
    const node = section
    const update = () => headings = Array.from(node.querySelectorAll<HTMLElement>('h1,h2,h3,h4'))
      .map(node => ({label:node.textContent ?? '',node}))
    update()
    const observer = new MutationObserver(update)
    observer.observe(node,{childList:true,subtree:true})
    return () => observer.disconnect()
  })

  function follow(event: MouseEvent, document:string) {
    const link = event.target instanceof Element ? event.target.closest<HTMLAnchorElement>('a[data-reference]') : null
    if (!link) return
    event.preventDefault()
    followPath(document,link.dataset.reference ?? '')
  }
  function followPath(document:string, raw:string) {
    if (/^https?:\/\//i.test(raw)) { window.open(raw, '_blank', 'noopener,noreferrer'); return }
    const ref = referencePath(document,raw)
    if (!ref) return
    if (raw.startsWith('#') && section) {
      const label = ref.label?.toLowerCase()
      const found = Array.from(section.querySelectorAll<HTMLElement>('h1,h2,h3,h4,h5,h6'))
        .find(node => node.textContent?.trim().toLowerCase().replace(/\s+/g,'-') === label)
      if (found) { found.scrollIntoView({block:'start'}); return }
    }
    const range = ref.label ? (side === 'base' ? model.base_labels : model.labels)[ref.path + '#' + ref.label] : undefined
    if (folders.has(ref.path)) open({kind:'folder',path:ref.path})
    else open({kind:'file',path:ref.path,range,reference:ref.label})
  }
  function formatted(text:string,path:string,previous?:string) {
    const images = (raw:string) => {
      const target = referencePath(path,raw)?.path
      return target && resourceAllowed(path,target) ? image(payload(target)) ?? undefined : undefined
    }
    return previous !== undefined && previous !== text ? renderChanged(text,previous,images) : render(text,images)
  }
  function symbol(path:string, word:string, current:Side) {
    const definitions = current === 'base' ? model.base_definitions : model.definitions
    const deps = current === 'base' ? model.baseline_workspace?.dependencies : model.workspace.dependencies
    const local = (definitions[path] ?? []).filter(item => item.name === word)
    if (local.length) return local.length === 1 ? local[0] : undefined
    const targets = new Set(deps?.filter(item => item.source === path && item.target && item.status !== 'reexport').map(item => item.target!))
    const candidates = Array.from(targets).flatMap(target => (definitions[target] ?? []).filter(item => item.name === word))
    return candidates.length === 1 ? candidates[0] : undefined
  }
</script>

<section class="repository-document" class:snapshot-base={side === 'base'} aria-label="阅读内容" bind:this={section}>
  <div class="document-toolbar">
    <code>{entry.path || '.'}</code>
    <span class="bar-spacer"></span>
    {#if entry.kind === 'folder' && object}<button onclick={() => open({kind:'file',path:descriptor(object.path)})}>原文</button>{/if}
    {#if entry.kind === 'file' && (markdown(entry.path) || mdx)}<button onclick={() => mode = mode === 'preview' ? 'source' : 'preview'}>{mode === 'preview' ? '源码' : '预览'}</button>{/if}
    {#if entry.kind === 'file' && data?.changes.length}<button onclick={() => open({kind:'diff',path:entry.path})}>文件差异</button>{/if}
    {#if entry.kind === 'diff'}<button onclick={() => rawPatch = !rawPatch}>{rawPatch ? '结构化差异' : '原始 patch'}</button>{/if}
    <button aria-pressed={outline} onclick={() => outline = !outline}>大纲</button>
    <button onclick={() => copy({...entry,range:resolvedRange})}>复制阅读位置</button>
  </div>
  {#if outline && headings.length}<nav class="repository-outline" aria-label="大纲">
    {#each headings as heading}<button onclick={() => heading.node.scrollIntoView({block:'start'})}>{heading.label}</button>{/each}
  </nav>{/if}

  {#if entry.kind === 'folder'}
    <h1>{title}</h1>
    {#if object}{@render fields(object.fields, opposite?.objects[object.path]?.fields, [])}{/if}
    {#if !folder && !object}<p>此目录在当前快照不可用。</p>{/if}
    {#if folder?.folders.length}<h2>子目录</h2><ul class="directory-contents">
      {#each folder.folders as child (child.path)}
        {@const childObject = workspace?.objects[child.path]}
        <li><button onclick={() => open({kind:'folder',path:child.path})}>{childObject?.title ?? child.name}</button>
          {#if childObject?.interface}<div class="prose">{@html render(childObject.interface)}</div>{/if}</li>
      {/each}
    </ul>{/if}
    {#if folder?.files.length}<h2>文件</h2><ul class="directory-contents">
      {#each folder.files as file (file.path)}<li><button onclick={() => open({kind:'file',path:file.path})}>{file.path.split('/').at(-1)}</button></li>{/each}
    </ul>{/if}
    {#if !entry.path && workspace?.schema?.documents?.length}
      <h2>辅助文档</h2>
      {#each workspace.schema.documents as doc}<button class="knowledge-link" onclick={() => open({kind:'file',path:doc.path})}>{doc.title}</button>{/each}
    {/if}
  {:else if entry.kind === 'external'}
    <h1>{external?.title ?? entry.path}</h1>
    {#if external}<div class="prose">{@html render(external.scope)}</div>
      {#if external.source}<p><a href={external.source} target="_blank" rel="noreferrer noopener">声明来源</a></p>{/if}
    {:else}<p>此快照没有这条外部知识声明。</p>{/if}
  {:else if entry.kind === 'info'}
    <h1>工作区</h1>
    {#each [model.target_commit,model.base_commit] as commit}
      {#if commit}<h2>{commit.title}</h2><p><code>{commit.id}</code></p><p>{commit.author} · {commit.time}</p><pre class="raw-diff">{commit.message}</pre>{/if}
    {/each}
    {#if workspace?.schema}
      <p><button onclick={() => open({kind:'file',path:'claristruct.toml'})}>描述协议原文</button></p>
      {#each Object.entries(workspace.schema.external) as [id, declaration]}
        <button class="knowledge-link" onclick={() => open({kind:'external',path:id})}>{declaration.title}</button>
      {/each}
    {/if}
    {#if workspace?.diagnostics.length}<details><summary>描述与引用问题</summary>
      {#each workspace.diagnostics as item}<p><button onclick={() => open({kind:'file',path:item.path,range:item.focus ? {path:item.path,start:item.focus,end:item.focus} : undefined})}>{item.path}</button> {item.detail}</p>{/each}
    </details>{/if}
  {:else if failure}
    <p role="alert">{failure}</p>
  {:else if !candidate}
    <p>此文件不在当前发布范围，或两侧快照均无对应路径。</p>
  {:else if !data}
    <p role="status">正在读取文件…</p>
  {:else if entry.kind === 'diff'}
    {#if rawPatch}<pre class="raw-diff">{data.patch || data.file.identity}</pre>
    {:else}
      <p>{data.file.identity}</p>
      {#if data.changes.some(change => change.line !== null)}
        {@const lines = codeRows(data.file,data.changes,() => true).filter(row => showContext || row.change)}
        <button aria-pressed={showContext} onclick={() => showContext = !showContext}>{showContext ? '仅显示改动' : '显示上下文'}</button>
        {#if lines.length > pageSize}{@render pageControls(lines.length)}{/if}
        {@render sourceRows(entry.path,lines.slice(sourceOffset,sourceOffset+pageSize),true)}
      {:else}<p>无可显示的文本行差异。</p>{/if}
    {/if}
  {:else}
    {#if side === 'base' ? !data.file.present_before : !data.file.present_after}
      <p>当前快照没有此文件。</p><button onclick={() => open({kind:'diff',path:entry.path})}>查看两侧差异</button>
    {:else if mdx && mode === 'preview'}
      {#if viewer}
        <MdxFrame url={root + 'mdx/' + side + '/' + mdx + '.json'} player={root + 'mdx/player.html'} packaged={true}
          title={entry.path} jump={0} marks={[]} onfocus={() => {}} onlink={href => followPath(entry.path,href)} />
      {:else}<button onclick={() => viewer = true}>打开已构建交互</button>{/if}
    {:else if markdown(entry.path) && mode === 'preview' && source(data) != null}
      <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
      <div class="prose" onclick={event => follow(event,entry.path)}>{@html formatted(source(data) ?? '',entry.path)}</div>
    {:else if image(data)}<img class="repository-image" src={image(data) ?? ''} alt={entry.path} />
    {:else if source(data) != null}
      {#if totalLines > pageSize}{@render pageControls(totalLines)}{/if}
      {@render sourceRows(entry.path,codeRows(data.file,[],(rowSide,line) => rowSide === side && inPage(line),side === 'base'),false)}
    {:else}<p>{data.file.identity}</p>{/if}
    {#if entry.reference?.match(/^(?:symbol|label):/) && !resolvedRange}<p>当前快照没有可唯一定位的引用范围。</p>{/if}
    {#if references.length}
      <h2>相关知识</h2>
      {#each references as reference}
        <p><button onclick={() => open({kind:'folder',path:reference.object === '.' ? '' : reference.object,reference:reference.field})}>
          {workspace?.objects[reference.object]?.title ?? reference.object} · {reference.field}
        </button></p>
      {/each}
    {/if}
  {/if}
</section>

{#snippet fields(values:Field[], previous:Field[]|undefined, prefix:string[])}
  {#each values.filter(field => field.display && field.kind !== 'title' && field.kind !== 'next') as field}
    {@const old = previous?.find(candidate => candidate.name === field.name)}
    {#if field.label !== field.name && field.items.length}<h2>{field.label}</h2>{/if}
    {#each field.items as item, index}
      {@const key = [...prefix,field.name,String(index)]}
      {@const match = model.item_comparisons?.[side]?.[object?.path ?? '']?.[JSON.stringify(key)]}
      {@const counterpart = match?.counterpart == null ? undefined : old?.items[match.counterpart]}
      <div class="repository-field" class:added={match?.status === 'added'} class:modified={match?.status === 'modified' && item.type !== 'record'} class:unmatched={match?.status === 'unknown'}>
        {#if item.type === 'text'}
          <div class="prose">{@html formatted(item.text,descriptor(object?.path ?? '.'),counterpart?.type === 'text' ? counterpart.text : undefined)}</div>
        {:else if item.type === 'record'}
          {@render fields(item.fields,counterpart?.type === 'record' ? counterpart.fields : undefined,key)}
        {:else if item.type === 'object'}
          <button class="knowledge-link" onclick={() => open({kind:'folder',path:item.path === '.' ? '' : item.path})}>{workspace?.objects[item.path]?.title ?? item.path}</button>
        {:else if item.type === 'external'}
          <button class="knowledge-link" onclick={() => open({kind:'external',path:item.id})}>{workspace?.schema?.external[item.id]?.title ?? item.id}</button>
        {:else}
          {@render linkedFile(item,field)}
        {/if}
      </div>
    {/each}
  {/each}
{/snippet}

{#snippet linkedFile(item:{path:string;range:Range|null;selector?:string|null}, field:Field)}
  {@const loaded = payload(item.path)}
  {@const showInline = field.kind === 'document' || field.kind === 'text' || field.kind === 'interface'}
  {#if showInline && markdown(item.path)}
    {#await ensureFile(item.path) then value}
      {@const text = source(value)}
      {#if typeof text === 'string'}
        {assetLinks(value,item.path) ?? ''}
        <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
        <div class="prose" onclick={event => follow(event,item.path)}>{@html formatted(text,item.path)}</div>
      {/if}
    {:catch}<p>无法读取 {item.path}</p>{/await}
  {:else if field.kind === 'code'}
    <details class="linked-source" ontoggle={event => { if (event.currentTarget.open) void ensureFile(item.path).catch(() => {}) }}>
      <summary>{field.label} · {item.path}{item.selector ? ' · ' + item.selector.replace(/^\w+:/,'') : ''}</summary>
      {#if loaded}
        {@render sourceRows(item.path,codeRows(loaded.file,[],(current,line) => current === side && (!item.range || item.range.start <= line && line <= item.range.end),side === 'base'),false)}
      {/if}
    </details>
  {/if}
  <div class="linked-commands">
    <button class="quiet-action" onclick={() => open({kind:'file',path:item.path,range:item.range ?? undefined,reference:item.selector ?? undefined})}>{field.kind === 'code' || showInline ? '打开源文件' : item.path}</button>
    <button class="quiet-action" onclick={() => open({kind:'file',path:item.path,range:item.range ?? undefined,reference:item.selector ?? undefined},true)}>另一栏</button>
    <button class="quiet-action" onclick={() => copy({kind:'file',path:item.path,range:item.range ?? undefined,reference:item.selector ?? field.name})}>复制引用</button>
  </div>
{/snippet}

{#snippet pageControls(total:number)}
  <div class="linked-commands">
    <button disabled={sourceOffset === 0} onclick={() => sourceOffset = Math.max(0,sourceOffset-pageSize)}>上一段</button>
    <span>{sourceOffset+1}–{Math.min(total,sourceOffset+pageSize)} / {total}</span>
    <button disabled={sourceOffset+pageSize >= total} onclick={() => sourceOffset += pageSize}>下一段</button>
  </div>
{/snippet}

{#snippet sourceRows(path:string, lines:ReturnType<typeof codeRows>, comparison:boolean)}
  <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
  <div class="code-window" tabindex="0" role="region" aria-label="源代码">
    {#each lines as row (row.side + row.number)}
      <div class="code-line" class:comparison-line={comparison} class:diff-add={row.change && row.side === 'target'} class:diff-remove={row.change && row.side === 'base'} class:located={row.number === resolvedRange?.start} data-line={row.number}>
        <span class="sign">{row.change ? row.side === 'target' ? '+' : '−' : ''}</span>
        {#if comparison}<span class="line-number">{row.side === 'base' ? row.number : row.oldNumber ?? ''}</span>{/if}
        <span class="line-number">{comparison && row.side === 'base' ? '' : row.number}</span>
        <code>{#each row.fragments as part}<span class={part.kind} class:edited={part.edited}>{#if path.endsWith('.py') && !part.opaque && !part.edited}{#each part.text.split(/([A-Za-z_][A-Za-z_0-9]*)/g) as word, index}{@const definition = index % 2 ? symbol(path,word,row.side) : undefined}{#if definition}<button class="symbol" onclick={() => open({kind:'file',path:definition.path,range:definition,reference:"symbol:" + definition.qualified_name})}>{word}</button>{:else}{word}{/if}{/each}{:else}{part.text}{/if}</span>{/each}</code>
      </div>
    {/each}
  </div>
{/snippet}
