// Today: the landing page, and the morning or evening briefing. One list in one column: what needs you, what's on
// today (working now, tasks due, routines and reminders still to come, and late in the day what's planned for
// tomorrow), and what finished while you were away, each one a step from where it's handled. This week shows the
// week's recap in the same rows. Everything comes from the inbox, the statuses and the `today`, `tasks`, `briefing`
// and `opportunities` commands: nothing is made up and nothing asks an AI.
import { useEffect, useId, useRef, useState, type ReactNode, type Ref } from 'react'
import { invoke } from '../api'
import type { TrackerUpdate } from '../tracker-save'
import type { Task } from '../work'
import { ago, time } from '../format'
import { LoadingRows, type Tone } from '../foundation'
import { INCOGNITO, useLoad } from '../shared'
import { Avatar, Icon, Segmented } from '../ui'
import type { Bot, Chat, Inbox, Routine, Run, Tab } from '../types'
import { RUN_TITLE, runTitle } from './activity'
import { budgetHoldTitle, emailOf } from './inbox'
import { recovery } from './recovery'
import { RunRow, useRunning } from './running'
import { byPref, Customize, prefRank, PrefChoices, PrefNotice, useBriefings, type BriefingCategory, type BriefingGo, type BriefingSection, type Briefings } from './briefing'
import { OpportunityRows, OpportunitySettings, useOpportunities } from './opportunities'
import { dayText } from './tasks'
import { scheduleAction, useScheduleChange } from './schedule-change'
import './today.css'


/** What the `today` command answers (crates' `today`): later today, finished since `since`, and the chats they're in. */
type TodayData = {
  upcoming: Routine[]; recent: Run[]; quiet: number; since: number; upcoming_count: number; recent_count: number; chats: Chat[]
  tracker_updates?: TrackerUpdate[]; tracker_updates_more?: boolean
}

