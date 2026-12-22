// Today: the landing page. What needs you, what's running, what's coming up later today and what finished while you
// were away, each one a step from where it's handled. Everything here comes from the inbox, the statuses and the
// `today` and `briefing` commands: nothing is made up and nothing asks an AI.
import { useEffect, useId, useState, type ReactNode } from 'react'
import { invoke } from '../api'
import type { Task } from '../work'
import { ago, time } from '../format'
import { LoadingRows, StateLabel, type Tone } from '../foundation'
import { INCOGNITO, useLoad } from '../shared'
import { Avatar, Icon } from '../ui'
import type { Bot, Chat, Inbox, Routine, Run, Tab } from '../types'
import { RUN_TITLE } from './activity'
import { failure } from './inbox'
import { RunningNow } from './running'
import { Briefing } from './briefing'
import { Opportunities } from './opportunities'
import './today.css'


/** What the `today` command answers (crates' `today`): later today, finished since `since`, and the chats they're in. */
type TodayData = { upcoming: Routine[]; recent: Run[]; quiet: number; since: number; upcoming_count: number; recent_count: number; chats: Chat[] }

type Props = {
  active: boolean
  openTasks: (id?: number) => void
  inbox: Inbox | null | undefined
  inboxError: string | null
  retryInbox: () => void
  troubled: { id: number; text: string }[]
  bots: Bot[]
  chatName: (chat: Chat) => string
  openBot: (id: number) => void
  openChat: (id: number, tab: Tab, ref?: number) => void
  openInbox: (focus?: string) => void
  talkTo: (id: number) => void
}

// ---------------- your last visit ----------------

const VISIT_KEY = 'mimir.today.visit'
const DAY = 86400, WEEK = 7 * DAY
/** Coming back within this long is the same sitting: "since you were away" keeps meaning the time before it. */
const SITTING = 30 * 60

type Visit = { seen: number; since: number; first: boolean }
const now = () => Math.floor(Date.now() / 1000)
const readVisit = (): { seen: number; since: number } | null => {
  try {
    const v = JSON.parse(localStorage.getItem(VISIT_KEY) ?? 'null')
    return typeof v?.seen === 'number' && typeof v?.since === 'number' ? v : null
  } catch { return null }
}
const writeVisit = (seen: number, since: number) => { try { localStorage.setItem(VISIT_KEY, JSON.stringify({ seen, since })) } catch { /* private mode: a day each time */ } }

/** Where "since you were away" starts: the last time you looked (or the day before, the first time), kept steady for
 *  this sitting, never more than a week back. */
function startVisit(): Visit {
  const t = now(), v = readVisit()
  const raw = v && t - v.seen < SITTING ? v.since : v?.seen ?? t - DAY
  const since = Math.min(t, Math.max(t - WEEK, Math.floor(raw)))
  return { seen: t, since, first: !v }
}

// ---------------- words ----------------

const greeting = (d: Date) => { const h = d.getHours(); return h >= 5 && h < 12 ? 'Good morning' : h >= 12 && h < 18 ? 'Good afternoon' : 'Good evening' }
const DATE = new Intl.DateTimeFormat(undefined, { weekday: 'long', day: 'numeric', month: 'long' })
const plural = (n: number, one: string, many = one + 's') => `${n} ${n === 1 ? one : many}`

