import { highlightedRows } from './highlight'
import { changedSpans, rows, type Change, type File } from './reader'

type Fragment = ReturnType<typeof highlightedRows>[number][number]
type Line = { side: 'base' | 'target'; number: number; oldNumber?: number; change?: Change; fragments: (Fragment & { edited?: boolean })[] }

const cache = new WeakMap<File, { base: Fragment[][]; target: Fragment[][] }>()

function tokens(file: File) {
  const saved = cache.get(file)
  if (saved) return saved
  const result = {
    base: (file.before?.length ?? 0) > 400_000 ? [] : highlightedRows(file.before ?? '', file.path),
    target: (file.after?.length ?? 0) > 400_000 ? [] : highlightedRows(file.after ?? '', file.path),
  }
  cache.set(file, result)
  return result
}

function mark(fragments: Fragment[], spans: [number, number][]): Line['fragments'] {
  let position = 0
  return fragments.flatMap(fragment => {
    const result: Line['fragments'] = []
    const limit = position + fragment.text.length
    let cursor = position
    for (const [start, end] of spans) {
      if (start >= limit) break
      if (end <= position) continue
      const from = Math.max(position, start)
      const to = Math.min(limit, end)
      if (from > cursor) result.push({ ...fragment, text: fragment.text.slice(cursor - position, from - position) })
      result.push({ ...fragment, text: fragment.text.slice(from - position, to - position), edited: true })
      cursor = to
    }
    if (cursor < limit) result.push({ ...fragment, text: fragment.text.slice(cursor - position) })
    position = limit
    return result
  })
}

export function codeRows(file: File, changes: Change[], show: (side: 'base' | 'target', line: number) => boolean, historical = false): Line[] {
  const syntax = tokens(file)
  const output: Line[] = []
  const additions = new Map<number, Change>()
  const removals = new Map<number, Change[]>()
  for (const change of changes) {
    if (change.side === 'target' && change.line !== null) additions.set(change.line, change)
    if (change.side === 'base' && change.target_anchor !== null) {
      const previous = removals.get(change.target_anchor) ?? []
      previous.push(change)
      removals.set(change.target_anchor, previous)
    }
  }
  const targetRows = rows(file.after)
  let oldNumber = 1
  const add = (side: Line['side'], number: number, text: string, change?: Change, other?: Change, previous?: number) => {
    if (!show(side, number) && (previous === undefined || !show('base', previous))) return
    const fragments = syntax[side][number - 1] ?? [{ text, kind: '', opaque: !file.path.endsWith('.py') }]
    output.push({
      side, number, change, oldNumber: previous,
      fragments: other && change ? mark(fragments, changedSpans(text, other.text)) : fragments,
    })
  }
  if (historical) {
    const byLine = new Map(changes.filter(item => item.side === 'base').map(item => [item.line, item]))
    rows(file.before).forEach((text, index) => {
      const change = byLine.get(index + 1)
      const anchor = change?.target_anchor
      const counterpart = anchor != null && removals.get(anchor)?.length === 1 && !additions.has(anchor + 1)
        ? additions.get(anchor) : undefined
      add('base', index + 1, text, change, counterpart)
    })
    return output
  }
  for (let number = 1; number <= targetRows.length + 1; number++) {
    const removed = removals.get(number) ?? []
    const replacement = removed.length === 1 && additions.has(number) && !additions.has(number + 1)
      ? additions.get(number) : undefined
    for (const change of removed) {
      add('base', change.line!, change.text, change, replacement)
      oldNumber = change.line! + 1
    }
    if (number <= targetRows.length) {
      const added = additions.get(number)
      const previous = !added && file.present_before && file.before !== null ? oldNumber++ : undefined
      add('target', number, targetRows[number - 1], added, replacement ? removed[0] : undefined, previous)
    }
  }
  if (!file.present_after && !changes.length) rows(file.before).forEach((text, index) => add('base', index + 1, text))
  return output
}
