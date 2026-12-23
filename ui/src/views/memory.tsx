import { useContext, useEffect, useState } from 'react'
import type { ReactNode } from 'react'
import { invoke } from '../api'
import { ago } from '../format'
import { Markdown } from '../markdown'
import { ask, tell, Empty, Icon, Segmented } from '../ui'
import { useLeave } from './inbox'
import { useLoad, HOUSEHOLD, Bots } from '../shared'
import type { Bot, Kind, Skill } from '../types'
import { dueOf, SaveTask } from './capture'
import { TaskChats } from '../work'
import { AboutYou } from './about-you'
import './memory.css'

export type EntryRow = {
  capture_key?: string | null
  id: number; kind: Kind; title: string; body: string; source: string; created_at: number
  status: 'active' | 'superseded' | 'forgotten'; superseded_by: number | null; access_count: number; pinned?: boolean; background?: boolean
  origin?: '' | 'you' | 'bot' | 'tidy' | 'import' | 'know_me'; bot_id?: number | null; tainted?: boolean; missteps?: number; valid_until?: number | null; asked?: string | null
  /** Kept by one bot only (0: all bots). */
  for_bot?: number
}

type Suggestion = { id: number; action: 'add' | 'update' | 'forget' | 'demote'; entry_id: number | null; type: Kind; title: string; body: string; reason: string; check?: string | null; tainted?: boolean }

const KINDS: { id: Kind; title: string; empty: string }[] = [
  { id: 'convention', title: 'Preferences', empty: 'How you like things done.' },
  { id: 'knowledge', title: 'Facts', empty: 'People, places and details about your life.' },
  { id: 'task', title: 'Tasks', empty: 'Things you asked it to keep track of.' },
]

const KIND_SINGULAR: Record<Kind, string> = { convention: 'Preference', knowledge: 'Fact', task: 'Task' }

// ---------------- search: words, dates and filters ----------------

/** A span of saved dates, unix seconds, from inclusive and to exclusive. */
type Span = { from: number; to: number; label: string }

const MONTHS = ['january', 'february', 'march', 'april', 'may', 'june', 'july', 'august', 'september', 'october', 'november', 'december']
const MONTH_NAME = new Intl.DateTimeFormat(undefined, { month: 'long', year: 'numeric' })
const DAY_NAME = new Intl.DateTimeFormat(undefined, { day: 'numeric', month: 'short', year: 'numeric' })
const at = (d: Date) => Math.floor(d.getTime() / 1000)
const dayStart = (d: Date) => new Date(d.getFullYear(), d.getMonth(), d.getDate())
const addDays = (d: Date, n: number) => new Date(d.getFullYear(), d.getMonth(), d.getDate() + n)

/** A month name ("march", "mar", "sept"): its index, or -1. Three-letter forms are read only with a year or "in". */
const monthOf = (w: string, strict: boolean) => {
  const full = MONTHS.indexOf(w)
  // "may" is a word too: a month only with a year or "in" before it.
  if (full >= 0) return strict || w !== 'may' ? full : -1
  if (!strict) return -1
  return w === 'sept' ? 8 : MONTHS.findIndex(m => w.length === 3 && m.startsWith(w))
}

/** A month or year as a span: a month without a year is the latest one that has started. */
function periodOf(month: number, year: number | null, now: Date): Span {
  if (month < 0) {
    const y = year as number
    return { from: at(new Date(y, 0, 1)), to: at(new Date(y + 1, 0, 1)), label: String(y) }
  }
  const y = year ?? (month > now.getMonth() ? now.getFullYear() - 1 : now.getFullYear())
  const start = new Date(y, month, 1)
  return { from: at(start), to: at(new Date(y, month + 1, 1)), label: MONTH_NAME.format(start) }
}

/** Reads a date out of a search ("last week", "in March", "2025", "before June", "2026-03-14"): the span of saved
 *  dates it means, and the words left to search for. */
function readWhen(query: string, now = new Date()): { span: Span; phrase: string; rest: string } | null {
  const q = query.toLowerCase()
  const today = dayStart(now)
  const found = (index: number, text: string, span: Span) => ({ span, phrase: text.trim(), rest: (query.slice(0, index) + ' ' + query.slice(index + text.length)).replace(/\s+/g, ' ').trim() })
  let m: RegExpExecArray | null
  if ((m = /\b(?:saved\s+)?today\b/.exec(q))) return found(m.index, m[0], { from: at(today), to: at(addDays(today, 1)), label: 'today' })
  if ((m = /\b(?:saved\s+)?yesterday\b/.exec(q))) return found(m.index, m[0], { from: at(addDays(today, -1)), to: at(today), label: 'yesterday' })
  if ((m = /\b(?:in\s+the\s+)?(?:last|past)\s+(\d{1,3})\s+(day|week|month)s?\b/.exec(q))) {
    const n = Number(m[1]), unit = m[2]
    const from = unit === 'day' ? addDays(today, -n + 1) : unit === 'week' ? addDays(today, -7 * n + 1) : new Date(today.getFullYear(), today.getMonth() - n, today.getDate() + 1)
    return found(m.index, m[0], { from: at(from), to: Infinity, label: `in the last ${n} ${unit}${n === 1 ? '' : 's'}` })
  }
  if ((m = /\b(this|last|past)\s+(week|month|year)\b/.exec(q))) {
    const [, which, unit] = m
    if (which === 'past') {
      const from = unit === 'week' ? addDays(today, -6) : unit === 'month' ? new Date(today.getFullYear(), today.getMonth() - 1, today.getDate() + 1) : new Date(today.getFullYear() - 1, today.getMonth(), today.getDate() + 1)
      return found(m.index, m[0], { from: at(from), to: Infinity, label: `in the past ${unit}` })
    }
    const back = which === 'last' ? 1 : 0
    if (unit === 'week') {
      // Weeks start on Monday.
      const monday = addDays(today, -((today.getDay() + 6) % 7) - 7 * back)
      return found(m.index, m[0], { from: at(monday), to: at(addDays(monday, 7)), label: `${which} week` })
    }
    if (unit === 'month') {
      const start = new Date(today.getFullYear(), today.getMonth() - back, 1)
      return found(m.index, m[0], { from: at(start), to: at(new Date(start.getFullYear(), start.getMonth() + 1, 1)), label: `in ${MONTH_NAME.format(start)}` })
    }
    const year = periodOf(-1, today.getFullYear() - back, now)
    return found(m.index, m[0], { ...year, label: `in ${year.label}` })
  }
  if ((m = /\b((?:19|20)\d{2})-(\d{2})(?:-(\d{2}))?\b/.exec(q))) {
    const y = Number(m[1]), mo = Number(m[2]) - 1, d = m[3] ? Number(m[3]) : 0
    if (mo < 0 || mo > 11 || (m[3] && (d < 1 || d > 31))) return null
    if (!d) { const month = periodOf(mo, y, now); return found(m.index, m[0], { ...month, label: `in ${month.label}` }) }
    const start = new Date(y, mo, d)
    if (start.getMonth() !== mo) return null
    return found(m.index, m[0], { from: at(start), to: at(addDays(start, 1)), label: `on ${DAY_NAME.format(start)}` })
  }
  // "before March", "since 2025", "after june 2026", "in may", "march 2026", "march", "2025".
  const relative = (rel: string | undefined, span: Span): Span =>
    rel === 'before' ? { from: -Infinity, to: span.from, label: `before ${span.label}` }
    : rel === 'after' ? { from: span.to, to: Infinity, label: `after ${span.label}` }
    : rel === 'since' || rel === 'from' ? { from: span.from, to: Infinity, label: `since ${span.label}` }
    : { ...span, label: `in ${span.label}` }
  if ((m = /\b(?:(before|after|since|from|in)\s+)?(?:([a-z]{3,9})\s+)?((?:19|20)\d{2})\b/.exec(q))) {
    const month = m[2] ? monthOf(m[2], true) : -1
    if (m[2] && month < 0) {
      // "dentist 2025": the year alone.
      const i = m.index + m[0].lastIndexOf(m[3])
      return found(i, m[3], relative(undefined, periodOf(-1, Number(m[3]), now)))
    }
    return found(m.index, m[0], relative(m[1], periodOf(month, Number(m[3]), now)))
  }
  const re = /\b(?:(before|after|since|from|in)\s+)?([a-z]{3,9})\b/g
  while ((m = re.exec(q))) {
    const month = monthOf(m[2], !!m[1])
    if (month >= 0) return found(m.index, m[0], relative(m[1], periodOf(month, null, now)))
    // "in march" read past "in": try the next word on its own too.
    if (m[1]) re.lastIndex = m.index + m[0].length - m[2].length
  }
  return null
}

