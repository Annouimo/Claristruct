<script lang="ts">
  import type { Entry, Structure, SymbolInfo } from './reader'

  let { entry, index, document, error, selected, linked, pending, excluded, confirmed, changes, select, enter, relation, label }:
    { entry: Entry; index?: Structure; document?: { headings: string[]; introduction: string }; error?: string;
      selected: boolean; linked: boolean; pending: boolean; excluded: boolean; confirmed: boolean; changes: string[];
      select: (entry: Entry, symbol?: SymbolInfo) => void; enter: (entry: Entry, symbol?: SymbolInfo) => void;
      relation: (file: number, name: string | null) => void; label: (id: number) => string } = $props()

  const definitions = $derived(index?.symbols.filter(s => s.parent === null) ?? [])
  const major = $derived(definitions.length === 1 && index && !index.partial ? definitions[0] : undefined)
  const links = $derived(index?.imports.flatMap(item => item.targets.map(target => ({ ...target, span: item.span }))) ?? [])
</script>

{#snippet definition(symbol: SymbolInfo, compact: boolean)}
  <section class="definition">
    <div class="definition-head">
      <button class="symbol-title" onclick={() => select(entry, symbol)} title={symbol.signature}>
        <span class="kind">{symbol.kind}</span>
        {symbol.name}
      </button>
      {#if symbol.kind === 'class'}
        <button class="scope-link" aria-label={'Enter ' + symbol.name} onclick={() => enter(entry, symbol)}>›</button>
      {/if}
    </div>
    {#if symbol.preview}
      <pre class="short-source">{symbol.preview}</pre>
    {:else if index}
      {#if symbol.kind === 'class'}
        {#if compact && symbol.docstring}<p class="contract">{symbol.docstring.length > 150 ? symbol.docstring.slice(0, 147) + '…' : symbol.docstring}</p>{/if}
        <div class="interface">
          {#each index.symbols.filter(item => item.parent === symbol.id).slice(0, 5) as member (member.id)}
            <button onclick={() => select(entry, member)} title={member.signature}>
              {#if member.decorators.length}<code class="decorator">{member.decorators.join(' ')}</code>{/if}
              <code>{member.signature}</code>
            </button>
          {/each}
          {#if index.symbols.filter(item => item.parent === symbol.id).length > 5}
            <button class="text-link" onclick={() => enter(entry, symbol)}>All members</button>
          {/if}
        </div>
      {:else}
        <pre class="signature">{symbol.signature}</pre>
      {/if}
    {/if}
  </section>
{/snippet}

<article class="knowledge" class:selected class:linked data-file={entry.path} data-entry={entry.id}>
  {#if major}{@render definition(major, true)}{/if}
  <div class="source-bar">
    <button class="filename" onclick={() => select(entry)} title={entry.path}>{entry.name}</button>
    {#each changes as change}<span class="change" data-change={change}>{change}</span>{/each}
    {#if pending}<span class="unread">To read</span>
    {:else if excluded}<span class="reading-state">Outside reading scope</span>
    {:else if confirmed}<span class="reading-state">Confirmed</span>{/if}
    {#if definitions.length && !major}<button class="scope-link" aria-label={'Enter ' + entry.name} onclick={() => enter(entry)}>›</button>{/if}
  </div>
  {#if error}<small class="status" title={error}>Preview unavailable</small>{/if}
  {#if index?.partial}<small class="status">Partial Python syntax · original available</small>{/if}
  {#if !major}
    {#each definitions as symbol (symbol.id)}{@render definition(symbol, false)}{/each}
  {/if}
  {#if document}
    <div class="document-preview">
      {#if document.headings[0]}<button onclick={() => select(entry)}>{document.headings[0]}</button>{/if}
      {#if document.introduction}<p>{document.introduction}</p>{/if}
      {#if document.headings.length > 1}<small>{document.headings.slice(1).join(' / ')}</small>{/if}
    </div>
  {/if}
  {#if links.length && (selected || definitions.length)}
    <div class="connections">
      {#each links.slice(0, 3) as link}
        <button class:candidate={link.evidence === 'repository candidate'} onclick={() => relation(link.file, link.name)}
          title={link.evidence + ' · line ' + link.span.line}>→ {link.name ?? label(link.file)}{link.evidence === 'repository candidate' ? ' ?' : ''}</button>
      {/each}
      {#if links.length > 3}<button onclick={() => select(entry)}>All imports</button>{/if}
    </div>
  {/if}
</article>
