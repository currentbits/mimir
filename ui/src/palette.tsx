// ⌘K: one box to find anything of yours (messages, tasks, memories, files, cards, trackers, meetings, routines, projects) and to
// do common things ("new task call the bank", "pause Scout", "run the morning brief", "ask Scout …").
import { useEffect, useRef, useState, type ReactNode } from 'react'
import { ago, ahead, trackerCounts } from './format'
import { Icon } from './ui'
import './palette.css'

export type PaletteItem = { key: string; label: string; sub?: string; icon: ReactNode; hint?: string; run: () => void }

export type FindKind = 'messages' | 'tasks' | 'memories' | 'files' | 'cards' | 'trackers' | 'meetings' | 'routines' | 'projects'
export const FIND_KINDS: FindKind[] = ['messages', 'tasks', 'memories', 'files', 'cards', 'trackers', 'meetings', 'routines', 'projects']
/** One thing `find` found (crates/mimir-core/src/db/find.rs `Hit`). */
export type Hit = {
  kind: 'message' | 'task' | 'memory' | 'file' | 'sent' | 'card' | 'tracker' | 'meeting' | 'routine' | 'project'
  id: number; title: string; excerpt: string; at: number
  bot_id?: number; chat_id?: number; ws?: number; path?: string; ts?: number
  tracker?: { unreviewed: number; starred_changes: number; failed: boolean }
  note?: 'you' | 'done' | 'unconfirmed' | 'paused' | 'reminder' | 'archived'
}
export type FindGroup = { kind: FindKind; hits: Hit[]; more: boolean }

/** What the box can do; the app knows how. */
export type PaletteCtx = {
  bots: { id: number; name: string }[]
  /** Paused: one bot, or all (null). */
  paused: (bot: number | null) => boolean
  find: (q: string, kinds?: FindKind[], limit?: number) => Promise<FindGroup[]>
  open: (h: Hit) => void
  /** A hit's bot and chat, by name. */
  where: (h: Hit) => { bot?: string; chat?: string }
  newTask: (title: string) => Promise<number>
  undoTask: (id: number) => Promise<unknown>
  openTask: (id: number) => void
  newRoutine: () => void
  newBot: () => void
  /** Pause choices for a bot (or all: null); resume at once. */
  pause: (bot: number | null) => void
  resume: (bot: number | null) => void
  run: (h: Hit) => void
  ask: (bot: number, text: string) => void
  settings: Record<string, string>
  openSettings: (name: string) => void
}

/** A row of the list: something to open, an action, or "Show more". `fill` puts words in the box instead of running;
 *  `keep` leaves the box open. */
type Row = { key: string; label: ReactNode; sub?: ReactNode; icon: ReactNode; hint?: string; run?: () => void; fill?: string; keep?: boolean; off?: boolean }
type Section = { id: string; title: string; rows: Row[] }

const TITLES: Record<FindKind, string> = { messages: 'Messages', tasks: 'Tasks', memories: 'Memories', files: 'Files', cards: 'Cards', trackers: 'Trackers', meetings: 'Meetings', routines: 'Routines', projects: 'Projects' }
const WHAT: Record<Hit['kind'], string> = { message: 'Reply', task: 'Task', memory: 'Memory', file: 'File', sent: 'File a bot sent', card: 'Card', tracker: 'Tracker', meeting: 'Meeting', routine: 'Routine', project: 'Project' }
const NOTE: Record<string, string> = { done: 'Task, done', unconfirmed: 'Memory, not confirmed yet', paused: 'Routine, paused', reminder: 'Reminder', archived: 'Project, archived' }
const ICON: Record<Hit['kind'], string> = { message: 'chat', task: 'check', memory: 'memory', file: 'file', sent: 'attach', card: 'pin', tracker: 'clock', meeting: 'mic', routine: 'clock', project: 'archive' }
/** The pause in typing before the box asks for more than the bots, chats and places it already has. */
const DELAY = 220
/** Words a routine's request is said with, not words of the routine ("run the morning brief"). */
const FILLER = new Set(['the', 'my', 'a', 'an', 'routine', 'now', 'please'])