/** Search words as the bots' search takes them: letters and digits, two or more, lower case, accents ignored. */
const fold = (s: string) => s.normalize('NFD').replace(/\p{M}/gu, '').toLowerCase()
const wordsOf = (s: string) => [...new Set(fold(s).split(/[^\p{L}\p{N}]+/u).filter(w => w.length >= 2))]

/** Where each search word starts a word in a memory: its label, its text, where it was learned, what you said. */
const FIELDS: { key: 'title' | 'body' | 'source' | 'asked'; name: string }[] = [
  { key: 'title', name: 'the label' }, { key: 'body', name: 'the text' }, { key: 'source', name: 'where it was learned' }, { key: 'asked', name: 'what you said' },
]
function matchOf(r: EntryRow, words: string[]): { field: string; words: string[] }[] {
  const out: { field: string; words: string[] }[] = []
  for (const f of FIELDS) {
    const tokens = wordsOf(r[f.key] ?? '')
    const hit = words.filter(w => tokens.some(t => t.startsWith(w)))
    if (hit.length) out.push({ field: f.name, words: hit })
  }
  return out
}

type Filters = { kind: 'any' | Kind; from: 'any' | 'you' | 'bots' | 'tidy' | 'import' | 'know_me'; state: 'any' | 'pinned' | 'background' | 'unconfirmed' | 'ended' | 'corrected' | 'replaced' | 'forgotten'; when: 'any' | 'week' | 'month' | 'year' | 'older' }
const NO_FILTERS: Filters = { kind: 'any', from: 'any', state: 'any', when: 'any' }
const filtersOn = (f: Filters) => (Object.keys(f) as (keyof Filters)[]).filter(k => f[k] !== 'any').length

const WHEN_DAYS: Record<Exclude<Filters['when'], 'any'>, number> = { week: 7, month: 30, year: 365, older: 365 }

const ordinal = (n: number) => n === 1 ? 'first' : n === 2 ? 'second' : n === 3 ? 'third' : `#${n}`