type Props = {
  active: boolean
  openTracker: (id?: number) => void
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
const localDay = (d: Date) => new Date(+d - d.getTimezoneOffset() * 60000).toISOString().slice(0, 10)
const SHORT_DATE = new Intl.DateTimeFormat(undefined, { day: 'numeric', month: 'short' })
const DATE = new Intl.DateTimeFormat(undefined, { weekday: 'long', day: 'numeric', month: 'long' })
const plural = (n: number, one: string, many = one + 's') => `${n} ${n === 1 ? one : many}`
/** "a, b and c". */
const list = (xs: string[]) => xs.length < 2 ? xs.join('') : `${xs.slice(0, -1).join(', ')} and ${xs[xs.length - 1]}`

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

/** How soon, after its clock time: "in 25 min", "in 5 h" (the clock time beside it is exact). */
function soon(ts: number, nowS: number) {
  const m = Math.round((ts - nowS) / 60)
  if (m <= 0) return 'due now'
  if (m < 60) return `in ${m} min`
  return `in ${Math.round(m / 60)} h`
}

const routineKind = (r: Routine) => r.quiet ? 'Quiet check' : r.followup ? 'Follow-up' : r.once ? 'Reminder' : r.watch ? 'Watch' : 'Routine'


// ---------------- what needs you, most pressing first ----------------

/** `things` names what a row is about (approval-3, run-12, routine-4, task-7, goal-2), so nothing gets two rows; `also`
 *  what it stands in for without being it (next-4: the row for routine 4's next run). */
type Need = { key: string; things: string[]; also?: string[]; rank: number; tone: Tone; lead: ReactNode; title: string; desc: string; action: string; go: () => void; due?: number; routine?: number | null }

/** What a request asks: an email by who it's to and its subject (its text is on the card), anything else as the core says it. */
function askTitle(a: Inbox['approvals'][number]): string {
  const mail = emailOf(a)
  return mail && !mail.before ? mail.line : a.summary
}

function needsOf(p: Props, botName: (id: number) => string, where: (id: number) => string, inbox: Inbox): Need[] {
  const { troubled, openBot, openChat, openInbox } = p
  const face = (id: number, sad = false) => <Avatar id={id} name={botName(id)} size={28} mood={sad ? 'sad' : 'asking'} still />
  const glyph = (name: string) => <span className="today-glyph" aria-hidden="true"><Icon name={name} size={15} /></span>
  const out: Need[] = []
  const add = (n: Omit<Need, 'things'> & { things?: string[] }) => out.push({ things: [n.key], ...n })
  if (inbox.damage) add({ key: 'damage', rank: 0, tone: 'blocked', lead: glyph('alert'), title: 'The database reports damage', desc: inbox.damage, action: 'See what to do', go: () => openInbox('needs') })
  for (const t of troubled) add({ key: `bot-${t.id}`, rank: 3, tone: 'blocked', lead: face(t.id, true), title: `${botName(t.id)} can’t connect`, desc: t.text, action: 'Fix', go: () => openBot(t.id) })
  for (const a of inbox.approvals) {
    const left = a.expires_at - now()
    add({
      key: `approval-${a.id}`, rank: a.parked ? 2 : 1, due: a.expires_at, tone: 'waiting', lead: face(a.bot_id),
      title: askTitle(a),
      desc: `${!a.parked && left > 0 && left < 3600 ? `Answer within ${Math.max(1, Math.round(left / 60))} min · ` : ''}${botName(a.bot_id)} asks in ${where(a.chat_id)} · ${ago(a.created_at)}`,
      action: 'Review', go: () => openInbox(`approval-${a.id}`),
    })
  }
  for (const g of inbox.goals ?? []) {
    const review = g.status === 'review'
    add({
      key: `goal-${g.id}`, rank: g.status === 'blocked' ? 3 : 5, tone: g.status === 'paused' ? 'neutral' : 'waiting', lead: face(g.bot_id),
      title: `“${g.text}” ${g.status === 'blocked' ? 'needs you' : review ? 'is ready for your review' : 'is paused'}`,
      desc: `${botName(g.bot_id)} in ${where(g.chat_id)}${g.why ? ` · ${g.why}` : ''}`, action: review ? 'Review' : 'Open the chat', go: () => openChat(g.chat_id, 'chat'),
    })
  }
  for (const r of inbox.failed) {
    const f = recovery(r, runTitle(r))
    add({
      key: `run-${r.id}`, things: [`run-${r.id}`], also: r.routine_id ? [`next-${r.routine_id}`] : [], routine: r.routine_id,
      rank: 4, tone: r.status === 'missed' ? 'waiting' : 'blocked', lead: face(r.bot_id, true), title: f.title,
      desc: `${f.detail} · ${botName(r.bot_id)} · ${where(r.chat_id)} · ${ago(r.started_at)}${(r.repeats ?? 1) > 1 ? ` · ${r.repeats} times` : ''}`,
      action: f.fixLabel, go: () => f.fix === 'bot' ? openBot(r.bot_id) : f.fix === 'routines' ? openChat(r.chat_id, 'routines', r.routine_id ?? undefined) : openChat(r.chat_id, 'activity', r.id),
    })
  }
  for (const m of inbox.mail ?? []) add({ key: `mail-${m.id}`, rank: 5, tone: 'waiting', lead: face(m.bot_id), title: `${m.from}: “${m.subject}”`, desc: `${botName(m.bot_id)} handed this reply to you · ${ago(m.at)}`, action: 'Open the chat', go: () => openChat(m.chat_id, 'chat') })
  if (inbox.away) add({ key: 'away', rank: 6, tone: 'waiting', lead: glyph('pause'), title: 'Your routines were paused while you were away', desc: 'Resume them, or send any bot a message.', action: 'Resume', go: () => openInbox('needs') })
  const holds = inbox.holds ?? []
  if (holds.length) add({ key: 'holds', rank: 6, tone: 'waiting', lead: glyph('clock'), title: holds.length === 1 ? holds[0].key.startsWith('hold:budget:') ? budgetHoldTitle(holds[0], botName) : 'Something is on hold' : `${holds.length} things are on hold`, desc: holds[0].routine ? `“${holds[0].routine}”: ${holds[0].why}` : holds[0].why.charAt(0).toUpperCase() + holds[0].why.slice(1), action: 'Decide', go: () => openInbox('needs') })
  for (const u of inbox.unconfirmed ?? []) add({ key: `unconfirmed-${u.chat_id}`, rank: 7, tone: 'waiting', lead: glyph('shield'), title: `${plural(u.count, 'memory', 'memories')} to confirm`, desc: `In ${where(u.chat_id)}. Not used until you say they’re right.`, action: 'Review', go: () => openChat(u.chat_id, 'memory') })
  if (inbox.missed.length) add({ key: 'missed', rank: 8, tone: 'neutral', lead: glyph('history'), title: `${plural(inbox.missed.length, 'request')} timed out`, desc: 'Nobody answered in time, so nothing was done.', action: 'See them', go: () => openInbox('needs') })
  if (inbox.server_update) add({ key: 'update', rank: 8, tone: 'neutral', lead: glyph('server'), title: `Mimir ${inbox.server_update.latest} is out`, desc: `Your server runs ${inbox.server_update.current}.`, action: 'How to update', go: () => openInbox('needs') })
  for (const s of inbox.suggestions) add({ key: `suggest-${s.chat_id}`, rank: 9, tone: 'neutral', lead: glyph('wand'), title: `${plural(s.count, 'suggested memory change')}`, desc: `For ${where(s.chat_id)}. Nothing changes until you accept.`, action: 'Review', go: () => openChat(s.chat_id, 'memory') })
  const hints = inbox.rule_hints ?? []
  if (hints.length) add({ key: 'hints', rank: 9, tone: 'neutral', lead: glyph('check'), title: hints.length === 1 ? 'One thing you always allow could stop asking' : `${hints.length} things you always allow could stop asking`, desc: 'Your call: nothing changes on its own.', action: 'Look', go: () => openInbox('needs') })
  return out.sort((a, b) => a.rank - b.rank || (a.due ?? Infinity) - (b.due ?? Infinity))
}

// ---------------- the page ----------------

/** The first few of each section; the rest are a press away. */
const SHOW_NEEDS = 4, SHOW_TODAY = 5, SHOW_FINISHED = 3

type Row = { key: string; things: string[]; also?: string[]; node: ReactNode }

export function TodayView(props: Props) {
  const { inbox, bots, chatName, openBot, openChat, openInbox, openTasks, talkTo } = props
  const [visit] = useState(startVisit)
  const [view, setView] = useState<'today' | 'upcoming' | 'week'>('today')
  const [customize, setCustomize] = useState(false)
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
    if (!props.active) return Promise.resolve(null)
    const midnight = new Date()
    midnight.setHours(24, 0, 0, 0)
    return invoke<TodayData>('today', { since: visit.since, until: midnight.getTime() / 1000 })
  }, [visit.since, props.active], 30_000)
  const data = today.data
  // Due and done tasks; a date-only deadline is a calendar day on the viewer's device. Refresh when a page over Today closes.
  const day = localDay(clock)
  const tasks = useLoad(() => props.active ? invoke<Task[]>('tasks') : Promise.resolve(null), [props.active], 30_000)
  const running = useRunning()
  const b = useBriefings(props.active, visit.since, view === 'week')
  // Seven calendar days, including today. A clock change can make the window longer or shorter.
  const end = new Date(clock.getFullYear(), clock.getMonth(), clock.getDate() + 7)
  const until = end.getTime() / 1000
  const agenda = useLoad(() => props.active && view === 'upcoming' ? invoke<Routine[]>('upcoming_schedule', { until }) : Promise.resolve(null),
    [props.active, view, until], 30_000)
  const changeTime = useScheduleChange(async () => {
    await Promise.all([today.reload(), b.reload(), view === 'upcoming' && agenda.reload()])
  })
  const opps = useOpportunities(props.active)
  const ids = { custom: useId(), plan: useId() }
  const planHead = useRef<HTMLHeadingElement>(null)
  const [said, setSaid] = useState('')

  const botName = (id: number) => bots.find(x => x.id === id)?.name ?? `Bot ${id}`
  const where = (id: number) => id === INCOGNITO ? 'Incognito chat' : chatName(data?.chats.find(c => c.chat_id === id) ?? { chat_id: id, title: '', memories: 0, channel: 'local' })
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

  // Each thing once: one approval, task, routine, run or goal has one row on the page. Needs you claims first, then
  // Today, then Finished, so a thing shows where you can do the most about it; a later section skips what's claimed.
  // A routine that failed or is working has no row for its next run, but what it's doing now and its newer results show.
  // The summary line counts these same rows.
  const claimed = new Set<string>()
  const claim = <T extends { things: string[]; also?: string[] }>(rows: T[]) => rows.filter(r => {
    if (r.things.some(t => claimed.has(t))) return false
    for (const t of [...r.things, ...r.also ?? []]) claimed.add(t)
    return true
  })
  const nowS = clock.getTime() / 1000
  const upcomingAt = new Map((data?.upcoming ?? []).map(r => [r.id, r.next_fire]))

  const needs = inbox ? claim(needsOf(props, botName, where, inbox)).map(n => {
    // A routine whose last run failed runs again later today: say when here, as its upcoming row won't show.
    const next = n.routine != null ? upcomingAt.get(n.routine) : undefined
    return next ? { ...n, desc: `${n.desc} · runs again at ${time(new Date(next * 1000))}` } : n
  }) : null

  // What finished, grouped before Today claims anything, so a routine listed for later today can say how it went.
  type Result = { routine: number | null; runs: Run[] }
  const results: Result[] = []
  for (const r of data?.recent ?? []) {
    const g = r.routine_id != null ? results.find(x => x.routine === r.routine_id) : undefined
    if (g) g.runs.push(r)
    else results.push({ routine: r.routine_id, runs: [r] })
  }
  const ranLabel = (n: number) => n === 1 ? 'ran once since you were away' : `ran ${n} times since you were away`

  // ---- Today: working now, then overdue and due tasks, then what's still to come, by time ----
  const todayRows: Row[] = []
  for (const r of running.runs ?? []) todayRows.push({
    key: `running-${r.id}`, things: [`run-${r.id}`], also: r.routine_id ? [`next-${r.routine_id}`] : [],
    node: <RunRow r={r} now={running.now} openChat={openChat} onStopped={msg => { setSaid(msg); running.reload(); requestAnimationFrame(() => { if (!document.activeElement || document.activeElement === document.body) planHead.current?.focus() }) }} />,
  })
  const due = (tasks.data ?? []).filter(t => t.status !== 'done' && t.due && t.due <= day)
    .sort((x, y) => x.due.localeCompare(y.due) || x.title.localeCompare(y.title, undefined, { sensitivity: 'base' }) || x.id - y.id)
  const taskRow = (t: Task): Row => ({
    key: `task-${t.id}`, things: [`task-${t.id}`],
    node: <Item tone={t.due < day ? 'blocked' : 'waiting'} onClick={() => openTasks(t.id)} testid="today-task-item" data={{ 'data-task': t.id }}
      lead={<span className="today-glyph" aria-hidden="true"><Icon name="check" size={15} /></span>}
      title={t.title} desc={`${t.due < day ? `Overdue · ${dayText(t.due, day)}` : t.due === day ? 'Due today' : 'Task due'}${t.priority === 'high' ? ' · high priority' : ''}${t.bot_id ? ' · ' + botName(t.bot_id) : ''}`} />,
  })
  const dueRows = byPref(b.prefOf('due'), due).map(taskRow)
  // Tasks your choice keeps off the page are still counted, so an overdue one isn't out of sight altogether.
  const dueHidden = due.length - dueRows.length
  const routineRow = (r: Routine): Row => {
    const action = scheduleAction(r)
    const ran = view === 'today' && results.find(x => x.routine === r.id)
    return {
      key: `routine-${r.id}`, things: [`routine-${r.id}`, `next-${r.id}`],
      node: (
        <div className="today-plan-row">
          <button type="button" className="today-item plan" onClick={() => openChat(r.chat_id, 'routines', r.id)} data-testid="today-upcoming-item" data-routine={r.id}>
            <span className="today-when">
              <time dateTime={new Date(r.next_fire * 1000).toISOString()}>{time(new Date(r.next_fire * 1000))}</time>
              {view === 'today' && <small>{soon(r.next_fire, nowS)}</small>}
            </span>
            <span className="today-item-main">
              <span className="today-item-title">{plain(r.prompt, 120) || routineKind(r)}</span>
              <span className="today-item-desc">{routineKind(r)} · {botName(r.bot_id)}{ran ? ' · ' + ranLabel(ran.runs.length) : ` in ${where(r.chat_id)}`}</span>
            </span>
          </button>
          {action && <button type="button" className="btn btn-ghost btn-sm" aria-label={`${action} “${plain(r.prompt, 64)}”`}
            onClick={e => changeTime.open(r, e.currentTarget)}>{r.once ? 'Move' : 'Skip'}</button>}
        </div>
      ),
    }
  }
  const routineRows = (data?.upcoming ?? []).map(routineRow)
  // Your say on tasks due puts them ahead of what's running when you said always or useful.
  const plan = claim(prefRank(b.prefOf('due')) < 2 ? [...dueRows, ...todayRows, ...routineRows] : [...todayRows, ...dueRows, ...routineRows])
  const upcomingMore = data ? data.upcoming_count - data.upcoming.length : 0
  // Late in the day the evening briefing's tomorrow: what's planned that isn't already a row today.
  const tomorrow = b.data?.sections.find(s => s.category === 'tomorrow')
  const tomorrowItems = (tomorrow?.items ?? []).filter(it => !claimed.has(it.key) && !claimed.has(it.key.replace('routine-', 'next-')))
  const tomorrowCount = tomorrowItems.length + (tomorrow?.more ?? 0)

  // Tracker reviews persist across visits, independently of the recent activity window.
  const updates: Row[] = (data?.tracker_updates ?? []).map(t => {
    const count = t.today_mode === 'starred' ? plural(t.starred_changes, 'starred row') :
      plural(t.unreviewed, 'row') + (t.starred_changes ? ` · ${t.starred_changes} starred` : '')
    const status = t.failed ? 'Latest check failed' : `Checked ${ago(t.checked)}`
    return {
      key: `tracker-${t.id}`, things: [`tracker-${t.id}`],
      node: <Item testid="today-tracker" data={{ 'data-tracker': t.id }} onClick={() => props.openTracker(t.id)}
        lead={<Avatar id={t.bot_id} name={botName(t.bot_id)} size={28} still />}
        title={t.title} desc={`${count} · ${status} · ${botName(t.bot_id)}`} />,
    }
  })

  // ---- Finished: results and tasks done since you were away, newest first ----
  const doneTasks = (tasks.data ?? []).map(t => ({ t, at: t.completed.filter(c => c >= visit.since) }))
    .filter(x => x.at.length).map(x => ({ ...x, last: Math.max(...x.at) }))
  const resultRows = byPref(b.prefOf('changed'), results).map(g => {
    const r = g.runs[0], n = g.runs.length
    return {
      at: r.ended_at ?? r.started_at, rank: prefRank(b.prefOf('changed')), key: `result-${r.id}`,
      things: [...g.runs.map(x => `run-${x.id}`), ...g.routine != null ? [`routine-${g.routine}`] : []],
      node: (
        <Item onClick={() => openChat(r.chat_id, 'activity', r.id)} testid="today-recent-item" data={{ 'data-run': r.id }}
          lead={<Avatar id={r.bot_id} name={botName(r.bot_id)} size={28} still />}
          title={plain(r.reply) || runTitle(r)}
          desc={`${RUN_TITLE[r.trigger]} · ${botName(r.bot_id)}${n > 1 ? ` · ${n} times` : ''} · ${ago(r.ended_at ?? r.started_at)}`} />
      ),
    }
  })
  const doneRows = byPref(b.prefOf('done'), doneTasks.sort((x, y) => y.last - x.last)).map(({ t, at, last }) => ({
    at: last, rank: prefRank(b.prefOf('done')), key: `done-${t.id}`, things: [`task-${t.id}`],
    node: (
      <Item onClick={() => openTasks(t.id)} testid="today-done-item" data={{ 'data-task': t.id }}
        lead={<span className="today-glyph done" aria-hidden="true"><Icon name="check" size={15} /></span>}
        title={t.title} desc={`Task done${at.length > 1 ? ` ${at.length} times` : ''}${t.bot_id ? ' · ' + botName(t.bot_id) : ''} · ${ago(last)}`} />
    ),
  }))
  const finished = claim([...resultRows, ...doneRows].sort((x, y) => x.rank - y.rank || y.at - x.at))
  const quiet = b.prefOf('quiet') === 'never' ? 0 : data?.quiet ?? 0
  const finishedMore = data && b.prefOf('changed') !== 'never' ? data.recent_count - data.recent.length : 0
  // "Always" keeps a category in view on a quiet day: the briefing's own words for an empty one.
  const always = (c: BriefingCategory) => b.prefOf(c) === 'always' ? b.data?.sections.find(s => s.category === c && !s.count)?.empty : undefined
  const emptyLines = (cs: BriefingCategory[]) => cs.map(always).filter(Boolean).map(t => <p key={t} className="today-quiet-line">{t}</p>)

  // ---- the line under the greeting: the rows below, counted ----
  const parts = [
    needs?.length ? `${plural(needs.length, 'thing')} ${needs.length === 1 ? 'needs' : 'need'} you` : '',
    plan.length ? `${plan.length} on today’s list` : '',
    updates.length ? `${data?.tracker_updates_more ? `${updates.length}+ trackers` : plural(updates.length, 'tracker')} to review` : '',
    finished.length ? `${finished.length} finished ${visit.first ? 'in the last day' : 'since you were away'}` : '',
  ].filter(Boolean)
  const summary = !needs || !data ? props.inboxError || today.error ? 'Couldn’t load all of your day.' : 'Getting your day together…'
    : parts.length ? list(parts) + '.' : 'You’re all caught up. Nothing else is planned today.'
  const dayEmpty = !!data && !dueHidden && tasks.data != null && running.runs != null && !plan.length && !tomorrowCount && !(opps.on && opps.data?.items.length)

  return (
    <div className="today" data-testid="today">
      {changeTime.dialog}
      <header className="today-head">
        <p className="today-date"><time dateTime={day}>{DATE.format(clock)}</time></p>
        <h1 className="today-hello" data-testid="today-greeting" tabIndex={-1}>{greeting(clock)}</h1>
        <p className="today-summary" aria-live="polite">{view === 'week' ? b.weekly.data?.headline ?? 'Putting the week together…'
          : view === 'upcoming' ? 'The next 7 days, including today. Each routine shows its next run only.' : summary}</p>
        <div className="today-talk" role="group" aria-label="Start a chat">
          {bots.map((x, i) => (
            <button key={x.id} type="button" className={'today-talk-btn' + (i === 0 ? ' first' : '')} onClick={() => talkTo(x.id)} data-testid={`today-talk-${x.id}`}>
              <Avatar id={x.id} name={x.name} size={22} still />
              <span>{i === 0 ? `Talk to ${x.name}` : x.name}</span>
            </button>
          ))}
        </div>
        <div className="today-tools">
          <Segmented label="What to show" value={view} options={[{ id: 'today', label: 'Today' }, { id: 'upcoming', label: 'Upcoming' }, { id: 'week', label: 'This week' }]} onChange={setView} />
          {view !== 'upcoming' && <button type="button" className={'today-customize' + (customize ? ' on' : '')} aria-expanded={customize} aria-controls={ids.custom}
            onClick={() => setCustomize(c => !c)} data-testid="briefing-customize">
            <Icon name="settings" size={15} />Customize
          </button>}
        </div>
        {view !== 'upcoming' && customize && <Customize b={b} id={ids.custom}><OpportunitySettings o={opps} /></Customize>}
      </header>

      {view === 'upcoming' ? (
        agenda.error || tasks.error ? <Failed error={(agenda.error ?? tasks.error)!} retry={() => { agenda.reload(); tasks.reload() }} />
          : agenda.data && tasks.data ? <Upcoming day={day} end={localDay(end)} tasks={tasks.data} routines={agenda.data} taskRow={taskRow} routineRow={routineRow} />
            : <LoadingRows label="Loading upcoming plans" />
      ) : view === 'week' ? <WeekView b={b} go={go} botName={botName} asks={inbox?.approvals ?? []} /> : <>
        {needs?.length !== 0 && <Section title="Needs you" testid="today-attention" cls="attention"
          menu={<MenuLink onClick={() => openInbox('needs')}>Open Inbox</MenuLink>}>
          {needs == null ? props.inboxError ? <Failed error={props.inboxError} retry={props.retryInbox} /> : <LoadingRows label="Loading what needs you" />
            : <Reveal rows={needs.map(n => ({
                key: n.key, things: n.things, node: (
                  <button type="button" className={'today-item tone-' + n.tone} onClick={n.go} data-testid="today-attention-item" data-key={n.key}>
                    <span className="today-item-lead">{n.lead}</span>
                    <span className="today-item-main">
                      <span className="today-item-title">{n.title}</span>
                      <span className="today-item-desc">{n.desc}</span>
                    </span>
                    <span className="today-item-go">{n.action}<Icon name="chevron" size={13} /></span>
                  </button>
                ),
              }))} show={SHOW_NEEDS} noun="thing" testid="today-attention-more" />}
        </Section>}

        {dayEmpty ? <p className="today-quiet-line" data-testid="today-plan-empty">Nothing else is planned for today.</p>
          : <Section title="Today" testid="today-plan" cls="plan" headRef={planHead} id={ids.plan}
            menu={<>
              <MenuLink onClick={() => openTasks()}>All tasks</MenuLink>
              <PrefChoices b={b} category="due" />
              <PrefChoices b={b} category="tomorrow" note="Late in the day" />
            </>}>
            <p className="running-sr" role="status" aria-live="polite">{said}</p>
            {!data || !tasks.data ? today.error || tasks.error
              ? <Failed error={(today.error ?? tasks.error)!} retry={() => { today.reload(); tasks.reload() }} /> : <LoadingRows label="Loading today" />
              : <>
                {running.error && <Failed error={`Couldn’t see what’s running: ${running.error}`} retry={running.reload} />}
                {plan.length > 0 && <Reveal rows={plan} show={SHOW_TODAY} noun="thing" testid="today-plan-more" />}
                {upcomingMore > 0 && <p className="today-more-note">{plural(upcomingMore, 'more run')} later today.</p>}
                {dueHidden > 0 && <button type="button" className="today-reveal" onClick={() => openTasks()} data-testid="today-due-hidden">{plural(dueHidden, dueRows.length ? 'more task' : 'task')} due<Icon name="chevron" size={13} /></button>}
                {emptyLines(['due'])}
                <OpportunityRows o={opps} listed={k => claimed.has(k)} open={openTasks} openChat={openChat} />
                {tomorrowCount > 0 && <Tomorrow items={tomorrowItems} more={tomorrow?.more ?? 0} go={go} />}
                {!tomorrowCount && emptyLines(['tomorrow'])}
              </>}
          </Section>}

        {updates.length > 0 && <Section title="Tracker updates" note="Since your last review" testid="today-trackers" cls="trackers"
          menu={<MenuLink onClick={() => props.openTracker()}>All trackers in Library</MenuLink>}>
          <Reveal rows={updates} show={3} noun="tracker" testid="today-trackers-more" />
          {data?.tracker_updates_more && <button className="today-reveal" onClick={() => props.openTracker()}>See all trackers in Library<Icon name="chevron" size={13} /></button>}
        </Section>}

        {/* Today's section shows the loading and any error for both. */}
        {data && tasks.data && (finished.length > 0 || quiet > 0 || always('changed') || always('done')) && (
          <Section title="Finished" note={visit.first ? 'In the last day' : sinceText(data.since)} testid="today-since" cls="since"
            menu={<>
              <MenuLink onClick={() => openInbox('finished')}>Finished goals</MenuLink>
              <MenuLink onClick={() => openInbox('following')}>Watches</MenuLink>
              <PrefChoices b={b} category="changed" note="Results" />
              <PrefChoices b={b} category="done" />
              <PrefChoices b={b} category="quiet" />
            </>}>
            {finished.length > 0 && <Reveal rows={finished} show={SHOW_FINISHED} noun="result" testid="today-since-more" />}
            {finishedMore > 0 && <p className="today-more-note">{plural(finishedMore, 'more result')} in chat activity.</p>}
            {emptyLines(['changed', 'done'])}
            {quiet > 0 && (
              <button type="button" className="today-quiet" onClick={() => openInbox('following')} data-testid="today-quiet">
                <Icon name="eye" size={15} />
                <span><strong>{plural(quiet, 'quiet check')}</strong> found nothing new</span>
                <Icon name="chevron" size={13} />
              </button>
            )}
          </Section>
        )}
      </>}
      <PrefNotice b={b} />
    </div>
  )
}

