// Opportunities on Today: connections between your own tasks, commitments, projects and routines that are worth a
// look (a close deadline still waiting on unfinished work, a reminder booked after the date it's for). Off until you
// turn it on in Customize; then a short group in Today. Everything comes from the `opportunities` command's fixed
// local rules: no AI and no network. Accepting only opens the thing to review; "Not now" sets one aside until its
// facts change. Nothing is ever changed for you.
import { useEffect, useId, useRef, useState } from 'react'
import { invoke } from '../api'
import type { Tone } from '../foundation'
import { useLoad } from '../shared'
import { Icon } from '../ui'
import type { Tab } from '../types'
import './opportunities.css'

export type OpportunitySource = 'tasks' | 'commitments' | 'routines' | 'projects'
export type OpportunityConfig = { enabled: boolean; sources: OpportunitySource[]; frequency: 'always' | 'daily' | 'weekly'; max: number }
export type Opportunity = {
  key: string
  kind: string
  source: OpportunitySource
  level: 'high' | 'medium' | 'low'
  title: string
  evidence: { label: string; detail: string }[]
  why: string
  recommendation: string
  outcome: string
  review: { kind: 'task' | 'tasks' | 'routine'; id?: number; chat_id?: number; label: string }
}
/** What the `opportunities` command answers. */
export type OpportunitiesData = {
  enabled: boolean
  restricted: boolean
  config: OpportunityConfig
  items: Opportunity[]
  total: number
  held: boolean
  next: string | null
  sources: OpportunitySource[]
}

const SOURCES: { id: OpportunitySource; label: string; hint: string }[] = [
  { id: 'tasks', label: 'Tasks', hint: 'Deadlines against unfinished dependencies, last steps, overdue piles' },
  { id: 'commitments', label: 'Commitments', hint: 'Things you’re waiting on, and promises from chats and meetings with no date' },
  { id: 'routines', label: 'Reminders and routines', hint: 'Reminders that run after a task’s deadline, paused or ending routines' },
  { id: 'projects', label: 'Projects', hint: 'Projects gone quiet with a deadline coming up' },
]
const FREQUENCY: { id: OpportunityConfig['frequency']; label: string }[] = [
  { id: 'always', label: 'Every visit' },
  { id: 'daily', label: 'Once a day' },
  { id: 'weekly', label: 'Once a week' },
]
const LEVEL: Record<Opportunity['level'], { tone: Tone; label: string }> = {
  high: { tone: 'blocked', label: 'Act soon' },
  medium: { tone: 'waiting', label: 'Worth a look' },
  low: { tone: 'neutral', label: 'Idea' },
}
const SOURCE_LABEL: Record<OpportunitySource, string> = { tasks: 'Tasks', commitments: 'Commitments', routines: 'Routines', projects: 'Projects' }

/** The viewer's calendar day: deadlines are dates on this device, not the server's. */
const localDay = () => { const d = new Date(); return new Date(d.getTime() - d.getTimezoneOffset() * 60000).toISOString().slice(0, 10) }
const nextLabel = (next: string | null) => {
  if (!next) return ''
  const [y, m, d] = next.split('-').map(Number)
  const date = new Date(y, m - 1, d), tomorrow = new Date()
  tomorrow.setHours(0, 0, 0, 0); tomorrow.setDate(tomorrow.getDate() + 1)
  return date.getTime() === tomorrow.getTime() ? 'tomorrow' : new Intl.DateTimeFormat(undefined, { weekday: 'long', day: 'numeric', month: 'short' }).format(date)
}

export type Opps = ReturnType<typeof useOpportunities>

/** Today's suggestions and your settings for them; an answer from a change (saved settings, something set aside)
 *  shows at once, until the next load catches up. */
export function useOpportunities(active: boolean) {
  const [day, setDay] = useState(localDay)
  useEffect(() => { const t = setInterval(() => setDay(localDay()), 60_000); return () => clearInterval(t) }, [])
  const load = useLoad(() => active ? invoke<OpportunitiesData>('opportunities', { day }) : Promise.resolve(null), [active, day], 60_000)
  const [fresh, setFresh] = useState<{ base: OpportunitiesData | null; data: OpportunitiesData } | null>(null)
  const data = fresh && fresh.base === load.data ? fresh.data : load.data
  const [busy, setBusy] = useState<string | null>(null)
  // What failed ('config', or the key of a suggestion set aside), so the message shows where it was tried.
  const [error, setError] = useState<{ what: string; text: string } | null>(null)
  const [announce, setAnnounce] = useState('')
  const send = async (args: Record<string, unknown>, what: string, said: string) => {
    setBusy(what); setError(null)
    try {
      setFresh({ base: load.data, data: await invoke<OpportunitiesData>('opportunities', { day, ...args }) })
      setAnnounce(said)
      return true
    } catch (e) { setError({ what, text: String(e) }); return false } finally { setBusy(null) }
  }
  // Nothing here is for a guest's or incognito view.
  const on = !!data?.enabled && !data.restricted
  return { data, loadError: load.error, reload: load.reload, on, busy, error, announce, send }
}

