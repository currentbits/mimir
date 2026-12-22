// Briefings on Today: a morning, evening or weekly read of what Mimir already knows (decisions waiting, tasks due and
// done, what changed and what stayed quiet, a recap by bot, issues). It all comes from the `briefing` command, which
// only reads the database: no AI and no network. Your say on each kind of thing ("useful", "less like this", "never",
// "always") is kept on the server and can always be taken back.
import { useEffect, useId, useRef, useState, type KeyboardEvent } from 'react'
import { invoke } from '../api'
import { ago, time } from '../format'
import { LoadingRows, type Tone } from '../foundation'
import { useLoad } from '../shared'
import { Avatar, Icon, Segmented } from '../ui'
import type { Tab } from '../types'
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

type Props = {
  active: boolean
  /** Where "since you were away" starts on Today: the morning briefing looks back to it. */
  since: number
  botName: (id: number) => string
  openTasks: (id?: number) => void
  openChat: (id: number, tab: Tab, ref?: number) => void
  openBot: (id: number) => void
  openInbox: (focus?: string) => void
}

const KINDS: { id: BriefingKind; label: string; icon: string }[] = [
  { id: 'morning', label: 'Morning', icon: 'clock' },
  { id: 'evening', label: 'Evening', icon: 'moon' },
  { id: 'weekly', label: 'Week', icon: 'history' },
]
/** The feedback a section offers, in the order shown. Pressing the one that's on takes it back. */
const FEEDBACK: { pref: BriefingPref; icon: string; label: string; on: string }[] = [
  { pref: 'useful', icon: 'check', label: 'Useful', on: 'Marked useful' },
  { pref: 'less', icon: 'down', label: 'Less like this', on: 'Showing less' },
  { pref: 'always', icon: 'pin', label: 'Always include', on: 'Always included' },
  { pref: 'never', icon: 'x', label: 'Never include', on: 'Hidden' },
]
const PREF_LABEL: Record<BriefingPref, string> = { useful: 'Useful', less: 'Less', always: 'Always', never: 'Never' }
const CATEGORY_ICON: Record<BriefingCategory, string> = {
  decisions: 'shield', due: 'clock', done: 'check', tomorrow: 'pin', changed: 'activity', quiet: 'eye', bots: 'user', issues: 'alert',
}

const COLLAPSED_KEY = 'mimir.briefing.collapsed'
const readCollapsed = () => { try { return localStorage.getItem(COLLAPSED_KEY) === '1' } catch { return false } }
const writeCollapsed = (v: boolean) => { try { localStorage.setItem(COLLAPSED_KEY, v ? '1' : '0') } catch { /* private mode */ } }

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

/** Mornings until mid-afternoon, evenings after; Sunday evening looks back on the week. */
function defaultKind(d: Date): BriefingKind {
  const h = d.getHours()
  if (d.getDay() === 0 && h >= 15) return 'weekly'
  return h >= 4 && h < 15 ? 'morning' : 'evening'
}

