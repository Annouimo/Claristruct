<script lang="ts">
  let { surface, source, targets }: {
    surface: HTMLElement; source: number; targets: { file: number; candidate: boolean }[]
  } = $props()
  let canvas = $state<HTMLCanvasElement>()

  $effect(() => {
    const layer = canvas
    const map = surface
    const origin = source
    const edges = targets
    if (!layer) return
    layer.width = 0
    layer.height = 0
    if (!edges.length) return
    const context = layer.getContext('2d')
    if (!context) return
    const nodes = [...map.querySelectorAll<HTMLElement>('[data-entry]')]
    const find = (id: number) => nodes.find(node => node.dataset.entry === String(id))
    const sourceNode = find(origin)
    if (!sourceNode) return
    function draw() {
      if (!context || !layer || !sourceNode) return
      const bounds = map.getBoundingClientRect()
      const start = sourceNode.getBoundingClientRect()
      // Clamp raster memory. Links remain readable as text on very tall or narrow maps.
      if (bounds.height > 2600 || bounds.width < 640) {
        layer.width = 0
        layer.height = 0
        return
      }
      const scale = Math.min(devicePixelRatio, 2)
      layer.width = Math.ceil(bounds.width * scale)
      layer.height = Math.ceil(bounds.height * scale)
      context.scale(scale, scale)
      context.lineWidth = 1.4
      context.lineCap = 'round'
      for (const edge of edges) {
        const target = find(edge.file)
        if (!target || target === sourceNode) continue
        const end = target.getBoundingClientRect()
        // Route across the gutter between neighboring groups when there is room.
        const rightward = end.left > start.right
        const leftward = end.right < start.left
        if (!rightward && !leftward) continue
        const x1 = (rightward ? start.right : start.left) - bounds.left
        const x2 = (rightward ? end.left : end.right) - bounds.left
        const y1 = start.top - bounds.top + Math.min(24, start.height / 2)
        const y2 = end.top - bounds.top + Math.min(24, end.height / 2)
        const middle = (x1 + x2) / 2
        context.strokeStyle = edge.candidate ? '#587569a0' : '#225b48'
        context.setLineDash(edge.candidate ? [3, 4] : [])
        context.beginPath()
        context.moveTo(x1, y1)
        context.bezierCurveTo(middle, y1, middle, y2, x2, y2)
        context.stroke()
        context.setLineDash([])
        const tail = rightward ? x2 - 5 : x2 + 5
        context.beginPath()
        context.moveTo(tail, y2 - 3)
        context.lineTo(x2, y2)
        context.lineTo(tail, y2 + 3)
        context.stroke()
      }
    }
    const resize = new ResizeObserver(draw)
    resize.observe(map)
    for (const node of nodes) resize.observe(node)
    draw()
    return () => resize.disconnect()
  })
</script>

<canvas class="connection-lines" aria-hidden="true" bind:this={canvas}></canvas>
