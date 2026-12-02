<script lang="ts">
  import App from './App.svelte'
  import Launcher from './Launcher.svelte'
  const reading = document.documentElement.hasAttribute('data-claristruct-static')
  const local = /^\/reading\/[a-f0-9]{32}\/(?:comparison-\d+\/)?$/.test(location.pathname)
</script>

{#if reading}
  <App onhome={local ? () => location.assign('../../' + (location.pathname.includes('/comparison-') ? '../' : '')) : undefined} />
{:else}
  <Launcher />
{/if}