// ---------------- Upcoming ----------------

function Upcoming({ day, end, tasks, routines, taskRow, routineRow }: {
  day: string; end: string; tasks: Task[]; routines: Routine[]; taskRow: (t: Task) => Row; routineRow: (r: Routine) => Row
}) {
  const [filter, setFilter] = useState('all')
  const groups = new Map<string, Row[]>()
  const add = (date: string, row: Row) => {
    const rows = groups.get(date)
    if (rows) rows.push(row)
    else groups.set(date, [row])
  }
  // Tasks have dates but no clock times. Show them first, then the server's ordered next runs.
  if (filter === 'all' || filter === 'tasks') {
    for (const t of tasks) if (t.status !== 'done' && t.due >= day && t.due < end) add(t.due, taskRow(t))
  }
  for (const r of routines) {
    if (filter !== 'all' && filter !== (r.once && !r.cron ? 'reminders' : 'routines')) continue
    add(localDay(new Date(r.next_fire * 1000)), routineRow(r))
  }
  return <div data-testid="upcoming-agenda">
    <div className="agenda-tools">
      <h2>Next 7 days</h2>
      <select className="input" aria-label="Show upcoming items" value={filter} onChange={e => setFilter(e.target.value)}>
        <option value="all">Everything</option>
        <option value="tasks">Tasks</option>
        <option value="reminders">Reminders</option>
        <option value="routines">Routines</option>
      </select>
    </div>
    {!groups.size && <p className="today-quiet-line" role="status">{filter === 'all' ? 'Nothing planned for the next 7 days.' : `No ${filter} in the next 7 days.`}</p>}
    {[...groups.keys()].sort().map(date => (
      <section key={date} className="today-section" aria-label={dayText(date, day)} data-day={date}>
        <div className="today-section-head">
          <h3>{dayText(date, day)}</h3>
          <time className="today-note" dateTime={date}>{SHORT_DATE.format(new Date(date + 'T12:00'))}</time>
        </div>
        <Reveal key={filter} rows={groups.get(date)!} show={SHOW_TODAY} noun="item" testid={`upcoming-more-${date}`} />
      </section>
    ))}
  </div>
}

