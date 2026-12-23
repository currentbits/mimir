// Briefings: Today is the morning or evening briefing, and its This week view the weekly one. What they hold comes from
// the `briefing` command, which only reads the database: no AI and no network. Your say on each kind of thing
// ("useful", "less like this", "always", "never") is kept on the server, applies to the matching rows on Today and in
// the week's recap, and can always be taken back.
import { useEffect, useRef, useState, type ReactNode } from 'react'
import { invoke } from '../api'
import { LoadingRows, type Tone } from '../foundation'
import { useLoad } from '../shared'
import { Icon } from '../ui'
import './briefing.css'

export type BriefingKind = 'morning' | 'evening' | 'weekly'
export type BriefingPref = 'useful' | 'less' | 'never' | 'always'
export type BriefingCategory = 'decisions' | 'due' | 'done' | 'tomorrow' | 'changed' | 'quiet' | 'bots' | 'issues'
export type BriefingGo = { to: 'approval' | 'goal' | 'task' | 'tasks' | 'run' | 'routine' | 'bot' | 'following' | 'finished' | 'inbox'; id: number; chat_id: number | null }
export type BriefingItem = { key: string; title: string; detail: string; tone: Tone; bot_id: number | null; at: number | null; go: BriefingGo }
export type BriefingSection = {
  category: BriefingCategory; title: string; tone: Tone; pref: BriefingPref | null; count: number
  items: BriefingItem[]; more: number; empty: string; all: BriefingGo | null
}
/** What the `briefing` command answers. */
export type BriefingData = {
  kind: BriefingKind; title: string; headline: string; calm: boolean; since: number; until: number; day: string
  sections: BriefingSection[]
  hidden: { id: BriefingCategory; title: string }[]
  categories: { id: BriefingCategory; title: string; pref: BriefingPref | null }[]
}

/** The choices a section's ⋯ menu offers, in the order shown. Pressing the one that's on takes it back. */
const FEEDBACK: { pref: BriefingPref; label: string }[] = [
  { pref: 'useful', label: 'Useful' },
  { pref: 'less', label: 'Less' },
  { pref: 'always', label: 'Always' },
  { pref: 'never', label: 'Hide' },
]
const PREF_LABEL: Record<BriefingPref, string> = { useful: 'Useful', less: 'Less', always: 'Always', never: 'Never' }

/** The viewer's calendar: today's date and the midnights around it, on this device. */
function calendar(d: Date) {
  const start = new Date(d); start.setHours(0, 0, 0, 0)
  const end = new Date(start); end.setDate(end.getDate() + 1)
  const tomorrowEnd = new Date(end); tomorrowEnd.setDate(tomorrowEnd.getDate() + 1)
  const weekStart = new Date(start); weekStart.setDate(start.getDate() - 6)
  const day = new Date(start.getTime() - start.getTimezoneOffset() * 60000).toISOString().slice(0, 10)
  return { day, start: Math.floor(start.getTime() / 1000), end: Math.floor(end.getTime() / 1000),
    tomorrowEnd: Math.floor(tomorrowEnd.getTime() / 1000), weekStart: Math.floor(weekStart.getTime() / 1000) }
}

/** Your say on a category, applied to its rows on Today the way the briefing command applies it to a briefing's
 *  sections (crates' db/briefing.rs): never hides them, less keeps the first one, and useful or always put them
 *  ahead of the rest. Rank them with `prefRank`; Needs you never goes through this. */
export function byPref<T>(pref: BriefingPref | null, rows: T[]): T[] {
  return pref === 'never' ? [] : pref === 'less' ? rows.slice(0, 1) : rows
}
export const prefRank = (pref: BriefingPref | null) => pref === 'always' ? 0 : pref === 'useful' ? 1 : 2

export type Briefings = ReturnType<typeof useBriefings>

/** Today's briefing (morning until mid-afternoon, evening after) and, while it's shown, the week's; your choices and
 *  the last change, so it can be undone. */
export function useBriefings(active: boolean, since: number, week: boolean) {
  const [clock, setClock] = useState(() => new Date())
  useEffect(() => { const t = setInterval(() => setClock(new Date()), 60_000); return () => clearInterval(t) }, [])
  const cal = calendar(clock)
  const h = clock.getHours()
  const kind: BriefingKind = h >= 4 && h < 15 ? 'morning' : 'evening'
  const args = { ...cal, since }
  const deps = [active, cal.day, cal.start, cal.end, cal.tomorrowEnd, cal.weekStart, since]
  const load = useLoad(() => active ? invoke<BriefingData>('briefing', { ...args, kind }) : Promise.resolve(null), [...deps, kind], 60_000)
  const weekly = useLoad(() => active && week ? invoke<BriefingData>('briefing', { ...args, kind: 'weekly' }) : Promise.resolve(null), [...deps, week], 60_000)
  // The answer to a change shows at once, until the next load catches up with it: it stands in only over the load
  // it answered, and a load follows it, so one that crossed it on the way never leaves the change unseen.
  const [fresh, setFresh] = useState<{ data: BriefingData; over: BriefingData | null } | null>(null)
  const data = fresh && fresh.over === load.data && fresh.data.kind === kind && fresh.data.day === cal.day ? fresh.data : load.data
  const [busy, setBusy] = useState(false)
  const [failed, setFailed] = useState<string | null>(null)
  const [notice, setNotice] = useState<{ category: BriefingCategory; text: string; undo: BriefingPref | null } | null>(null)

  const prefOf = (c: BriefingCategory) => data?.categories.find(x => x.id === c)?.pref ?? null
  const send = async (extra: Record<string, unknown>) => {
    setBusy(true); setFailed(null)
    try {
      const d = await invoke<BriefingData>('briefing', { ...args, kind, ...extra })
      setFresh({ data: d, over: load.data })
      load.reload()
      if (week) weekly.reload()
      return d
    } catch (e) { setFailed(String(e)); return null } finally { setBusy(false) }
  }
  const setPref = async (category: BriefingCategory, pref: BriefingPref | null, undoing = false) => {
    const before = prefOf(category)
    const d = await send({ set: { category, pref } })
    if (!d) return
    const title = d.categories.find(c => c.id === category)?.title ?? category
    setNotice(undoing ? null : {
      category, undo: before,
      text: pref === 'never' ? `Hidden: ${title}` : pref ? `${title}: ${PREF_LABEL[pref].toLowerCase()}` : `${title}: back to normal`,
    })
  }
  const reset = async () => { if (await send({ reset: true })) setNotice(null) }
  const undo = () => { if (notice) { setNotice(null); setPref(notice.category, notice.undo, true) } }
  return { kind, data, error: load.error, reload: load.reload, weekly, prefOf, setPref, reset, undo, busy, failed, setFailed, notice, setNotice }
}

