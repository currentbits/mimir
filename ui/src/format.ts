// Plain helpers: bot pigments and human-friendly time/schedule text.
import type { Projection } from './types'

// ---------------- bots: a pigment each ----------------

/** Muted pigments that hold up in light and dark. A bot keeps its colour (by id) for life, unless you pick one. */
export const PIGMENTS = ['#C2614A', '#4A6FC4', '#5E8F45', '#8160BE', '#BD8A2B', '#2E8F88', '#B5527D', '#5F6670', '#A86A3D', '#3D8DB5', '#8A8F3A', '#9C4F9E']

/** How a bot's creature looks, if you chose: any part left out comes from its id. */
export type Look = { shape?: string; eyes?: string; extra?: string; color?: string }
const looks = new Map<number, Look>()
/** The bots' chosen looks (from the bots list), so every avatar of a bot shows the same creature. */
export function setLooks(bots: { id: number; look?: string }[]) {
  looks.clear()
  for (const b of bots) {
    try { if (b.look) looks.set(b.id, JSON.parse(b.look)) } catch { /* an unreadable look: the default one */ }
  }
}
export const lookOf = (id: number): Look | undefined => looks.get(id)
export const pigment = (id: number, look = looks.get(id)) => look?.color ?? PIGMENTS[(Math.max(id, 1) - 1) % 8]

/** A saved comparison's pending changes, in Library and in search results. */
export function trackerCounts(t: { unreviewed: number; starred_changes: number }) {
  return t.unreviewed ? `${t.unreviewed} to review` + (t.starred_changes ? ` · ${t.starred_changes} starred` : '') : 'No changes'
}

// ---------------- time & schedule text ----------------

// Formatters are made once: toLocale*String builds a new one on every call, which is most of a long chat's render.
const fmt = (o: Intl.DateTimeFormatOptions) => new Intl.DateTimeFormat(undefined, o)
const HM = fmt({ hour: 'numeric', minute: '2-digit' }), WEEKDAY = fmt({ weekday: 'long' }), WD = fmt({ weekday: 'short' })
const LONG = fmt({ weekday: 'long', day: 'numeric', month: 'long' }), LONG_Y = fmt({ weekday: 'long', day: 'numeric', month: 'long', year: 'numeric' })
const SHORT = fmt({ weekday: 'short', day: 'numeric', month: 'short' }), FULL_TIME = fmt({ dateStyle: 'medium', timeStyle: 'short' })

export const time = (d: Date) => HM.format(d)
const sameDay = (a: Date, b: Date) => a.toDateString() === b.toDateString()

/** "just now", "12 min ago", "3 h ago", "Yesterday 14:05", "Mon 9 Oct" */
/** "Today", "Yesterday", "Monday", then "Monday 28 September". */
export function dayLabel(ts: number) {
  const d = new Date(ts * 1000), now = new Date()
  const days = Math.round((new Date(now.toDateString()).getTime() - new Date(d.toDateString()).getTime()) / 86400000)
  if (days === 0) return 'Today'
  if (days === 1) return 'Yesterday'
  if (days < 7) return WEEKDAY.format(d)
  return (d.getFullYear() === now.getFullYear() ? LONG : LONG_Y).format(d)
}

export const mmss = (s: number) => `${Math.floor(s / 60)}:${String(Math.floor(s % 60)).padStart(2, '0')}`
export const fullTime = (ts: number) => FULL_TIME.format(new Date(ts * 1000))

/** A routine's end: "Thu 30 Oct" when it's through that day (23:59), else the date and time. */
export function untilText(ts: number) {
  const d = new Date(ts * 1000)
  return d.getHours() === 23 && d.getMinutes() === 59 ? SHORT.format(d) : FULL_TIME.format(d)
}

