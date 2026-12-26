// The logic behind a chart in a reply: a `chart` tool's block (a `[[chart:bar:€]] Title` line over a Markdown table
// of plain numbers, crates/mimir-core/src/chart.rs), or a table the bot wrote that a chart makes sense for (a label or
// date column, one to four number columns in one unit, at least three rows). Also the numbers on the axes and in the
// summary, written the same way as the picture a chat app gets. Pure functions only, so they can be tested without a page.
import { MIN_ROWS, dateOf, decimalOf, isBlank, kindOf, numberOf, plain } from './comparison.core.ts'

export type ChartKind = 'line' | 'bar'
export type Series = { name: string; values: (number | null)[] }
/** `at`: where each label sits in time (a line of dates), when that isn't evenly spaced; else see `timeline`. */
export type ChartData = { kind: ChartKind; title: string; unit: string; labels: string[]; series: Series[]; at?: number[] }

export const MARK = '[[chart:'
export const MAX_ROWS = 100
export const MAX_SERIES = 4

/** A block's first line: its kind, unit and title; null when the line isn't one. */
export function chartLine(line: string): { kind: ChartKind; unit: string; title: string } | null {
  const m = line.trim().match(/^\[\[chart:(line|bar)(?::([^\]]*))?\]\]\s*(.*)$/)
  return m ? { kind: m[1] as ChartKind, unit: (m[2] ?? '').trim(), title: m[3].trim() } : null
}

/** A tool's block, from its line and its table (header first); null if it isn't one within the limits (then it's a table). */
export function fromBlock(meta: { kind: ChartKind; unit: string; title: string }, rows: string[][]): ChartData | null {
  const [head, ...body] = rows
  const names = head?.slice(1) ?? []
  if (!names.length || names.length > MAX_SERIES || !body.length || body.length > MAX_ROWS) return null
  const series: Series[] = names.map(n => ({ name: n, values: [] }))
  for (const r of body) {
    for (let j = 0; j < series.length; j++) {
      const cell = (r[j + 1] ?? '').trim()
      const n = cell === '' ? null : Number(cell)
      if (n !== null && (!Number.isFinite(n) || Math.abs(n) >= 1e15 || !/^-?\d/.test(cell))) return null
      series[j].values.push(n)
    }
  }
  if (series.every(s => s.values.every(v => v === null))) return null
  return { ...meta, labels: body.map(r => r[0] ?? ''), series }
}

// ---------------------------------------------------------------- tables a chart makes sense for

