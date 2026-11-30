import MarkdownIt from 'markdown-it'
import { katex } from '@mdit/plugin-katex'

export type Entry = {
  id: number
  parent: number | null
  path: string
  name: string
  kind: 'directory' | 'file' | 'symlink' | 'submodule'
  mode: string
  link_commit?: string
  valid_path: boolean
  size: number | null
}
export type Side = 'target' | 'base'
export type Change = { kind: string; old: number | null; new: number | null }
export type Reading = { writable: boolean; advanced: boolean; baseline: string | null; pending: number[]; excluded: number[]; events: number[]; parts: Record<number, string[]> }
export type Snapshot = {
  project: string; commit: string; entries: Entry[]; token: string
  base: { commit: string; entries: Entry[] } | null
  changes: [number, Change][]; baseline_error: string | null; reading: Reading | null; static_view: boolean
}
export type Span = { start: number; end: number; line: number; end_line: number }
export type SymbolInfo = {
  id: number; parent: number | null; kind: string; name: string; signature: string
  decorators: string[]; docstring: string | null; span: Span; preview: string | null; digest: string
}
export type Structure = {
  partial: boolean
  symbols: SymbolInfo[]
  imports: { statement: string; span: Span; targets: { file: number; name: string | null; evidence: string }[] }[]
  calls: { expression: string; span: Span }[]
}
export type BlobInfo = { kind: string; text: string; bytes: Uint8Array<ArrayBuffer> }
export type Action =
  | { action: 'open'; reference: string }
  | { action: 'confirm'; file: number; part?: string }
  | { action: 'confirm_scope'; directory: number | null }
  | { action: 'confirm_event'; change: number }
  | { action: 'advance' }

async function request(url: string, options?: RequestInit) {
  const response = await fetch(url, options)
  if (!response.ok) throw new Error(await response.text() || response.statusText)
  return response
}

const resource = (token: string, file: string) => './api/session/' + token + '/' + file
export const snapshot = async (): Promise<Snapshot> => (await request('./api/snapshot.json')).json()
export const update = async (token: string, payload: Action): Promise<Snapshot> =>
  (await request(resource(token, 'action'), { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(payload) })).json()
export const rawUrl = (token: string, side: Side, id: number) => resource(token, side + '/blob/' + id + '/content.bin')
export async function structure(token: string, side: Side, id: number): Promise<Structure> {
  const result = await (await request(resource(token, side + '/structure/' + id + '/index.json'))).json()
  if ('Err' in result) throw new Error(result.Err)
  return result.Ok
}
export const patch = async (token: string, id: number): Promise<string> =>
  (await request(resource(token, 'diff/' + id + '/patch.json'))).json()
export async function blob(project: Snapshot, side: Side, entry: Entry): Promise<BlobInfo> {
  let response: Response
  try {
    response = await request(rawUrl(project.token, side, entry.id))
  } catch (error) {
    if (!project.static_view) throw error
    const info = await fetch(resource(project.token, side + '/blob/' + entry.id + '/error.json'))
    if (info.ok) throw new Error(await info.json())
    throw new Error('Blob is unavailable in this publication')
  }
  const bytes = new Uint8Array(await response.arrayBuffer())
  try {
    if (bytes.includes(0)) throw new Error('Binary content')
    const text = new TextDecoder('utf-8', { fatal: true, ignoreBOM: true }).decode(bytes)
    const kind = entry.kind === 'symlink' ? 'symlink' : text.startsWith('version https://git-lfs.github.com/spec/v1\n') ? 'lfs' : 'text'
    return { kind, bytes, text }
  } catch {
    return { kind: 'binary', bytes, text: '' }
  }
}
export function sourceSlice(blob: BlobInfo, span: Span): string {
  return new TextDecoder('utf-8', { fatal: true, ignoreBOM: true }).decode(blob.bytes.subarray(span.start, span.end))
}

const markdown = new MarkdownIt({ html: false }).use(katex, {
  output: 'mathml',
  throwOnError: false,
  trust: false,
  maxExpand: 100,
  maxSize: 20,
})
markdown.renderer.rules.image = (tokens, index) => {
  const image = tokens[index]
  return '<span class="unavailable">[Image: ' + markdown.utils.escapeHtml(image.content) + ']</span>'
}

function relativePath(source: string, link: string): string | null {
  if (link.startsWith('/') || link.includes('\\')) return null
  const parts = source.split('/').slice(0, -1)
  for (const component of link.split('/')) {
    if (component === '..') {
      if (!parts.length) return null
      parts.pop()
    } else if (component && component !== '.') parts.push(component)
  }
  return parts.join('/')
}

markdown.renderer.rules.link_open = (tokens, index, options, env: { entry: Entry; entries: Entry[] }, self) => {
  const token = tokens[index]
  const href = token.attrGet('href') ?? ''
  if (/^https?:\/\//i.test(href) || /^mailto:/i.test(href)) {
    token.attrSet('target', '_blank')
    token.attrSet('rel', 'noopener noreferrer')
    return self.renderToken(tokens, index, options)
  }
  try {
    const [path, fragment] = href.split('#', 2)
    const targetPath = path ? relativePath(env.entry.path, decodeURIComponent(path)) : env.entry.path
    const matches = env.entries.filter(entry => env.entry.valid_path && entry.valid_path && entry.path === targetPath)
    if (matches.length === 1) {
      token.attrSet('href', '#entry-' + matches[0].id)
      token.attrSet('data-entry', String(matches[0].id))
      if (fragment) token.attrSet('data-fragment', decodeURIComponent(fragment))
      return self.renderToken(tokens, index, options)
    }
  } catch {
    // A malformed URL still has readable link text.
  }
  token.attrSet('href', '#')
  token.attrSet('aria-disabled', 'true')
  token.attrSet('title', 'Link cannot be resolved in this commit')
  token.attrSet('class', 'unavailable')
  return self.renderToken(tokens, index, options)
}

export const headingSlug = (heading: string) => heading.toLowerCase().trim().replace(/[^\p{L}\p{N}\s_-]/gu, '').replace(/\s+/g, '-')
export const renderMarkdown = (text: string, entry: Entry, entries: Entry[]) => markdown.render(text, { entry, entries })

export function documentPreview(text: string) {
  const tokens = markdown.parse(text, {})
  const headings: string[] = []
  let introduction = ''
  for (let i = 1; i < tokens.length; i++) {
    if (tokens[i].type !== 'inline') continue
    const text = tokens[i].children?.map(token => token.type === 'softbreak' ? ' ' : token.content).join('') ?? tokens[i].content
    if (tokens[i - 1].type === 'heading_open') headings.push(text)
    if (tokens[i - 1].type === 'paragraph_open' && !introduction) introduction = text
  }
  return { headings: headings.slice(0, 5), introduction: introduction.length > 200 ? introduction.slice(0, 197) + '…' : introduction }
}

export function symbolKey(index: Structure, symbol: SymbolInfo): string {
  const names = [symbol.kind + ' ' + symbol.name]
  while (symbol.parent !== null) {
    symbol = index.symbols[symbol.parent]
    names.unshift(symbol.kind + ' ' + symbol.name)
  }
  return names.join(' / ')
}
