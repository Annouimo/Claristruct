import MarkdownIt from 'markdown-it'

export type Entry = {
  id: number
  parent: number | null
  path: string
  name: string
  kind: 'directory' | 'file' | 'symlink' | 'submodule'
  mode: string
  valid_path: boolean
  size: number | null
}
export type Snapshot = { project: string; commit: string; entries: Entry[] }
export type Span = { start: number; end: number; line: number; end_line: number }
export type SymbolInfo = {
  id: number; parent: number | null; kind: string; name: string; signature: string
  decorators: string[]; docstring: string | null; span: Span
}
export type Structure = {
  partial: boolean
  symbols: SymbolInfo[]
  imports: { statement: string; span: Span; targets: { file: number; name: string | null }[] }[]
  calls: { expression: string; span: Span }[]
}
export type BlobInfo = { kind: string; text: string; bytes: Uint8Array<ArrayBuffer> }

async function request(url: string) {
  const response = await fetch(url)
  if (!response.ok) throw new Error(await response.text() || response.statusText)
  return response
}

export const snapshot = async (): Promise<Snapshot> => (await request('/api/snapshot')).json()
export const structure = async (id: number): Promise<Structure> => (await request('/api/structure/' + id)).json()
export async function blob(id: number): Promise<BlobInfo> {
  const response = await request('/api/blob/' + id)
  const bytes = new Uint8Array(await response.arrayBuffer())
  const kind = response.headers.get('x-blob-kind') || 'text'
  return { kind, bytes, text: kind === 'binary' ? '' : new TextDecoder('utf-8', { ignoreBOM: true }).decode(bytes) }
}

export function sourceSlice(blob: BlobInfo, span: Span): string {
  return new TextDecoder('utf-8', { fatal: true, ignoreBOM: true }).decode(blob.bytes.subarray(span.start, span.end))
}

const markdown = new MarkdownIt({ html: false })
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