// A cell that is one amount and nothing else: an optional currency before it, an optional unit after it.
const AMOUNT = /^(?:(?:about|approx\.?|ca\.?)\s+)?[~≈]?\s*([A-Z]{3}\s?|[$€£¥₹₩₽₺₪฿₫]|[A-Z]{1,2}\$)?\s*[-−]?\s*\d[\d.,\s']*(?:\s*(?:k|bn)\b)?\s*(%|\/\s*\d+|[a-zA-Zµ°²³/]{1,8})?$/i
// Headers of columns that hold numbers but no amounts (an order ID, a phone number, the year a firm was founded, a
// postcode, a version), in English and Dutch, as whole words anywhere; "per year" is still an amount.
const NOT_A_MEASURE = /(?<!(?:\bper|\ba|\beach|\bevery|\bpro|\bje)\s+|\/\s*)(?<![\p{L}\p{N}])(?:id|ids|rank|ranking|year|jaar|bouwjaar|founded|opgericht|established|zip|zipcode|postal|postcode|phone|telephone|tel|telefoon|telefoonnummer|mobile|mobiel|version|versie|code|isbn|ean|sku|iban|nummer|ordernummer|bestelnummer|klantnummer|huisnummer|kvk)(?![\p{L}\p{N}])/iu
const NOT_A_MEASURE_ALONE = /^(#|no\.?|nr\.?)$/i
export const notAMeasure = (header: string) => NOT_A_MEASURE.test(header) || NOT_A_MEASURE_ALONE.test(header.trim())

/** A last row that adds up or averages the others (as a bar it would dwarf them). The same words as is_total in chart.rs. */
export function isTotal(label: string): boolean {
  const l = label.trim().replace(/:+$/, '').toLowerCase().replace(/^grand /, '').replace(/^sub/, '')
  return ['total', 'totals', 'totaal', 'sum', 'som', 'average', 'avg', 'mean', 'gemiddeld', 'gemiddelde'].includes(l) || l.startsWith('total ') || l.startsWith('totaal ')
}

/** The unit a cell's amount is in ("$", "%", "kg", "" for none); null when the cell is more than one amount. */
export function unitOf(text: string): string | null {
  const t = text.trim()
  if (/\d\s*[-–—]\s*\d|\bto\b/.test(t.replace(/^[-−]/, ''))) return null
  const m = t.match(AMOUNT)
  // numberOf reads "5 m" as five million: a unit that could be a scale is too unsure to draw.
  if (!m || numberOf(t) === null || /^(m|mm|b|t)$/i.test(m[2] ?? '')) return null
  return ((m[1] ?? '') + (m[2] ?? '')).replace(/\s+/g, '').toLowerCase()
}

const isYear = (c: string) => /^(19|20)\d\d$/.test(c.trim())

/**
 * The chart a Markdown table makes sense as, or null: at least three rows (and at most MAX_ROWS), the first column
 * names or dates (or years), and one to four columns of real amounts that share one unit. Dates (or years) in order
 * make a line; anything else bars. Nothing is guessed: a column with a range, a note, a second unit or a number that
 * could be read two ways (€1.250 with nothing to say which) stays out, and so does a last row of totals.
 */
export function fromTable(rows: string[][]): ChartData | null {
  const [head, ...all] = rows
  const body = all.length && isTotal(plain(all[all.length - 1][0] ?? '')) ? all.slice(0, -1) : all
  if (!head || head.length < 2 || body.length < MIN_ROWS || body.length > MAX_ROWS) return null
  const col = (j: number) => body.map(r => plain(r[j] ?? ''))
  const first = col(0)
  const years = first.every(isYear)
  const firstKind = years ? 'date' : kindOf(first)
  if (firstKind === 'number' || first.some(isBlank)) return null
  const picked: { j: number; unit: string; mark: '.' | ',' | null }[] = []
  for (let j = 1; j < head.length; j++) {
    const cells = col(j)
    const mark = decimalOf(cells.filter(c => !isBlank(c)))
    if (kindOf(cells) !== 'number' || notAMeasure(plain(head[j])) || mark === undefined) continue
    const units = new Set<string>()
    let ok = true
    for (const c of cells) {
      if (isBlank(c)) continue
      const u = unitOf(c)
      if (u === null) { ok = false; break }
      // "Free" is 0 in whatever unit the others are in.
      if (!/^free$|^included$/i.test(c)) units.add(u)
    }
    if (!ok || units.size > 1 || cells.filter(c => !isBlank(c)).length < 2) continue
    picked.push({ j, unit: [...units][0] ?? '', mark })
  }
  // One axis: only the columns in the first one's unit.
  const chosen = picked.filter(p => p.unit === picked[0]?.unit)
  if (!chosen.length || chosen.length > MAX_SERIES) return null
  const times = years ? first.map(Number) : firstKind === 'date' ? first.map(c => dateOf(c) ?? NaN) : null
  const ordered = !!times && times.every((t, i) => i === 0 || t >= times[i - 1])
  const apart = !!times && times.every((t, i) => i === 0 || t > times[i - 1])
  return {
    kind: ordered ? 'line' : 'bar',
    title: '',
    unit: unitShown(chosen[0].j, body),
    labels: first,
    series: chosen.map(({ j, mark }) => ({ name: plain(head[j]) || `Column ${j + 1}`, values: col(j).map(c => isBlank(c) ? null : numberOf(c, mark)) })),
    ...(apart && times ? { at: times } : {}),
  }
}

/**
 * Where each label sits in time, for a line whose labels are all dates written alike (2026, 2026-03 or 2026-03-01) and
 * in order, in days: a month's gap then looks like one. null otherwise (evenly spaced). As `timeline` in chart.rs.
 */
export function timeline(labels: string[]): number[] | null {
  const t: [number, number][] = []
  for (const l of labels) {
    const m = l.trim().match(/^(\d{4})(?:-(\d{2}))?(?:-(\d{2}))?$/)
    if (!m || (m[3] && !m[2])) return null
    const [y, mo, d] = [Number(m[1]), Number(m[2] ?? 1), Number(m[3] ?? 1)]
    if (mo < 1 || mo > 12 || d < 1 || d > 31) return null
    t.push([m[3] ? 3 : m[2] ? 2 : 1, Date.UTC(y, mo - 1, d) / 864e5])
  }
  const ok = t.length > 1 && t.every(x => x[0] === t[0][0]) && t.every((x, i) => i === 0 || x[1] > t[i - 1][1])
  return ok ? t.map(x => x[1]) : null
}

/** The fewest decimals (up to 6) that keep a chart's different numbers different: 100.001 and 100.003 aren't both 100. */
export function places(c: ChartData): number {
  const v = [...new Set(c.series.flatMap(s => s.values.filter((x): x is number => x !== null)))].sort((a, b) => a - b)
  for (let d = 0; d < 6; d++) {
    if (v.every((x, i) => i === 0 || roundAway(x * 10 ** d) !== roundAway(v[i - 1] * 10 ** d))) return d
  }
  return 6
}

/** Rounding half away from zero, as Rust's f64::round. */
const roundAway = (x: number) => Math.sign(x) * Math.round(Math.abs(x))

/** The unit as the table writes it (its case: "kWh", not "kwh"). */
function unitShown(j: number, body: string[][]): string {
  for (const r of body) {
    const m = plain(r[j] ?? '').trim().match(AMOUNT)
    if (m && (m[1] || m[2])) return ((m[1] ?? '') + (m[2] ?? '')).replace(/\s+/g, '')
  }
  return ''
}

// ---------------------------------------------------------------- numbers, as chart.rs writes them

const unitFirst = (u: string) => [...u].length <= 3 && /[$€£¥₹₩₽₺₪฿₫]$/.test(u)

function withUnit(num: string, unit: string): string {
  if (!unit) return num
  if (unit === '%' || unit.startsWith('/')) return num + unit
  if (unitFirst(unit) || /^[A-Z]{3}$/.test(unit)) {
    const sep = /^[A-Z]{3}$/.test(unit) ? ' ' : ''
    return num.startsWith('-') ? `-${unit}${sep}${num.slice(1)}` : `${unit}${sep}${num}`
  }
  return `${num} ${unit}`
}

function grouped(n: number, decimals: number): string {
  const s = Math.abs(n).toFixed(decimals)
  const [int, frac] = s.split('.')
  const g = int.replace(/\B(?=(\d{3})+(?!\d))/g, ',')
  const sign = n < 0 && /[1-9]/.test(s) ? '-' : ''
  return sign + g + (frac ? '.' + frac : '')
}

/** A value as a person reads it: €1,234.50, 0.0042 kg, 12%; with at least `places` decimals when its chart needs them. */
export function value(n: number, unit: string, places = 0): string {
  const a = Math.abs(n)
  const money = unitFirst(unit) || /^[A-Z]{3}$/.test(unit)
  const decimals = Math.max(places, Number.isInteger(n) || (a >= 1000 && !money) ? 0 : a >= 1 ? 2 : Math.min(12, Math.max(0, 2 - Math.floor(Math.log10(a)))))
  let s = grouped(n, decimals)
  // Money keeps its cents: $15.50, not $15.5.
  if (s.includes('.') && !(money && a >= 1)) s = s.replace(/0+$/, '').replace(/\.$/, '')
  return withUnit(s, unit)
}

/** Round ticks covering [lo, hi], about `count` of them, and their step. */
export function ticks(lo: number, hi: number, count = 5): { ticks: number[]; step: number } {
  if (Math.abs(hi - lo) < Number.EPSILON * Math.max(1, Math.abs(hi))) {
    const pad = lo === 0 ? 1 : Math.abs(lo) * 0.1
    lo -= pad; hi += pad
  }
  const rough = (hi - lo) / (Math.max(2, count) - 1)
  const mag = 10 ** Math.floor(Math.log10(rough))
  const step = [1, 2, 2.5, 5, 10].map(m => m * mag).find(s => s >= rough) ?? 10 * mag
  const out: number[] = []
  for (let i = Math.floor(lo / step); i <= Math.ceil(hi / step); i++) out.push(i * step)
  return { ticks: out, step }
}

/**
 * An axis tick: whole numbers in full under 10,000, then 10K, 2.5M, 1B; as many decimals as the step needs. Numbers
 * close together far from zero (an odometer) stay in full: 1,000,002.5 km, not 1.0000025M km.
 */
export function tick(n: number, step: number, top: number, unit: string): string {
  const a = Math.abs(top)
  const decimals = (s: number) => { let d = 0; while (d < 12 && Math.abs(Math.round(s * 10 ** d) - s * 10 ** d) >= 1e-6) d++; return d }
  let [div, suffix] = a >= 1e9 ? [1e9, 'B'] : a >= 1e6 ? [1e6, 'M'] : a >= 1e4 ? [1e3, 'K'] : [1, '']
  if (decimals(step / div) > 2) [div, suffix] = [1, '']
  return withUnit(n === 0 ? '0' : grouped(n / div, decimals(step / div)) + suffix, unit)
}

/**
 * Which labels along the bottom fit side by side, and where (kept inside [lo, hi]): every so many, the first always,
 * the last where there's room (in place of the one before it if need be). The same in chart.rs.
 */
export function thin(centers: number[], widths: number[], lo: number, hi: number, gap = 8): { i: number; x: number }[] {
  const n = centers.length
  if (!n) return []
  const spacing = n > 1 ? (centers[n - 1] - centers[0]) / (n - 1) : hi - lo
  const every = Math.max(1, Math.ceil((Math.max(...widths) + gap) / Math.max(spacing, 1e-6)))
  const place = (i: number) => ({ i, x: Math.min(Math.max(centers[i], lo + widths[i] / 2), hi - widths[i] / 2) })
  const clear = (a: { i: number; x: number }, b: { i: number; x: number }) => b.x - widths[b.i] / 2 >= a.x + widths[a.i] / 2 + gap
  const out: { i: number; x: number }[] = []
  for (let i = 0; i < n; i += every) { const p = place(i); if (!out.length || clear(out[out.length - 1], p)) out.push(p) }
  if (out[out.length - 1].i !== n - 1) {
    const end = place(n - 1)
    while (out.length > 1 && !clear(out[out.length - 1], end)) out.pop()
    if (clear(out[out.length - 1], end)) out.push(end)
  }
  return out
}

/** What the chart shows, in words, for a screen reader (and the chart's own description). */
export function describe(c: ChartData): string {
  const n = c.labels.length
  const head = `${c.kind === 'line' ? 'Line' : 'Bar'} chart${c.title ? `, ${c.title}` : ''}: ${n} ${n === 1 ? 'point' : 'points'}${n > 1 ? `, ${c.labels[0]} to ${c.labels[n - 1]}` : ''}.`
  const parts = c.series.map(s => {
    const pts = s.values.flatMap((v, i) => v === null ? [] : [[i, v] as const])
    if (!pts.length) return `${s.name}: no numbers.`
    const hi = pts.reduce((a, b) => b[1] > a[1] ? b : a), lo = pts.reduce((a, b) => b[1] < a[1] ? b : a)
    const v = (x: number) => value(x, c.unit, places(c))
    const from = pts.length > 1 && c.kind === 'line' ? ` From ${v(pts[0][1])} to ${v(pts[pts.length - 1][1])}.` : ''
    return `${s.name}:${from} Highest ${v(hi[1])} (${c.labels[hi[0]]}), lowest ${v(lo[1])} (${c.labels[lo[0]]}).`
  })
  return [head, ...parts].join(' ')
}

/** A reply's text with each chart line's mark as 📊, its numbers left as a table: for Copy. As `plain` in chart.rs. */
export const chartPlain = (text: string) => text.replace(/\[\[chart:[^\n]*?\]\]/g, '📊')