export function ago(ts: number) {
  const s = Date.now() / 1000 - ts
  const d = new Date(ts * 1000)
  if (s < 45) return 'just now'
  if (s < 3600) return `${Math.round(s / 60)} min ago`
  if (s < 6 * 3600) return `${Math.round(s / 3600)} h ago`
  const now = new Date()
  if (sameDay(d, now)) return `Today ${time(d)}`
  const y = new Date(now); y.setDate(now.getDate() - 1)
  if (sameDay(d, y)) return `Yesterday ${time(d)}`
  return SHORT.format(d)
}

/** "in 20 min", "today 19:00", "tomorrow 08:30", "Mon 08:30" (reads after "Next run") */
export function ahead(ts: number) {
  const s = ts - Date.now() / 1000
  const d = new Date(ts * 1000)
  if (s < 60) return 'in a moment'
  if (s < 3600) return `in ${Math.round(s / 60)} min`
  const now = new Date()
  if (sameDay(d, now)) return `today ${time(d)}`
  const t = new Date(now); t.setDate(now.getDate() + 1)
  if (sameDay(d, t)) return `tomorrow ${time(d)}`
  return `${WD.format(d)} ${time(d)}`
}

// The scheduler's weekday numbers start at 1 on Sunday. The picker starts on Monday.
const CRON_WEEK = ['Sun', 'Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat']
export const WEEK = [...CRON_WEEK.slice(1), 'Sun']
const FULL: Record<string, string> = { Mon: 'Monday', Tue: 'Tuesday', Wed: 'Wednesday', Thu: 'Thursday', Fri: 'Friday', Sat: 'Saturday', Sun: 'Sunday' }
export const fullDay = (d: string) => FULL[d] ?? d

function dayIndex(day: string) {
  if (/^[1-7]$/.test(day)) return Number(day) - 1
  const name = day.toLowerCase()
  if (name === 'tues' || name === 'thurs') return CRON_WEEK.indexOf(name === 'tues' ? 'Tue' : 'Thu')
  return CRON_WEEK.findIndex(d => d.toLowerCase() === name || FULL[d].toLowerCase() === name)
}

/** The fixed-time weekly schedules the picker can edit. Leave more complex expressions in Custom. */
export function clockSchedule(cron: string) {
  const match = cron.trim().match(/^(\d{1,2})\s+(\d{1,2})\s+\*\s+\*\s+(\S+)$/)
  if (!match || +match[1] > 59 || +match[2] > 23) return null
  const time = `${match[2].padStart(2, '0')}:${match[1].padStart(2, '0')}`
  if (match[3] === '*') return { time, mode: 'daily' as const, days: WEEK }
  const selected = new Set<string>()
  for (const part of match[3].split(',')) {
    const [start, end = start, more] = part.split('-')
    const first = dayIndex(start), last = dayIndex(end)
    if (more !== undefined || first < 0 || last < first || /^\d/.test(start) !== /^\d/.test(end)) return null
    for (let i = first; i <= last; i++) selected.add(CRON_WEEK[i])
  }
  const days = WEEK.filter(d => selected.has(d))
  const mode = days.length === 7 ? 'daily' : days.length === 1 ? 'weekly'
    : days.join() === 'Mon,Tue,Wed,Thu,Fri' ? 'weekdays' : days.join() === 'Sat,Sun' ? 'weekends' : 'days'
  return { time, mode, days } as const
}

/** A calendar routine's next_fire while no matching event is coming up (db::IDLE). */
export const IDLE = 4_102_444_800