/** Opportunities in Customize: on or off, and the settings. Off, this is the only place they appear. */
export function OpportunitySettings({ o }: { o: Opps }) {
  const [setup, setSetup] = useState(false)
  const id = useId()
  const { data } = o
  if (!data) return o.loadError
    ? <p className="opp-error" role="alert">Couldn’t check for opportunities. <button type="button" className="brief-text-btn" onClick={() => o.reload()}>Try again</button></p>
    : null
  if (data.restricted) return null
  return (
    <section className="opp-settings" data-testid="opportunities" data-state={data.enabled ? 'on' : 'off'} aria-labelledby={id + 'h'}>
      <div className="opp-off">
        <span className="opp-glyph" aria-hidden="true"><Icon name="wand" size={15} /></span>
        <p className="opp-off-text"><strong id={id + 'h'}>Opportunities</strong> <span>{data.enabled
          ? 'On. Connections in your tasks and reminders show in Today.' : 'Off. Spots connections in your tasks and reminders, worked out locally.'}</span></p>
        <button type="button" className="brief-text-btn" aria-expanded={setup} aria-controls={id} onClick={() => setSetup(s => !s)} data-testid="opportunities-setup">
          {setup ? 'Close' : data.enabled ? 'Settings' : 'Set up'}
        </button>
      </div>
      {setup && <Setup id={id} config={data.config} busy={o.busy === 'config'} cancel={() => setSetup(false)}
        save={async c => { if (await o.send({ config: c }, 'config', c.enabled ? 'Opportunities saved.' : 'Opportunities turned off.')) setSetup(false) }} />}
      {o.error?.what === 'config' && <p className="opp-error" role="alert">{o.error.text}</p>}
    </section>
  )
}

/** On, the suggestions as a short group in Today. One about a task or routine already listed as its own row leads
 *  with what it adds (its recommendation) rather than naming the thing again. */
export function OpportunityRows({ o, listed, open, openChat }: {
  o: Opps; listed: (key: string) => boolean; open: (id?: number) => void; openChat: (id: number, tab: Tab, ref?: number) => void
}) {
  const data = o.data
  // What a change did is said once, here, wherever it was made.
  const status = <p className="opp-sr" aria-live="polite">{o.announce}</p>
  if (!o.on || !data?.items.length) return status
  const review = (x: Opportunity) => {
    if (x.review.kind === 'routine' && x.review.chat_id != null) openChat(x.review.chat_id, 'routines', x.review.id)
    else open(x.review.kind === 'task' ? x.review.id : undefined)
  }
  const held = data.held && data.next ? `New suggestions ${nextLabel(data.next)}` : ''
  return (
    <div className="opp" role="group" aria-label="Opportunities">
      <p className="opp-label">Worth a look{held && <span data-testid="opportunities-next"> · {held}</span>}</p>
      <ul className="today-list" data-testid="opportunities-list">
        {data.items.map(x => (
          <Item key={x.key} o={x} again={x.review.id != null && listed(`${x.review.kind}-${x.review.id}`)} busy={o.busy === x.key} review={() => review(x)}
            dismiss={() => o.send({ dismiss: x.key }, x.key, 'Set aside. It comes back if anything about it changes.')} />
        ))}
      </ul>
      {data.total > data.items.length && (
        <p className="opp-more" data-testid="opportunities-more">
          Showing {data.items.length} of {data.total}. {data.held ? `The rest can come ${nextLabel(data.next)}.` : 'Raise the limit in Customize to see more.'}
        </p>
      )}
      {o.error && o.error.what !== 'config' && <p className="opp-error" role="alert">{o.error.text}</p>}
      {status}
    </div>
  )
}