// ---------------- This week ----------------

/** The weekly briefing's sections, in Today's rows; each section's ⋯ holds your say on it and where to see all. */
function WeekView({ b, go, botName, asks }: { b: Briefings; go: (g: BriefingGo) => void; botName: (id: number) => string; asks: Inbox['approvals'] }) {
  const w = b.weekly
  return (
    <div className="today-week" data-testid="briefing" data-kind="weekly">
      {!w.data ? w.error ? <Failed error={w.error} retry={w.reload} /> : <LoadingRows label="Loading the week" />
        : !w.data.sections.length ? <p className="today-quiet-line" data-testid="briefing-calm">{w.data.hidden.length ? 'You can bring back hidden categories in Customize.' : 'A quiet week: no results, issues or tasks to recap.'}</p>
        : w.data.sections.map(s => (
          <Section key={s.category} title={s.title} testid={`briefing-section-${s.category}`} cls={'week tone-' + s.tone}
            menu={<>
              {s.all && <MenuLink onClick={() => go(s.all!)} testid={`briefing-all-${s.category}`}>See all</MenuLink>}
              <PrefChoices b={b} category={s.category} />
            </>}>
            <WeekRows s={s} go={go} botName={botName} asks={asks} />
          </Section>
        ))}
    </div>
  )
}