export function MemoryView({ chatId, onChange, openLibrary }: { chatId: number; onChange: () => void; openLibrary?: () => void }) {
  const rows = useLoad(() => invoke<EntryRow[]>('entries', { chatId }), [chatId])
  // How much of the standing memory (what every reply is given) is used.
  const standing = useLoad(() => invoke<{ used: number; budget: number; count: number }>('standing_memory', { chatId }), [chatId, rows.data?.map(r => `${r.id}:${r.status}:${r.pinned}:${r.background}`).join()])
  const [query, setQuery] = useState('')
  const [filters, setFilters] = useState<Filters>(NO_FILTERS)
  const [showFilters, setShowFilters] = useState(false)
  // The query whose date was dismissed ("march" meant the word, not the month).
  const [literal, setLiteral] = useState<string | null>(null)
  // The bots' search answer, with what it answered: one for another query, chat or list is never shown.
  const [found, setFound] = useState<{ key: string; ids: number[] } | null>(null)
  const [history, setHistory] = useState<'now' | 'all' | 'timeline'>('now')
  const [adding, setAdding] = useState<'one' | 'import' | null>(null)
  const [err, setErr] = useState<string | null>(null)
  // Another chat: its own memory, so the last chat's search, filters and notes go.
  const [shownChat, setShownChat] = useState(chatId)
  if (shownChat !== chatId) {
    setShownChat(chatId); setQuery(''); setFilters(NO_FILTERS); setLiteral(null); setFound(null); setErr(null); setAdding(null)
  }

  // The clock for date searches, read when the search or a filter changes rather than on every render.
  const [now, setNow] = useState(() => new Date())
  const when = literal === query ? null : readWhen(query, now)
  const words = wordsOf(when ? when.rest : query)
  const all = rows.data ?? []
  // The list as searched: after a change (a correction, a forget) the search runs again, so a result is never an old id.
  const listKey = all.map(r => `${r.id}:${r.status}`).join()
  const key = `${chatId}\n${words.join(' ')}\n${listKey}`

  useEffect(() => {
    if (!words.length || !rows.data) return
    let live = true
    const t = setTimeout(() => invoke<{ id: number }[]>('search', { chatId, query: words.join(' ') })
      .then(r => { if (live) { setFound({ key, ids: r.map(e => e.id) }); setErr(null) } }, e => { if (live) setErr(String(e)) }), 150)
    return () => { live = false; clearTimeout(t) }
  }, [key]) // eslint-disable-line react-hooks/exhaustive-deps

  const refresh = () => { rows.reload(); onChange() }
  const act = (p: Promise<unknown>) => p.then(() => { setErr(null); refresh() }, e => setErr(String(e)))

  const byId = new Map(all.map(r => [r.id, r]))
  const inactive = all.filter(r => r.status !== 'active').length
  const visible = history === 'all' ? all : all.filter(r => r.status === 'active')
  // id → the entry it replaced, to show lineage on the successor.
  const replaced = new Map(all.filter(r => r.superseded_by).map(r => [r.superseded_by as number, r.id]))
  // Earlier versions of a memory, newest first.
  const earlier = (id: number) => {
    const out: EntryRow[] = []
    for (let p = replaced.get(id); p !== undefined && out.length < 50; p = replaced.get(p)) { const r = byId.get(p); if (r) out.push(r) }
    return out
  }
  const card = (r: EntryRow, showKind = false, why?: string[]): ReactNode => <MemoryCard key={r.capture_key ?? r.id} r={r} versions={earlier(r.id)}
    next={r.superseded_by ? byId.get(r.superseded_by) : undefined} act={act} chatId={chatId} showKind={showKind} why={why} />
  const pinned = history === 'now' ? visible.filter(r => r.pinned) : []
  const background = history === 'now' ? visible.filter(r => r.background) : []

  // ---- results: shown while there are words, a date or a filter ----
  const searching = !!words.length || !!when || filtersOn(filters) > 0
  const ranked = found?.key === key ? found.ids : null
  const rank = new Map((ranked ?? []).map((id, i) => [id, i]))
  const nowSec = at(now)
  const ended = (r: EntryRow) => !!r.valid_until && r.valid_until <= nowSec
  const keep = (r: EntryRow) => {
    const f = filters
    if (f.kind !== 'any' && r.kind !== f.kind) return false
    if (f.from !== 'any' && (f.from === 'you' ? r.origin !== 'you' : f.from === 'bots' ? r.origin !== 'bot' : r.origin !== f.from)) return false
    // History: with the History tab, or when asking for what was replaced or forgotten.
    const old = f.state === 'replaced' || f.state === 'forgotten'
    if (!old && history !== 'all' && r.status !== 'active') return false
    switch (f.state) {
      case 'pinned': if (!r.pinned || r.status !== 'active') return false; break
      case 'background': if (!r.background || r.status !== 'active') return false; break
      case 'unconfirmed': if (!r.tainted || r.status !== 'active') return false; break
      case 'ended': if (!ended(r)) return false; break
      case 'corrected': if (!replaced.has(r.id) && (r.missteps ?? 0) < 2) return false; break
      case 'replaced': if (r.status !== 'superseded') return false; break
      case 'forgotten': if (r.status !== 'forgotten') return false; break
    }
    if (f.when !== 'any') {
      const edge = nowSec - WHEN_DAYS[f.when] * 86400
      if (f.when === 'older' ? r.created_at >= edge : r.created_at < edge) return false
    }
    if (when && (r.created_at < when.span.from || r.created_at >= when.span.to)) return false
    return true
  }
  const results = searching ? all.filter(keep).flatMap(r => {
    const m = words.length ? matchOf(r, words) : []
    const pos = rank.get(r.id)
    if (words.length && !m.length && pos === undefined) return []
    return [{ r, m, pos }]
  }).sort((a, b) =>
    // The bots' search order first, then other word matches (more words, then in the label), then newest.
    (a.pos ?? 1e9) - (b.pos ?? 1e9)
    || b.m.reduce((n, x) => n + x.words.length, 0) - a.m.reduce((n, x) => n + x.words.length, 0)
    || Number(b.m[0]?.field === 'the label') - Number(a.m[0]?.field === 'the label')
    || b.r.created_at - a.r.created_at) : []
  const whyOf = ({ r, m, pos }: (typeof results)[number]) => {
    const out: string[] = []
    if (m.length) out.push('Matches ' + m.map(x => `${x.words.map(w => `“${w}”`).join(', ')} in ${x.field}`).join('; '))
    else if (pos !== undefined) out.push('Found by the search your bots use')
    if (when) out.push(`Saved ${DAY_NAME.format(new Date(r.created_at * 1000))}, ${when.span.label}`)
    if (r.status !== 'active') { out.push(r.status === 'forgotten' ? 'Your bots no longer find it: forgotten' : `Your bots no longer find it: replaced by #${r.superseded_by}`); return out }
    if (words.length) {
      if (pos !== undefined) out.push(pos < 3 ? `Your bots would find this ${ordinal(pos + 1)} for these words` : `Your bots’ search ranks it ${pos + 1} of ${ranked!.length}`)
      else if (ranked) out.push('A weak match: your bots’ search leaves it out next to the better ones')
    }
    if (r.tainted) out.push('Waiting for you: a bot sees it, labelled, only when it searches; it isn’t brought up on its own')
    else if (words.length && (r.background || ended(r))) out.push(`${r.background ? 'In background' : 'Ended'}: brought up at half weight when a message needs it`)
    return out
  }
  const searchHint = when && !words.length ? `Memories saved ${when.span.label}.` : null

  const filterSelect = <K extends keyof Filters>(k: K, label: string, options: [Filters[K], string][]) => (
    <label className={'mem-filter' + (filters[k] !== 'any' ? ' on' : '')}>
      <select className="select" aria-label={label} value={filters[k]} onChange={e => { setFilters(f => ({ ...f, [k]: e.target.value as Filters[K] })); setNow(new Date()) }}>
        {options.map(([v, t]) => <option key={v} value={v}>{t}</option>)}
      </select>
    </label>
  )
  const nFilters = filtersOn(filters)

  return (
    <>
      <div className="page-head"><div><h1 className="display">Memory</h1>
        <p className="lead">What your bots know about you here. Correct it, pin it, or forget it anytime.</p></div>
        <button className="btn btn-primary head-action" onClick={() => setAdding(a => a === 'one' ? null : 'one')}><Icon name="plus" size={14} />Add memory</button></div>
      <div className="searchbar mem-searchbar" role="search" aria-label="Search memory">
        <label className="search"><Icon name="search" size={15} /><input className="input" type="search" placeholder="Search memory, or try “last month”" aria-label="Search memory"
          value={query} onChange={e => { setQuery(e.target.value); setNow(new Date()) }} onKeyDown={e => { if (e.key === 'Escape' && query) { e.preventDefault(); setQuery('') } }} /></label>
        <button type="button" className={'btn btn-ghost mem-filters-toggle' + (nFilters ? ' on' : '')} aria-expanded={showFilters} aria-controls="mem-filters"
          onClick={() => setShowFilters(v => !v)} title="Filter by type, where it came from, state and date">
          <Icon name="settings" size={14} />Filters{nFilters ? <span className="count">{nFilters}</span> : null}</button>
        <Segmented size="sm" label="Which memories" value={history} onChange={setHistory}
          options={[{ id: 'now', label: 'Current' }, { id: 'all', label: `History${inactive ? ` · ${inactive}` : ''}` }, { id: 'timeline', label: 'Timeline' }]} />
        {/* The tidy-up reads a chat's conversations; the household has none. */}
        {chatId !== HOUSEHOLD && <TidyButton chatId={chatId} onDone={refresh} />}
        <button className="btn btn-ghost" onClick={() => setAdding(a => a === 'import' ? null : 'import')} title="Bring in what another assistant remembers about you"><Icon name="archive" size={14} />Import</button>
      </div>
      {showFilters && (
        <div className="mem-filters" id="mem-filters" role="group" aria-label="Memory filters">
          {filterSelect('kind', 'Type', [['any', 'Any type'], ['convention', 'Preferences'], ['knowledge', 'Facts'], ['task', 'Tasks']])}
          {filterSelect('from', 'Where it came from', [['any', 'From anywhere'], ['you', 'Added by you'], ['bots', 'Learned by a bot'], ['tidy', 'From a tidy-up'], ['import', 'Imported'], ['know_me', 'Email & calendar']])}
          {filterSelect('state', 'State', [['any', 'Any state'], ['pinned', 'Pinned'], ['background', 'Background'], ['unconfirmed', 'Waiting for you'], ['ended', 'Ended'], ['corrected', 'Corrected'], ['replaced', 'Replaced'], ['forgotten', 'Forgotten']])}
          {filterSelect('when', 'Saved', [['any', 'Saved anytime'], ['week', 'This past week'], ['month', 'This past month'], ['year', 'This past year'], ['older', 'Over a year ago']])}
          {nFilters > 0 && <button type="button" className="btn btn-sm btn-ghost" onClick={() => setFilters(NO_FILTERS)}>Clear</button>}
        </div>
      )}
      {when && (
        <p className="mem-when" aria-live="polite"><Icon name="clock" size={13} /><span>Saved <b>{when.span.label}</b>{words.length ? <>, matching the other words</> : null}.</span>
          <button type="button" className="linkish" onClick={() => setLiteral(query)}>Search “{when.phrase}” as words instead</button></p>
      )}
      {(err || rows.error) && <p className="error">{err || rows.error}</p>}
      {standing.data && standing.data.count > 0 && (() => {
        const pct = Math.round(standing.data.used * 100 / standing.data.budget)
        return <div className="standing" title="Every reply is given your pinned memories, your preferences and your most recent facts and tasks, within this budget. The rest is found by search when a message needs it.">
          <div className="standing-bar"><i style={{ width: `${Math.min(pct, 100)}%` }} className={pct >= 90 ? 'full' : ''} /></div>
          <span className="hint">Standing memory {pct}% full · {standing.data.count} {standing.data.count === 1 ? 'memory' : 'memories'} in every reply{pct >= 90 ? '; pin less, or move some to background' : ''}</span>
        </div>
      })()}
      <Suggestions chatId={chatId} entries={all} onChange={refresh} />
      <ConfirmAll chatId={chatId} entries={all} onDone={refresh} />
      <Learned chatId={chatId} entries={all} onChange={refresh} />
      <Files chatId={chatId} openLibrary={openLibrary} />
      {adding === 'one' && <div className="editor-card"><Editor submit="Save memory" onCancel={() => setAdding(null)} onSave={(kind, title, body) => act(invoke('remember', { chatId, kind, title, body, supersedes: null })).then(() => setAdding(null))} /></div>}
      {adding === 'import' && <ImportMemory chatId={chatId} onDone={() => { setAdding(null); refresh() }} />}

      {searching ? (
        <section aria-label="Search results">
          <div className="section-title"><h2>Results</h2><span className="count" aria-live="polite">{results.length}</span>
            {searchHint && <span className="hint">{searchHint}</span>}
            {words.length > 0 && !ranked && !err && <span className="hint">Checking how your bots would find them…</span>}</div>
          {results.length ? <div className="mem-list">{results.map(x => card(x.r, true, whyOf(x)))}</div>
            : <Empty icon="search" title="Nothing matches">
              {words.length ? 'Search matches whole words and the start of words. ' : ''}
              {history !== 'all' && inactive ? <>Replaced and forgotten memories are in <button type="button" className="linkish" onClick={() => setHistory('all')}>History</button>. </> : null}
              {nFilters ? <button type="button" className="linkish" onClick={() => setFilters(NO_FILTERS)}>Clear the filters</button> : null}
            </Empty>}
        </section>
      ) : history === 'timeline' ? (
        <Timeline chatId={chatId} entries={all} card={card} />
      ) : (
        <>
          <AboutYou key={chatId} entries={all} card={card} chatId={chatId} />
          {visible.length === 0 ? (
            <Empty icon="memory" title="Nothing remembered yet">
              Tell a bot something about yourself, like “my dentist is Dr. Lee”. It’s saved here with where it was learned, and you can correct or forget it anytime.
            </Empty>
          ) : [{ id: 'pinned', title: 'Pinned' }, ...KINDS, { id: 'background', title: 'Background' }].map(k => {
            const items = k.id === 'pinned' ? pinned : k.id === 'background' ? background : visible.filter(r => r.kind === k.id && !pinned.includes(r) && !background.includes(r))
            return items.length ? (
              <section key={k.id}>
                <div className="section-title"><h2>{k.title}</h2><span className="count">{items.length}</span>
                  {k.id === 'background' && <span className="hint">Not kept in mind, but found when a message needs it.</span>}</div>
                <div className="mem-list">{items.map(r => card(r))}</div>
              </section>
            ) : null
          })}
        </>
      )}
    </>
  )
}

