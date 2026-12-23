// What changed between two versions of a file or card, line by line, in plain terms: lines added, lines removed, the
// rest the same. Pure functions with no imports, so they can be tested without a page (scripts/ui-flows.mjs).

export type Line = { kind: 'same' | 'add' | 'del'; text: string }
/** A run of unchanged lines folded away, to keep the changes in view. */
export type Skip = { kind: 'skip'; count: number }

/** Past this many line pairs to compare, a change is shown as the old text out and the new text in. */
const MAX_CELLS = 4_000_000

const split = (t: string) => t === '' ? [] : t.replace(/\r\n/g, '\n').replace(/\n$/, '').split('\n')

/** The lines of `now` against `old`: the longest run of lines they share stays, the rest is added or removed (removed
 *  first where a line was rewritten). */
export function diffLines(old: string, now: string): Line[] {
  const a = split(old), b = split(now)
  // What both start and end with is the same, whatever lies between.
  let start = 0
  while (start < a.length && start < b.length && a[start] === b[start]) start++
  let end = 0
  while (end < a.length - start && end < b.length - start && a[a.length - 1 - end] === b[b.length - 1 - end]) end++
  const x = a.slice(start, a.length - end), y = b.slice(start, b.length - end)
  const head: Line[] = a.slice(0, start).map(text => ({ kind: 'same', text }))
  const tail: Line[] = a.slice(a.length - end).map(text => ({ kind: 'same', text }))
  const n = x.length, m = y.length
  if (n * m > MAX_CELLS) return [...head, ...x.map(text => ({ kind: 'del' as const, text })), ...y.map(text => ({ kind: 'add' as const, text })), ...tail]
  // lcs[i][j]: how many lines x[i..] and y[j..] share, in a flat table.
  const w = m + 1, lcs = new Uint32Array((n + 1) * w)
  for (let i = n - 1; i >= 0; i--) for (let j = m - 1; j >= 0; j--)
    lcs[i * w + j] = x[i] === y[j] ? lcs[(i + 1) * w + j + 1] + 1 : Math.max(lcs[(i + 1) * w + j], lcs[i * w + j + 1])
  const mid: Line[] = []
  let i = 0, j = 0
  while (i < n || j < m) {
    if (i < n && j < m && x[i] === y[j]) { mid.push({ kind: 'same', text: x[i] }); i++; j++ }
    else if (i < n && (j >= m || lcs[(i + 1) * w + j] >= lcs[i * w + j + 1])) mid.push({ kind: 'del', text: x[i++] })
    else mid.push({ kind: 'add', text: y[j++] })
  }
  return [...head, ...mid, ...tail]
}

/** How many lines were added and removed. */
export function counts(lines: Line[]): { added: number; removed: number } {
  return { added: lines.filter(l => l.kind === 'add').length, removed: lines.filter(l => l.kind === 'del').length }
}

/** The changes with `around` unchanged lines either side; longer unchanged runs fold into a Skip. */
export function folded(lines: Line[], around = 2): (Line | Skip)[] {
  const near = lines.map((_, k) => lines.slice(Math.max(0, k - around), k + around + 1).some(l => l.kind !== 'same'))
  const out: (Line | Skip)[] = []
  lines.forEach((l, k) => {
    if (near[k]) return void out.push(l)
    const last = out.at(-1)
    if (last?.kind === 'skip') last.count++
    else out.push({ kind: 'skip', count: 1 })
  })
  return out
}

/** In plain words: "2 lines added, 1 removed", or that nothing differs. */
export function said(lines: Line[]): string {
  const { added, removed } = counts(lines)
  if (!added && !removed) return 'The same as now'
  const n = (k: number, what: string) => `${k} ${k === 1 ? 'line' : 'lines'} ${what}`
  return added && removed ? `${n(added, 'added')}, ${removed} removed` : added ? n(added, 'added') : n(removed, 'removed')
}