function Item({ o, again, busy, review, dismiss }: { o: Opportunity; again: boolean; busy: boolean; review: () => void; dismiss: () => void }) {
  const [more, setMore] = useState(false)
  const details = useId()
  const level = LEVEL[o.level] ?? LEVEL.low
  return (
    <li className={'opp-item level-' + o.level} data-testid="opportunity" data-key={o.key} data-kind={o.kind}>
      <button type="button" className={'today-item tone-' + level.tone} aria-expanded={more} aria-controls={details} onClick={() => setMore(m => !m)} data-testid="opportunity-why">
        <span className="today-item-lead"><span className="today-glyph" aria-hidden="true"><Icon name="wand" size={15} /></span></span>
        <span className="today-item-main">
          <span className="today-item-title">{again ? o.recommendation : o.title}</span>
          <span className="today-item-desc">{level.label} · {again ? SOURCE_LABEL[o.source] ?? o.source : o.recommendation}</span>
        </span>
        <span className="today-item-go"><Icon name="down" size={13} className={more ? 'up' : ''} /></span>
      </button>
      {more && (
        <div className="opp-details" id={details} data-testid="opportunity-details">
          <h3 className="opp-h">If you accept</h3>
          <p>{o.outcome}</p>
          <details className="opp-why">
            <summary>Why?</summary>
            <p>{o.why}</p>
            <h3 className="opp-h">Evidence</h3>
            <dl className="opp-evidence">
              {o.evidence.map((e, i) => <div key={i}><dt>{e.label}</dt><dd>{e.detail}</dd></div>)}
            </dl>
          </details>
          <div className="opp-actions">
            <button type="button" className="btn btn-primary" onClick={review} data-testid="opportunity-review">
              <span className="opp-btn-text">{o.review.label}</span><Icon name="chevron" size={13} />
            </button>
            <button type="button" className="btn btn-ghost" onClick={dismiss} disabled={busy} data-testid="opportunity-dismiss">
              {busy ? 'Setting aside…' : 'Not now'}
            </button>
          </div>
        </div>
      )}
    </li>
  )
}

function Setup({ id, config, busy, save, cancel }: { id: string; config: OpportunityConfig; busy: boolean; save: (c: OpportunityConfig) => void; cancel: () => void }) {
  const [c, setC] = useState<OpportunityConfig>(() => ({ ...config, enabled: true }))
  const first = useRef<HTMLInputElement>(null)
  useEffect(() => { first.current?.focus() }, [])
  const toggle = (s: OpportunitySource, on: boolean) => setC(x => ({ ...x, sources: on ? [...x.sources, s] : x.sources.filter(y => y !== s) }))
  const fid = useId()
  return (
    <form id={id} className="opp-setup" data-testid="opportunities-form" aria-label="Opportunity settings"
      onSubmit={e => { e.preventDefault(); save(c) }}>
      <label className="opp-switch">
        <input ref={first} type="checkbox" checked={c.enabled} onChange={e => setC(x => ({ ...x, enabled: e.target.checked }))} data-testid="opportunities-enabled" />
        <span>Show opportunities on Today</span>
      </label>
      <fieldset className="opp-fieldset" disabled={!c.enabled}>
        <legend>Look at</legend>
        {SOURCES.map(s => (
          <label key={s.id} className="opp-check">
            <input type="checkbox" checked={c.sources.includes(s.id)} onChange={e => toggle(s.id, e.target.checked)} data-testid={`opportunities-source-${s.id}`} />
            <span><span className="opp-check-label">{s.label}</span><span className="opp-check-hint">{s.hint}</span></span>
          </label>
        ))}
      </fieldset>
      <div className="opp-row">
        <label className="field-label" htmlFor={fid + 'f'}>
          <span>New suggestions</span>
          <select id={fid + 'f'} className="select" value={c.frequency} disabled={!c.enabled}
            onChange={e => setC(x => ({ ...x, frequency: e.target.value as OpportunityConfig['frequency'] }))} data-testid="opportunities-frequency">
            {FREQUENCY.map(f => <option key={f.id} value={f.id}>{f.label}</option>)}
          </select>
        </label>
        <label className="field-label" htmlFor={fid + 'm'}>
          <span>Show at most</span>
          <select id={fid + 'm'} className="select" value={c.max} disabled={!c.enabled}
            onChange={e => setC(x => ({ ...x, max: Number(e.target.value) }))} data-testid="opportunities-max">
            {[1, 2, 3, 5, 10].map(n => <option key={n} value={n}>{n}</option>)}
          </select>
        </label>
      </div>
      <p className="opp-note">Read only, from your own Mimir data: no AI, no messages, no notifications. Guest and incognito chats are never read. Accepting only opens the thing to review.</p>
      <div className="opp-form-actions">
        <button type="button" className="btn btn-sm btn-ghost" onClick={cancel}>Cancel</button>
        <button type="submit" className="btn btn-sm btn-primary" disabled={busy} data-testid="opportunities-save">{busy ? 'Saving…' : 'Save'}</button>
      </div>
    </form>
  )
}