function WeekRows({ s, go, botName, asks }: { s: BriefingSection; go: (g: BriefingGo) => void; botName: (id: number) => string; asks: Inbox['approvals'] }) {
  const titleOf = (it: BriefingSection['items'][number]) => { const a = asks.find(x => `approval-${x.id}` === it.key); return a ? askTitle(a) : it.title }
  if (!s.items.length) return <p className="today-quiet-line">{s.empty}</p>
  return (
    <>
      <ul className="today-list">
        {s.items.map(it => (
          <li key={it.key}>
            <Item tone={it.tone} onClick={() => go(it.go)} testid="briefing-item" data={{ 'data-key': it.key }}
              lead={it.bot_id != null ? <Avatar id={it.bot_id} name={botName(it.bot_id)} size={28} still /> : <span className="today-glyph" aria-hidden="true"><Icon name="check" size={15} /></span>}
              title={titleOf(it)} desc={`${it.detail}${it.at != null ? ' · ' + ago(it.at) : ''}`} />
          </li>
        ))}
      </ul>
      {s.more > 0 && (s.all
        ? <button type="button" className="today-reveal" onClick={() => go(s.all!)}>See {s.more} more<Icon name="chevron" size={13} /></button>
        : <p className="today-more-note">and {s.more} more</p>)}
    </>
  )
}

