// The logic behind a comparison table (a Markdown table in a bot's reply): what each cell says as plain text, how
// a column sorts (prices, numbers, dates or words), which rows a filter keeps, and how the rows a person can see
// leave as CSV or as tab-separated text for a spreadsheet, made safe against formula injection.
// Pure functions only, so they can be tested without a page.

/** Tables smaller than this stay plain: sorting three rows is clutter, not help. */
export const MIN_ROWS = 3
/** A filter box appears only once there are enough rows to look for one. */
export const FILTER_ROWS = 6

/** Whether a table is worth the controls: enough rows to compare and at least two columns to compare them by. */
export function interactive(rows: string[][]): boolean {
  return rows.length - 1 >= MIN_ROWS && (rows[0]?.length ?? 0) >= 2
}

const LINK = /\[([^\]\n]+)\]\((https?:\/\/[^\s)]+)\)/g

/** A cell's text as a reader sees it: no Markdown marks, a labelled link shows its label. */
export function plain(md: string): string {
  return md.replace(LINK, '$1').replace(/`([^`\n]+)`/g, '$1').replace(/\*\*([^*\n]+)\*\*/g, '$1')
    .replace(/(^|[^\w*])\*([^*\s][^*\n]*)\*/g, '$1$2').replace(/(^|[^\w])_([^_\s][^_\n]*)_(?!\w)/g, '$1$2')
    .replace(/<br\s*\/?>/gi, ' ').replace(/\s+/g, ' ').trim()
}

/** A cell's text for export: like `plain`, but a labelled link keeps where it goes, so a shortlist stays usable. */
export function exported(md: string): string {
  const withUrls = md.replace(LINK, (_, label: string, href: string) => {
    const l = plain(label)
    return l.replace(/^https?:\/\//, '').replace(/\/$/, '') === href.replace(/^https?:\/\//, '').replace(/\/$/, '') ? href : `${l} (${href})`
  })
  return plain(withUrls)
}

// ---------------------------------------------------------------- values

/** Cells that say "nothing here": they sort last whichever way a column runs. */
const BLANK = /^(|[-–—?]|n\/?a|none|unknown|tbd|tba|not (listed|available|specified)|varies)$/i
export const isBlank = (text: string) => BLANK.test(text.trim())

const FREE = /^(free|included|\$?0(\.0+)?)$/i
const SCALE: Record<string, number> = { k: 1e3, m: 1e6, mm: 1e6, b: 1e9, bn: 1e9, t: 1e12 }

const LEAD = /^(?:(?:from|up to|about|approx\.?|ca\.?|under|over|starting at)\s+)?[~≈<>≤≥+]?\s*(?:[A-Z]{3}\s?|[$€£¥₹₩₽₺₪฿₫]|[A-Z]{1,2}\$)?\s*([-−]?)\s*(\d[\d.,\s']*)(?:\s*(k|mm|m|bn|b|t)\b)?/i

/** The mark between whole numbers and decimals: "1,299.50" or "1.299,50". */
export type Mark = '.' | ','

/**
 * What the marks in a number's digits say about which one is decimal: '.' or ',' for sure; 'either' when a lone mark
 * has exactly three digits after it (1.250 is 1250 in Dutch and 1.25 in English); null when there's none to go by;
 * 'bad' when it isn't written as an amount is (1.2.3, 06 1234 5678, 007).
 */
function marksOf(raw: string): Mark | 'either' | 'bad' | null {
  let d = raw.trim().replace(/[.,]$/, '')
  if (/[\s']/.test(d)) {
    // Spaces (or apostrophes) only group thousands: 1 250 000, 12'500.
    if (!/^\d{1,3}(?:[\s']\d{3})+(?:[.,]\d+)?$/.test(d)) return 'bad'
    d = d.replace(/[\s']/g, '')
  }
  if (/^0\d/.test(d)) return 'bad'
  const dots = d.split('.').length - 1, commas = d.split(',').length - 1
  if (dots && commas) {
    // Whichever comes last is the decimal one, once, after whole numbers grouped by the other: 1,299.50, 1.299,50.
    const dec: Mark = d.lastIndexOf(',') > d.lastIndexOf('.') ? ',' : '.'
    const group = dec === ',' ? '\\.' : ','
    return new RegExp(`^\\d{1,3}(?:${group}\\d{3})+\\${dec}\\d+$`).test(d) ? dec : 'bad'
  }
  if (dots > 1 || commas > 1) {
    // Only grouping: 1.250.000 (Dutch), 12,000,000.
    const m = dots ? '\\.' : ','
    return new RegExp(`^\\d{1,3}(?:${m}\\d{3})+$`).test(d) ? (dots ? ',' : '.') : 'bad'
  }
  if (!dots && !commas) return null
  const [before, after] = d.split(/[.,]/)
  return after.length === 3 && before.length <= 3 && before !== '0' ? 'either' : (dots ? '.' : ',')
}

/**
 * The decimal mark a column's numbers use: settled by any cell that says (€1.250,50 or €980,00: comma; 1.25: dot). Else
 * by a whole amount beside them (€980 or 980 beside €1.250: with three decimals it would be €980.000), or a comma after
 * a dollar or pound sign ($1,299), which only ever groups thousands. null when no cell has a mark that could mean either;
 * undefined when it can't be told (only €1.250s, or cells that disagree), so a number in it can't be read for sure.
 */
export function decimalOf(cells: string[]): Mark | null | undefined {
  let sure: Mark | null = null, whole = false
  const lone = new Set<Mark>()
  for (const c of cells) {
    const t = c.trim(), m = t.match(LEAD)
    if (!m || FREE.test(t)) continue
    const k = marksOf(m[2])
    if (k === '.' || k === ',') {
      if (sure && sure !== k) return undefined
      sure = k
    } else if (k === 'either') {
      const mark: Mark = m[2].includes(',') ? ',' : '.'
      lone.add(mark)
      if (mark === ',' && /[$£]/.test(t)) whole = true
    } else if (k === null && !m[3] && (m[2].trim().length >= 3 || /[$€£]/.test(t))) whole = true
  }
  if (sure || !lone.size) return sure
  return whole && lone.size === 1 ? (lone.has(',') ? '.' : ',') : undefined
}

/**
 * The number a cell leads with, as a person reads it: "$1,299", "€1.299,00", "1.2k", "≈ 45%", "4.5/5", "$10–20"
 * (its low end), "Free" (0). Null when the cell isn't a number. `mark`, the column's decimal mark (decimalOf), settles a
 * lone mark before three digits; without it, 1,299 groups thousands and 1.250 is a decimal.
 */
export function numberOf(text: string, mark?: Mark | null): number | null {
  const t = text.trim()
  if (FREE.test(t)) return 0
  // Up to a few marks may lead: a currency symbol or code, "~", "≈", "<", "from", "up to".
  const m = t.match(LEAD)
  if (!m) return null
  const kind = marksOf(m[2])
  if (kind === 'bad') return null
  // Unsettled, as before: 1,299 groups thousands, 1.250 is a decimal (both: the dot is decimal).
  const dec: Mark | null = kind === 'either' ? mark ?? '.' : kind
  let digits = m[2].replace(/[\s']/g, '').replace(/[.,]$/, '')
  digits = dec === ',' ? digits.replace(/\./g, '').replace(',', '.') : digits.replace(/,/g, '')
  const n = Number(digits)
  if (!Number.isFinite(n)) return null
  const scale = m[3] ? SCALE[m[3].toLowerCase()] ?? 1 : 1
  return (m[1] ? -1 : 1) * n * scale
}

const MONTH = /^(?:\d{1,2}\s+)?(jan|feb|mar|apr|may|jun|jul|aug|sep|sept|oct|nov|dec)[a-z]*\.?(\s+\d{1,2})?,?\s+\d{4}$/i

/** A date a cell names (2026-03-01, "Mar 1, 2026", "1 March 2026"), as a time; null otherwise. */
export function dateOf(text: string): number | null {
  const t = text.trim()
  if (!/^\d{4}-\d{2}-\d{2}(?:[T ][\d:]+)?$/.test(t) && !MONTH.test(t)) return null
  const ms = Date.parse(t.replace(/(\d)(st|nd|rd|th)\b/, '$1'))
  return Number.isNaN(ms) ? null : ms
}

export type ColumnKind = 'number' | 'date' | 'text'

/** How a column sorts: by number or date when nearly every filled cell reads as one, else as words. */
export function kindOf(cells: string[]): ColumnKind {
  const filled = cells.filter(c => !isBlank(c))
  if (!filled.length) return 'text'
  if (filled.every(c => dateOf(c) !== null)) return 'date'
  const numeric = filled.filter(c => numberOf(c) !== null).length
  return numeric / filled.length >= 0.8 ? 'number' : 'text'
}

// ---------------------------------------------------------------- sorting and filtering

export type Sort = { col: number; dir: 'asc' | 'desc' } | null

const collator = new Intl.Collator(undefined, { numeric: true, sensitivity: 'base' })

/**
 * Row indexes in display order. Blank cells, and cells a number/date column can't read, sink to the bottom in
 * both directions; ties keep the order the reply gave (the sort is stable). `marks`: each column's decimalOf.
 */
export function sortRows(rows: string[][], sort: Sort, kinds: ColumnKind[], marks: (Mark | null | undefined)[] = []): number[] {
  const order = rows.map((_, i) => i)
  if (!sort) return order
  const kind = kinds[sort.col] ?? 'text'
  // A column that says which mark is decimal (€980,00 beside €1.250) sorts by it.
  const mark = marks[sort.col]
  const key = (i: number): number | string | null => {
    const text = plain(rows[i][sort.col] ?? '')
    if (isBlank(text)) return null
    return kind === 'number' ? numberOf(text, mark) : kind === 'date' ? dateOf(text) : text
  }
  const keys = order.map(key)
  const sign = sort.dir === 'asc' ? 1 : -1
  return order.sort((a, b) => {
    const ka = keys[a], kb = keys[b]
    if (ka === null || kb === null) return ka === kb ? a - b : ka === null ? 1 : -1
    const c = typeof ka === 'number' && typeof kb === 'number' ? ka - kb : collator.compare(String(ka), String(kb))
    return c ? c * sign : a - b
  })
}

/** Next sort when a column's header is pressed: ascending, then descending, then the reply's own order. */
// Text reads A→Z first; numbers and dates low→high, which for a price is cheapest first.
export function nextSort(sort: Sort, col: number): Sort {
  if (!sort || sort.col !== col) return { col, dir: 'asc' }
  return sort.dir === 'asc' ? { col, dir: 'desc' } : null
}

/** Whether a row holds every word of a filter, in any cell, ignoring case and accents. */
export function matches(row: string[], query: string): boolean {
  const words = fold(query).split(/\s+/).filter(Boolean)
  if (!words.length) return true
  const hay = fold(row.map(exported).join(' \u0000 '))
  return words.every(w => hay.includes(w))
}

const fold = (s: string) => s.normalize('NFKD').replace(/\p{M}/gu, '').toLowerCase()

// ---------------------------------------------------------------- export

/**
 * A cell made safe for a spreadsheet. A value that starts like a formula (=, +, -, @, a tab or a carriage return,
 * or their full-width forms, even after leading spaces) is prefixed with an apostrophe so it stays text; a plain
 * number such as -12.5 or +3% is left alone, since it can't run anything.
 */
export function safeCell(text: string): string {
  // oxlint-disable-next-line no-control-regex -- stripping control characters is the point
  const t = text.replace(/[\u0000-\u0008\u000B\u000C\u000E-\u001F\u007F]/g, '')
  if (/^[+-]?\d+(?:[.,]\d+)*%?$/.test(t) || t === '-') return t
  return /^\s*[=+\-@＝＋－＠]/.test(t) || /^[\t\r\n]/.test(t) ? `'${t}` : t
}