/** Lower case without accents, as the search folds them. */
const fold = (s: string) => s.normalize('NFD').replace(/\p{M}/gu, '').toLowerCase()
const wordsOf = (q: string) => fold(q).match(/[\p{L}\p{N}]+/gu) ?? []
/** Worth asking the server: what it would search for (one letter alone isn't). */
const searchable = (q: string) => { const w = wordsOf(q); return w.length > 1 || (w.length === 1 && (w[0].length > 1 || !/[\p{L}\p{N}]$/u.test(q))) }
/** Each of `words` begins a word of `text`: "trip" is in "Trip to Lisbon", not in "Stripe". */
const begins = (text: string, words: string[]) => { const t = wordsOf(text); return words.every(w => t.some(x => x.startsWith(w))) }

/** The words of `text` that start with one of `words`, marked. */
function Marked({ text, words }: { text: string; words: string[] }) {
  if (!words.length) return <>{text}</>
  const out: ReactNode[] = []
  let last = 0
  for (const m of text.matchAll(/[\p{L}\p{N}]+/gu)) {
    const t = fold(m[0])
    if (!words.some(w => t.startsWith(w))) continue
    out.push(text.slice(last, m.index), <mark key={m.index}>{m[0]}</mark>)
    last = m.index + m[0].length
  }
  out.push(text.slice(last))
  return <>{out}</>
}

const hitKey = (h: Hit) => `${h.kind}:${h.chat_id ?? h.ws ?? ''}:${h.id}:${h.path ?? ''}`

/** `find` after a pause in typing; answers to an older query are dropped. Until the new one comes, the last answer's hits
 *  that still match stay, so nothing jumps. */
function useFind(q: string, find: PaletteCtx['find'], kinds?: FindKind[]) {
  const [got, setGot] = useState<{ q: string; groups: FindGroup[] } | null>(null)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [again, setAgain] = useState(0)
  const seq = useRef(0)
  const ok = searchable(q)
  useEffect(() => {
    const n = ++seq.current
    setError(null)
    if (!ok) { setBusy(false); setGot(null); return }
    setBusy(true)
    const t = setTimeout(() => find(q, kinds).then(
      groups => { if (seq.current === n) { setGot({ q, groups }); setBusy(false) } },
      e => { if (seq.current === n) { setError(String(e).replace(/^Error: /, '')); setBusy(false) } }), DELAY)
    return () => clearTimeout(t)
  }, [q, ok, again]) // eslint-disable-line react-hooks/exhaustive-deps
  const words = wordsOf(q)
  const groups = !ok || !got ? [] : got.q === q ? got.groups
    : got.groups.map(g => ({ ...g, hits: g.hits.filter(h => begins(`${h.title} ${h.excerpt}`, words)) })).filter(g => g.hits.length)
  /** All of one kind (up to 20): the group grows in place. Resolves to the first hit it didn't show before. */
  const more = (kind: FindKind) => {
    const before = got?.groups.find(g => g.kind === kind)?.hits.length ?? 0
    return find(q, [kind], 20).then(g => {
      if (got?.q === q && g[0]) setGot(s => s && s.q === q ? { ...s, groups: s.groups.map(x => x.kind === kind ? g[0] : x) } : s)
      return g[0]?.hits[before]
    })
  }
  return { groups, settled: !ok || (!busy && got?.q === q) || !!error, busy: ok && busy, error, retry: () => setAgain(a => a + 1), more }
}

