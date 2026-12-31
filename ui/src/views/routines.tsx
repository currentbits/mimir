import { useContext, useEffect, useId, useMemo, useRef, useState, type ReactNode } from 'react'
import { inDesktop, invoke, remoteServer } from '../api'
import { ahead, clockSchedule, WEEK, monthText, fullDay, fullTime, IDLE, schedule, tok, untilText, usd } from '../format'
import { ask, Avatar, Empty, Icon, Switch } from '../ui'
import { RulePreview } from './whynow'
import { dueOf, SaveTask, titleOf } from './capture'
import { Menu, Paused, pausedText } from './chat'
import { RUN_DOT, skillSlug, useLoad, Bots, when, RehearsalResult, LOCAL } from '../shared'
import type { Run, Delivery, Bot, Skill, Routine, Rehearsed, Chat, Projection } from '../types'
import { adviseRoutines, READ_TITLE, READ_WORD, RoutineAdvice, type Advice, type RoutinePatch, type RoutineStats } from './routine-advice'
import { WorkflowGallery, WorkflowSetup, type Workflow, type WorkflowDraft } from './workflows'
import { RoutineAccess } from './routine-access'
import { scheduleAction, useScheduleChange } from './schedule-change'
import './forms.css'

const RUN_WORD: Record<Run['status'], string> = { ok: 'Ran', error: 'Failed', missed: 'Missed', running: 'Running', unchanged: 'Nothing changed, so no AI run' }

/** Under a routine: its last runs as dots (oldest left), and what it used in 30 days. */
function RoutineHealth({ s, month, id, onReset }: { s?: RoutineStats; month: string | null; id: number; onReset?: () => void }) {
  const cost = month && <span data-testid={`routine-cost-${id}`}>{month}</span>
  if (!s || (!s.last.length && !s.ignored?.length)) return cost && <div className="rh">{cost}</div>
  const each = s.runs ? Math.round(s.tokens / s.runs) : 0
  return (
    <div className="rh">
      <span className="rh-dots" aria-label="Last runs">{[...s.last].reverse().map((m, i) => <span key={i} className={'dot ' + RUN_DOT[m.status]} title={`${RUN_WORD[m.status]} · ${fullTime(m.at)}${m.tokens ? ` · ${tok(m.tokens)} tokens` : ''}`} />)}</span>
      {s.runs > 0 && <span>30 days: {s.runs} {s.runs === 1 ? 'run' : 'runs'}{each ? ` · about ${tok(each)} tokens each` : ''}{s.cost_usd ? ` · ${usd(s.cost_usd)} API-equivalent` : ''}</span>}
      {s.read && <span title={READ_TITLE[s.read[2]]} data-testid="routine-read">{READ_WORD[s.read[2]]} {s.read[0]} of the last {s.read[1]}</span>}
      {cost}
      {!!s.unchanged && <span title="Mimir looked and nothing had changed, so the AI didn't run">{s.unchanged} unchanged, free</span>}
      {!!s.ignored?.length && <span title={`Left out because they change on every load:\n${s.ignored.join('\n')}`}>
        ignoring {s.ignored.length} {s.ignored.length === 1 ? 'line' : 'lines'} that change on every load{onReset && <> · <button type="button" className="linkish" onClick={onReset}>Reset</button></>}</span>}
      {(s.failed > 0 || s.missed > 0) && <span className="bad">{[s.failed && `${s.failed} failed`, s.missed && `${s.missed} missed`].filter(Boolean).join(' · ')}</span>}
    </div>
  )
}

/** One-click quiet checks: read-only, and silent unless something needs attention. */
const CHECKINS = [
  { title: 'Morning task check', cron: '30 8 * * Mon-Fri', icon: 'check', prompt: 'Look at my open tasks in memory. If any are due today or overdue, remind me which and why. Otherwise say nothing.' },
  { title: 'Evening look-ahead', cron: '0 19 * * Sun-Thu', icon: 'moon', prompt: 'Check my memory for anything happening tomorrow (appointments, deadlines, people to contact). If there is something, give me a short heads-up.' },
  { title: 'Watch a web page', cron: '0 */3 * * *', icon: 'globe', prompt: 'Tell me if the page reports a problem, or what changed if it matters.', watch: 'https://example.com/status' },
  { title: 'A second look', cron: 'mail:subject:confirm|booking|reservation|itinerary|quote|quotation|invoice|bevestig|boeking|reservering|offerte|factuur', icon: 'search', hint: 'Each quote or invoice',
    prompt: 'This email may be a confirmation, quote, invoice or booking. Find what was agreed: the earlier emails with this sender or about this, my calendar around those dates, my memory and our chats. Compare the key details (dates, times, amounts, names, quantities, addresses), and look for duplicate lines. Only if something differs, tell me in one line what it says and what was agreed, e.g. "Hotel confirmation says 12–14 Nov; your calendar says 13–15." If it all matches, or there is nothing to compare it with, say nothing.' },
]

// ---- schedule picker: plain choices in, cron out (anything else stays editable as "Custom") ----
type WhenMode = 'once' | 'calendar' | 'daily' | 'weekdays' | 'weekends' | 'days' | 'weekly' | 'hours' | 'custom' | 'mail' | 'slack' | 'webhook' | 'github'

/** Event triggers written as `<prefix>:<rule>` where a cron goes. */
const RULED = { mail: 'mail:', slack: 'slack:', github: 'github:' } as const

type When = { mode: WhenMode; time: string; day: string; days: string[]; hours: number; dateTime: string; lead: string; calendar: string; cron: string; rule: string }

const clockModes = ['daily', 'weekdays', 'weekends', 'weekly', 'days']

function toWhen(cron: string): When {
  const base: When = { mode: 'custom', time: '08:00', day: 'Mon', days: [], hours: 3, dateTime: '', lead: '60', calendar: 'meetings', cron, rule: '' }
  const cal = cron.trim().match(/^calendar:(\d+)(?::(meetings|outside))?$/)
  if (cal) return { ...base, mode: 'calendar', lead: cal[1], calendar: cal[2] ?? '' }
  if (cron.trim() === 'webhook') return { ...base, mode: 'webhook' }
  for (const [mode, p] of Object.entries(RULED) as [keyof typeof RULED, string][]) if (cron.trim().startsWith(p)) return { ...base, mode, rule: cron.trim().slice(p.length).trim() }
  const clock = clockSchedule(cron)
  if (clock) return { ...base, ...clock, day: clock.days[0] }
  const hours = cron.trim().match(/^0\s+\*\/(\d+)\s+\*\s+\*\s+\*$/)
  if (hours && [1, 2, 3, 4, 6, 8, 12].includes(+hours[1])) return { ...base, mode: 'hours', hours: +hours[1] }
  return base
}