/** Rows as CSV (RFC 4180, every field quoted, CRLF), with a byte-order mark so Excel reads it as UTF-8. */
export function toCsv(rows: string[][]): string {
  const field = (s: string) => `"${safeCell(s).replace(/"/g, '""')}"`
  return '\uFEFF' + rows.map(r => r.map(field).join(',')).join('\r\n') + '\r\n'
}

/** Rows as tab-separated text, which a spreadsheet pastes into columns; tabs and line breaks inside a cell become spaces. */
export function toTsv(rows: string[][]): string {
  return rows.map(r => r.map(c => safeCell(c.replace(/[\t\r\n]+/g, ' '))).join('\t')).join('\n')
}

/** The rows a person can see, header first, as exported text. */
export function visibleRows(header: string[], rows: string[][], order: number[]): string[][] {
  const width = header.length
  return [header.map(exported), ...order.map(i => Array.from({ length: width }, (_, j) => exported(rows[i][j] ?? '')))]
}

/** A short, stable fingerprint of a table's content, so interactive state resets when the table changes. */
export function fingerprint(rows: string[][]): string {
  let h = 2166136261
  const s = rows.map(r => r.join('\u001F')).join('\u001E')
  for (let i = 0; i < s.length; i++) { h ^= s.charCodeAt(i); h = Math.imul(h, 16777619) }
  return (h >>> 0).toString(36) + ':' + s.length
}

/** Tracker preferences follow row keys across reordering. The in-memory table uses row indexes. */
export type TrackerView = { query: string; sort: Sort; picked: string[]; only: boolean }
export type TableView = Omit<TrackerView, 'picked'> & { picked: ReadonlySet<number> }

export function savedView(rows: string[][], key: number, view: TableView): TrackerView {
  return { ...view, picked: [...view.picked].map(i => rows[i + 1][key]).sort() }
}
