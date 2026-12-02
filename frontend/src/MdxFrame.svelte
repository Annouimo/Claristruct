<script lang="ts">
  let { url, player = './mdx/player.html', packaged, title, line, jump, marks, onfocus, onlink }: {
    url: string; player?: string; packaged: boolean; title: string; line?: number; jump: number; marks: [number, 'document' | 'linked' | 'deleted'][];
    onfocus: (line: number) => void; onlink: (href: string, line: number) => void
  } = $props()
  let frame = $state<HTMLIFrameElement>()
  let height = $state(180)
  let sentJump = 0
  let error = $state('')
  let delivered = false

  function locate(scroll = false) {
    frame?.contentWindow?.postMessage({ claristruct: 'marks', lines: marks }, '*')
    if (line) frame?.contentWindow?.postMessage({ claristruct: 'locate', line, scroll }, '*')
  }

  $effect(() => {
    const scroll = jump !== sentJump
    sentJump = jump
    locate(scroll)
  })

  function receive(event: MessageEvent) {
    if (event.origin !== 'null' || event.source !== frame?.contentWindow) return
    const data = event.data
    if (!data || typeof data !== 'object') return
    if (data.claristruct === 'size' && Number.isFinite(data.height)) {
      if (height === 180) locate()
      height = Math.max(36, Math.min(100_000, Math.ceil(data.height) + 4))
    }
    if (data.claristruct === 'offset' && Number.isFinite(data.top) && data.top >= 0 && data.top <= height) {
      const scroller = frame?.closest('.manuscript')
      if (frame && scroller) scroller.scrollTop += frame.getBoundingClientRect().top - scroller.getBoundingClientRect().top + data.top - 20
    }
    if (!Number.isSafeInteger(data.line) || data.line <= 0) return
    if (data.claristruct === 'focus') onfocus(data.line)
    if (data.claristruct === 'link' && typeof data.href === 'string' && data.href.length < 2048) onlink(data.href, data.line)
  }
  async function load() {
    if (!packaged || delivered) { locate(); return }
    try {
      const response = await fetch(url)
      if (!response.ok) throw new Error('Build artifact unavailable')
      const html = await response.json()
      if (typeof html !== 'string') throw new Error('Invalid build artifact')
      delivered = true
      frame?.contentWindow?.postMessage({ claristruct: 'load-document', html }, '*')
    } catch {
      error = '无法加载静态 MDX 产物，可切换至原文。'
    }
  }
</script>

<svelte:window onmessage={receive} />
{#if error}<p role="alert">{error}</p>{/if}
<iframe title={title} src={packaged ? player : url} sandbox="allow-scripts" referrerpolicy="no-referrer"
  bind:this={frame} style:height={height + 'px'} onload={load}></iframe>
<style>
  iframe { display:block; width:100%; border:0; background:transparent }
</style>