function toCron(w: When): string {
  if (w.mode === 'once') return ''
  if (w.mode === 'calendar') return w.lead ? `calendar:${w.lead}${w.calendar ? ':' + w.calendar : ''}` : ''
  if (clockModes.includes(w.mode)) {
    if (!w.time || (w.mode === 'days' && !w.days.length)) return ''
    const dow = w.mode === 'daily' ? '*' : w.mode === 'weekdays' ? 'Mon-Fri' : w.mode === 'weekends' ? 'Sat,Sun'
      : w.mode === 'weekly' ? w.day : w.days.join(',')
    const [h, m] = w.time.split(':').map(Number)
    const next = `${m} ${h} * * ${dow}`
    // Preserve the saved trigger verbatim when only the prompt or delivery changed.
    const original = clockSchedule(w.cron)
    return original?.time === w.time && original.days.join() === clockSchedule(next)?.days.join() ? w.cron : next
  }
  return w.mode === 'hours' ? `0 */${w.hours} * * *` : w.mode === 'mail' || w.mode === 'slack' ? (w.rule.trim() ? `${RULED[w.mode]}${w.rule.trim()}` : '')
    : w.mode === 'github' ? `github:${w.rule.trim()}` : w.mode === 'webhook' ? 'webhook' : w.cron
}

/** Its finishes and failures on your phone: '' as each phone is set, or always, or never. */
type Phone = '' | 'always' | 'never'
type RoutineDraft = { prompt: string; botId: number; quiet: boolean; when: When; delivery: Delivery; watch: string; urgent: string; onlyWhen: string; firstOnly?: boolean; until: string; phone?: Phone }