function TidyButton({ chatId, onDone }: { chatId: number; onDone: () => void }) {
  const [state, setState] = useState<string | null>(null)
  const run = () => {
    setState('Reviewing…')
    invoke<number>('tidy', { chatId }).then(
      n => { setState(n ? `${n} suggestion${n === 1 ? '' : 's'}` : 'All tidy'); onDone(); setTimeout(() => setState(null), 4000) },
      e => setState(String(e)),
    )
  }
  return (
    <button className="btn btn-ghost" onClick={run} disabled={state === 'Reviewing…'} title="Review memory against recent conversations. Runs by itself once a day when the chat is quiet.">
      <Icon name="wand" size={14} />{state ?? 'Tidy up'}
    </button>
  )
}

/** Memories saved after reading outside content wait for "Looks right": all of them at once, after you've read them. */
function ConfirmAll({ chatId, entries, onDone }: { chatId: number; entries: EntryRow[]; onDone: () => void }) {
  const waiting = entries.filter(e => e.tainted && e.status === 'active')
  if (waiting.length < 2) return null
  const confirm = async () => {
    if (!await ask(`Mark all ${waiting.length} as right? They were saved after a bot read outside content (a page, a file, an email), so check they say what you meant: your bots then keep them in mind like anything you said.`, 'All look right')) return
    for (const e of waiting) await invoke('confirm_memory', { chatId, id: e.id }).catch(err => tell(String(err)))
    onDone()
  }
  return (
    <div className="confirm-all"><Icon name="shield" size={14} /><span>{waiting.length} memories wait for you to say they look right (marked “after reading outside content” below).</span>
      <button className="btn btn-sm" onClick={confirm}>All look right</button></div>
  )
}

const ACTION: Record<Suggestion['action'], [string, string]> = { add: ['Remember', 'live'], update: ['Update', 'pending'], forget: ['Forget', 'danger'], demote: ['Background', 'pending'] }