export function Briefing({ active, since, botName, openTasks, openChat, openBot, openInbox }: Props) {
  const [clock, setClock] = useState(() => new Date())
  useEffect(() => { const t = setInterval(() => setClock(new Date()), 60_000); return () => clearInterval(t) }, [])
  const cal = calendar(clock)
  // Your pick holds for the day; a new day starts from the time of day again.
  const [picked, setPicked] = useState<{ day: string; kind: BriefingKind } | null>(null)
  const kind = picked?.day === cal.day ? picked.kind : defaultKind(clock)
  const [collapsed, setCollapsedState] = useState(readCollapsed)
  const setCollapsed = (v: boolean) => { setCollapsedState(v); writeCollapsed(v) }
  const [customize, setCustomize] = useState(false)
  const [busy, setBusy] = useState(false)
  const [failed, setFailed] = useState<string | null>(null)
  const [notice, setNotice] = useState<{ category: BriefingCategory; text: string; undo: BriefingPref | null } | null>(null)

  const args = { kind, ...cal, since }
  const load = useLoad(() => active ? invoke<BriefingData>('briefing', args) : Promise.resolve(null), [active, kind, cal.day, cal.start, cal.end, cal.tomorrowEnd, cal.weekStart, since], 60_000)
  // The answer to a change shows at once, until the next load catches up with it.
  // It stands in only over the load it answered: the next new load replaces it.
  const [fresh, setFreshState] = useState<{ data: BriefingData; over: BriefingData | null } | null>(null)
  const setFresh = (d: BriefingData) => setFreshState({ data: d, over: load.data })
  const data = fresh && fresh.over === load.data && fresh.data.kind === kind && fresh.data.day === cal.day ? fresh.data : load.data

  const ids = { head: useId(), body: useId(), custom: useId() }
  const body = useRef<HTMLDivElement>(null)

  const setPref = async (category: BriefingCategory, pref: BriefingPref | null, said?: string, undoing = false) => {
    const before = data?.categories.find(c => c.id === category)?.pref ?? null
    setBusy(true); setFailed(null)
    try {
      const d = await invoke<BriefingData>('briefing', { ...args, set: { category, pref } })
      setFresh(d)
      const title = d.categories.find(c => c.id === category)?.title ?? category
      setNotice(undoing ? null : { category, text: said ?? (pref ? `${title}: ${PREF_LABEL[pref].toLowerCase()}` : `${title}: back to normal`), undo: before })
    } catch (e) {
      setFailed(String(e))
    } finally { setBusy(false) }
  }
  const resetAll = async () => {
    setBusy(true); setFailed(null)
    try { setFresh(await invoke<BriefingData>('briefing', { ...args, reset: true })); setNotice(null) }
    catch (e) { setFailed(String(e)) } finally { setBusy(false) }
  }

  const go = (g: BriefingGo) => {
    switch (g.to) {
      case 'approval': return openInbox(`approval-${g.id}`)
      case 'goal': return g.chat_id != null && openChat(g.chat_id, 'chat')
      case 'task': return openTasks(g.id)
      case 'tasks': return openTasks()
      case 'run': return g.chat_id != null && openChat(g.chat_id, 'activity', g.id)
      case 'routine': return g.chat_id != null && openChat(g.chat_id, 'routines', g.id)
      case 'bot': return openBot(g.id)
      case 'following': return openInbox('following')
      case 'finished': return openInbox('finished')
      default: return openInbox('needs')
    }
  }

  // Up and down (and Home, End) move between the suggestions, so the briefing reads like one list.
  const onKey = (e: KeyboardEvent<HTMLDivElement>) => {
    if (e.altKey || e.ctrlKey || e.metaKey || !['ArrowDown', 'ArrowUp', 'Home', 'End'].includes(e.key)) return
    const items = Array.from(body.current?.querySelectorAll<HTMLButtonElement>('[data-brief-item]') ?? [])
    const at = items.indexOf(document.activeElement as HTMLButtonElement)
    if (at < 0) return
    const next = e.key === 'Home' ? 0 : e.key === 'End' ? items.length - 1 : Math.min(items.length - 1, Math.max(0, at + (e.key === 'ArrowDown' ? 1 : -1)))
    e.preventDefault()
    items[next]?.focus()
  }

  const when = (it: BriefingItem, category: BriefingCategory) => {
    if (it.at == null) return null
    const d = new Date(it.at * 1000)
    return <time dateTime={d.toISOString()} className="brief-when">{category === 'tomorrow' ? time(d) : ago(it.at)}</time>
  }

  return (
    <section className={'brief kind-' + kind + (collapsed ? ' collapsed' : '')} aria-labelledby={ids.head} data-testid="briefing" data-kind={kind}>
      <div className="brief-head">
        <span className="brief-mark" aria-hidden="true"><Icon name={KINDS.find(k => k.id === kind)!.icon} size={16} /></span>
        <div className="brief-titles">
          <h2 id={ids.head} className="brief-title">{data?.title ?? KINDS.find(k => k.id === kind)!.label + ' briefing'}</h2>
          {!collapsed && <p className="brief-headline" aria-live="polite" data-testid="briefing-headline">{data ? data.headline : load.error ? 'Couldn’t load your briefing.' : 'Putting it together…'}</p>}
        </div>
        <div className="brief-tools">
          {!collapsed && <Segmented size="sm" label="Which briefing" value={kind} options={KINDS.map(k => ({ id: k.id, label: k.label }))}
            onChange={k => { setPicked({ day: cal.day, kind: k }); setNotice(null) }} />}
          {!collapsed && (
            <button type="button" className={'brief-icon-btn' + (customize ? ' on' : '')} aria-expanded={customize} aria-controls={ids.custom}
              onClick={() => setCustomize(c => !c)} data-testid="briefing-customize" title="Choose what briefings include">
              <Icon name="settings" size={15} /><span className="brief-sr">Choose what briefings include</span>
            </button>
          )}
          <button type="button" className="brief-icon-btn" aria-expanded={!collapsed} aria-controls={ids.body}
            onClick={() => setCollapsed(!collapsed)} data-testid="briefing-collapse" title={collapsed ? 'Show the briefing' : 'Hide the briefing'}>
            <Icon name="down" size={15} className={collapsed ? '' : 'up'} /><span className="brief-sr">{collapsed ? 'Show the briefing' : 'Hide the briefing'}</span>
          </button>
        </div>
      </div>

      {!collapsed && (
        <div id={ids.body} ref={body} className="brief-body" onKeyDown={onKey} aria-busy={busy || !data}>
          {failed && (
            <div className="brief-alert" role="alert" data-testid="briefing-pref-error">
              <span>Couldn’t save that: <span className="selectable">{failed}</span></span>
              <button type="button" className="brief-text-btn" onClick={() => setFailed(null)}>Dismiss</button>
            </div>
          )}

          {customize && data && (
            <fieldset id={ids.custom} className="brief-custom" data-testid="briefing-prefs">
              <legend>What briefings include</legend>
              <p className="brief-custom-note">Applies to morning, evening and weekly briefings. Nothing here asks an AI.</p>
              <ul>
                {data.categories.map(c => (
                  <li key={c.id} className="brief-custom-row" data-testid={`briefing-pref-${c.id}`}>
                    <span className="brief-custom-name"><Icon name={CATEGORY_ICON[c.id]} size={14} />{c.title}</span>
                    <span className="brief-choice" role="radiogroup" aria-label={`${c.title} in briefings`}>
                      {([null, 'always', 'useful', 'less', 'never'] as (BriefingPref | null)[]).map(p => (
                        <button key={p ?? 'normal'} type="button" role="radio" aria-checked={c.pref === p} disabled={busy}
                          className={c.pref === p ? 'on' : ''} onClick={() => c.pref !== p && setPref(c.id, p)} data-testid={`briefing-pref-${c.id}-${p ?? 'normal'}`}>
                          {p ? PREF_LABEL[p] : 'Normal'}
                        </button>
                      ))}
                    </span>
                  </li>
                ))}
              </ul>
              {data.categories.some(c => c.pref) && (
                <button type="button" className="brief-text-btn" onClick={resetAll} disabled={busy} data-testid="briefing-reset">Reset all to normal</button>
              )}
            </fieldset>
          )}

          {notice && (
            <div className="brief-notice" role="status" data-testid="briefing-notice">
              <Icon name="check" size={14} />
              <span>{notice.text}</span>
              <button type="button" className="brief-text-btn" disabled={busy} onClick={() => { const n = notice; setNotice(null); setPref(n.category, n.undo, undefined, true) }} data-testid="briefing-undo">Undo</button>
              <button type="button" className="brief-icon-btn sm" onClick={() => setNotice(null)} aria-label="Dismiss"><Icon name="x" size={12} /></button>
            </div>
          )}

          {!data ? load.error ? (
            <div className="brief-alert" role="alert" data-testid="briefing-error">
              <span>Couldn’t load this: <span className="selectable">{load.error}</span></span>
              <button type="button" className="btn btn-sm" onClick={load.reload}>Try again</button>
            </div>
          ) : <LoadingRows label="Loading your briefing" />
            : !data.sections.length ? (
              <div className="brief-calm" data-testid="briefing-calm">
                <span className="brief-calm-icon" aria-hidden="true"><Icon name="check" size={16} /></span>
                <p>{data.hidden.length ? 'You can bring back hidden categories below.' : kind === 'weekly' ? 'A quiet week: no results, issues or tasks to recap.' : 'Nothing to report. Decisions, tasks and anything your bots find will show up here.'}</p>
              </div>
            ) : (
              <div className="brief-sections">
                {data.sections.map(s => (
                  <article key={s.category} className={'brief-sec tone-' + s.tone + (s.pref ? ' pref-' + s.pref : '')} data-testid={`briefing-section-${s.category}`} data-category={s.category} aria-labelledby={`${ids.body}-${s.category}`}>
                    <header className="brief-sec-head">
                      <span className="brief-sec-icon" aria-hidden="true"><Icon name={CATEGORY_ICON[s.category]} size={14} /></span>
                      <h3 id={`${ids.body}-${s.category}`}>{s.title}</h3>
                      {s.count > 0 && <span className="brief-count" aria-label={`${s.count} in total`}>{s.count}</span>}
                      {s.pref && <span className="brief-pref-tag">{PREF_LABEL[s.pref]}</span>}
                      <span className="brief-feedback" role="group" aria-label={`Feedback on ${s.title}`}>
                        {FEEDBACK.map(f => {
                          const on = s.pref === f.pref
                          return (
                            <button key={f.pref} type="button" className={'brief-fb' + (on ? ' on' : '')} aria-pressed={on} disabled={busy}
                              title={on ? `${f.on}. Press to undo` : f.label} aria-label={`${f.label}: ${s.title}`}
                              onClick={() => setPref(s.category, on ? null : f.pref, f.pref === 'never' && !on ? `${s.title} won’t be included` : undefined)}
                              data-testid={`briefing-${f.pref}-${s.category}`}>
                              <Icon name={f.icon} size={13} />
                            </button>
                          )
                        })}
                      </span>
                    </header>
                    {!s.items.length ? <p className="brief-empty">{s.empty}</p> : (
                      <ul className="brief-list">
                        {s.items.map(it => (
                          <li key={it.key}>
                            <button type="button" className={'brief-item tone-' + it.tone} onClick={() => go(it.go)} data-brief-item data-testid="briefing-item" data-key={it.key}>
                              {s.category === 'bots' && it.bot_id != null
                                ? <Avatar id={it.bot_id} name={botName(it.bot_id)} size={22} still />
                                : <span className="brief-dot" aria-hidden="true" />}
                              <span className="brief-item-main">
                                <span className="brief-item-title">{it.title}</span>
                                <span className="brief-item-desc">{it.detail}{it.at != null && <> · {when(it, s.category)}</>}</span>
                              </span>
                              <Icon name="chevron" size={12} className="brief-go" />
                            </button>
                          </li>
                        ))}
                      </ul>
                    )}
                    {(s.more > 0 || s.all) && (
                      <div className="brief-sec-foot">
                        {s.more > 0 && <span>{s.more} more</span>}
                        {s.all && <button type="button" className="brief-text-btn" onClick={() => go(s.all!)} data-testid={`briefing-all-${s.category}`}>See all<Icon name="chevron" size={11} /></button>}
                      </div>
                    )}
                  </article>
                ))}
              </div>
            )}

          {data && data.hidden.length > 0 && (
            <p className="brief-hidden" data-testid="briefing-hidden">
              <span>Never included:</span>
              {data.hidden.map(h => (
                <button key={h.id} type="button" className="brief-chip" disabled={busy} onClick={() => setPref(h.id, null, `${h.title} is back`)} data-testid={`briefing-restore-${h.id}`}
                  aria-label={`Include ${h.title} again`}>
                  {h.title}<Icon name="plus" size={11} />
                </button>
              ))}
            </p>
          )}
        </div>
      )}
    </section>
  )
}
