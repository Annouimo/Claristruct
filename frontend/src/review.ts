import MarkdownIt from 'markdown-it'
import { highlight } from './highlight'
import { katex } from '@mdit/plugin-katex'

export type Range = { path: string; start: number; end: number }
export type Focus = { id: number; title: string; document: string | null; markdown: string; ranges: Range[]; obligations: string[]; estimate: number }
export type Obligation = { id: string; path: string; side: 'target' | 'base' | 'metadata'; line: number | null; text: string; level: 'key' | 'ordinary' }
export type Definition = Range & { name: string; signature: string; comment: string | null }
export type File = { path: string; before: string | null; after: string | null; identity: string; excluded: boolean }
export type Diagnostic = { level: 'error' | 'warning' | 'design' | 'unknown'; path: string; detail: string; focus: number | null }
type WorkRecord = {
  base: string | null
  calls?: { tool: string; unix_seconds: number; scope: string; fingerprint: string }[]
  check?: { tool_version?: string; fingerprint: string; diagnostics: Diagnostic[] }
  self_check?: { tool_version?: string; fingerprint: string; responses: Record<string, { response: string; handoff: boolean; path?: string }> }
}
export type View = { token: string; accepted: string[]; writable: boolean; tag: string | null; base_trusted: boolean; static_site: boolean; changed?: boolean; tool_version?: string; model: {
  title: string; base: string | null; target: string | null; fingerprint: string; foci: Focus[]; files: File[];
  obligations: Obligation[]; diagnostics: Diagnostic[]; definitions: Record<string, Definition[]>;
  labels: Record<string, Range>; imports: Record<string, Record<string, string[]>>; budget: number; source_analysis?: Record<string, Record<string, { annotations: { raw: string }[] }>>; work_record?: WorkRecord
} }

export type Action =
  | { action: 'inspect' | 'refresh' }
  | { action: 'mark'; ids: string[]; accepted: boolean }
  | { action: 'finish'; commit: string }
  | { action: 'open'; target: string; worktree: boolean }

async function request(url: string, init?: RequestInit): Promise<View> {
  const response = await fetch(url, init)
  if (!response.ok) throw new Error(await response.text())
  return response.json()
}

export const load = () => request('./api/review.json')
export const submit = (token: string, action: Action) => request('./api/review/' + token, {
  method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(action),
})

const md = new MarkdownIt({ html: false, highlight }).use(katex, { output: 'mathml', trust: false, throwOnError: false, maxExpand: 100, maxSize: 20 })
md.renderer.rules.image = (tokens, index) => '<span>[' + md.utils.escapeHtml(tokens[index].content) + ']</span>'
md.renderer.rules.link_open = (tokens, index, options, _env, self) => {
  const token = tokens[index]
  const url = token.attrGet('href') ?? ''
  if (/^https?:\/\//i.test(url)) {
    token.attrSet('target', '_blank')
    token.attrSet('rel', 'noopener noreferrer')
  } else {
    token.attrSet('href', '#')
    token.attrSet('data-reference', url)
  }
  return self.renderToken(tokens, index, options)
}
export const render = (markdown: string) => md.render(markdown)

export function referencePath(document: string, raw: string) {
  try {
    const [relative, label] = raw.split('#', 2).map(decodeURIComponent)
    if (relative.startsWith('/') || relative.includes('\\') || relative.includes(':')) return undefined
    if (!relative) return { path: document, label }
    const parts = document.split('/').slice(0, -1)
    for (const part of relative.split('/')) {
      if (part === '..') { if (!parts.length) return undefined; parts.pop() }
      else if (part !== '.' && part) parts.push(part)
    }
    return { path: parts.join('/'), label }
  } catch {
    return undefined
  }
}

export type Folder = { path: string; name: string; folders: Folder[]; files: File[] }
export function tree(files: File[]): Folder {
  const root: Folder = { path: '', name: '', folders: [], files: [] }
  for (const file of files) {
    let parent = root
    for (const name of file.path.split('/').slice(0, -1)) {
      let child = parent.folders.find(folder => folder.name === name)
      if (!child) {
        child = { path: parent.path ? parent.path + '/' + name : name, name, folders: [], files: [] }
        parent.folders.push(child)
      }
      parent = child
    }
    parent.files.push(file)
  }
  return root
}

export function rows(text: string | null) {
  if (!text) return []
  const result = text.split('\n')
  if (result.at(-1) === '') result.pop()
  return result.map(line => line.replace(/\r$/, ''))
}

export function contains(range: Range, line: number) {
  return range.start <= line && line <= range.end
}
