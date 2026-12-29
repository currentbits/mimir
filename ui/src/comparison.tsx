// A comparison table: a Markdown table in a bot's reply that a person can work with. Columns sort (prices and
// numbers as numbers, dates as dates), rows can be starred onto a shortlist, a filter narrows a long table, and the
// rows in view copy into a spreadsheet or save as CSV, with formula-like cells defused. Cells still render through
// the reply's own inline Markdown, so links keep their safety (opened outside the app, real host shown).
// Small tables stay plain; see `interactive` in comparison.core. A table a chart makes sense for (or a `chart` tool's
// numbers) also switches to a chart (chart.tsx).
import './comparison.css'
import { TrackButton, type TrackerSource } from './tracker-save'
import { useEffect, useId, useMemo, useRef, useState, type ReactNode } from 'react'
import { copyText, saveDownload } from './api'
import { Icon, tell } from './ui'
import { Chart } from './chart'
import { fromTable, type ChartData } from './chart.core'
import {
  FILTER_ROWS, decimalOf, kindOf, matches, nextSort, plain, sortRows, toCsv, toTsv, visibleRows,
  savedView, type ColumnKind, type Sort, type TrackerView,
} from './comparison.core'

const HAS_LINK = /\[[^\]\n]+\]\(https?:\/\/|https?:\/\//

type Props = {
  /** Header row first, as Markdown cell text. */
  rows: string[][]
  /** The reply's inline renderer, so cells look and link exactly as the rest of the reply does. */
  render: (md: string) => ReactNode[]
  /** A `chart` tool's numbers: shown as a chart first, with this table a tap away. */
  chart?: ChartData
  source?: TrackerSource
  tracked?: { key: number; view: TrackerView; notes: Record<string, string>; save: (view: TrackerView) => void; busy: boolean }
}

/** Mount it with `key={fingerprint(rows)}`: new content starts from a clean sort, filter and shortlist. */
export function ComparisonTable({ rows: all, render, chart: given, source, tracked }: Props) {
  const header = useMemo(() => all[0] ?? [], [all])
  const body = useMemo(() => all.slice(1), [all])
  const width = header.length
  const kinds: ColumnKind[] = useMemo(() => header.map((_, j) => kindOf(body.map(r => plain(r[j] ?? '')))), [header, body])
  // Which mark is decimal in each column, where its cells say (€980,00 beside €1.250): it sorts by that.
  const marks = useMemo(() => header.map((_, j) => decimalOf(body.map(r => plain(r[j] ?? '')))), [header, body])
  const names = useMemo(() => header.map((h, j) => plain(h) || `Column ${j + 1}`), [header])

  const [sort, setSort] = useState<Sort>(tracked?.view.sort ?? null)
  const [query, setQuery] = useState(tracked?.view.query ?? '')
  const [picked, setPicked] = useState<ReadonlySet<number>>(() => {
    const keys = new Set(tracked?.view.picked)
    return new Set(body.flatMap((r, i) => tracked && keys.has(r[tracked.key]) ? [i] : []))
  })
  const [onlyPicked, setOnlyPicked] = useState(tracked?.view.only ?? false)
  const state = { query, picked, only: onlyPicked, sort }
  const current = tracked && savedView(all, tracked.key, state)
  const changed = tracked && current && (current.query !== tracked.view.query || current.only !== tracked.view.only ||
    current.sort?.col !== tracked.view.sort?.col || current.sort?.dir !== tracked.view.sort?.dir ||
    JSON.stringify(current.picked) !== JSON.stringify(tracked.view.picked.filter(k => body.some(r => r[tracked.key] === k)).sort()))
  const [done, setDone] = useState<'copy' | 'csv' | null>(null)
  const [said, setSaid] = useState('')
  // Only offered where a chart makes sense; the table stays the default for a table the bot wrote.
  const drawn = useMemo(() => given ?? fromTable(all), [given, all])
  const [view, setView] = useState<'table' | 'chart'>(given ? 'chart' : 'table')
  const charted = !!drawn && view === 'chart'
  const hint = useId()
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined)
  useEffect(() => () => clearTimeout(timer.current), [])

  const showOnly = onlyPicked && (picked.size > 0 || !!tracked?.view.picked.length)
  const order = useMemo(() => sortRows(body, sort, kinds, marks)
    .filter(i => (!showOnly || picked.has(i)) && matches(body[i], query)), [body, sort, kinds, marks, showOnly, picked, query])
  const narrowed = order.length !== body.length

  const announce = (text: string) => setSaid(s => s === text ? text + '\u00A0' : text)
  const flash = (what: 'copy' | 'csv') => {
    setDone(what)
    clearTimeout(timer.current)
    timer.current = setTimeout(() => setDone(null), 1800)
  }

  const sortBy = (col: number) => {
    const next = nextSort(sort, col)
    setSort(next)
    announce(next ? `Sorted by ${names[col]}, ${dirWord(next.dir, kinds[col])}.` : 'Back in the original order.')
  }

  const pick = (i: number) => {
    const next = new Set(picked)
    const on = !next.has(i)
    if (on) next.add(i); else next.delete(i)
    setPicked(next)
    if (!next.size) setOnlyPicked(false)
    announce(`${rowName(body[i])} ${on ? 'added to' : 'removed from'} the shortlist. ${count(next.size, 'row')} shortlisted.`)
  }

  const rowsOut = () => visibleRows(header, body, order)
  const copy = () => copyText(toTsv(rowsOut())).then(
    () => { flash('copy'); announce(`Copied ${count(order.length, 'row')}, ready to paste into a spreadsheet.`) },
    e => tell(`Couldn't copy the table: ${e}`))
  const save = () => saveDownload(`comparison-${today()}.csv`, toCsv(rowsOut()), 'text/csv;charset=utf-8').then(
    where => { flash('csv'); announce(`Saved ${count(order.length, 'row')} as CSV to ${where}.`) },
    e => tell(`Couldn't save the table: ${e}`))

  const clear = () => { setQuery(''); setOnlyPicked(false) }
  const show = (v: 'table' | 'chart') => { setView(v); announce(v === 'chart' ? 'Showing the chart.' : 'Showing the table.') }

  return (
    <div className={drawn ? 'cmp cmp-wide' : 'cmp'}>
      <div className="cmp-bar" role="toolbar" aria-label="Table tools">
        {given?.title && <span className="cmp-title">{given.title}</span>}
        {drawn && (
          <div className="segmented cmp-view" role="group" aria-label="Show as">
            <button type="button" className={charted ? undefined : 'on'} aria-pressed={!charted} onClick={() => show('table')}>Table</button>
            <button type="button" className={charted ? 'on' : undefined} aria-pressed={charted} onClick={() => show('chart')}>Chart</button>
          </div>
        )}
        {!charted && (tracked || body.length >= FILTER_ROWS) && (
          <label className="cmp-filter">
            <Icon name="search" size={13} />
            <input className="input" type="search" value={query} placeholder="Filter rows" aria-label="Filter rows"
              onChange={e => setQuery(e.target.value)} onKeyDown={e => { if (e.key === 'Escape' && query) { e.stopPropagation(); setQuery('') } }} />
          </label>
        )}
        {!charted && (picked.size > 0 || showOnly) && (
          <button type="button" className={`cmp-chip${showOnly ? ' on' : ''}`} aria-pressed={showOnly} onClick={() => setOnlyPicked(v => !v)}
            title={showOnly ? 'Show every row' : 'Show only shortlisted rows'}>
            <Star on={showOnly} />Shortlist<span className="cmp-n">{picked.size}</span>
          </button>
        )}
        <span className="cmp-grow" />
        {!charted && narrowed && <span className="cmp-count">{order.length} of {body.length}</span>}
        {/* Copy and CSV go together: neither wraps onto a line of its own. */}
        <span className="cmp-acts">
        <button type="button" className="btn btn-ghost btn-sm cmp-act" onClick={copy} disabled={!order.length}
          title={narrowed ? 'Copy the rows in view, for a spreadsheet' : 'Copy the table, for a spreadsheet'}>
          <Icon name={done === 'copy' ? 'check' : 'copy'} size={13} /><span className="cmp-act-label">{done === 'copy' ? 'Copied' : 'Copy'}</span>
        </button>
        <button type="button" className="btn btn-ghost btn-sm cmp-act" onClick={save} disabled={!order.length}
          title={narrowed ? 'Save the rows in view as CSV' : 'Save the table as CSV'}>
          <Icon name={done === 'csv' ? 'check' : 'file'} size={13} /><span className="cmp-act-label">{done === 'csv' ? 'Saved' : 'CSV'}</span>
        </button>
        </span>
      </div>
      {tracked && current && changed && <div className="track-actions"><button type="button" className="btn btn-sm" disabled={tracked.busy} onClick={() => tracked.save(current)}>Save view</button><span className="hint">Keep this filter, sort and shortlist.</span></div>}
      <span id={hint} className="cmp-sr">Press to sort; press again to reverse, a third time for the original order.</span>
      <span className="cmp-sr" role="status" aria-live="polite">{said}</span>

      {charted ? <>{tracked && narrowed && <p className="hint">Chart includes all rows. Filters apply to the table.</p>}<Chart data={drawn} /></> : <div className="md-table cmp-scroll"><table>
        <thead><tr>
          <th scope="col" className="cmp-pick"><span className="cmp-sr">Shortlist</span></th>
          {header.map((c, j) => {
            const on = sort?.col === j ? sort.dir : null
            return (
              <th key={j} scope="col" className={kinds[j] === 'number' ? 'num' : undefined}
                aria-sort={on === 'asc' ? 'ascending' : on === 'desc' ? 'descending' : undefined}>
                <button type="button" className={`cmp-sort${on ? ' on' : ''}`} onClick={() => sortBy(j)} aria-describedby={hint}
                  title={sortTitle(names[j], kinds[j], on)}>
                  {/* A link can't sit inside a button: such a header sorts by its words alone. */}
                  <span>{HAS_LINK.test(c) ? names[j] : render(c)}</span>
                  <SortGlyph dir={on} />
                </button>
              </th>
            )
          })}
        </tr></thead>
        <tbody>
          {order.map(i => {
            const r = body[i]
            const on = picked.has(i)
            return (
              <tr key={i} className={on ? 'picked' : undefined}>
                <td className="cmp-pick">
                  <button type="button" className="cmp-star" aria-pressed={on} onClick={() => pick(i)}
                    aria-label={`Shortlist ${rowName(r)}`} title={on ? 'Remove from shortlist' : 'Add to shortlist'}>
                    <Star on={on} />
                  </button>
                </td>
                {Array.from({ length: Math.max(width, r.length) }, (_, k) =>
                  <td key={k} className={kinds[k] === 'number' ? 'num' : undefined}>{render(r[k] ?? '')}
                    {tracked && k === tracked.key && Object.hasOwn(tracked.notes, r[k]) && <small className="track-note">{tracked.notes[r[k]]}</small>}
                  </td>)}
              </tr>
            )
          })}
          {!order.length && (
            <tr><td colSpan={width + 1} className="cmp-empty">
              {query ? <>No rows match “{query}”.</> : showOnly ? 'No shortlisted rows in this update.' : 'No rows to show.'}{' '}
              <button type="button" className="cmp-link" onClick={clear}>Show all rows</button>
            </td></tr>
          )}
        </tbody>
      </table></div>}
      {source && <TrackButton source={source} rows={all} view={state} />}
    </div>
  )
}