/** The other memory of a duplicate or a contradiction ("Duplicate of #N", "Contradicts #N"): the one the card keeps. */
const pairedId = (reason: string) => { const m = /^(?:Duplicate of|Contradicts) #(\d+)/.exec(reason); return m ? Number(m[1]) : null }

/** Proposed changes from the tidy-up. Nothing changes until accepted. */
function Suggestions({ chatId, entries, onChange }: { chatId: number; entries: EntryRow[]; onChange: () => void }) {
  const list = useLoad(() => invoke<Suggestion[]>('suggestions', { chatId }), [chatId], 10000)
  const [err, setErr] = useState<string | null>(null)
  const [checking, setChecking] = useState<Set<number>>(new Set())
  const { leaving, leave } = useLeave()
  const items = list.data ?? []
  if (!items.length) return null
  const target = (id: number | null) => entries.find(e => e.id === id)
  const check = (id: number) => {
    setChecking(c => new Set(c).add(id))
    invoke('check_suggestion', { chatId, id }).then(() => list.reload(), e => setErr(String(e)))
      .finally(() => setChecking(c => { const n = new Set(c); n.delete(id); return n }))
  }
  const decide = (id: number, accept: boolean) =>
    leave(id, () => invoke('decide_suggestion', { chatId, id, accept }).then(() => { setErr(null); return list.reload().then(onChange) }, e => setErr(String(e))))
  const forgetFor = (id: number, entryId: number) =>
    leave(id, () => invoke('forget_for_suggestion', { chatId, id, entryId }).then(() => { setErr(null); return list.reload().then(onChange) }, e => setErr(String(e))))
  // Which side of a contradiction is right is yours to say: Accept all leaves them.
  const clash = (s: Suggestion) => s.reason.startsWith('Contradicts #')
  const all = async (accept: boolean) => {
    if (!accept && !await ask(`Dismiss all ${items.length} suggestions?`, 'Dismiss all', true)) return
    for (const s of items.filter(s => !accept || !clash(s))) await invoke('decide_suggestion', { chatId, id: s.id, accept }).catch(e => setErr(String(e)))
    list.reload().then(onChange)
  }
  return (
    <section className="suggest" aria-label="Suggested memory changes">
      <div className="suggest-head"><Icon name="wand" /><b>{items.length} suggested {items.length === 1 ? 'change' : 'changes'}</b><small>{items.every(s => s.reason.startsWith('Imported')) ? 'From what you imported.' : 'From recent conversations.'} Nothing changes until you accept.</small>
        {/* All at once. Ones drawn from outside content stay marked unconfirmed after accepting, as one by one. */}
        {items.length > 1 && <span className="suggest-all">
          <button className="btn btn-sm btn-ghost" onClick={() => all(false)}>Dismiss all</button>
          <button className="btn btn-sm" onClick={() => all(true)} title={[items.some(s => s.tainted) && 'The ones drawn from outside content stay marked unconfirmed until you say they look right.', items.some(clash) && 'Contradictions wait for you to pick which to keep.'].filter(Boolean).join(' ') || undefined}>Accept all</button>
        </span>}</div>
      {items.map(s => {
        const t = target(s.entry_id)
        const [label, tone] = ACTION[s.action]
        const other = s.action === 'forget' ? target(pairedId(s.reason)) : undefined
        // A pair: both memories side by side, and you keep either one (or both).
        if (other) return (
          <div className={'sugg' + (leaving.has(s.id) ? ' leaving' : '')} key={s.id}>
            <span className={'badge ' + (clash(s) ? 'danger' : 'pending')}>{clash(s) ? 'Conflict' : 'Duplicate'}</span>
            <div className="what selectable">
              {[{ e: t, keep: () => forgetFor(s.id, other.id) }, { e: other, keep: () => decide(s.id, true) }].map(({ e, keep }, i) => (
                <div className="either" key={i}><span><b>{e?.title ?? s.title}</b>{e?.body ?? s.body}</span>
                  <button className="btn btn-sm btn-ghost" onClick={keep}>Keep this one</button></div>
              ))}
              <div className="why">{s.reason.replace(/^(?:Duplicate of|Contradicts) #\d+ \("[^"]*"\)\.?\s*/, '') || 'They say the same thing.'} The other one is forgotten (it stays in History).</div>
            </div>
            <div className="choices"><button className="btn btn-sm btn-ghost" onClick={() => decide(s.id, false)}>Keep both</button></div>
          </div>
        )
        return (
          <div className={'sugg ' + s.action + (leaving.has(s.id) ? ' leaving' : '')} key={s.id}>
            <span className={'badge ' + tone}>{label}</span>
            <div className="what selectable">
              {s.action === 'forget' || s.action === 'demote'
                ? <><b>{t?.title ?? s.title}</b><span className="old">{t?.body ?? s.body}</span></>
                : <><b>{s.title}</b>{s.body}{s.action === 'update' && t && <div className="old">Was: {t.body}</div>}</>}
              <div className="why">{s.reason}</div>
              {s.tainted && <div className="why warn-line"><Icon name="shield" size={11} />Drawn from outside content (a page, a file, a forwarded message), not your own words. Accepting keeps it marked unconfirmed.</div>}
              {s.check && <div className="why checked"><Icon name="history" size={11} />{s.check}</div>}
              {checking.has(s.id) && <div className="why"><span className="typing" aria-hidden="true"><i /><i /><i /></span>Replaying past corrections…</div>}
            </div>
            <div className="choices">
              {(s.action === 'add' || s.action === 'update') && !s.check && !checking.has(s.id) && (
                <button className="btn btn-sm btn-ghost" onClick={() => check(s.id)} title="Re-answer past corrections with this change and see if it would have helped. Uses your AI account for a few short replies.">Check</button>
              )}
              {/* Unused for months: keep it, move it out of mind, or let it go. */}
              {s.action === 'demote' && s.entry_id !== null && <button className="btn btn-sm btn-ghost btn-danger" onClick={() => forgetFor(s.id, s.entry_id!)}>Forget</button>}
              <button className="btn btn-sm btn-ghost" onClick={() => decide(s.id, false)}>{s.action === 'demote' ? 'Keep' : 'Dismiss'}</button>
              <button className="btn btn-sm" onClick={() => decide(s.id, true)}>{s.action === 'demote' ? 'Background' : 'Accept'}</button>
            </div>
          </div>
        )
      })}
      {err && <p className="error" style={{ padding: '0 14px' }}>{err}</p>}
    </section>
  )
}

type Week = { start: number; turns: number; corrections: number; stops: number; denials: number; tool_calls: number; tool_errors: number; accepted: number; dismissed: number; repeats: number; forgot: number; undone: number }

/** This week against the three before it, as short phrases; only what there's data for. */
function trends(weeks: Week[]): string[] {
  const now = weeks[weeks.length - 1], before = weeks.slice(0, -1)
  if (!now) return []
  const sum = (ws: Week[], k: keyof Week) => ws.reduce((n, w) => n + w[k], 0)
  const per10 = (ws: Week[], k: keyof Week) => sum(ws, 'turns') ? Math.round(sum(ws, k) * 100 / sum(ws, 'turns')) / 10 : null
  const out: string[] = []
  const was = (v: number | null) => v === null ? '' : ` (was ${v})`
  if (now.turns) out.push(`${per10([now], 'corrections')} corrections per 10 messages${was(per10(before, 'corrections'))}`)
  if (now.repeats) out.push(`${now.repeats} repeated an earlier correction`)
  if (now.forgot) out.push(`${now.forgot} “I told you”`)
  if (now.denials || now.stops) out.push(`${now.denials} denied, ${now.stops} stopped`)
  if (now.tool_calls) out.push(`${Math.round(now.tool_errors * 100 / now.tool_calls)}% of actions failed`)
  if (now.accepted + now.dismissed) out.push(`${now.accepted} of ${now.accepted + now.dismissed} suggestions accepted`)
  if (now.undone) out.push(`${now.undone} learned ${now.undone === 1 ? 'memory' : 'memories'} taken back`)
  return out
}

/** The weekly look back: what was learned without you typing it, since you last checked (each can be undone),
 *  and how this week went compared with the ones before. */
function Learned({ chatId, entries, onChange }: { chatId: number; entries: EntryRow[]; onChange: () => void }) {
  // The clock is read when loading, not while rendering.
  const info = useLoad(() => invoke<{ weeks: Week[]; seen: number }>('learning', { chatId }).then(d => ({ ...d, now: Date.now() / 1000 })), [chatId], 60000)
  const [err, setErr] = useState<string | null>(null)
  const { leaving, leave } = useLeave()
  const botOf = useContext(Bots)
  if (!info.data) return null
  const since = Math.max(info.data.seen, info.data.now - 7 * 86400)
  const items = entries.filter(r => r.status === 'active' && r.origin && r.origin !== 'you' && r.created_at > since)
  if (!items.length) return null
  const undo = (id: number) => leave(id, () => invoke('undo_memory', { chatId, id }).then(() => { setErr(null); onChange() }, e => setErr(String(e))))
  const replaced = new Set(entries.map(e => e.superseded_by))
  const trend = trends(info.data.weeks)
  return (
    <section className="suggest weekly" aria-label="Learned this week">
      <div className="suggest-head"><Icon name="memory" /><b>Learned this week</b><small>Saved without you typing it. Undo anything that's wrong.</small>
        <button className="btn btn-sm btn-ghost" onClick={() => invoke('learned_seen', { chatId }).then(() => info.reload(), e => tell(String(e)))}>All good</button></div>
      {items.map(r => (
        <div className={'sugg' + (leaving.has(r.id) ? ' leaving' : '')} key={r.id}>
          <span className="badge">{r.origin === 'tidy' ? 'Tidy-up' : r.origin === 'import' ? 'Imported' : r.origin === 'know_me' ? 'Email & calendar' : r.bot_id ? botOf(r.bot_id).name : 'A bot'}</span>
          <div className="what selectable"><b>{r.title}</b>{r.body}
            {/* Their own words next to what was saved: a remark saved as firmer than they said it shows. */}
            {r.asked && <div className="why">You said: “{r.asked.length > 160 ? r.asked.slice(0, 160) + '…' : r.asked}”</div>}
            <div className="why">{replaced.has(r.id) ? 'Replaced an earlier version; undo brings it back. ' : ''}{ago(r.created_at)}</div></div>
          <div className="choices"><button className="btn btn-sm btn-ghost" onClick={() => undo(r.id)}>Undo</button></div>
        </div>
      ))}
      {trend.length > 0 && <p className="weekly-trend">This week: {trend.join(' · ')}</p>}
      {err && <p className="error" style={{ padding: '0 14px' }}>{err}</p>}
    </section>
  )
}

/** What your bots learned, by day: memories saved without you typing them and the skills you accepted, newest first. */
function Timeline({ chatId, entries, card }: { chatId: number; entries: EntryRow[]; card: (r: EntryRow, showKind?: boolean) => React.ReactNode }) {
  const skills = useLoad(() => invoke<Skill[]>('skills', { chatId }), [chatId])
  const [err, setErr] = useState<string | null>(null)
  const botOf = useContext(Bots)
  // Library skills are ones you added, not learned.
  const items = [
    ...entries.filter(r => r.status === 'active' && r.origin && r.origin !== 'you').map(r => ({ at: r.created_at, node: card(r, true) })),
    ...(skills.data ?? []).filter(k => k.status === 'active' && k.kind !== 'library').map(k => ({
      at: k.created_at, node: (
        <article className="mem" key={`s${k.id}`}>
          <div className="mem-actions">
            <button className="btn btn-ghost btn-danger btn-sm icon-btn" title="Remove" aria-label={`Remove ${k.name}`}
              onClick={() => invoke('remove_skill', { chatId, id: k.id }).then(() => { setErr(null); return skills.reload() }, e => setErr(String(e)))}><Icon name="trash" size={14} /></button>
          </div>
          <div className="mem-title"><Icon name="bolt" size={12} />{k.name}</div>
          <p className="mem-body">{k.description}</p>
          <div className="mem-meta"><span>Skill</span><span>{k.bot_id ? `for ${botOf(k.bot_id).name}` : 'for all bots'}</span><span>{ago(k.created_at)}</span></div>
        </article>
      ),
    })),
  ].sort((a, b) => b.at - a.at)
  if (!items.length) return <Empty icon="memory" title="Nothing learned yet">What your bots pick up from conversations, and skills you accept, show here by the day they were learned.</Empty>
  const days = new Map<string, typeof items>()
  for (const i of items) {
    const d = new Date(i.at * 1000).toLocaleDateString(undefined, { weekday: 'short', day: 'numeric', month: 'short', year: 'numeric' })
    days.set(d, [...(days.get(d) ?? []), i])
  }
  return (
    <>
      {err && <p className="error">{err}</p>}
      {[...days].map(([d, list]) => (
        <section key={d}>
          <div className="section-title"><h2>{d}</h2><span className="count">{list.length}</span></div>
          <div className="mem-list">{list.map(i => i.node)}</div>
        </section>
      ))}
    </>
  )
}

/** The chat's file workspace: what the bots wrote there (notes, lists, drafts). Your own chat's are in the Library (one
 *  line here says so); a guest's or a chat API token's stay here, to read or delete. */
function Files({ chatId, openLibrary }: { chatId: number; openLibrary?: () => void }) {
  const list = useLoad(() => invoke<{ path: string; size: number }[]>('files', { chatId }), [chatId], 15000)
  const [open, setOpen] = useState<{ path: string; text: string } | null>(null)
  const [err, setErr] = useState<string | null>(null)
  const where = useLoad(() => invoke<{ path: string; machine: string; can_open: boolean }>('workspace', { chatId }), [chatId], 60000)
  const chat = useContext(TaskChats).find(c => c.chat_id === chatId)
  if (!list.data?.length) return null
  const folder = <>{where.data && <> In <code className="selectable">{where.data.path}</code> on {where.data.machine}.</>}
    {where.data?.can_open && <> <button type="button" className="linkish" onClick={() => invoke('open_workspace', { chatId }).catch(e => setErr(String(e)))}>Open workspace folder</button></>}</>
  if (openLibrary && (chatId === 0 || (chat && !chat.guest && chat.channel !== 'api'))) return (
    <section aria-label="Files" className="mem-files-line">
      <p className="hint"><Icon name="file" size={13} /> {list.data.length} {list.data.length === 1 ? 'file' : 'files'} your bots made in this chat, with their earlier versions, are in the <button type="button" className="linkish" onClick={openLibrary} data-testid="memory-files-library">Library</button>.{folder}</p>
      {err && <p className="error">{err}</p>}
    </section>
  )
  const show = (path: string) => open?.path === path ? setOpen(null) : invoke<string>('file', { chatId, path }).then(text => { setErr(null); setOpen({ path, text }) }, e => setErr(String(e)))
  const remove = (path: string) => ask(`Delete ${path}?`, 'Delete', true).then(ok => { if (ok) void invoke('delete_file', { chatId, path }).then(() => { if (open?.path === path) setOpen(null); return list.reload() }, e => setErr(String(e))) })
  return (
    <section aria-label="Files">
      <div className="section-title"><h2>Files</h2><span className="count">{list.data.length}</span></div>
      <p className="hint">Your bots' workspace in this chat: notes, lists and drafts too long for a memory. A rewritten file keeps its earlier version.
        {folder}</p>
      {err && <p className="error">{err}</p>}
      <div className="mem-list">{list.data.map(f => (
        <article className="mem" key={f.path}>
          <div className="mem-actions">
            <button className="btn btn-ghost btn-danger btn-sm icon-btn" title="Delete" aria-label={`Delete ${f.path}`} onClick={() => remove(f.path)}><Icon name="trash" size={14} /></button>
          </div>
          <div className="mem-title"><Icon name="file" size={13} /> {f.path}</div>
          {open?.path === f.path && <div className="skill-steps selectable">{f.path.endsWith('.md') ? <Markdown text={open.text} /> : <pre className="file-text">{open.text}</pre>}</div>}
          <div className="mem-meta">
            <button type="button" className="linkish" aria-expanded={open?.path === f.path} onClick={() => show(f.path)}>{open?.path === f.path ? 'hide' : 'open'}</button>
            <span>{f.size < 1024 ? `${f.size} bytes` : `${Math.round(f.size / 1024)} KB`}</span>
          </div>
        </article>
      ))}</div>
    </section>
  )
}

type AgentSource = { id: string; label: string; memories: number; skills: number; routines: number }

/** Paste another assistant's memories; the memory bot turns them into suggestions to accept or dismiss. */
function ImportMemory({ chatId, onDone }: { chatId: number; onDone: () => void }) {
  const [text, setText] = useState('')
  const [state, setState] = useState<{ busy?: boolean; err?: string; note?: string }>({})
  // Another agent's persona (SOUL.md): offered as the bot's role, set only on a click.
  const [role, setRole] = useState<{ text: string; flags: string[]; bot: number; from: string } | null>(null)
  const botOf = useContext(Bots)
  const go = () => {
    setState({ busy: true })
    invoke<number>('import_memory', { chatId, text }).then(
      n => n ? onDone() : setState({ note: 'Nothing new to add: your memory already has all of it.' }),
      e => setState({ err: String(e) }))
  }
  // Other agents on this computer, brought in with one click: memories as suggestions, skills as proposals, jobs as paused routines.
  const agents = useLoad(() => invoke<AgentSource[]>('import_sources'), []).data
  const many = (n: number, one: string) => `${n} ${one}${n === 1 ? '' : 's'}`
  const bring = (a: AgentSource) => {
    setState({ busy: true })
    invoke<{ memories: number; skills: number; routines: number; role: string | null; role_flags: string[]; bot: number }>('import_agent', { chatId, source: a.id }).then(
      r => {
        setRole(r.role ? { text: r.role, flags: r.role_flags, bot: r.bot, from: a.label } : null)
        const got = [r.memories && `${many(r.memories, 'suggested memory')} below`, r.skills && `${many(r.skills, 'skill')} to review in Skills`, r.routines && `${many(r.routines, 'routine')} paused in Routines (resume one to start it)`].filter(Boolean)
        setState({ note: got.length ? `From ${a.label}: ${got.join(', ')}.` : `Nothing new from ${a.label}: you already have all of it.` })
        if (r.memories) onDone()
      },
      e => setState({ err: String(e) }))
  }
  const takeRole = async () => {
    if (!role) return
    const b = (await invoke<Bot[]>('bots')).find(b => b.id === role.bot)
    if (!b || (b.persona.trim() && !await ask(`Replace ${b.name}'s role with ${role.from}'s persona?\n\n${role.text.slice(0, 600)}`, 'Replace'))) return
    invoke('save_bot', { bot: { ...b, persona: role.text }, secrets: {} }).then(
      () => { setRole(null); setState({ note: `${b.name}'s role is now ${role.from}'s persona. Change it on ${b.name}'s page.` }) },
      e => setState({ err: String(e) }))
  }
  return (
    <div className="editor-card import">
      {!!agents?.length && <div className="er">
        <span className="grow hint">Other agents found where Mimir runs:</span>
        {agents.map(a => <button key={a.id} className="btn btn-ghost" disabled={state.busy} onClick={() => bring(a)}
          title={[many(a.memories, 'memory file'), many(a.skills, 'skill'), many(a.routines, 'scheduled job')].join(', ')}>From {a.label}</button>)}
      </div>}
      {role && <div className="er">
        <span className="grow hint" title={role.text}>{role.from} has a persona{role.flags.length ? ` (it ${role.flags.join(', ')})` : ''}.</span>
        <button className="btn btn-ghost" disabled={state.busy} onClick={takeRole}>Use as {botOf(role.bot).name}'s role</button>
      </div>}
      <p className="hint" style={{ margin: 0 }}>Paste what another assistant remembers about you. In ChatGPT: Settings → Personalization → Manage memories; or ask any assistant “List everything you remember about me.”</p>
      <textarea className="textarea" rows={7} aria-label="Memories to import" placeholder={'- Lives in Cape Town\n- Prefers short answers\n- Training for a half marathon in March'} value={text} onChange={e => setText(e.target.value)} autoFocus />
      <div className="er">
        <span className="grow">{state.err ? <span className="error">{state.err}</span> : state.note ? <span className="hint">{state.note}</span> : <span className="hint">You'll see each one as a suggestion first. Nothing is saved until you accept it.</span>}</span>
        {state.busy && <span className="typing" aria-hidden="true"><i /><i /><i /></span>}
        <button className="btn btn-primary" disabled={!text.trim() || state.busy} onClick={go}>{state.busy ? 'Reading…' : 'Suggest memories'}</button>
      </div>
    </div>
  )
}

/** Plain answers to "where did this come from, who keeps it, is it used, was it corrected": one line each. */
function aboutOf(r: EntryRow, who: string, chatId: number, versions: EntryRow[], next: EntryRow | undefined, botName: (id: number) => string): [string, string][] {
  const day = (t: number) => DAY_NAME.format(new Date(t * 1000))
  const endedAt = r.valid_until && r.valid_until * 1000 <= Date.now() ? r.valid_until : null
  const out: [string, string][] = []
  out.push(['Origin', `${who === 'no source' ? 'Where it came from wasn’t recorded' : who[0].toUpperCase() + who.slice(1)}, ${day(r.created_at)}${r.source && r.origin !== 'bot' && who !== r.source ? ` · “${r.source}”` : ''}`])
  const keeper = r.for_bot ? `only ${botName(r.for_bot)}` : 'all your bots'
  out.push(['Scope', chatId === HOUSEHOLD ? `Household: shared with every chat in it, for ${keeper}` : `This chat, for ${keeper}`])
  out.push(['Status', r.status === 'forgotten' ? 'Forgotten: your bots no longer use it. Erase it to delete it for good.'
    : r.status === 'superseded' ? `Replaced${next ? ` on ${day(next.created_at)}` : ''} by #${r.superseded_by}: your bots use that one instead.`
    : r.tainted ? 'Waiting for you to say it looks right: until then it’s not in replies, and a bot sees it, labelled, only when it searches.'
    : r.pinned ? 'Pinned: in every reply.'
    : endedAt ? `Ended ${day(endedAt)}: found by search as history, not kept in mind.`
    : r.background ? 'Background: not kept in mind, found by search when a message needs it.'
    : r.kind === 'convention' ? 'Preferences come first in every reply, while there’s room; otherwise found by search.'
    : 'Recent facts and tasks are in every reply, while there’s room; older ones are found by search.'])
  const fixes = [
    versions.length ? `Corrects ${versions.length === 1 ? 'an earlier version' : `${versions.length} earlier versions`} (#${versions[0].id}).` : '',
    (r.missteps ?? 0) >= 2 ? `Replies that used it were corrected ${r.missteps}×.` : '',
  ].filter(Boolean).join(' ')
  if (fixes) out.push(['Correction', fixes])
  if (r.access_count > 0) out.push(['Recall', `Found by search ${r.access_count}×, counting searches on this page.`])
  return out
}

function MemoryCard({ r, versions, next, act, chatId, showKind, why }: { r: EntryRow; versions: EntryRow[]; next?: EntryRow; act: (p: Promise<unknown>) => Promise<unknown>; chatId: number; showKind: boolean; why?: string[] }) {
  const [editing, setEditing] = useState(false)
  const [showVersions, setShowVersions] = useState(false)
  const [showAbout, setShowAbout] = useState(false)
  const aboutId = `mem-about-${r.id}`
  const [check, setCheck] = useState<{ busy?: boolean; note?: string }>({})
  const botOf = useContext(Bots)
  // Who wrote it is recorded by Mimir; "source" is what the bot said about where it learned it.
  const who = r.origin === 'you' ? 'added by you' : r.origin === 'tidy' ? 'from a tidy-up' : r.origin === 'import' ? 'imported'
    : r.origin === 'bot' && !r.bot_id ? 'suggested by a bot, approved by you'
    : r.origin === 'bot' ? `learned by ${r.bot_id ? botOf(r.bot_id).name : 'a bot'}${r.source ? ` · “${r.source}”` : ''}` : r.source || 'no source'
  return (
    <article className={'mem ' + r.status + (r.pinned ? ' pinned' : '')} data-entry={r.id}>
      {r.status !== 'active' && (
        <div className="mem-actions">
          <button className="btn btn-ghost btn-danger btn-sm" title="Delete it for good, with its earlier versions" onClick={() => {
            ask(`Erase “${r.title}” for good${versions.length ? `, with ${versions.length} earlier version${versions.length === 1 ? '' : 's'}` : ''}? It can't be undone.`, 'Erase', true).then(ok => { if (ok) act(invoke('erase', { chatId, id: r.id })) })
          }}>Erase</button>
        </div>
      )}
      {r.status === 'active' && !editing && (
        <div className="mem-actions">
          <button className={'btn btn-ghost btn-sm icon-btn' + (r.pinned ? ' on' : '')} aria-pressed={!!r.pinned} title={r.pinned ? 'Unpin' : 'Pin: your bots always keep this in mind'} aria-label={`${r.pinned ? 'Unpin' : 'Pin'} ${r.title}`}
            onClick={() => act(invoke('pin', { chatId, id: r.id, pinned: !r.pinned }))}><Icon name="pin" size={14} /></button>
          <button className={'btn btn-ghost btn-sm icon-btn' + (r.background ? ' on' : '')} aria-pressed={!!r.background}
            title={r.background ? 'Bring back: your bots keep this in mind again' : 'Move to background: out of mind, but found when a message needs it'}
            aria-label={`${r.background ? 'Bring back' : 'Move to background'} ${r.title}`}
            onClick={() => act(invoke('background', { chatId, id: r.id, on: !r.background }))}><Icon name="archive" size={14} /></button>
          {r.kind === 'task' && r.capture_key && <SaveTask compact className="btn btn-ghost btn-sm icon-btn" chatId={chatId} task={{
            title: r.title, notes: r.body, ...(r.valid_until ? { due: dueOf(r.valid_until) } : {}),
            source: { kind: 'memory', key: r.capture_key, label: r.title, chat_id: chatId, ...(r.bot_id ? { bot_id: r.bot_id } : {}) },
          }} />}
          <button className="btn btn-ghost btn-sm icon-btn" title="Correct" aria-label={`Correct ${r.title}`} onClick={() => setEditing(true)}><Icon name="pencil" size={14} /></button>
          <button className="btn btn-ghost btn-danger btn-sm icon-btn" title="Forget" aria-label={`Forget ${r.title}`} onClick={() => act(invoke('forget', { chatId, id: r.id }))}><Icon name="trash" size={14} /></button>
        </div>
      )}
      <div className="mem-title">{r.pinned && <Icon name="pin" size={12} />}{r.title}</div>
      {editing ? (
        <Editor initial={r} submit="Save correction" onCancel={() => setEditing(false)}
          onSave={(kind, title, body) => act(invoke('remember', { chatId, kind, title, body, supersedes: r.id })).then(() => setEditing(false))} />
      ) : (
        <p className="mem-body">{r.body}</p>
      )}
      {!!why?.length && <ul className="mem-why" aria-label="Why it’s here">{why.map(w => <li key={w}>{w}</li>)}</ul>}
      <div className="mem-meta">
        {showKind && <span>{KIND_SINGULAR[r.kind]}</span>}
        {/* Where it came from, unless it's the usual: you. */}
        {r.origin !== 'you' && <span>{who}</span>}
        {r.tainted && <span className="warn" title="A bot saved this in a conversation that had read outside content (a web page, a file, a tool’s result). Check it says what you meant; until you confirm it, your bots don't keep it in mind (they only see it, labelled, if they search for it).">after reading outside content</span>}
        {r.tainted && r.status === 'active' && <button type="button" className="linkish" onClick={() => act(invoke('confirm_memory', { chatId, id: r.id }))}>Looks right</button>}
        <span>{ago(r.created_at)}</span>
        {/* Kept by one bot only, or by all: the bot that keeps it (or learned it) can have it to itself. */}
        {r.status === 'active' && chatId !== HOUSEHOLD && (r.for_bot || (r.origin === 'bot' && r.bot_id)) ? (
          <select className="inline-date" aria-label={`Which bots keep ${r.title}`} value={r.for_bot ?? 0}
            title="Only one bot keeps this in mind (your other bots don't see it), or all of them."
            onChange={e => act(invoke('memory_for_bot', { chatId, id: r.id, botId: Number(e.target.value) }))}>
            <option value={0}>all bots</option>
            <option value={r.for_bot || r.bot_id!}>only {botOf(r.for_bot || r.bot_id!).name}</option>
          </select>
        ) : null}
        {r.valid_until && r.status === 'active' && (
          <span className={r.valid_until * 1000 <= Date.now() ? 'gone' : undefined}
            title="Your bots keep it in mind through this day; after that only search finds it, marked as ended.">
            {r.valid_until * 1000 <= Date.now() ? 'ended ' : 'until '}
            {/* sv-SE formats a local date as YYYY-MM-DD, what a date input takes. */}
            <input type="date" className="inline-date" aria-label={`End date of ${r.title}`} value={new Date(r.valid_until * 1000).toLocaleDateString('sv-SE')}
              onChange={e => e.target.value && act(invoke('set_until', { chatId, id: r.id, until: e.target.value }))} />
            {' '}<button type="button" className="linkish" onClick={() => act(invoke('set_until', { chatId, id: r.id, until: null }))}>no end</button>
          </span>
        )}
        {r.access_count > 0 && <span>recalled {r.access_count}×</span>}
        {r.kind === 'convention' && r.status === 'active' && !check.busy && !check.note && (
          <button type="button" className="linkish" title="Re-answer your past corrections about this with and without it, on your bot's current model (useful after switching models). Uses your AI account for a few short replies."
            onClick={() => { setCheck({ busy: true }); invoke<string>('check_memory', { chatId, id: r.id }).then(note => setCheck({ note }), e => setCheck({ note: String(e) })) }}>Check</button>
        )}
        {(r.missteps ?? 0) >= 2 && r.status === 'active' && <span className="warn" title="Replies that used this memory were corrected. If it's wrong or outdated, correct it; the tidy-up will also look at it.">corrected after use {r.missteps}×</span>}
        {versions.length > 0 && <button type="button" className="lineage linkish" aria-expanded={showVersions} onClick={() => setShowVersions(v => !v)}>
          {showVersions ? 'hide' : versions.length === 1 ? 'earlier version' : `${versions.length} earlier versions`}</button>}
        {r.status === 'superseded' && <span className="lineage">replaced by #{r.superseded_by}</span>}
        {r.status === 'forgotten' && <span className="gone">forgotten</span>}
        <button type="button" className="linkish" aria-expanded={showAbout} aria-controls={aboutId} onClick={() => setShowAbout(v => !v)}>{showAbout ? 'hide details' : 'details'}</button>
        <span className="mem-id">#{r.id}</span>
      </div>
      {showAbout && (
        <dl className="mem-about" id={aboutId}>
          {aboutOf(r, who, chatId, versions, next, id => botOf(id).name).map(([k, v]) => <div key={k}><dt>{k}</dt><dd>{v}</dd></div>)}
          {r.asked && <div><dt>You said</dt><dd className="selectable">“{r.asked.length > 240 ? r.asked.slice(0, 240) + '…' : r.asked}”</dd></div>}
        </dl>
      )}
      {check.busy && <p className="mem-check"><span className="typing" aria-hidden="true"><i /><i /><i /></span>Replaying past corrections…</p>}
      {check.note && (
        <p className="mem-check">{check.note}
          {/* Fixes nothing the model doesn't already get right: it can leave standing memory. */}
          {check.note.startsWith('Fixes 0 ') && check.note.includes('already fine') && !r.background && <>{' '}
            <button type="button" className="linkish" onClick={() => act(invoke('background', { chatId, id: r.id, on: true }))}>Move to background</button></>}
        </p>
      )}
      {showVersions && (
        <ol className="versions">
          {versions.map(v => <li key={v.id}><span className="selectable">{v.title !== r.title && <b>{v.title}: </b>}{v.body}</span><small>{ago(v.created_at)} · #{v.id}</small></li>)}
        </ol>
      )}
    </article>
  )
}

export function Editor({ initial, submit, onSave, onCancel }: {
  initial?: { kind: Kind; title: string; body: string }; submit: string
  onSave: (kind: Kind, title: string, body: string) => void; onCancel?: () => void
}) {
  const [kind, setKind] = useState<Kind>(initial?.kind ?? 'knowledge')
  const [title, setTitle] = useState(initial?.title ?? '')
  const [body, setBody] = useState(initial?.body ?? '')
  const ok = title.trim() && body.trim()
  return (
    <form className="editor" onSubmit={e => { e.preventDefault(); if (ok) onSave(kind, title.trim(), body.trim()) }}>
      <div className="er">
        <select className="select" value={kind} onChange={e => setKind(e.target.value as Kind)} aria-label="Type">
          <option value="convention">Preference</option>
          <option value="knowledge">Fact</option>
          <option value="task">Task</option>
        </select>
        <input className="input" placeholder="Short label, e.g. Dentist" value={title} onChange={e => setTitle(e.target.value)} autoFocus />
      </div>
      <textarea className="textarea" placeholder="The fact itself, e.g. My dentist is Dr. Naledi Lee in Stellenbosch." value={body} onChange={e => setBody(e.target.value)} />
      <div className="er" style={{ justifyContent: 'flex-end' }}>
        {onCancel && <button type="button" className="btn btn-ghost" onClick={onCancel}>Cancel</button>}
        <button className="btn btn-primary" disabled={!ok}>{submit}</button>
      </div>
    </form>
  )
}
