import hljs from 'highlight.js/lib/core'
import python from 'highlight.js/lib/languages/python'

hljs.registerLanguage('python', python)

export function highlight(text: string, language: string) {
  if (language !== 'python' && language !== 'py') return ''
  return hljs.highlight(text, { language: 'python', ignoreIllegals: true }).value
}

type Fragment = { text: string; kind: string; opaque: boolean }

export function highlightedRows(text: string, path: string): Fragment[][] {
  if (!path.endsWith('.py') || !text) return []
  const html = highlight(text, 'python')
  const root = new DOMParser().parseFromString(html, 'text/html').body
  const rows: Fragment[][] = [[]]
  function consume(node: Node, kind = '', opaque = false) {
    if (node.nodeType === Node.TEXT_NODE) {
      const lines = (node.textContent ?? '').split('\n')
      for (const [i, line] of lines.entries()) {
        if (i > 0) rows.push([])
        if (line) rows.at(-1)!.push({ text: line.replace(/\r$/, ''), kind, opaque })
      }
      return
    }
    const token = node instanceof Element ? [...node.classList].find(value => /^hljs-[a-z_]+$/.test(value)) : undefined
    for (const child of node.childNodes) consume(child, token ?? kind, opaque || token === 'hljs-string' || token === 'hljs-comment')
  }
  consume(root)
  return rows
}