/** A reply or prompt as one plain line: no markdown marks, links as their words. */
function plain(text: string | null | undefined, max = 160): string {
  const t = (text ?? '')
    .replace(/```[\s\S]*?```/g, ' ')
    // A heading reads as a lead-in: "Morning brief: Three meetings today…"
    .replace(/^\s{0,3}#{1,6}\s+(.+?)[\s#]*$/gm, (_, h: string) => /[.:!?]$/.test(h) ? h : h + ':')
    .replace(/!?\[([^\]]*)\]\([^)]*\)/g, '$1')
    .replace(/^\s{0,3}(#{1,6}|>|[-*+]|\d+\.)\s+/gm, '')
    .replace(/[*_`~]+/g, '')
    .replace(/\s+/g, ' ').trim()
  return t.length > max ? t.slice(0, max - 1).trimEnd() + '…' : t
}

/** "Since 2 h ago" reads badly: "Since 9:40 AM", "Since yesterday 6:05 PM", "Since Mon 9 Dec". */
function sinceText(ts: number) {
  const a = ago(ts)
  if (a === 'just now') return 'Since a moment ago'
  if (a.endsWith('ago')) return `Since ${time(new Date(ts * 1000))}`
  return `Since ${a.replace(/^(Today|Yesterday) /, (_, d: string) => d === 'Today' ? '' : 'yesterday ')}`
}

/** How soon, under its clock time: "in 25 min", "in 1 h 40 min", "in 5 h". */
function soon(ts: number, nowS: number) {
  const m = Math.round((ts - nowS) / 60)
  if (m <= 0) return 'due now'
  if (m < 60) return `in ${m} min`
  const h = Math.floor(m / 60), r = m % 60
  return h < 3 && r ? `in ${h} h ${r} min` : `in ${Math.round(m / 60)} h`
}

const routineKind = (r: Routine) => r.quiet ? 'Quiet check' : r.followup ? 'Follow-up' : r.once ? 'Reminder' : r.watch ? 'Watch' : 'Routine'


// ---------------- what needs you, most pressing first ----------------

type Need = { key: string; rank: number; tone: Tone; lead: ReactNode; title: string; desc: string; action: string; go: () => void; due?: number }

function needsOf(p: Props, botName: (id: number) => string, where: (id: number) => string, inbox: Inbox): Need[] {
  const { troubled, openBot, openChat, openInbox } = p
  const face = (id: number, sad = false) => <Avatar id={id} name={botName(id)} size={28} mood={sad ? 'sad' : 'asking'} still />
  const glyph = (name: string) => <span className="today-glyph" aria-hidden="true"><Icon name={name} size={15} /></span>
  const out: Need[] = []
  if (inbox.damage) out.push({ key: 'damage', rank: 0, tone: 'blocked', lead: glyph('alert'), title: 'The database reports damage', desc: inbox.damage, action: 'See what to do', go: () => openInbox('needs') })
  for (const t of troubled) out.push({ key: `bot-${t.id}`, rank: 3, tone: 'blocked', lead: face(t.id, true), title: `${botName(t.id)} can’t connect`, desc: t.text, action: 'Fix', go: () => openBot(t.id) })
  for (const a of inbox.approvals) {
    const left = a.expires_at - now()
    out.push({
      key: `approval-${a.id}`, rank: a.parked ? 2 : 1, due: a.expires_at, tone: 'waiting', lead: face(a.bot_id), title: a.summary,
      desc: `${!a.parked && left > 0 && left < 3600 ? `Answer within ${Math.max(1, Math.round(left / 60))} min · ` : ''}${botName(a.bot_id)} asks in ${where(a.chat_id)} · ${ago(a.created_at)}`,
      action: 'Review', go: () => openInbox(`approval-${a.id}`),
    })
  }
  for (const g of inbox.goals ?? []) {
    const review = g.status === 'review'
    out.push({
      key: `goal-${g.id}`, rank: g.status === 'blocked' ? 3 : 5, tone: g.status === 'paused' ? 'neutral' : 'waiting', lead: face(g.bot_id),
      title: `“${g.text}” ${g.status === 'blocked' ? 'needs you' : review ? 'is ready for your review' : 'is paused'}`,
      desc: `${botName(g.bot_id)} in ${where(g.chat_id)}${g.why ? ` · ${g.why}` : ''}`, action: review ? 'Review' : 'Open the chat', go: () => openChat(g.chat_id, 'chat'),
    })
  }
  for (const r of inbox.failed) {
    const f = failure(r.error, r.status, r.delivered)
    out.push({
      key: `run-${r.id}`, rank: 4, tone: r.status === 'missed' ? 'waiting' : 'blocked', lead: face(r.bot_id, true), title: f.title,
      desc: `${botName(r.bot_id)} · ${RUN_TITLE[r.trigger]} in ${where(r.chat_id)} · ${ago(r.started_at)}${(r.repeats ?? 1) > 1 ? ` · ${r.repeats} times` : ''}`,
      action: 'See what happened', go: () => openInbox(`run-${r.id}`),
    })
  }
  for (const m of inbox.mail ?? []) out.push({ key: `mail-${m.id}`, rank: 5, tone: 'waiting', lead: face(m.bot_id), title: `${m.from}: “${m.subject}”`, desc: `${botName(m.bot_id)} handed this reply to you · ${ago(m.at)}`, action: 'Open the chat', go: () => openChat(m.chat_id, 'chat') })
  if (inbox.away) out.push({ key: 'away', rank: 6, tone: 'waiting', lead: glyph('pause'), title: 'Your routines were paused while you were away', desc: 'Resume them, or send any bot a message.', action: 'Resume', go: () => openInbox('needs') })
  const holds = inbox.holds ?? []
  if (holds.length) out.push({ key: 'holds', rank: 6, tone: 'waiting', lead: glyph('clock'), title: holds.length === 1 ? 'Something is on hold' : `${holds.length} things are on hold`, desc: holds[0].routine ? `“${holds[0].routine}”: ${holds[0].why}` : holds[0].why, action: 'Decide', go: () => openInbox('needs') })
  for (const u of inbox.unconfirmed ?? []) out.push({ key: `unconfirmed-${u.chat_id}`, rank: 7, tone: 'waiting', lead: glyph('shield'), title: `${plural(u.count, 'memory', 'memories')} to confirm`, desc: `In ${where(u.chat_id)}. Not used until you say they’re right.`, action: 'Review', go: () => openChat(u.chat_id, 'memory') })
  if (inbox.missed.length) out.push({ key: 'missed', rank: 8, tone: 'neutral', lead: glyph('history'), title: `${plural(inbox.missed.length, 'request')} timed out`, desc: 'Nobody answered in time, so nothing was done.', action: 'See them', go: () => openInbox('needs') })
  if (inbox.server_update) out.push({ key: 'update', rank: 8, tone: 'neutral', lead: glyph('server'), title: `Mimir ${inbox.server_update.latest} is out`, desc: `Your server runs ${inbox.server_update.current}.`, action: 'How to update', go: () => openInbox('needs') })
  for (const s of inbox.suggestions) out.push({ key: `suggest-${s.chat_id}`, rank: 9, tone: 'neutral', lead: glyph('wand'), title: `${plural(s.count, 'suggested memory change')}`, desc: `For ${where(s.chat_id)}. Nothing changes until you accept.`, action: 'Review', go: () => openChat(s.chat_id, 'memory') })
  const hints = inbox.rule_hints ?? []
  if (hints.length) out.push({ key: 'hints', rank: 9, tone: 'neutral', lead: glyph('check'), title: hints.length === 1 ? 'One thing you always allow could stop asking' : `${hints.length} things you always allow could stop asking`, desc: 'Your call: nothing changes on its own.', action: 'Look', go: () => openInbox('needs') })
  return out.sort((a, b) => a.rank - b.rank || (a.due ?? Infinity) - (b.due ?? Infinity))
}

// ---------------- the page ----------------

const SHOW_NEEDS = 4, SHOW_UPCOMING = 5, SHOW_RECENT = 5

export function TodayView(props: Props) {
  const { inbox, bots, chatName, openBot, openChat, openInbox, talkTo } = props
  const [visit] = useState(startVisit)
  // Now and then, so "in 20 min" and the greeting keep up while the page stays open.
  const [clock, setClock] = useState(() => new Date())
  useEffect(() => { const t = setInterval(() => setClock(new Date()), 60_000); return () => clearInterval(t) }, [])
  // The last time you looked is when you leave (or the window goes), so the next visit starts from there.
  useEffect(() => {
    const leave = () => writeVisit(now(), visit.since)
    leave()
    window.addEventListener('pagehide', leave)
    return () => { leave(); window.removeEventListener('pagehide', leave) }
  }, [visit.since])

  const today = useLoad(() => {
    const midnight = new Date()
    midnight.setHours(24, 0, 0, 0)
    return invoke<TodayData>('today', { since: visit.since, until: midnight.getTime() / 1000 })
  }, [visit.since], 30_000)
  const data = today.data
  // A date-only deadline is a calendar day on the viewer's device. Refresh when a sheet closes.
  const day = new Date(clock.getTime() - clock.getTimezoneOffset() * 60000).toISOString().slice(0, 10)
  const due = useLoad(() => props.active
    ? invoke<Pick<Task, 'id' | 'title' | 'due' | 'bot_id'>[]>('tasks_due', { day })
    : Promise.resolve([]), [props.active, day], 30_000)

  const botName = (id: number) => bots.find(b => b.id === id)?.name ?? `Bot ${id}`
  const where = (id: number) => id === INCOGNITO ? 'Incognito chat' : chatName(data?.chats.find(c => c.chat_id === id) ?? { chat_id: id, title: '', memories: 0, channel: 'local' })

  const needs = inbox ? needsOf(props, botName, where, inbox) : null
  // Counted as the rows below (a chat's memory suggestions are one row), so the page agrees with itself.
  const needCount = needs ? needs.length : null
  const since = data?.since ?? visit.since

  const ids = { tasks: useId(), needs: useId(), upcoming: useId(), since: useId() }
  const jump = (id: string) => {
    const el = document.getElementById(id)
    if (!el) return
    el.scrollIntoView({ behavior: matchMedia('(prefers-reduced-motion: reduce)').matches ? 'auto' : 'smooth', block: 'start' })
    el.focus({ preventScroll: true })
  }

  if (!bots.length) return (
    <div className="today" data-testid="today">
      <header className="today-head">
        <p className="today-date">{DATE.format(clock)}</p>
        <h1 className="today-hello" data-testid="today-greeting">{greeting(clock)}</h1>
      </header>
      <section className="today-fresh" data-testid="today-fresh" aria-label="Get started">
        <span className="today-fresh-icon" aria-hidden="true"><Icon name="plus" size={22} /></span>
        <h2>Make your first bot</h2>
        <p>Give it a name and an AI account. Then this page shows what it’s working on, what it needs from you and what it will do later today.</p>
        <button type="button" className="btn btn-primary btn-lg" onClick={() => openBot(0)} data-testid="today-new-bot">Make a bot</button>
      </section>
    </div>
  )

  const attention = needCount === 1 ? 'One item needs your attention.' : needCount
    ? `${needCount} items need your attention.` : 'You’re all caught up.'
  const upcoming = !data ? '' : data.upcoming_count === 1 ? 'One run is scheduled for later today.'
    : data.upcoming_count ? `${data.upcoming_count} runs are scheduled for later today.` : 'Nothing else is scheduled today.'
  const summary = needCount == null ? props.inboxError ? 'Couldn’t load your inbox.' : 'Getting your day together…'
    : `${attention} ${upcoming}`

  return (
    <div className="today" data-testid="today">
      <header className="today-head">
        <p className="today-date"><time dateTime={day}>{DATE.format(clock)}</time></p>
        <h1 className="today-hello" data-testid="today-greeting">{greeting(clock)}</h1>
        <p className="today-summary" aria-live="polite">{summary}</p>
        <div className="today-talk" role="group" aria-label="Start a chat">
          {bots.slice(0, 4).map((b, i) => (
            <button key={b.id} type="button" className={'today-talk-btn' + (i === 0 ? ' first' : '')} onClick={() => talkTo(b.id)} data-testid={`today-talk-${b.id}`}>
              <Avatar id={b.id} name={b.name} size={22} still />
              <span>{i === 0 ? `Talk to ${b.name}` : b.name}</span>
            </button>
          ))}
          {bots.length > 4 && <span className="today-talk-more">and {plural(bots.length - 4, 'other')} in the sidebar</span>}
        </div>
      </header>

      <nav className="today-stats" aria-label="Today at a glance" data-testid="today-stats">
        <Stat label="Needs attention" value={needCount} tone={needCount ? 'waiting' : 'neutral'} onClick={() => jump(ids.needs)} testid="today-stat-needs" />
        <Stat label="Later today" value={data?.upcoming_count} onClick={() => jump(ids.upcoming)} testid="today-stat-upcoming" />
        <Stat label="Finished" value={data?.recent_count} onClick={() => jump(ids.since)} testid="today-stat-finished" />
        <Stat label="Quiet checks" value={data?.quiet} onClick={() => jump(ids.since)} testid="today-stat-quiet" />
      </nav>

      <Briefing active={props.active} since={visit.since} botName={botName} openTasks={props.openTasks} openChat={openChat} openBot={openBot} openInbox={openInbox} />

      <div className="today-grid">
        <div className="today-col primary">
          <Section id={ids.needs} cls="attention" title="Needs your attention" count={needs?.length} testid="today-attention"
            action={needs?.length ? <button type="button" className="today-link" onClick={() => openInbox('needs')}>Open Inbox<Icon name="chevron" size={13} /></button> : undefined}>
            {needs == null ? props.inboxError ? <Failed error={props.inboxError} retry={props.retryInbox} /> : <LoadingRows label="Loading what needs you" />
              : !needs.length ? (
                <div className="today-calm" data-testid="today-attention-empty">
                  <span className="today-calm-icon" aria-hidden="true"><Icon name="check" size={18} /></span>
                  <div><strong>No decisions waiting</strong><p>Approvals, runs that didn’t work and bots that can’t connect show up here first.</p></div>
                </div>
              ) : <Reveal items={needs} show={SHOW_NEEDS} noun="thing" testid="today-attention-more" render={n => (
                <button type="button" className={'today-item tone-' + n.tone} onClick={n.go} data-testid="today-attention-item" data-key={n.key}>
                  <span className="today-item-lead">{n.lead}</span>
                  <span className="today-item-main">
                    <span className="today-item-title">{n.title}</span>
                    <span className="today-item-desc">{n.desc}</span>
                  </span>
                  <span className="today-item-go">{n.action}<Icon name="chevron" size={13} /></span>
                </button>
              )} keyOf={n => n.key} />}
          </Section>

          <div className="today-opportunities" data-testid="today-opportunities">
            <Opportunities active={props.active} open={props.openTasks} openChat={openChat} />
          </div>

          <Section id={ids.since} cls="since" title="Since you were away" testid="today-since"
            note={visit.first ? 'In the last day' : sinceText(since)}
            action={data && (data.recent_count || data.quiet) ? <button type="button" className="today-link" onClick={() => openInbox('finished')}>Finished goals<Icon name="chevron" size={13} /></button> : undefined}>
            {!data ? today.error ? <Failed error={today.error} retry={today.reload} /> : <LoadingRows label="Loading what finished" />
              : !data.recent.length && !data.quiet ? (
                <p className="today-empty" data-testid="today-since-empty">Nothing finished since then. Replies, routines and checks your bots run will collect here.</p>
              ) : <>
                {data.recent.length > 0 && <Reveal items={data.recent} show={SHOW_RECENT} noun="result" testid="today-since-more" keyOf={r => String(r.id)} render={r => {
                  const title = plain(r.reply) || RUN_TITLE[r.trigger]
                  return (
                    <button type="button" className="today-item result" onClick={() => openChat(r.chat_id, 'activity', r.id)} data-testid="today-recent-item" data-run={r.id}>
                      <span className="today-item-lead"><Avatar id={r.bot_id} name={botName(r.bot_id)} size={28} still /></span>
                      <span className="today-item-main">
                        <span className="today-item-title">{title}</span>
                        <span className="today-item-desc">{RUN_TITLE[r.trigger]} · {botName(r.bot_id)} in {where(r.chat_id)} · {ago(r.ended_at ?? r.started_at)}</span>
                      </span>
                      <span className="today-item-state"><StateLabel tone="done">Done</StateLabel></span>
                    </button>
                  )
                }} />}
                {data.recent_count > data.recent.length && <p className="today-more-note">{plural(data.recent_count - data.recent.length, 'more result')} in chat activity.</p>}
                {data.quiet > 0 && (
                  <button type="button" className="today-quiet" onClick={() => openInbox('following')} data-testid="today-quiet">
                    <Icon name="eye" size={15} />
                    <span><strong>{plural(data.quiet, 'quiet check')}</strong> ran and found nothing new · View watches</span>
                    <Icon name="chevron" size={13} />
                  </button>
                )}
              </>}
          </Section>
        </div>

        <div className="today-col side">
          <div className="today-running">
            <RunningNow openChat={openChat} openInbox={openInbox} />
          </div>

          {(!!due.data?.length || due.error) && <Section id={ids.tasks} cls="due" title="Tasks due" count={due.data?.length} testid="today-tasks"
            action={<button type="button" className="today-link" onClick={() => props.openTasks()}>All tasks<Icon name="chevron" size={13} /></button>}>
            {due.error ? <Failed error={due.error} retry={due.reload} /> :
              <Reveal items={due.data ?? []} show={4} noun="task" testid="today-tasks-more" keyOf={t => String(t.id)} render={t => (
                <button type="button" className="today-item" onClick={() => props.openTasks(t.id)}>
                  <span className="today-item-main">
                    <span className="today-item-title">{t.title}</span>
                    <span className="today-item-desc">{t.due < day ? 'Overdue · ' + t.due : 'Today'}{t.bot_id && ' · ' + botName(t.bot_id)}</span>
                  </span>
                  <span className="today-item-go"><Icon name="chevron" size={13} /></span>
                </button>
              )} />}
          </Section>}

          <Section id={ids.upcoming} cls="upcoming" title="Coming up" note="Later today" count={data?.upcoming_count} testid="today-upcoming">
            {!data ? today.error ? <Failed error={today.error} retry={today.reload} /> : <LoadingRows label="Loading what’s coming up" />
              : !data.upcoming.length ? (
                <p className="today-empty" data-testid="today-upcoming-empty">Nothing else is planned for today. Ask a bot to remind you of something, or to check on something every morning.</p>
              ) : <>
                <Reveal items={data.upcoming} show={SHOW_UPCOMING} noun="run" testid="today-upcoming-more" keyOf={r => String(r.id)} render={r => (
                  <button type="button" className="today-item plan" onClick={() => openChat(r.chat_id, 'routines', r.id)} data-testid="today-upcoming-item" data-routine={r.id}>
                    <span className="today-when">
                      <time dateTime={new Date(r.next_fire * 1000).toISOString()}>{time(new Date(r.next_fire * 1000))}</time>
                      <small>{soon(r.next_fire, clock.getTime() / 1000)}</small>
                    </span>
                    <span className="today-item-main">
                      <span className="today-item-title">{plain(r.prompt, 120) || routineKind(r)}</span>
                      <span className="today-item-desc">{routineKind(r)} · {botName(r.bot_id)} in {where(r.chat_id)}</span>
                    </span>
                  </button>
                )} />
                {data.upcoming_count > data.upcoming.length && <p className="today-more-note">{plural(data.upcoming_count - data.upcoming.length, 'more run')} later today.</p>}
              </>}
          </Section>
        </div>
      </div>
    </div>
  )
}

// ---------------- pieces ----------------

function Stat({ label, value, tone = 'neutral', onClick, testid }: { label: string; value: number | null | undefined; tone?: Tone; onClick: () => void; testid: string }) {
  const known = value != null
  return (
    <button type="button" className={'today-stat tone-' + tone} onClick={onClick} data-testid={testid} aria-busy={!known}
      aria-label={known ? `${value} ${label.toLowerCase()}` : `${label}: loading`}>
      <span className="today-stat-value">{known ? value : '–'}</span>
      <span className="today-stat-label">{label}</span>
    </button>
  )
}

function Section({ id, cls, title, note, count, action, testid, children }: {
  id: string; cls: string; title: string; note?: string; count?: number; action?: ReactNode; testid: string; children: ReactNode
}) {
  return (
    <section className={'today-section ' + cls} aria-labelledby={id + '-h'} data-testid={testid}>
      <div className="today-section-head">
        <h2 id={id + '-h'}><span id={id} tabIndex={-1} className="today-anchor">{title}</span></h2>
        {count != null && count > 0 && <span className="today-count">{count}</span>}
        {note && <span className="today-note">{note}</span>}
        {action && <span className="today-section-action">{action}</span>}
      </div>
      {children}
    </section>
  )
}

/** The first few, and the rest a press away. */
function Reveal<T>({ items, show, noun, render, keyOf, testid }: { items: T[]; show: number; noun: string; render: (t: T) => ReactNode; keyOf: (t: T) => string; testid: string }) {
  const [open, setOpen] = useState(false)
  const list = useId()
  const rest = items.length - show
  // One extra isn't worth a button: show it.
  const shown = open || rest <= 1 ? items : items.slice(0, show)
  return (
    <>
      <ul className="today-list" id={list}>
        {shown.map(t => <li key={keyOf(t)}>{render(t)}</li>)}
      </ul>
      {rest > 1 && (
        <button type="button" className="today-reveal" aria-expanded={open} aria-controls={list} onClick={() => setOpen(o => !o)} data-testid={testid}>
          {open ? 'Show fewer' : `Show ${rest} more ${noun}s`}
          <Icon name="down" size={13} className={open ? 'up' : ''} />
        </button>
      )}
    </>
  )
}

function Failed({ error, retry }: { error: string; retry: () => void }) {
  return (
    <div className="today-failed" role="alert" data-testid="today-error">
      <span>Couldn’t load this: <span className="selectable">{error}</span></span>
      <button type="button" className="btn btn-sm" onClick={retry}>Try again</button>
    </div>
  )
}