// ---------------- pieces ----------------

/** A row that opens what it's about. */
function Item({ tone, lead, title, desc, onClick, testid, data }: {
  tone?: Tone; lead: ReactNode; title: string; desc?: string; onClick: () => void; testid: string; data?: Record<string, string | number>
}) {
  return (
    <button type="button" className={'today-item' + (tone ? ' tone-' + tone : '')} onClick={onClick} data-testid={testid} {...data}>
      <span className="today-item-lead">{lead}</span>
      <span className="today-item-main">
        <span className="today-item-title">{title}</span>
        {desc && <span className="today-item-desc">{desc}</span>}
      </span>
      <span className="today-item-go"><Icon name="chevron" size={13} /></span>
    </button>
  )
}

/** Late in the day: one row for tomorrow that opens to show what's planned. */
function Tomorrow({ items, more, go }: { items: BriefingSection['items']; more: number; go: (g: BriefingGo) => void }) {
  const [open, setOpen] = useState(false)
  const id = useId()
  return (
    <div className="today-tomorrow">
      <button type="button" className="today-item" aria-expanded={open} aria-controls={id} onClick={() => setOpen(o => !o)} data-testid="today-tomorrow">
        <span className="today-item-lead"><span className="today-glyph" aria-hidden="true"><Icon name="moon" size={15} /></span></span>
        <span className="today-item-main"><span className="today-item-title">Tomorrow: {items.length + more} planned</span></span>
        <span className="today-item-go"><Icon name="down" size={13} className={open ? 'up' : ''} /></span>
      </button>
      {open && (
        <ul className="today-list nested" id={id}>
          {items.map(it => (
            <li key={it.key}>
              <Item onClick={() => go(it.go)} testid="today-tomorrow-item" data={{ 'data-key': it.key }}
                lead={<span className="today-when-sm">{it.at != null ? time(new Date(it.at * 1000)) : ''}</span>}
                title={it.title} desc={it.detail} />
            </li>
          ))}
          {more > 0 && <li><p className="today-more-note">and {more} more</p></li>}
        </ul>
      )}
    </div>
  )
}