/** Cron → plain words for the common shapes; anything else is shown as-is. */
export function schedule(cron: string): string {
  if (cron.trim() === 'webhook') return 'When its webhook is called'
  if (cron.trim().startsWith('mail:')) return `When an email matches ${cron.trim().slice(5).trim()}`
  if (cron.trim().startsWith('slack:')) return `When a Slack message matches ${cron.trim().slice(6).trim()}`
  if (cron.trim().startsWith('github:')) return `On GitHub ${cron.trim().slice(7).trim() || 'events'}`
  const cal = cron.trim().match(/^calendar:(\d+)(?::(meetings|outside))?$/)
  if (cal) {
    const m = +cal[1], lead = m % 60 === 0 && m > 0 ? `${m / 60} hour${m === 60 ? '' : 's'}` : `${m} min`
    return `${lead} before each ${cal[2] === 'meetings' ? 'meeting with someone else' : cal[2] === 'outside' ? 'meeting with someone outside' : 'calendar event'}`
  }
  const f = cron.trim().split(/\s+/)
  if (f.length !== 5) return cron
  const [m, h, dom, mon, dow] = f
  const num = (x: string) => /^\d+$/.test(x)
  const every = (x: string) => x.match(/^\*\/(\d+)$/)?.[1]
  const clock = clockSchedule(cron)
  if (clock) {
    const { mode, days } = clock
    const range = dow.split('-')
    const list = range.length === 2 && !dow.includes(',') ? range.map(d => CRON_WEEK[dayIndex(d)]).join('–') : days.join(', ')
    const label = mode === 'daily' ? 'Every day' : mode === 'weekdays' ? 'Weekdays' : mode === 'weekends' ? 'Weekends'
      : mode === 'weekly' ? `Every ${fullDay(days[0])}` : list
    return `${label} at ${time(new Date(2000, 0, 1, +h, +m))}`
  }
  if (num(m) && num(h) && mon === '*' && num(dom) && dow === '*') return `Monthly on day ${dom} at ${time(new Date(2000, 0, 1, +h, +m))}`
  if (dom !== '*' || mon !== '*' || dow !== '*') return cron
  if (m === '0' && every(h)) return `Every ${every(h)} hours`
  if (m === '0' && h === '*') return 'Every hour'
  if (every(m) && h === '*') return `Every ${every(m)} minutes`
  return cron
}

export const tok = (n: number) => n >= 1e6 ? `${(n / 1e6).toFixed(1)}M` : n >= 1e3 ? `${(n / 1e3).toFixed(1)}k` : String(n)
export const usd = (n: number) => n < 0.01 && n > 0 ? '<$0.01' : `$${n.toFixed(2)}`

/** A monthly budget's amount in its unit: $4.20 or 1.2M tokens. */
export const amountOf = (unit: 'usd' | 'tokens', n: number) => unit === 'usd' ? usd(n) : `${tok(n)} tokens`

/** What a routine may use in a month, for its card (which has its schedule already): "About 504k tokens a month at this
 *  pace"; null before a run or rehearsal, or without a schedule. */
export function monthText(p?: Projection | null): string | null {
  if (!p || p.basis === 'none' || p.runs_month == null) return null
  const month = p.month_usd != null ? usd(p.month_usd) : `${tok(p.month_tokens ?? 0).replace('.0', '')} tokens`
  return `About ${month} a month ${p.basis === 'runs' ? 'at this pace' : 'at its rehearsal’s use'}`
}

/** "Runs 48 times a day, about $0.90 a month at the last runs' average": from real numbers only, none before a run
 *  or rehearsal. `perRun`: also the cost of one run when it has no schedule (the routine card already says it). */
export function costText(p?: Projection | null, perRun = true): string | null {
  if (!p || p.basis === 'none') return null
  const at = p.basis === 'runs' ? (p.runs === 1 ? 'at the last run’s use' : 'at the last runs’ average') : 'at this rehearsal’s use'
  const each = p.per_run_usd != null ? usd(p.per_run_usd) : `${tok(p.per_run)} tokens`
  if (p.runs_month == null) return perRun ? `About ${each} a run, ${at}` : null
  const n = p.runs_month, perDay = n / 30, perWeek = n * 7 / 30
  const times = (k: number) => { const r = Math.round(k); return r <= 1 ? 'once' : r === 2 ? 'twice' : `${r} times` }
  const often = perDay >= 0.95 ? `${times(perDay)} a day` : perWeek >= 0.95 ? `${times(perWeek)} a week` : `${times(n)} a month`
  const month = p.month_usd != null ? usd(p.month_usd) : `${tok(p.month_tokens ?? 0)} tokens`
  return `Runs ${often}, about ${month} a month ${at}`
}
