import { diffArrays, diffChars } from 'diff'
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
  reading_heights?: Record<string, {estimate:number; budget:number; over:number}>
  checks?: Record<string, "passed" | "not_run" | "error" | "warning" | "unknown">
}
export type Change = { id: string; path: string; side: 'target' | 'base' | 'metadata'; line: number | null; text: string; target_anchor: number | null; category: 'associated' | 'unassociated' | 'excluded'; objects: string[] }
export type KnowledgeChange = { kind: "object" | "schema" | "document" | "external"; key: string; title: string; status: "added" | "removed" | "modified"; fields: string[] }
export type Definition = Range & { name: string; signature: string; comment: string | null }
export type File = { path: string; before: string | null; after: string | null; identity: string; excluded: boolean; present_before: boolean; present_after: boolean; image_before: string | null; image_after: string | null }
export type Diagnostic = { level: 'error' | 'warning' | 'design' | 'unknown'; path: string; detail: string; focus: number | null; category?: string; field?: string | null }
export type Side = 'base' | 'target'
export type CommitInfo = { id: string; title: string; message: string; author: string; time: string; parents: string[]; tags: string[] }
export type Comparison = { path: string; base: string | null; commit: CommitInfo | null }
export type View = { tool_version: string; mdx?: Record<string, Partial<Record<Side, string>>>; model: {
  title: string; base: string | null; target: string | null; base_commit: CommitInfo | null; target_commit: CommitInfo | null; fingerprint: string; base_fingerprint: string | null; files: File[];
  workspace_prefix: string; workspace: Workspace; baseline_workspace: Workspace | null;
  changes: Change[]; knowledge_changes?: KnowledgeChange[];
  item_comparisons?: Partial<Record<Side, Record<string, Record<string, {status:'equal' | 'modified' | 'added' | 'unknown'; counterpart:number | null}>>>>; diagnostics: Diagnostic[]; definitions: Record<string, Definition[]>;
  labels: Record<string, Range>; base_labels: Record<string, Range>; base_definitions: Record<string, Definition[]>;
  base_selection: string; target_selection: string; base_strategy: string;
  renames: [string, string][];
} }

async function request<T>(url: string): Promise<T> {
  const response = await fetch(url)
  if (!response.ok) throw new Error(await response.text())
  return response.json()
}
export const load = () => request<View>('./api/reader.json')
export const comparisons = () => request<Comparison[]>('./api/comparisons.json')
export const diff = async (path: string | null) => {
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

export function changedSpans(text: string, other: string): [number, number][] {
  const parts = diffChars(other, text, { maxEditLength: 1024, timeout: 25 })
  if (!parts) return []
  let offset = 0
  return parts.flatMap(part => {
    if (part.removed) return []
    const start = offset
    offset += part.value.length
    return part.added ? [[start, offset] as [number, number]] : []
  })
}

export function renderChanged(markdown: string, comparison: string, image?: (src: string) => string | undefined) {
  const parse = (text: string) => new DOMParser().parseFromString(render(text, image), 'text/html').body
  const body = parse(markdown)
  const old = parse(comparison)
  type Edit = { node: Text; spans: [number, number][] }
  function compare(left: Node, right: Node, edits: Edit[]): boolean {
    if (left.isEqualNode(right)) return true
    if (left instanceof Text && right instanceof Text) {
      const spans = changedSpans(left.data, right.data)
      if (spans.length) edits.push({ node: left, spans })
      return true
    }
    if (!(left instanceof Element) || !(right instanceof Element) || left.tagName !== right.tagName ||
      left.matches('math, pre, table') || left.childNodes.length !== right.childNodes.length ||
      left.attributes.length !== right.attributes.length ||
      [...left.attributes].some(attribute => right.getAttribute(attribute.name) !== attribute.value)) return false
    return [...left.childNodes].every((node, index) => compare(node, right.childNodes[index], edits))
  }
  const parts = diffArrays([...old.children], [...body.children], {
    comparator: (left, right) => left.isEqualNode(right), maxEditLength: 300, timeout: 25,
  })
  if (!parts) return body.innerHTML
  for (let i = 0; i < parts.length; i++) {
    const part = parts[i]
    if (!part.added) continue
    const preceding = parts[i - 1]
    if (preceding?.removed && preceding.value.length === 1 && part.value.length === 1) {
      const block = part.value[0]
      const edits: Edit[] = []
      if (compare(block, preceding.value[0], edits) && edits.length) {
        for (const { node, spans } of edits) {
          const fragment = body.ownerDocument.createDocumentFragment()
          let cursor = 0
          for (const [start, end] of spans) {
            fragment.append(node.data.slice(cursor, start))
            const mark = body.ownerDocument.createElement('mark')
            mark.textContent = node.data.slice(start, end)
            fragment.append(mark)
            cursor = end
          }
          fragment.append(node.data.slice(cursor))
          node.replaceWith(fragment)
        }
        continue
      }
    }
    for (const block of part.value) block.classList.add('diff-block')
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
export type NavNode = { id: string; title: string; children: NavNode[]; number?: string }

export function directory(workspace: Workspace | null | undefined): NavNode[] {
  if (!workspace?.schema) return []
  const roots: NavNode[] = []
  const objects = new Map(workspace.order.map(id => [id, { id, title: workspace.objects[id]?.title ?? id, children: [] } as NavNode]))
  for (const [id, node] of objects) {
    const parentId = workspace.objects[id]?.parent
    const parent = parentId && parentId !== '.' ? objects.get(parentId) : undefined
    ;(parent?.children ?? roots).push(node)
  }
  function number(nodes: NavNode[], parent = '') {
    let index = 0
    for (const node of nodes) {
      if (node.id !== '.') node.number = parent + (++index)
      if (node.children.length) number(node.children, node.number ? node.number + '.' : '')
    }
  }
  number(roots)
  return roots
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