/** A section: its title, and every control it has in one ⋯ menu. */
function Section({ title, note, menu, testid, cls, id, headRef, children }: {
  title: string; note?: string; menu: ReactNode; testid: string; cls: string; id?: string; headRef?: Ref<HTMLHeadingElement>; children: ReactNode
}) {
  const auto = useId(), h = id ?? auto
  const [open, setOpen] = useState(false)
  const wrap = useRef<HTMLDivElement>(null)
  // The menu closes on Escape (focus back on ⋯) and when focus or a press goes elsewhere.
  useEffect(() => {
    if (!open) return
    const away = (e: Event) => { if (!wrap.current?.contains(e.target as Node)) setOpen(false) }
    document.addEventListener('pointerdown', away)
    document.addEventListener('focusin', away)
    return () => { document.removeEventListener('pointerdown', away); document.removeEventListener('focusin', away) }
  }, [open])
  return (
    <section className={'today-section ' + cls} aria-labelledby={h + '-h'} data-testid={testid}>
      <div className="today-section-head" ref={wrap} onKeyDown={e => { if (e.key === 'Escape' && open) { e.stopPropagation(); setOpen(false); wrap.current?.querySelector<HTMLButtonElement>('.today-menu-btn')?.focus() } }}>
        <h2 id={h + '-h'} ref={headRef} tabIndex={-1}>{title}</h2>
        {note && <span className="today-note">{note}</span>}
        <button type="button" className="today-menu-btn" aria-expanded={open} aria-controls={h + '-menu'} aria-label={`${title}: options`}
          onClick={() => setOpen(o => !o)} data-testid={`${testid}-menu`}>
          <Icon name="more" size={18} />
        </button>
        {open && <div className="today-menu" id={h + '-menu'} role="group" aria-label={`${title} options`}>{menu}</div>}
      </div>
      {children}
    </section>
  )
}

function MenuLink({ onClick, testid, children }: { onClick: () => void; testid?: string; children: ReactNode }) {
  return <button type="button" className="today-menu-link" onClick={onClick} data-testid={testid}>{children}<Icon name="chevron" size={13} /></button>
}

/** The first few, and the rest a press away. */
function Reveal({ rows, show, noun, testid }: { rows: Row[]; show: number; noun: string; testid: string }) {
  const [open, setOpen] = useState(false)
  const id = useId()
  const rest = rows.length - show
  // One extra isn't worth a button: show it.
  const shown = open || rest <= 1 ? rows : rows.slice(0, show)
  return (
    <>
      <ul className="today-list" id={id}>
        {shown.map(r => <li key={r.key}>{r.node}</li>)}
      </ul>
      {rest > 1 && (
        <button type="button" className="today-reveal" aria-expanded={open} aria-controls={id} onClick={() => setOpen(o => !o)} data-testid={testid}>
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
      <button type="button" className="btn" onClick={retry}>Try again</button>
    </div>
  )
}