function rowName(r: string[]): string {
  return plain(r[0] ?? '') || 'this row'
}

function dirWord(dir: 'asc' | 'desc', kind: ColumnKind): string {
  if (kind === 'number') return dir === 'asc' ? 'lowest first' : 'highest first'
  if (kind === 'date') return dir === 'asc' ? 'earliest first' : 'latest first'
  return dir === 'asc' ? 'A to Z' : 'Z to A'
}

function sortTitle(name: string, kind: ColumnKind, on: 'asc' | 'desc' | null): string {
  if (on === 'desc') return `Sorted by ${name}, ${dirWord('desc', kind)}. Press for the original order.`
  if (on === 'asc') return `Sorted by ${name}, ${dirWord('asc', kind)}. Press to reverse.`
  return `Sort by ${name}, ${dirWord('asc', kind)}`
}

const count = (n: number, what: string) => `${n} ${what}${n === 1 ? '' : 's'}`

function today(): string {
  const d = new Date()
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`
}

function Star({ on }: { on: boolean }) {
  return (
    <svg className={`icon cmp-star-icon${on ? ' on' : ''}`} width={14} height={14} viewBox="0 0 24 24" aria-hidden="true"
      fill={on ? 'currentColor' : 'none'} stroke="currentColor" strokeWidth={1.7} strokeLinejoin="round">
      <path d="m12 3.8 2.5 5.1 5.6.8-4 3.9.9 5.6-5-2.6-5 2.6.9-5.6-4-3.9 5.6-.8L12 3.8Z" />
    </svg>
  )
}

/** Both arrows when unsorted (faint, brighter on hover); one arrow, the way the column runs, when sorted. */
function SortGlyph({ dir }: { dir: 'asc' | 'desc' | null }) {
  return (
    <svg className={`cmp-glyph${dir ? ' ' + dir : ''}`} width={10} height={12} viewBox="0 0 10 12" aria-hidden="true"
      fill="none" stroke="currentColor" strokeWidth={1.5} strokeLinecap="round" strokeLinejoin="round">
      {dir !== 'desc' && <path className="up" d="M2 4.5 5 1.5l3 3" />}
      {dir !== 'asc' && <path className="dn" d="M2 7.5l3 3 3-3" />}
    </svg>
  )
}
