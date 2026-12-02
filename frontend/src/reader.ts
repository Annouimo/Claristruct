import MarkdownIt from 'markdown-it'
import { highlight } from './highlight'
import { katex } from '@mdit/plugin-katex'

export type Range = { path: string; start: number; end: number }
export type Kind = 'title' | 'text' | 'interface' | 'document' | 'interactive' | 'code' | 'resource' | 'reference' | 'import' | 'next' | 'record'
export type Field = { name: string; label: string; kind: Kind; display: boolean; items: Item[] }
export type Item = { type: 'text'; text: string } | { type: 'object'; path: string } |
  { type: 'external'; id: string } | { type: 'file'; path: string; range: Range | null; selector?: string | null } |
  { type: 'record'; fields: Field[] }
export type Knowledge = { path: string; parent: string | null; title: string; interface: string | null; fields: Field[] }
export type External = { title: string; scope: string; source: string | null }
export type SchemaField = {
  name: string; type: Kind; label: string | null; description: string | null
  required: boolean; multiple: boolean; display: boolean; fields: SchemaField[]
}
export type Document = { title: string; path: string; resources?: string[] }
export type Workspace = {
  schema: { title: string | null; fields: SchemaField[]; external: Record<string, External>; documents?: Document[] } | null
  objects: Record<string, Knowledge>; order: string[]; order_valid: boolean
  references: Record<string, { object: string; field: string; range: Range | null }[]>
  coverage: Record<string, { owner: string | null; category: string; via: string | null }>
  dependencies: { source: string; line: number; import: string; target: string | null; owner: string | null; status: string }[]
  diagnostics: Diagnostic[]
  checks?: Record<string, "passed" | "not_run" | "error" | "warning" | "unknown">
}
export type Change = { id: string; path: string; side: 'target' | 'base' | 'metadata'; line: number | null; text: string; target_anchor: number | null; category: 'associated' | 'unassociated' | 'excluded'; objects: string[] }
export type KnowledgeChange = { kind: "object" | "schema" | "document" | "external"; key: string; title: string; status: "added" | "removed" | "modified"; fields: string[] }
export type Definition = Range & { name: string; signature: string; comment: string | null }
export type File = { path: string; before: string | null; after: string | null; identity: string; excluded: boolean; present_before: boolean; present_after: boolean; image_before: string | null; image_after: string | null }
export type Diagnostic = { level: 'error' | 'warning' | 'design' | 'unknown'; path: string; detail: string; focus: number | null; category?: string; field?: string | null }
export type Side = 'base' | 'target'
export type View = { token: string; static_site: boolean; changed: boolean; repository: string; tool_version: string; mdx?: Record<string, Partial<Record<Side, string>>>; model: {
  title: string; base: string | null; target: string | null; fingerprint: string; base_fingerprint: string | null; files: File[];
  workspace_prefix: string; workspace: Workspace; baseline_workspace: Workspace | null;
  changes: Change[]; knowledge_changes?: KnowledgeChange[]; diagnostics: Diagnostic[]; definitions: Record<string, Definition[]>;
  labels: Record<string, Range>; base_labels: Record<string, Range>; base_definitions: Record<string, Definition[]>;
  base_selection: string; target_selection: string; base_strategy: string;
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
md.renderer.rules.image = (tokens, index, _options, env) => {
  const token = tokens[index]
  const image = (env.image as ((source: string) => string | undefined) | undefined)?.(token.attrGet('src') ?? '')
  const description = md.utils.escapeHtml(token.content)
  return image ? '<img src="' + md.utils.escapeHtml(image) + '" alt="' + description + '">' : '<span>[' + description + ']</span>'
}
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
export const render = (markdown: string, image?: (src: string) => string | undefined) => md.render(markdown, { image })

export function changedSpan(text: string, other: string): [number, number] {
  const a = [...text], b = [...other]
  let start = 0, end = 0
  while (start < a.length && start < b.length && a[start] === b[start]) start++
  while (end < a.length - start && end < b.length - start && a[a.length - 1 - end] === b[b.length - 1 - end]) end++
  return [a.slice(0, start).join('').length, text.length - a.slice(a.length - end).join('').length]
}

// Mark text only when the already-sanitized rendered blocks have the same
// structure. A changed formula, link target or code block keeps the full block.
export function renderChanged(markdown: string, comparison: string, image?: (src: string) => string | undefined) {
  const html = render(markdown, image)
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
    const repo = document.startsWith('repo:/')
    if (repo) document = document.slice(6)
    const [relative, label] = raw.split('#', 2).map(decodeURIComponent)
    if (relative.startsWith('/') || relative.includes('\\') || relative.includes(':')) return undefined
    if (!relative) return { path: (repo ? 'repo:/' : '') + document, label }
    const parts = document.split('/').slice(0, -1)
    for (const part of relative.split('/')) {
      if (part === '..') { if (!parts.length) return undefined; parts.pop() }
      else if (part !== '.' && part) parts.push(part)
    }
    return { path: (repo ? 'repo:/' : '') + parts.join('/'), label }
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

export const schemaNode = 'workspace:schema'
export const documentNode = (path: string) => 'document:' + path
export const externalNode = (id: string) => 'external:' + id
export type NavNode = { id: string; title: string; children: NavNode[] }

export function directory(workspace: Workspace | null | undefined): NavNode[] {
  if (!workspace?.schema) return []
  const branches: NavNode[] = [
    { id: 'branch:workspace', title: '工作区', children: [
      { id: schemaNode, title: '工作区规范', children: [] },
      ...(workspace.schema.documents ?? []).map(doc => ({ id: documentNode(doc.path), title: doc.title, children: [] })),
    ] },
    { id: 'branch:research', title: '研究知识', children: [] },
    { id: 'branch:external', title: '外部知识', children: Object.entries(workspace.schema.external)
      .map(([id, value]) => ({ id: externalNode(id), title: value.title, children: [] })) },
  ]
  const objects = new Map(workspace.order.map(id => [id, { id, title: workspace.objects[id]?.title ?? id, children: [] } as NavNode]))
  for (const [id, node] of objects) {
    const parent = objects.get(workspace.objects[id]?.parent ?? '')
    ;(parent ?? branches[1]).children.push(node)
  }
  return branches
}

export function descriptor(path: string) { return path === '.' ? 'knowledge.toml' : path + '/knowledge.toml' }

export function fieldLine(text: string | undefined, name: string | undefined) {
  if (!text || !name) return undefined
  const field = name.split('.').at(-1)
  const matches = rows(text).flatMap((line, index) => {
    const key = line.split('=', 1)[0].trim()
    return [field, '"' + field + '"', "'" + field + "'"].includes(key) && line.includes('=') ? [index + 1] : []
  })
  return matches.length === 1 ? matches[0] : undefined
}

export function comparableField(field: Field) {
  const clean = (value: Field): unknown => ({
    name: value.name, kind: value.kind, items: value.items.map(item => {
      if (item.type === 'file') return { type: item.type, path: item.path, selector: item.selector }
      if (item.type === 'record') return { type: item.type, fields: item.fields.map(clean) }
      return item
    }),
  })
  return JSON.stringify(clean(field))
}