export function Palette({ items, ctx, onClose }: { items: PaletteItem[]; ctx: PaletteCtx; onClose: () => void }) {
  const [opener] = useState(() => document.activeElement)
  const [q, setQ] = useState('')
  const [sel, setSel] = useState<string | null>(null)
  // What the box just did ("Added … to Tasks"), with a way to open it or take it back.
  const [done, setDone] = useState<{ text: string; task?: number } | null>(null)
  const input = useRef<HTMLInputElement>(null)
  const list = useRef<HTMLDivElement>(null)
  const words = wordsOf(q)
  const found = useFind(q, ctx.find)

  // ---- what the words ask to do ----
  const lower = q.trim().replace(/\s+/g, ' ')
  const verb = /^(\S+)(?: (.*))?$/.exec(lower)
  const first = fold(verb?.[1] ?? '')
  const rest = verb?.[2] ?? ''
  const runWhat = first === 'run' ? wordsOf(rest).filter(w => !FILLER.has(w)).join(' ') : ''
  const routines = useFind(runWhat, ctx.find, ['routines'])
  const botsFor = (s: string) => { const t = fold(s.trim()); return ctx.bots.filter(b => !t || fold(b.name).startsWith(t)) }
  const actions: Row[] = []
  const act = (key: string, icon: string, label: ReactNode, sub: ReactNode, more: Partial<Row>) => actions.push({ key: `do-${key}`, icon: <Icon name={icon} size={15} />, label, sub, ...more })
  if (/^(new|add|create)$/.test(first) || (/^(ne|ad|cr|cre|crea|creat)$/.test(first) && !rest)) {
    const t = /^(task|todo|to-do)\b ?(.*)$/i.exec(rest)
    if (t?.[2].trim()) {
      const title = t[2].trim()
      act('task', 'check', <>Add the task “{title}”</>, 'To your tasks', { keep: true, run: () => void ctx.newTask(title).then(id => { setQ(''); setDone({ text: `Added “${title}” to your tasks.`, task: id }); setSel('done-open') }, e => setDone({ text: `Couldn’t add the task: ${String(e).replace(/^Error: /, '')}` })) })
    } else {
      if (!rest || 'task'.startsWith(fold(rest))) act('task', 'check', 'New task…', 'Type what to do after “new task”', { fill: 'new task ' })
      if (!rest || 'routine'.startsWith(fold(rest))) act('routine', 'clock', 'New routine', 'Opens Routines to set one up', { run: ctx.newRoutine })
      if (!rest || 'bot'.startsWith(fold(rest))) act('bot', 'plus', 'New bot', 'Opens a new bot’s page', { run: ctx.newBot })
    }
  }
  if (first === 'pause' || first === 'resume' || ((/^(pa|pau|paus)$/.test(first) || /^(res|resu|resum)$/.test(first)) && !rest)) {
    const on = first.startsWith('p')
    const all = /^(all|everything|every|all bots|everyone)$/.test(fold(rest))
    const one = (id: number | null, name: string) => {
      const is = ctx.paused(id)
      if (on && is) act(`resume-${id}`, 'play', `Resume ${name}`, `${name === 'all bots' ? 'All bots are' : `${name} is`} paused`, { run: () => ctx.resume(id) })
      else if (on) act(`pause-${id}`, 'pause', `Pause ${name}…`, 'Choose for how long', { run: () => ctx.pause(id) })
      else if (is) act(`resume-${id}`, 'play', `Resume ${name}`, 'Back to work now', { run: () => ctx.resume(id) })
      else act(`resume-${id}`, 'play', `${name === 'all bots' ? 'No bot is' : `${name} isn’t`} paused`, 'Nothing to resume', { off: true })
    }
    if (!rest || all || 'all'.startsWith(fold(rest))) one(null, 'all bots')
    if (!all) botsFor(rest).slice(0, 4).forEach(b => one(b.id, b.name))
  }
  if (first === 'run' || ((first === 'ru') && !rest)) {
    if (!runWhat) act('run', 'play', 'Run a routine…', 'Type which, like “run the morning brief”', { fill: 'run ' })
    else {
      const hits = routines.groups.flatMap(g => g.hits)
      hits.forEach(h => {
        const w = ctx.where(h)
        act(`run-${h.id}`, 'play', <>Run “<Marked text={h.title} words={wordsOf(runWhat)} />”</>, ['Routine', w.bot && `by ${w.bot}`, w.chat].filter(Boolean).join(' · '), { run: () => ctx.run(h) })
      })
      if (!hits.length) act('run', 'play', routines.settled ? `No routine matches “${runWhat}”` : 'Looking for routines…', routines.error ?? 'Routines are found by the words of what they do', { off: true })
    }
  }
  if (/^(ask|tell|message)$/.test(first) || (/^(as|te|tel|mes|mess|messa|messag)$/.test(first) && !rest)) {
    const t = fold(rest)
    const bot = ctx.bots.toSorted((a, b) => b.name.length - a.name.length).find(b => t.startsWith(fold(b.name)) && !/[\p{L}\p{N}]/u.test(t.charAt(b.name.length)))
    if (bot) {
      const said = rest.slice(bot.name.length).replace(/^[\s,:]+/, '').replace(/^(to|that) /i, '')
      act(`ask-${bot.id}`, 'chat', said ? <>Ask {bot.name}: “{said}”</> : `Write to ${bot.name}`, said ? `Puts it in ${bot.name}’s message box; you send it` : `Opens your chat with ${bot.name}`, { run: () => ctx.ask(bot.id, said) })
    } else botsFor(rest.split(' ')[0] ?? '').slice(0, 4).forEach(b => act(`ask-${b.id}`, 'chat', `Ask ${b.name}…`, 'Type what to ask after the name', { fill: `${first.startsWith('m') ? 'message' : first.startsWith('t') ? 'tell' : 'ask'} ${b.name} ` }))
  }

  // ---- the sections ----
  const row = (it: PaletteItem): Row => ({ key: it.key, icon: it.icon, label: <Marked text={it.label} words={words} />, sub: it.sub, hint: it.hint, run: it.run })
  const sections: Section[] = []
  if (done && !q) sections.push({ id: 'done', title: done.text, rows: done.task ? [
    { key: 'done-open', icon: <Icon name="check" size={15} />, label: 'Open the task', run: () => ctx.openTask(done.task!) },
    { key: 'done-undo', icon: <Icon name="history" size={15} />, label: 'Undo', sub: 'Remove the task again', keep: true,
      run: () => void ctx.undoTask(done.task!).then(() => { setDone({ text: 'The task is removed.' }); setSel(null) }, e => setDone({ text: String(e) })) },
  ] : [] })
  if (!q) {
    const recent = items.filter(it => /^[bc]-?\d/.test(it.key))
    sections.push({ id: 'recent', title: 'Bots and chats', rows: recent.slice(0, 8).map(row) })
    sections.push({ id: 'places', title: 'Places', rows: items.filter(it => !recent.includes(it)).map(row) })
  } else {
    if (actions.length) sections.push({ id: 'do', title: 'Do', rows: actions })
    const said = new Set(actions.map(a => typeof a.label === 'string' ? a.label : ''))
    const go = items.filter(it => begins(`${it.label} ${it.sub ?? ''}`, words) && !said.has(it.label)).slice(0, 8)
    if (go.length) sections.push({ id: 'go', title: 'Go to', rows: go.map(row) })
    for (const g of found.groups) {
      const rows: Row[] = g.hits.map(h => {
        const w = ctx.where(h)
        const what = h.kind === 'message' ? (h.note === 'you' ? (w.bot ? `You, to ${w.bot}` : 'You') : w.bot ?? WHAT.message) : NOTE[h.note ?? ''] ?? WHAT[h.kind]
        const who = h.kind === 'message' ? undefined : h.kind === 'memory' && w.bot ? `saved by ${w.bot}` : w.bot
        const when = h.kind === 'routine' ? h.at ? `next ${ahead(h.at)}` : undefined : h.at ? ago(h.at) : undefined
        const meta = (h.tracker
          ? [h.tracker.failed && 'Check failed', trackerCounts(h.tracker), who, when && `Checked ${when}`]
          : [what, who, w.chat, when]).filter(Boolean).join(' · ')
        const title = h.kind === 'message' ? h.excerpt : h.title
        const excerpt = h.kind === 'message' ? '' : h.excerpt
        return { key: hitKey(h), icon: <Icon name={ICON[h.kind]} size={15} />, label: <Marked text={title} words={words} />,
          sub: <>{meta}{excerpt && <> — <Marked text={excerpt} words={words} /></>}</>, run: () => ctx.open(h) }
      })
      if (g.more) rows.push({ key: `more-${g.kind}`, icon: <Icon name="down" size={15} />, label: `Show more ${TITLES[g.kind].toLowerCase()}`, keep: true,
        run: () => void found.more(g.kind).then(next => { if (next) setSel(hitKey(next)) }, () => {}) })
      sections.push({ id: g.kind, title: TITLES[g.kind], rows })
    }
    const sets = q.trim().length > 1 ? Object.entries(ctx.settings).filter(([name, also]) => begins(`${name} ${also}`, words)).slice(0, 3) : []
    if (sets.length) sections.push({ id: 'settings', title: 'Settings', rows: sets.map(([name]) => ({ key: `set-${name}`, icon: <Icon name="settings" size={15} />, label: <Marked text={name} words={words} />, sub: 'Settings', run: () => ctx.openSettings(name) })) })
    if (found.error) sections.push({ id: 'error', title: 'Couldn’t search', rows: [
      { key: 'err', icon: <Icon name="alert" size={15} />, label: 'Messages, tasks, memories and files couldn’t be searched', sub: found.error, off: true },
      { key: 'retry', icon: <Icon name="history" size={15} />, label: 'Try again', keep: true, run: found.retry },
    ] })
  }
  const flat = sections.flatMap(s => s.rows)
  const usable = (i: number) => !!flat[i] && !flat[i].off
  const picked = sel ? flat.findIndex(r => r.key === sel) : -1
  // Settings come last, and aren't picked for you while the search still looks: Enter would open them instead of what you typed for.
  const at = picked >= 0 ? picked : flat.findIndex(r => !r.off && !(q && !found.settled && r.key.startsWith('set-')))
  const step = (d: 1 | -1) => { for (let i = at + d; i >= 0 && i < flat.length; i += d) if (usable(i)) return setSel(flat[i].key) }
  const pick = (r: Row) => {
    if (r.off) return
    if (r.fill !== undefined) { setQ(r.fill); setSel(null); input.current?.focus(); return }
    if (!r.keep) onClose()
    r.run?.()
  }

  useEffect(() => { list.current?.querySelector('.on')?.scrollIntoView({ block: 'nearest' }) }, [at, flat.length])
  useEffect(() => () => {
    if (document.activeElement === document.body && opener instanceof HTMLElement && opener.isConnected) opener.focus({ preventScroll: true })
  }, [opener])
  // A phone: the sheet fits above the keyboard (the visible part of the window).
  const [vh, setVh] = useState<number>()
  useEffect(() => {
    const v = window.visualViewport
    if (!v) return
    const fit = () => setVh(v.height)
    fit()
    v.addEventListener('resize', fit)
    return () => v.removeEventListener('resize', fit)
  }, [])

  const results = flat.filter(r => !r.off && !r.key.startsWith('more-') && r.key !== 'retry').length
  const settled = !q || found.settled
  const status = done && !q ? done.text : !q || !settled ? '' : results ? `${results} ${results === 1 ? 'result' : 'results'}` : `Nothing found for ${q.trim()}`
  return (
    <div className="palette-backdrop" style={vh ? { '--vvh': `${vh}px` } as React.CSSProperties : undefined} onMouseDown={e => { if (e.target === e.currentTarget) onClose() }}>
      <div className="palette" role="dialog" aria-modal="true" aria-label="Search or do something">
        <label className="palette-bar"><Icon name="search" size={17} />
          <input ref={input} autoFocus value={q} placeholder="Search or do something" aria-label="Search or do something" role="combobox"
            aria-expanded="true" aria-controls="palette-list" aria-autocomplete="list" aria-activedescendant={flat[at] ? `pal-${flat[at].key}` : undefined}
            enterKeyHint="go" autoComplete="off" spellCheck={false}
            onChange={e => { setQ(e.target.value); setSel(null); setDone(null) }}
            onKeyDown={e => {
              if (e.key === 'Tab') { e.preventDefault(); return }
              if (e.key === 'ArrowDown') step(1)
              else if (e.key === 'ArrowUp') step(-1)
              else if (e.key === 'Home' && e.ctrlKey) setSel(null)
              else if (e.key === 'Enter') { if (flat[at]) pick(flat[at]) }
              else if (e.key === 'Escape') onClose()
              else return
              // Not the page's Escape too, nor the textarea's caret.
              e.preventDefault(); e.stopPropagation()
            }} />
          {found.busy && <span className="palette-busy" aria-hidden="true">Searching…</span>}
          <kbd className="palette-esc">esc</kbd>
          <button type="button" className="palette-close" onClick={onClose}>Cancel</button>
        </label>
        <div className="palette-list" id="palette-list" role="listbox" aria-label="Results" ref={list}>
          {sections.map(s => (
            <div key={s.id} role="group" aria-label={s.title} data-section={s.id} className={'palette-group' + (s.id === 'done' ? ' done' : '')}>
              <div className="palette-head" aria-hidden="true">{s.title}</div>
              {s.rows.map(r => {
                const n = flat.indexOf(r)
                return (
                  <button key={r.key} id={`pal-${r.key}`} type="button" tabIndex={-1} role="option" aria-selected={n === at} aria-disabled={r.off || undefined}
                    className={'palette-item' + (n === at ? ' on' : '') + (r.off ? ' off' : '')} onMouseMove={() => { if (!r.off && n !== at) setSel(r.key) }} onClick={() => pick(r)}>
                    <span className="pi-icon">{r.icon}</span>
                    <span className="pi-text"><b>{r.label}</b>{r.sub && <small>{r.sub}</small>}</span>
                    {r.hint && <kbd>{r.hint}</kbd>}
                  </button>
                )
              })}
            </div>
          ))}
          {q && !results && (found.busy ? <p className="palette-none">Searching…</p> : settled && <p className="palette-none">Nothing found for “{q.trim()}”.</p>)}
        </div>
        <div className="sr-only" role="status" aria-live="polite">{status}</div>
      </div>
    </div>
  )
}
