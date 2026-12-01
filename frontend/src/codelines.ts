import { highlightedRows } from './highlight'
import { changedSpan, rows, type Change, type File } from './reader'

type Fragment = ReturnType<typeof highlightedRows>[number][number]
type Line = { side: 'base' | 'target'; number: number; change?: Change; fragments: (Fragment & { edited?: boolean })[] }

const cache = new WeakMap<File, { base: Fragment[][]; target: Fragment[][] }>()

function tokens(file: File) {
  const saved = cache.get(file)
  if (saved) return saved
  const result = {
    base: highlightedRows(file.before ?? '', file.path),
    target: highlightedRows(file.after ?? '', file.path),
  }
  cache.set(file, result)
  return result
}

function mark(fragments: Fragment[], [start, end]: [number, number]): Line['fragments'] {
  let position = 0
  return fragments.flatMap(fragment => {
    const length = fragment.text.length
    const from = Math.min(length, Math.max(0, start - position))
    const to = Math.min(length, Math.max(from, end - position))
    position += length
    return [
      { ...fragment, text: fragment.text.slice(0, from) },
      { ...fragment, text: fragment.text.slice(from, to), edited: true },
      { ...fragment, text: fragment.text.slice(to) },
    ].filter(piece => piece.text.length)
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
  let paired = new Map<number, Change>()
  const add = (side: Line['side'], number: number, text: string, change?: Change, other?: Change) => {
    if (!show(side, number)) return
    const fragments = syntax[side][number - 1] ?? [{ text, kind: '', opaque: !file.path.endsWith('.py') }]
    output.push({
      side, number, change,
      fragments: other && change ? mark(fragments, changedSpan(text, other.text)) : fragments,
    })
  }
  if (historical) {
    const byLine = new Map(changes.filter(item => item.side === 'base').map(item => [item.line, item]))
    rows(file.before).forEach((text, index) => add('base', index + 1, text, byLine.get(index + 1)))
    return output
  }
  for (let number = 1; number <= targetRows.length + 1; number++) {
    const removed = removals.get(number)
    if (removed?.length) {
      paired = new Map()
      removed.forEach((change, index) => {
        const newLine = number + index
        const replacement = additions.get(newLine)
        if (replacement) paired.set(newLine, change)
        add('base', change.line!, change.text, change, replacement)
      })
    }
    if (number <= targetRows.length) add('target', number, targetRows[number - 1], additions.get(number), paired.get(number))
  }
  if (!file.present_after && !changes.length) rows(file.before).forEach((text, index) => add('base', index + 1, text))
  return output
}
