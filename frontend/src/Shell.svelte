<script lang="ts">
  import { onMount } from 'svelte'
  import App from './App.svelte'
  import Launcher from './Launcher.svelte'
  type Home = { token: string; project: string | null; recent: string[]; warning: string | null; picker: boolean }
  let home = $state<Home>()
  let reading = $state(false)
  let booted = $state(false)
  let error = $state('')
  onMount(() => {
    if (document.documentElement.hasAttribute('data-claristruct-static')) { booted = true; return }
    void fetch('./api/launcher.json').then(async response => {
      if (response.status === 404) return
      if (!response.ok) throw new Error(await response.text())
      home = await response.json()
    }).catch(reason => { error = reason.message }).finally(() => { booted = true })
  })
</script>

{#if error}<p role="alert">{error}</p>
{:else if booted}
  {#if home && !reading}
    <Launcher state={home} onupdate={value => home = value} onread={() => reading = true} />
  {:else}
    <App onhome={home ? () => reading = false : undefined} />
  {/if}
{/if}