/** A date input's day as the routine's end (through that day), and back; '' and 0 are none. */
const endOf = (day: string) => day ? Math.floor(new Date(`${day}T23:59:59`).getTime() / 1000) : 0
const dayOf = (ts?: number) => { if (!ts) return ''; const d = new Date(ts * 1000); return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}` }

const firstMatch = (d: RoutineDraft) => !!d.firstOnly && (d.when.mode === 'mail' || d.when.mode === 'slack')
const once = (d: RoutineDraft) => d.when.mode === 'once' || firstMatch(d)
function formValues(d: RoutineDraft) {
  return {
    cron: toCron(d.when), prompt: d.prompt, quiet: d.quiet, delivery: d.delivery,
    watch: d.quiet ? d.watch.trim() : '', urgent: d.urgent, onlyWhen: d.onlyWhen,
    ends: once(d) ? 0 : endOf(d.until), phone: d.phone ?? '',
  }
}

function NextRuns({ cron, ends, first }: { cron: string; ends: number; first?: number }) {
  const [result, setResult] = useState<{ times: number[]; error?: string } | null>(null)
  useEffect(() => {
    let live = true
    const timer = setTimeout(() => {
      invoke<number[]>('routine_preview', { cron, ends, first }).then(
        times => { if (live) setResult({ times }) },
        e => { if (live) setResult({ times: [], error: String(e) }) },
      )
    }, 200)
    return () => { live = false; clearTimeout(timer) }
  }, [cron, ends, first])
  return <div className="next-runs" role="status">
    {!result ? 'Checking schedule…' : result.error ? <span className="error">{result.error}</span>
      : result.times.length ? <><b>Upcoming in your time zone</b>
        {result.times.map(t => <time key={t} dateTime={new Date(t * 1000).toISOString()}>{fullTime(t)}</time>)}</>
      : 'Runs when a matching event arrives.'}
  </div>
}

const DELIVERY_SAYS: Record<Delivery, string> = {
  now: 'messages you right away',
  digest: 'adds it to your daily digest',
  card: 'rewrites a card pinned at the top of the chat',
  log: 'only logs it in Activity',
}

const clip = (t: string, n = 90) => { const s = t.trim().replace(/\s+/g, ' '); return s.length > n ? s.slice(0, n - 1) + '…' : s }
const hostOf = (watch: string) => { if (watch === 'mail') return 'new mail'; try { return new URL(watch).host } catch { return watch } }

/** Why the routine can't be saved yet, in a few words; '' when it can. */
function missing(d: RoutineDraft, cron: string, valid: boolean): string {
  if (!d.prompt.trim()) return 'Say what it should do.'
  if (valid) return ''
  const w = d.when
  return w.mode === 'once' ? (w.dateTime ? 'Choose a future time before 2100.' : 'Choose when it runs.')
    : w.mode === 'calendar' ? 'Say how many minutes before.'
    : w.mode === 'mail' ? 'Say which email to wait for.'
    : w.mode === 'slack' ? 'Say which Slack message to wait for.'
    : w.mode === 'days' && !w.days.length ? 'Choose at least one day.'
    : w.mode === 'custom' && !cron.trim() ? 'Enter a schedule.' : 'Finish the schedule.'
}

/** The routine as it stands, in plain words: only what saving it would really do. */
function Summary({ draft, cron, bot, at, problem }: { draft: RoutineDraft; cron: string; bot?: string; at: number | null; problem: string }) {
  const w = draft.when
  const timing = w.mode === 'once' ? (at && !Number.isNaN(at) ? `Once, ${fullTime(at / 1000)}` : 'Once, at a time you choose')
    : !cron.trim() ? (w.mode === 'mail' ? 'When a matching email arrives' : w.mode === 'slack' ? 'On a matching Slack message' : 'On a schedule you haven’t finished')
    : schedule(cron)
  const first = firstMatch(draft)
  const lines: ReactNode[] = [
    <><b>{timing}</b>{first && ', for the first match only'}{bot && <>, {bot}</>} {draft.prompt.trim()
      ? <>will {draft.prompt.trim().startsWith('/') ? 'run the skill' : 'do'} <q>{clip(draft.prompt)}</q>{/[.!?…]$/.test(clip(draft.prompt)) ? '' : '.'}</> : 'will do what you describe above.'}</>,
    draft.quiet
      ? <>It’s a quiet check: read-only and silent unless something needs your attention; then it {DELIVERY_SAYS[draft.delivery]}.</>
      : <>When it runs, it {DELIVERY_SAYS[draft.delivery]}.</>,
  ]
  if (draft.quiet && draft.watch.trim()) lines.push(<>It looks at {hostOf(draft.watch.trim())} first, and the AI runs only when that changed.</>)
  if (draft.onlyWhen.trim()) lines.push(<>It stays silent unless {clip(draft.onlyWhen, 120)}.</>)
  if (draft.urgent.trim() && (draft.delivery === 'digest' || draft.delivery === 'log')) lines.push(<>It comes through right away if {clip(draft.urgent, 120)}.</>)
  else if (draft.urgent.trim()) lines.push(<>During quiet hours, it still comes through if {clip(draft.urgent, 120)}.</>)
  if (once(draft)) lines.push(<>Then it’s gone.</>)
  else if (draft.until) lines.push(<>Its last run is on or before {untilText(endOf(draft.until))}; then it’s gone.</>)
  return (
    <section className="rf-summary" aria-label="Summary">
      <h3>In short</h3>
      {lines.map((l, i) => <p key={i}>{l}</p>)}
      {problem && <p className="rf-missing">{problem}</p>}
    </section>
  )
}

function RoutineForm({ chatId, chatName, draft, setDraft, bots, onCancel, onSave, inline, skills = [], banner }: {
  chatId: number; chatName?: string; draft: RoutineDraft; setDraft: (d: RoutineDraft) => void; bots: Bot[]; onCancel: () => void; onSave: () => Promise<unknown>; inline?: Routine; skills?: Skill[]
  /** Where this draft came from (a suggestion, a workflow) and what it changes, above the form. */
  banner?: ReactNode
}) {
  const runnable = skills.filter(k => k.status === 'active' && (k.bot_id === draft.botId || k.bot_id === 0))
  const w = draft.when
  const cron = toCron(w)
  const when = (patch: Partial<When>) => setDraft({ ...draft, when: { ...w, ...patch } })
  const readable = schedule(cron)
  const [checking, setChecking] = useState(false)
  const [saving, setSaving] = useState(false)
  const [error, setError] = useState('')
  const [now, setNow] = useState(() => Date.now())
  useEffect(() => {
    const timer = setInterval(() => setNow(Date.now()), 30000)
    return () => clearInterval(timer)
  }, [])
  const at = w.mode === 'once' ? new Date(w.dateTime).getTime() : null
  const valid = at === null ? !!cron.trim() : at > now && at < IDLE * 1000
  const preview = cron.trim() && (clockModes.includes(w.mode) || w.mode === 'hours' || w.mode === 'custom')
  const first = inline && inline.cron === cron.trim() && !inline.retries && inline.next_fire < IDLE ? inline.next_fire : undefined
  const problem = missing(draft, cron, valid)
  const save = async () => {
    if (saving || !valid || !draft.prompt.trim()) return
    setSaving(true)
    setError('')
    try { await onSave() } catch (e) { setError(String(e)) } finally { setSaving(false) }
  }
  // The less-used options start open when the routine already uses one (a quiet check, a condition, an end date).
  const [advanced, setAdvanced] = useState(() => draft.quiet || !!draft.onlyWhen || !!draft.urgent || !!draft.until)
  const set = [
    draft.quiet && (draft.watch.trim() ? `Quiet, watching ${hostOf(draft.watch.trim())}` : 'Quiet'),
    draft.onlyWhen.trim() && 'Only when…',
    draft.urgent.trim() && 'Urgent if…',
    !once(draft) && draft.until && `Until ${untilText(endOf(draft.until))}`,
  ].filter(Boolean) as string[]
  // The data a page loaded while you were in control of the bots' computer: a check can watch that instead.
  const [found, setFound] = useState<{ page: string; bot?: number; offers: { url: string; holds: string }[] }>({ page: '', offers: [] })
  const page = draft.quiet && /^https?:\/\//.test(draft.watch.trim()) ? draft.watch.trim() : ''
  const offers = page && found.page === page && found.bot === draft.botId ? found.offers : []
  useEffect(() => {
    if (!page) return
    let live = true
    invoke<{ url: string; holds: string }[]>('watch_offer', { botId: draft.botId, url: page }).then(o => { if (live) setFound({ page, bot: draft.botId, offers: o }) }, () => {})
    return () => { live = false }
  }, [page, draft.botId])
  const id = useId()
  const deliveryHint = draft.delivery === 'now' ? 'A message (and a notification) as soon as it runs.' : draft.delivery === 'digest' ? 'Collected into one message a day, at the time set in Settings.' : draft.delivery === 'card' ? 'Nothing is sent: it rewrites a card pinned at the top of the chat (a list, bills due). Tick items there yourself.' : 'Nothing is sent; see what it found in Activity.'
  return (
    <form className={(inline ? 'routine-inline' : 'editor-card') + ' editor routine-form rf'} aria-label={inline ? 'Edit routine' : 'New routine'} data-routine={inline?.id} tabIndex={inline ? -1 : undefined} onSubmit={e => { e.preventDefault(); void save() }}
      data-testid={inline ? 'routine-edit-form' : 'routine-form'}>
      {banner}
      <fieldset className="rf-step">
        <legend><span className="rf-num" aria-hidden="true">1</span>What should it do?</legend>
        <textarea className={'textarea' + (draft.prompt.length > 400 ? ' rf-long' : '')} autoFocus={!banner} aria-label="What should it do?" aria-describedby={`${id}-what`} value={draft.prompt} placeholder="e.g. Send me the top 3 tech headlines, one line each, with links."
          onChange={e => setDraft({ ...draft, prompt: e.target.value })} />
        <span className="hint" id={`${id}-what`}>Write it as you’d ask the bot in a chat.</span>
        {(runnable.length > 0 || (bots.length > 1 && !inline)) && <div className="rf-pair">
          {runnable.length > 0 && (
            <label className="field-label"><span>Or run one of its skills</span>
              <select className="select" value={runnable.find(k => draft.prompt.trim() === `/${skillSlug(k.name)}`)?.id ?? ''}
                onChange={e => { const k = runnable.find(x => x.id === Number(e.target.value)); if (k) setDraft({ ...draft, prompt: `/${skillSlug(k.name)}` }) }}>
                <option value="">Choose a skill…</option>{runnable.map(k => <option key={k.id} value={k.id}>{k.name}</option>)}
              </select></label>
          )}
          {bots.length > 1 && !inline && (
            <label className="field-label"><span>Which bot</span>
              <select className="select" aria-label="Bot" value={draft.botId} onChange={e => setDraft({ ...draft, botId: Number(e.target.value) })}>
                {bots.map(b => <option key={b.id} value={b.id}>{b.name}</option>)}
              </select></label>
          )}
        </div>}
      </fieldset>

      <fieldset className="rf-step">
        <legend><span className="rf-num" aria-hidden="true">2</span>When should it run?</legend>
        <div className="er when-row">
          <select className="select" aria-label="When" value={w.mode} onChange={e => {
            const mode = e.target.value as WhenMode
            if (mode === 'days') {
              const clock = clockSchedule(cron)
              when({ mode, time: clock?.time ?? w.time, days: clock && clock.mode !== 'daily' ? clock.days : [] })
            } else when(mode === 'custom' ? { mode, cron } : { mode })
          }}>
            <optgroup label="On a schedule">
              {!inline && <option value="once">Once</option>}
              <option value="daily">Every day</option><option value="weekdays">Weekdays</option>
              <option value="weekends">Weekends</option><option value="days">Choose days</option>
              <option value="weekly">Weekly</option><option value="hours">Every few hours</option>
              <option value="custom">Custom</option>
            </optgroup>
            <optgroup label="When something happens">
              <option value="calendar">Calendar event</option><option value="mail">When email arrives</option>
              <option value="slack">On a Slack message</option><option value="webhook">When called</option>
              <option value="github">On GitHub</option>
            </optgroup>
          </select>
          {w.mode === 'once' && <input className="input" type="datetime-local" aria-label="Run once at" required value={w.dateTime}
            aria-invalid={!!w.dateTime && !valid} aria-describedby={`${id}-when`} onChange={e => when({ dateTime: e.target.value })} />}
          {w.mode === 'calendar' && <>
            <label className="er when-row">
              <input className="input" type="number" aria-label="Minutes before" min={0} max={2880} required value={w.lead} onChange={e => when({ lead: e.target.value })} />
              minutes before
            </label>
            <select className="select" aria-label="Which events" value={w.calendar} onChange={e => when({ calendar: e.target.value })}>
              <option value="">All timed events</option><option value="meetings">Meetings with others</option><option value="outside">External meetings</option>
            </select>
          </>}
          {w.mode === 'weekly' && (
            <select className="select" aria-label="Day" value={w.day} onChange={e => when({ day: e.target.value })}>
              {WEEK.map(d => <option key={d} value={d}>{fullDay(d)}</option>)}
            </select>
          )}
          {clockModes.includes(w.mode) && <input className="input" type="time" aria-label="Time" value={w.time} required onChange={e => when({ time: e.target.value })} />}
          {w.mode === 'hours' && (
            <select className="select" aria-label="Every how many hours" value={w.hours} onChange={e => when({ hours: Number(e.target.value) })}>
              {[1, 2, 3, 4, 6, 8, 12].map(n => <option key={n} value={n}>Every {n === 1 ? 'hour' : `${n} hours`}</option>)}
            </select>
          )}
          {w.mode === 'custom' && <input className="input mono" aria-label="Cron schedule" aria-describedby={`${id}-when`} value={w.cron} placeholder="30 8 * * Mon-Fri" onChange={e => when({ cron: e.target.value })} />}
          {w.mode === 'mail' && <input className="input mono" aria-label="Which email" aria-describedby={`${id}-when`} value={w.rule} placeholder='from:acme.com subject:invoice' onChange={e => when({ rule: e.target.value })} />}
          {w.mode === 'slack' && <input className="input mono" aria-label="Which Slack message" aria-describedby={`${id}-when`} value={w.rule} placeholder='#deploys from:@sam failed' onChange={e => when({ rule: e.target.value })} />}
          {w.mode === 'github' && <input className="input mono" aria-label="Which GitHub events" aria-describedby={`${id}-when`} value={w.rule} placeholder='issues.opened repo:acme/app' onChange={e => when({ rule: e.target.value })} />}
        </div>
        {w.mode === 'days' && <div className="rf-days" role="group" aria-label="Days of the week">
          {WEEK.map(day => <button key={day} type="button" className="btn" aria-label={fullDay(day)} aria-pressed={w.days.includes(day)}
            onClick={() => when({ days: WEEK.filter(d => d === day ? !w.days.includes(d) : w.days.includes(d)) })}>{day}</button>)}
        </div>}
        <div id={`${id}-when`} className="rf-hints">
          {preview && (!inDesktop || remoteServer()) && <span className="hint">The schedule uses the server’s clock. Upcoming runs below use your device’s time zone.</span>}
          {w.mode === 'once' && <span className={w.dateTime && !valid ? 'error' : 'hint'}>{w.dateTime && !valid
            ? 'Choose a future time before 2100.' : 'Uses your local time. After it runs successfully, it leaves this list.'}</span>}
          {w.mode === 'calendar' && <span className="hint">Uses the calendar in Settings or the iCal link in Meetings. External meetings include someone from another email domain. Private chats only.</span>}
          {w.mode === 'mail' && <span className="hint"><code>from:</code> an address or domain, <code>subject:</code> a word or "a phrase", and any other words the email must contain. Mimir checks new mail every 2 minutes; mail that doesn’t match costs nothing.</span>}
          {w.mode === 'slack' && <span className="hint">The <code>#channel</code> (a channel the bot is in), <code>from:@person</code>, and any words the message must contain. Mimir watches it itself; messages that don’t match cost nothing.</span>}
          {w.mode === 'github' && <span className="hint">Events like <code>issues.opened</code>, <code>pull_request</code> or <code>push</code> (several with commas; none for any), and <code>repo:owner/name</code>. Point a GitHub webhook at the address shown after saving; other events are taken without a run.</span>}
          {w.mode === 'webhook' && <span className="hint">Runs each time its address on your Mimir server is called, with what was sent. After saving, the routine shows the address and its secret.</span>}
          {w.mode === 'custom' && <span className="hint">{readable !== cron ? readable : 'Enter minute, hour, day of month, month and weekday.'} Use day names like Mon,Wed,Fri. Numbers run from 1 (Sunday) to 7 (Saturday).</span>}
        </div>
        {(w.mode === 'mail' || w.mode === 'slack') && draft.firstOnly !== undefined && (
          <div className="quiet-row">
            <Switch label="Only the first one" checked={draft.firstOnly} onChange={firstOnly => setDraft({ ...draft, firstOnly })} />
            <div><b>Only the first one</b><span>Runs for the first match, then it’s gone (“tell me when it arrives”).</span></div>
          </div>
        )}
        {preview && <NextRuns first={first} key={cron + ':' + first + ':' + draft.until + ':' + Math.floor(now / 60000)} cron={cron} ends={endOf(draft.until)} />}
      </fieldset>

      <fieldset className="rf-step">
        <legend><span className="rf-num" aria-hidden="true">3</span>How should you hear about it?</legend>
        <select className="select rf-fit" aria-label="Send it" aria-describedby={`${id}-send`} value={draft.delivery} onChange={e => setDraft({ ...draft, delivery: e.target.value as Delivery })}>
          <option value="now">Right away</option><option value="digest">In my daily digest</option>
          <option value="card">Update a card</option><option value="log">Just log it</option>
        </select>
        <span className="hint" id={`${id}-send`}>{deliveryHint}</span>
        {/* Phone notifications come from a Mimir server: not the desktop app on its own. */}
        {(!inDesktop || remoteServer()) && <label className="field-label"><span>On your phone</span>
          <select className="select rf-fit" aria-describedby={`${id}-phone`} value={draft.phone ?? ''} onChange={e => setDraft({ ...draft, phone: e.target.value as Phone })}>
            <option value="">Like my phone settings</option><option value="always">Always tell me</option><option value="never">Never</option>
          </select>
          <span className="hint" id={`${id}-phone`}>When it has something to tell you, or starts failing. What it asks you to approve follows each phone’s Approvals switch.</span>
        </label>}
      </fieldset>

      <details className="rf-advanced" open={advanced} onToggle={e => setAdvanced(e.currentTarget.open)}>
        <summary>
          <Icon name="chevron" size={14} />
          <span className="rf-adv-title">Advanced options</span>
          <span className="rf-adv-set">{set.length ? set.join(' · ') : 'Quiet checks, conditions, an end date'}</span>
        </summary>
        <div className="rf-adv-body">
          <div className="quiet-row">
            <Switch label="Quiet" checked={draft.quiet} onChange={quiet => setDraft({ ...draft, quiet })} />
            <div><b>Quiet</b><span>Read-only, and it only messages you when something needs your attention.</span></div>
          </div>
          {draft.quiet && (
            <label className="field-label rf-indent"><span>Watch (optional)</span>
              <input className="input" value={draft.watch} placeholder="https://… or mail" onChange={e => setDraft({ ...draft, watch: e.target.value })} />
              <span className="hint">A page, a feed, or <code>mail</code> for new unread email (only in your own private chat). Mimir looks first and only runs the AI when it changed, so checking often costs almost nothing.</span>
              {offers.filter(o => o.url !== draft.watch.trim()).map(o => (
                <span key={o.url} className="hint">
                  Watch this instead: <code>GET {o.url}</code>{o.holds && <> (it holds “{o.holds}”)</>}. The page loaded it on the bots’ computer; watching it needs no browser, and it’s sent with the bot’s own login there.{' '}
                  <button type="button" className="linkish" onClick={() => setDraft({ ...draft, watch: o.url })}>Use it</button>
                </span>
              ))}
            </label>
          )}
          <label className="field-label"><span>Only tell me when (optional)</span>
            <input className="input" value={draft.onlyWhen} maxLength={200} placeholder="e.g. the price drops below $80" onChange={e => setDraft({ ...draft, onlyWhen: e.target.value })} />
            <span className="hint">The bot still runs. It stays silent unless this condition is met.</span>
          </label>
          {inline && <RulePreview routine={inline} rule={draft.onlyWhen} />}
          <label className="field-label"><span>Come through right away if (optional)</span>
            <input className="input" value={draft.urgent} maxLength={200} placeholder="e.g. my flight is delayed or cancelled" onChange={e => setDraft({ ...draft, urgent: e.target.value })} />
            <span className="hint">When it would otherwise wait (in the digest, log only, or quiet hours). The message says it came through because of this. At most 3 a day, all bots together.</span>
          </label>
          {once(draft) ? <p className="hint">A one-off has no end date: it’s gone after it runs.</p>
            : <label className="field-label"><span>Until (optional)</span>
              <input className="input rf-date" type="date" value={draft.until} min={dayOf(now / 1000)} onChange={e => setDraft({ ...draft, until: e.target.value })} />
              <span className="hint">Its last run is the last one on or before that day; then it’s gone.</span>
            </label>}
        </div>
      </details>

      {checking ? <RoutineAccess chatId={chatId} chatName={chatName} routineId={inline?.id} onClose={() => setChecking(false)}
        draft={{ bot_id: draft.botId, quiet: draft.quiet, cron, at: at === null ? null : Math.floor(at / 1000),
          watch: draft.quiet ? draft.watch.trim() : '', delivery: draft.delivery, urgent: !!draft.urgent.trim() }} />
        : <button type="button" className="btn rf-fit" disabled={!valid} onClick={() => setChecking(true)}><Icon name="shield" size={15} />Check access</button>}

      <Summary draft={draft} cron={cron} at={at} problem={problem} bot={bots.length > 1 ? bots.find(b => b.id === draft.botId)?.name : undefined} />

      {error && <div role="alert" className="error">{error}</div>}
      <div className="er rf-actions">
        <button type="button" className="btn btn-ghost" disabled={saving} onClick={onCancel}>Cancel</button>
        <button className="btn btn-primary" disabled={saving || !draft.prompt.trim() || !valid} aria-describedby={problem ? `${id}-why` : undefined} data-testid="routine-save">{saving ? 'Saving…' : inline ? 'Save' : 'Add routine'}</button>
        {problem && <span id={`${id}-why`} className="rf-sr">{problem}</span>}
      </div>
    </form>
  )
}

/** A webhook routine's address and secret, shown when asked for (the secret is made then). */
function WebhookAddress({ chatId, id }: { chatId: number; id: number }) {
  const [hook, setHook] = useState<{ path: string; secret: string } | string | null>(null)
  if (!hook) return <button type="button" className="linkish" onClick={() => invoke<{ path: string; secret: string }>('webhook', { chatId, id }).then(setHook, e => setHook(String(e)))}>Show its address and secret</button>
  if (typeof hook === 'string') return <p className="error">{hook}</p>
  const base = (inDesktop ? remoteServer()?.url ?? '' : location.origin).replace(/\/$/, '')
  return (
    <div className="hint selectable">
      <div>POST <code>{base}{hook.path}</code></div>
      <div>Secret: <code>{hook.secret}</code>, sent as <code>Authorization: Bearer …</code>, or as an HMAC-SHA256 of the body in <code>X-Hub-Signature-256: sha256=…</code> (GitHub’s webhook secret works as is). What’s sent is treated as outside content.</div>
    </div>
  )
}

/** A saved routine as an editor draft. */
const draftOf = (r: Routine): RoutineDraft => ({ prompt: r.prompt, quiet: r.quiet, botId: r.bot_id, when: toWhen(r.cron), delivery: r.delivery ?? 'now', watch: r.watch ?? '', urgent: r.urgent ?? '', onlyWhen: r.only_when ?? '', until: dayOf(r.ends), phone: (r.phone ?? '') as Phone })

/** A suggestion's change on top of a routine's draft (nothing is saved here). */
function patched(r: Routine, p: RoutinePatch): RoutineDraft {
  const d = draftOf(r)
  return {
    ...d, ...(p.cron !== undefined && { when: toWhen(p.cron) }), ...(p.delivery && { delivery: p.delivery }),
    ...(p.quiet !== undefined && { quiet: p.quiet }), ...(p.watch !== undefined && { watch: p.watch, quiet: true }), ...(p.only_when !== undefined && { onlyWhen: p.only_when }),
  }
}

/** A banner over a draft: it takes focus when it appears, so a screen reader hears where the draft came from first. */
function DraftBanner({ kicker, title, children, testId, onBack, back }: { kicker: string; title: string; children: ReactNode; testId: string; onBack?: () => void; back?: string }) {
  const ref = useRef<HTMLDivElement>(null)
  useEffect(() => { ref.current?.focus({ preventScroll: false }) }, [])
  return (
    <div className="rf-banner" role="note" tabIndex={-1} ref={ref} data-testid={testId} aria-label={`${kicker}: ${title}`}>
      <p className="rf-banner-kicker">{kicker}</p>
      <b className="rf-banner-title">{title}</b>
      {children}
      {onBack && <button type="button" className="linkish" onClick={onBack}>{back}</button>}
    </div>
  )
}

/** `initialRoutine`: a routine to bring into view once the list loads (from Today, say): scrolled to, lit and focused. */
export function RoutinesView({ chatId, bots, initialRoutine, openSettings }: { openSettings: (query: string) => void; chatId: number; bots: Bot[]; initialRoutine?: number }) {
  const rows = useLoad(() => invoke<Routine[]>('routines', { chatId }), [chatId])
  const changeTime = useScheduleChange(rows.reload)
  const stats = useLoad(() => invoke<RoutineStats[]>('routine_stats', { chatId }), [chatId], 30000)
  const costs = useLoad(() => invoke<Record<string, Projection>>('routine_costs', { chatId }), [chatId], 60000)
  const botOf = useContext(Bots)
  const pausedOf = useContext(Paused)
  const [err, setErr] = useState<string | null>(null)
  const [draft, setDraft] = useState<RoutineDraft | null>(null)
  const [editing, setEditing] = useState<{ id: number; revision: string; draft: RoutineDraft; advice?: Advice } | null>(null)
  // A workflow being set up (step 1), and the workflow a new draft came from (step 2, in the routine editor).
  const [setup, setSetup] = useState<{ workflow: Workflow; values?: Record<string, string> } | null>(null)
  const [origin, setOrigin] = useState<{ workflow: Workflow; values: Record<string, string> } | null>(null)
  // A routine just added from a workflow: offered for a rehearsal before its first real run.
  const [added, setAdded] = useState<{ id: number; title: string; after?: string } | null>(null)
  const [pausing, setPausing] = useState<number | null>(null)
  const runs = useLoad(() => invoke<Run[]>('runs', { chatId }), [chatId], 60000)
  const chats = useLoad(() => invoke<Chat[]>('chats'), [], 60000)
  // Email and calendar triggers (and workflows that read them) are only for your own private chat, never a guest's or a group.
  const here = chats.data?.find(c => c.chat_id === chatId)
  const ownChat: boolean | null = chatId === LOCAL ? true : !chats.data ? null : !!here && !!here.private && !here.guest && !here.family
  const [runningId, setRunningId] = useState<number | null>(null)
  const [rehearsal, setRehearsal] = useState<{ id: number; r: Rehearsed | null } | null>(null)
  // A routine's less-used actions (rehearse, edit, delete), behind its ⋯ button.
  const [more, setMore] = useState<{ x: number; y: number; id: number } | null>(null)
  const [access, setAccess] = useState<number | null>(null)
  const rehearse = (id: number) => { setAccess(null); setRehearsal({ id, r: null }); invoke<Rehearsed>('rehearse', { chatId, routineId: id }).then(r => setRehearsal({ id, r }), e => { setRehearsal(null); setErr(String(e)) }) }
  const skillRows = useLoad(() => invoke<Skill[]>('skills', { chatId }), [chatId])
  const list = rows.data ?? []
  const advice = useMemo(() => rows.data && stats.data ? adviseRoutines(rows.data, stats.data, runs.data ?? []) : [], [rows.data, stats.data, runs.data])
  // Bring the asked-for routine into view once, when the list has loaded; say so if it's gone.
  const listRef = useRef<HTMLDivElement>(null)
  const shown = useRef<number | undefined>(undefined)
  const [lit, setLit] = useState<number | null>(null)
  const [goneFor, setGoneFor] = useState<number | undefined>()
  const gone = initialRoutine !== undefined && goneFor === initialRoutine
  const loaded = !!rows.data
  useEffect(() => {
    const id = initialRoutine
    if (id === undefined || !loaded || shown.current === id) return
    shown.current = id
    // After this render has put the rows on screen.
    let done = false
    const frame = requestAnimationFrame(() => {
      done = true
      const el = listRef.current?.querySelector<HTMLElement>(`[data-routine="${id}"]`)
      if (!el) { setGoneFor(id); return }
      el.scrollIntoView({ block: 'center', behavior: matchMedia('(prefers-reduced-motion: reduce)').matches ? 'auto' : 'smooth' })
      el.focus({ preventScroll: true })
      setLit(id)
    })
    return () => { if (!done) { cancelAnimationFrame(frame); shown.current = undefined } }
  }, [initialRoutine, loaded])
  useEffect(() => {
    if (lit === null) return
    const t = setTimeout(() => setLit(null), 4000)
    return () => clearTimeout(t)
  }, [lit])
  const update = async (r: Routine, patch: Partial<ReturnType<typeof formValues>> & { paused?: boolean }) => {
    const changed = await invoke<boolean>('save_routine', {
      chatId, id: r.id, expectedRevision: r.revision, cron: r.cron, prompt: r.prompt, quiet: r.quiet, paused: r.paused, ...patch,
      ends: patch.ends === endOf(dayOf(r.ends)) ? null : patch.ends,
    }).catch(e => { rows.reload(); throw e })
    if (!changed) throw new Error('This routine is no longer available.')
    setErr(null)
    setEditing(null)
    rows.reload()
  }
  const start = (cron: string, prompt: string, quiet: boolean, w = '') => {
    setErr(null)
    setOrigin(null)
    setSetup(null)
    setDraft({ prompt, quiet, botId: bots[0]?.id ?? 1, when: toWhen(cron), delivery: 'now', watch: w, urgent: '', onlyWhen: '', firstOnly: false, until: '' })
  }
  /** Step 1 done: the workflow becomes an ordinary draft in the editor, to change, preview and add. Nothing is saved yet. */
  const fromWorkflow = (workflow: Workflow, d: WorkflowDraft, values: Record<string, string>) => {
    setErr(null)
    setSetup(null)
    setOrigin({ workflow, values })
    setDraft({ prompt: d.prompt, quiet: d.quiet, botId: draft?.botId ?? bots[0]?.id ?? 1, when: toWhen(d.cron), delivery: d.delivery, watch: d.watch, urgent: d.urgent, onlyWhen: d.onlyWhen, firstOnly: d.firstOnly ?? false, until: d.until })
  }
  const add = async () => {
    if (!draft) return
    const saved = await invoke<Routine | null>('save_routine', {
      chatId, botId: draft.botId, ...formValues(draft), firstOnly: firstMatch(draft),
      at: draft.when.mode === 'once' ? Math.floor(new Date(draft.when.dateTime).getTime() / 1000) : null,
    })
    if (origin && saved?.id) { setAdded({ id: saved.id, title: origin.workflow.title, after: origin.workflow.after }); setLit(saved.id) }
    setDraft(null)
    setOrigin(null)
    setErr(null)
    rows.reload()
  }
  /** A suggestion to pause: asked first; the routine stays and can be turned back on. */
  const pauseFor = (a: Advice) => {
    const r = list.find(x => x.id === a.routineId)
    if (!r) return
    void ask(`Pause “${clip(r.prompt, 60)}”? It stays in the list, and you can turn it back on any time.`, 'Pause it').then(ok => {
      if (!ok) return
      setPausing(r.id)
      update(r, { paused: true }).catch(e => setErr(String(e))).finally(() => { setPausing(null); stats.reload() })
    })
  }
  /** A suggestion to change: the routine's editor opens with the change filled in; only Save saves it. */
  const review = (a: Advice) => {
    const r = list.find(x => x.id === a.routineId)
    if (!r || a.accept.kind !== 'edit') return
    setErr(null)
    setAccess(null)
    setEditing({ id: r.id, revision: r.revision, draft: patched(r, a.accept.patch), advice: a })
  }
  return (
    <>
      <div className="page-head"><div><h1 className="display">Routines</h1>
        <p className="lead">What your bots do on a schedule, and what they keep an eye on for you.</p></div>
        {!draft && !setup && <button className="btn btn-primary head-action" onClick={() => start('0 8 * * *', '', false)}><Icon name="plus" size={14} />New routine</button>}</div>
      {err && <p className="error" role="alert">{err}</p>}
      {added && (
        <div className="rf-added" role="status" data-testid="workflow-added">
          <Icon name="check" size={15} />
          <div>
            <b>{added.title} is added.</b>{' '}
            <span>Rehearse it to see what it would do on real input: anything it would send or change is only described.{added.after ? ` ${added.after}` : ''}</span>
          </div>
          <div className="rf-added-actions">
            <button type="button" className="btn btn-sm" data-testid="workflow-added-rehearse" disabled={rehearsal?.id === added.id && !rehearsal.r}
              onClick={() => { const id = added.id; setAdded(null); setLit(id); setAccess(id) }}><Icon name="shield" size={13} />Check access</button>
            <button type="button" className="btn btn-sm btn-ghost" onClick={() => setAdded(null)}>Dismiss</button>
          </div>
        </div>
      )}
      {!draft && !setup && <RoutineAdvice key={chatId} chatId={chatId} items={advice} routines={list} busy={pausing}
        onReview={review} onPause={pauseFor} onRehearse={id => { setLit(id); setAccess(id); listRef.current?.querySelector<HTMLElement>(`[data-routine="${id}"]`)?.scrollIntoView({ block: 'nearest' }) }} />}
      {gone && <p className="hint rf-gone" role="status">That routine isn’t here any more: it may have finished or been deleted.{' '}
        <button type="button" className="linkish" onClick={() => setGoneFor(undefined)}>Dismiss</button></p>}
      {setup && <WorkflowSetup key={setup.workflow.id} workflow={setup.workflow} values={setup.values} ownChat={ownChat} onCancel={() => setSetup(null)}
        onContinue={(d, values) => fromWorkflow(setup.workflow, d, values)} />}
      {draft && <RoutineForm chatId={chatId} chatName={here?.title} skills={skillRows.data ?? []} draft={draft} setDraft={setDraft} bots={bots} onCancel={() => { setDraft(null); setOrigin(null) }} onSave={add}
        banner={origin && <DraftBanner kicker="Guided workflow · step 2 of 2" title={`Review “${origin.workflow.title}”`} testId="workflow-draft"
          onBack={() => { setSetup({ workflow: origin.workflow, values: origin.values }); setOrigin(null); setDraft(null) }} back="Back to its setup">
          <p>Check the instructions, schedule and delivery before adding this routine. It starts on its next trigger. Turning off Quiet check allows the bot to use its usual action permissions.</p>
        </DraftBanner>} />}
      {list.length === 0 ? !draft && !setup && (
        <Empty icon="clock" title="Nothing scheduled">
          Ask a bot for something recurring — “every weekday at 7:30, send me the top 3 tech headlines” — or to keep an eye on something and only speak up when it matters.
        </Empty>
      ) : (
        <>
          <div className="section-title" style={{ marginTop: 0 }}><h2>Scheduled</h2><span className="count">{list.length}</span></div>
          <div className="group" ref={listRef}>
            {list.map(r => {
              const b = botOf(r.bot_id)
              const held = pausedOf(r.bot_id)
              if (editing?.id === r.id) return (
                <RoutineForm chatId={chatId} chatName={here?.title} key={r.id} inline={r} skills={skillRows.data ?? []} draft={editing.draft} setDraft={d => setEditing({ ...editing, draft: d })} bots={bots} onCancel={() => setEditing(null)}
                  onSave={() => update({ ...r, revision: editing.revision }, formValues(editing.draft))}
                  banner={editing.advice && <DraftBanner kicker="Suggested change" title={editing.advice.title} testId="advice-draft">
                    <ul className="rf-banner-change">{editing.advice.change.map(c => <li key={c.field}><b>{c.field}:</b> {c.from} → {c.to}</li>)}</ul>
                    <p>Filled in below. Check it, change it if you like, and press Save; Cancel leaves the routine as it was.</p>
                  </DraftBanner>} />
              )
              return (
                <div className={'routine' + (r.paused || held !== undefined || r.goal_held ? ' paused' : '') + (lit === r.id ? ' rf-lit' : '')} key={r.id}
                  data-routine={r.id} tabIndex={-1} aria-current={lit === r.id ? 'true' : undefined}>
                  <span className={'ri' + (r.quiet ? ' quiet' : '')}><Icon name={r.quiet ? 'eye' : 'clock'} /></span>
                  <div>
                    <div className="rp selectable">{r.prompt}</div>
                    <div className="rm"><span className="rt">{when(r)}{r.followup && <span className="badge" title="The bot booked this on its own, to check back. Delete it to cancel.">Follow-up</span>}{r.for_goal && <span className="badge" title="Booked for this chat's goal: it goes when the goal is done or removed">For the goal</span>}{!!r.ends && <span className="badge" title="Its last run is the last one before this; then it’s gone">Until {untilText(r.ends)}</span>}{r.quiet && <span className="badge" title="Read-only; speaks up only when something needs your attention">Quiet</span>}{r.failing ? <span className="badge" title="Mimir paused it after it failed 10 times in a row; Resume in Needs you, or turn it back on here">Paused: kept failing</span> : (r.paused || held !== undefined) ? <span className="badge">Paused</span> : r.goal_held && <span className="badge" title="Its goal is paused or done; it runs again when the goal is resumed">Paused (goal)</span>}{r.delivery === 'digest' && <span className="badge" title="Collected into your daily digest">In digest</span>}{r.delivery === 'log' && <span className="badge" title="Not sent; see Activity">Log only</span>}{r.delivery === 'card' && <span className="badge" title="Updates a card pinned at the top of the chat; nothing is sent">On a card</span>}{r.urgent && <span className="badge" title={`Comes through right away if: ${r.urgent}`}>Urgent if…</span>}{r.quiet && r.watch && <span className="badge" title="Mimir looks first and only runs the AI when this changed">Watching {r.watch === 'mail' ? 'mail' : (() => { try { return new URL(r.watch).host } catch { return r.watch } })()}</span>}</span><span>·</span><Avatar id={b.id} name={b.name} size={18} still /><span>{b.name}</span><span className="rn-dot">·</span><span className="rn">{r.failing ? `Failed ${r.fails ?? 10} times in a row, so it won’t run until you turn it back on` : r.paused ? 'Won’t run until you turn it back on' : held !== undefined ? `${pausedText(held)} with ${b.name}; ${r.once ? 'it runs once then' : 'runs in between are skipped, not caught up'}` : r.goal_held ? 'Waits while its goal is paused' : r.once && !r.cron && r.next_fire >= IDLE ? 'Running, or waits for you in Needs you' : r.next_fire >= IDLE ? `${r.cron === 'webhook' ? 'Waits for a call' : r.cron.startsWith('github:') ? 'Waits for a GitHub event' : r.cron.startsWith('mail:') ? 'Waits for a matching email' : r.cron.startsWith('slack:') ? 'Waits for a matching Slack message' : 'No matching event on the calendar this week'}${r.once ? ', then it’s gone' : ''}` : `${r.once ? 'Runs' : 'Next run'} ${ahead(r.next_fire)}${r.once ? ', then it’s gone' : ''}`}</span></div>
                    {r.only_when && <div className="hint selectable">Only when {r.only_when}</div>}
                    {(r.cron === 'webhook' || r.cron.startsWith('github:')) && <WebhookAddress chatId={chatId} id={r.id} />}
                    <RoutineHealth id={r.id} month={monthText(costs.data?.[r.id])} s={stats.data?.find(x => x.id === r.id)} onReset={() => invoke('reset_watch_noise', { chatId, id: r.id }).then(stats.reload, e => setErr(String(e)))} />
                    {rehearsal?.id === r.id && (rehearsal.r ? <RehearsalResult r={rehearsal.r} onClose={() => setRehearsal(null)} /> : <p className="hint">Rehearsing… it runs for real on what a real run would get (its meeting, the latest matching email, the watched page), but anything it would send or change is only described.</p>)}
                  </div>
                  <div className="routine-actions">
                    {/* A reminder (a one-off at a set time, not a watch) can be a task too, due the day it comes. */}
                    {r.once && !r.quiet && r.next_fire < IDLE && <SaveTask compact className="btn btn-ghost btn-sm icon-btn" chatId={chatId} task={{
                      title: titleOf(r.prompt), notes: r.prompt, due: dueOf(r.next_fire),
                      source: { kind: 'routine', key: String(r.id), label: `Reminder ${fullTime(r.next_fire)}`, chat_id: r.chat_id, bot_id: r.bot_id },
                    }} />}
                    <Switch label={r.paused ? `Resume: ${when(r)}` : `Pause: ${when(r)}`} checked={!r.paused} onChange={on => update(r, { paused: !on }).catch(e => setErr(String(e)))} />
                    <button className="btn btn-sm run-now" disabled={runningId === r.id} title="Run it once now; the result goes to the chat"
                      onClick={() => { setRunningId(r.id); invoke<string>('run_routine', { chatId, id: r.id }).then(() => setErr(null), e => setErr(String(e))).finally(() => { setRunningId(null); rows.reload(); stats.reload() }) }}>
                      <Icon name="play" size={13} />{runningId === r.id ? 'Running…' : 'Run now'}
                    </button>
                    <button className="btn btn-ghost btn-sm icon-btn" title="Check access, rehearse, edit or delete" aria-label="More for this routine" aria-haspopup="menu"
                      onClick={e => { const b = e.currentTarget.getBoundingClientRect(); setMore({ x: b.right - 190, y: b.bottom + 4, id: r.id }) }}><Icon name="more" size={16} /></button>
                  </div>
                  {access === r.id && <RoutineAccess key={JSON.stringify(r)} chatId={chatId} chatName={here?.title} routineId={r.id}
                    openSettings={draft || editing || setup ? undefined : openSettings} onClose={() => setAccess(null)}
                    onRehearse={rehearsal && !rehearsal.r ? undefined : () => rehearse(r.id)} />}
                </div>
              )
            })}
          </div>
        </>
      )}

      {changeTime.dialog}
      {more && (() => { const r = list.find(x => x.id === more.id); const action = r && (r.once || pausedOf(r.bot_id) === undefined) && scheduleAction(r); return r && <Menu at={more} name="Routine" onClose={() => setMore(null)} items={[
                      ['shield', 'Check access', () => { setMore(null); setAccess(r.id) }],
                      ['play', 'Rehearse…', () => { setMore(null); setAccess(r.id) }],
                      ...(action ? [['clock', action + '…', () => {
                        setMore(null)
                        changeTime.open(r, listRef.current?.querySelector(`[data-routine="${r.id}"] .routine-actions [aria-haspopup="menu"]`) ?? null)
                      }] as [string, string, () => void]] : []),
                      ...(r.once ? [] : [['pencil', 'Edit', () => { setMore(null); setAccess(null); setEditing({ id: r.id, revision: r.revision, draft: draftOf(r) }) }] as [string, string, () => void]]),
                      ['trash', 'Delete…', () => { setMore(null); void ask(`Delete “${clip(r.prompt, 80)}” (${when(r)})?`, 'Delete', true).then(ok => { if (ok) void invoke('delete_routine', { chatId, id: r.id, expectedRevision: r.revision }).then(() => setErr(null), e => setErr(String(e))).finally(rows.reload) }) }],
                    ]} /> })()}
      {!draft && !setup && <>
        <div className="section-title"><h2>Add a routine</h2></div>
        <p className="hint" style={{ margin: '-4px 0 12px' }}>Anything a bot should do on a schedule. Quiet ones only message you when something needs your attention.</p>
        <div className="presets four">
          {CHECKINS.map(c => (
            <button key={c.title} className="preset" onClick={() => start(c.cron, c.prompt, true, c.watch)}>
              <Icon name={c.icon} size={18} /><b>{c.title}</b><span>{c.hint ?? schedule(c.cron)}</span>
            </button>
          ))}
        </div>
        <WorkflowGallery ownChat={ownChat} onPick={workflow => { setErr(null); setAdded(null); setSetup({ workflow }) }} />
      </>}
    </>
  )
}
