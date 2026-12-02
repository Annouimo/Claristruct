import hljs from 'highlight.js/lib/core'
import python from 'highlight.js/lib/languages/python'

import ini from 'highlight.js/lib/languages/ini'
import markdown from 'highlight.js/lib/languages/markdown'
import javascript from 'highlight.js/lib/languages/javascript'
import typescript from 'highlight.js/lib/languages/typescript'
import json from 'highlight.js/lib/languages/json'

hljs.registerLanguage('python', python)
hljs.registerLanguage('ini', ini)
hljs.registerLanguage('javascript', javascript)
hljs.registerLanguage('typescript', typescript)
hljs.registerLanguage('markdown', markdown)
hljs.registerLanguage('json', json)

const languages: Record<string, string> = {
  py: 'python', python: 'python', toml: 'ini', ini: 'ini',
  md: 'markdown', markdown: 'markdown', mdx: 'markdown',
  js: 'javascript', jsx: 'javascript', mjs: 'javascript', javascript: 'javascript',
  ts: 'typescript', tsx: 'typescript', mts: 'typescript', typescript: 'typescript', json: 'json',
}

export const languageFor = (path: string) => languages[path.split('.').at(-1)?.toLowerCase() ?? '']

export function highlight(text: string, language: string) {
  const grammar = languages[language.toLowerCase()]
  return grammar ? hljs.highlight(text, { language: grammar, ignoreIllegals: true }).value : ''
}

type Fragment = { text: string; kind: string; opaque: boolean }

export function highlightedRows(text: string, path: string): Fragment[][] {
  const grammar = languageFor(path)
  if (!grammar || !text) return []
  const html = highlight(text, grammar)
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