/** One category's choices, for a section's ⋯ menu. */
export function PrefChoices({ b, category, note }: { b: Briefings; category: BriefingCategory; note?: string }) {
  const c = b.data?.categories.find(x => x.id === category)
  if (!c) return null
  return (
    <div className="pref-row" role="group" aria-label={c.title}>
      <span className="pref-name">{c.title}{note && <small>{note}</small>}</span>
      <span className="pref-choice">
        {FEEDBACK.map(f => {
          const on = c.pref === f.pref
          return (
            <button key={f.pref} type="button" aria-pressed={on} disabled={b.busy} onClick={() => b.setPref(category, on ? null : f.pref)}
              data-testid={`briefing-${f.pref}-${category}`}>{f.label}</button>
          )
        })}
      </span>
    </div>
  )
}

/** Customize: every category's choice at once, the hidden ones to bring back, and reset. */
export function Customize({ b, id, children }: { b: Briefings; id: string; children?: ReactNode }) {
  const data = b.data
  return (
    <div id={id} className="brief-custom" data-testid="briefing-prefs">
      {!data ? b.error ? <p className="brief-alert" role="alert">Couldn’t load your choices: {b.error}</p> : <LoadingRows label="Loading your choices" /> : (
        <fieldset>
          <legend>What Today and This week show</legend>
          <p className="brief-custom-note">Needs you always shows. Nothing here asks an AI.</p>
          <ul>
            {data.categories.map(c => (
              <li key={c.id} className="brief-custom-row" data-testid={`briefing-pref-${c.id}`}>
                <span className="brief-custom-name">{c.title}</span>
                <span className="brief-choice" role="radiogroup" aria-label={c.title}>
                  {([null, 'always', 'useful', 'less', 'never'] as (BriefingPref | null)[]).map(p => (
                    <button key={p ?? 'normal'} type="button" role="radio" aria-checked={c.pref === p} disabled={b.busy}
                      className={c.pref === p ? 'on' : ''} onClick={() => c.pref !== p && b.setPref(c.id, p)} data-testid={`briefing-pref-${c.id}-${p ?? 'normal'}`}>
                      {p ? PREF_LABEL[p] : 'Normal'}
                    </button>
                  ))}
                </span>
              </li>
            ))}
          </ul>
          {data.hidden.length > 0 && (
            <p className="brief-hidden" data-testid="briefing-hidden">
              <span>Hidden:</span>
              {data.hidden.map(h => (
                <button key={h.id} type="button" className="brief-chip" disabled={b.busy} onClick={() => b.setPref(h.id, null)} data-testid={`briefing-restore-${h.id}`}
                  aria-label={`Show ${h.title} again`}>
                  {h.title}<Icon name="plus" size={12} />
                </button>
              ))}
            </p>
          )}
          {data.categories.some(c => c.pref) && (
            <button type="button" className="brief-text-btn" onClick={b.reset} disabled={b.busy} data-testid="briefing-reset">Reset all to normal</button>
          )}
        </fieldset>
      )}
      {children}
    </div>
  )
}

/** What the last change did, with Undo; it stays in view at the foot of the page wherever it was made. */
export function PrefNotice({ b }: { b: Briefings }) {
  // Hiding a category can take the menu it was hidden from with it: focus then goes to Undo, not the top of the page.
  const undo = useRef<HTMLButtonElement>(null)
  useEffect(() => { if (b.notice && (!document.activeElement || document.activeElement === document.body)) undo.current?.focus() }, [b.notice])
  return (
    <div className="brief-toast" role="status">
      {b.failed && (
        <div className="brief-alert" role="alert" data-testid="briefing-pref-error">
          <span>Couldn’t save that: <span className="selectable">{b.failed}</span></span>
          <button type="button" className="brief-text-btn" onClick={() => b.setFailed(null)}>Dismiss</button>
        </div>
      )}
      {b.notice && (
        <div className="brief-notice" data-testid="briefing-notice">
          <Icon name="check" size={14} />
          <span>{b.notice.text}</span>
          <button ref={undo} type="button" className="brief-text-btn" disabled={b.busy} onClick={b.undo} data-testid="briefing-undo">Undo</button>
          <button type="button" className="brief-text-btn close" onClick={() => b.setNotice(null)} aria-label="Dismiss"><Icon name="x" size={13} /></button>
        </div>
      )}
    </div>
  )
}
