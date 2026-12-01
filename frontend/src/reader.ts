import MarkdownIt from 'markdown-it'
import { highlight } from './highlight'
import { katex } from '@mdit/plugin-katex'

export type Range = { path: string; start: number; end: number }
export type Focus = { id: number; title: string; document: string | null; markdown: string; ranges: Range[]; changes: string[]; document_range: [number, number] | null; deleted: boolean; mdx_kind?: string | null }
export type Change = { id: string; path: string; side: 'target' | 'base' | 'metadata'; line: number | null; text: string; target_anchor: number | null }
export type Definition = Range & { name: string; signature: string; comment: string | null }
export type File = { path: string; before: string | null; after: string | null; identity: string; excluded: boolean; present_before: boolean; present_after: boolean }
export type Diagnostic = { level: 'error' | 'warning' | 'design' | 'unknown'; path: string; detail: string; focus: number | null }
export type Annotation = { raw: string; plain: string; kind: 'docstring' | 'comment' | 'label' | 'directive'; span: { line: number; end_line: number }; owner_line: number | null }
type Side = 'base' | 'target'
type WorkCheck = { fingerprint: string; tool_version?: string }
type WorkRecord = {
  base: string | null; check?: WorkCheck;
  self_check?: WorkCheck & { responses: Record<string, { response: string; handoff: boolean }> }
}
export type View = { token: string; static_site: boolean; changed: boolean; repository: string; tool_version: string; mdx?: Record<string, Partial<Record<Side, string>>>; model: {
  title: string; base: string | null; target: string | null; fingerprint: string; base_fingerprint?: string | null; foci: Focus[]; historical_mdx?: Focus[]; files: File[];
  changes: Change[]; diagnostics: Diagnostic[]; definitions: Record<string, Definition[]>;
  labels: Record<string, Range>; base_labels: Record<string, Range>;
  base_definitions: Record<string, Definition[]>; base_imports: Record<string, Record<string, string[]>>; imports: Record<string, Record<string, string[]>>;
  source_analysis: Record<Side, Record<string, { annotations: Annotation[]; complete: boolean }>>;
  context: Record<number, { range: Range; required: boolean; kind: string }[]>;
  base_selection: string; target_selection: string; base_strategy: string;
  work_record?: WorkRecord;
  refs: { id: string; subject: string; names: string }[]; renames: [string, string][];
} }

type Action = { action: 'inspect' | 'refresh' } | { action: 'compare'; base: string; target: string }
type Diff = { action: 'diff'; path: string | null }

async function request<T>(url: string, init?: RequestInit): Promise<T> {
  const response = await fetch(url, init)
  if (!response.ok) throw new Error(await response.text())
  return response.json()
}

export const load = () => request<View>('./api/reader.json')
const actionRequest = <T>(token: string, action: Action | Diff) => request<T>('./api/reader/' + token, {
  method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(action),
})
export const submit = (token: string, action: Action) => actionRequest<View>(token, action)
export const diff = async (view: View, path: string | null) => {
  if (!view.static_site) return actionRequest<string>(view.token, { action: 'diff', path })
  const all = await request<Record<string, string>>('./api/diff.json')
  return path === null ? Object.values(all).join('') : all[path] ?? ''
}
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

export function changedSpan(text: string, other: string): [number, number] {
  const a = [...text], b = [...other]
  let start = 0, end = 0
  while (start < a.length && start < b.length && a[start] === b[start]) start++
  while (end < a.length - start && end < b.length - start && a[a.length - 1 - end] === b[b.length - 1 - end]) end++
  return [a.slice(0, start).join('').length, text.length - a.slice(a.length - end).join('').length]
}

// Mark text only when the already-sanitized rendered blocks have the same
// structure. A changed formula, link target or code block keeps the full block.
export function renderChanged(markdown: string, comparison: string) {
  const html = render(markdown)
  const parse = (text: string) => new DOMParser().parseFromString(text, 'text/html').body
  const body = parse(html)
  const other = parse(render(comparison))
  const edits: { node: Text; start: number; end: number }[] = []
  function compare(left: Node, right: Node): boolean {
    if (left.isEqualNode(right)) return true
    if (left instanceof Text && right instanceof Text) {
      const [start, end] = changedSpan(left.data, right.data)
      if (start < end) edits.push({ node: left, start, end })
      return true
    }
    if (!(left instanceof Element) || !(right instanceof Element) || left.tagName !== right.tagName ||
      left.matches('math, pre, table') || left.childNodes.length !== right.childNodes.length ||
      left.attributes.length !== right.attributes.length ||
      [...left.attributes].some(attribute => right.getAttribute(attribute.name) !== attribute.value)) return false
    return [...left.childNodes].every((node, index) => compare(node, right.childNodes[index]))
  }
  if (!compare(body, other)) return html
  for (const { node, start, end } of edits) {
    const mark = body.ownerDocument.createElement('mark')
    mark.textContent = node.data.slice(start, end)
    node.replaceWith(node.data.slice(0, start), mark, node.data.slice(end))
  }
  return body.innerHTML
}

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
