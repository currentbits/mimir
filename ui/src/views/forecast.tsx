import { useContext, useId, useState } from 'react'
import { invoke } from '../api'
import { fullTime } from '../format'
import { Group, Icon } from '../ui'
import { useLoad, Bots } from '../shared'
import './forecast.css'

type CapUse = { cap: number | null; used: number; projected: number; waived: boolean; status: 'ok' | 'near' | 'will_reach' | 'over' | 'waived' | 'none' }
type DayUse = { day: string; start: number; routines: number; other: number; total: number }
type RoutineUse = CapUse & {
  id: number; bot_id: number; chat_id: number; title: string; cron: string; paused: boolean; held: boolean; held_until: number | null
  runs: number; per_run: number | null; per_run_guess: boolean; runs_left: number; global_cap: number | null; own_cap: number | null
}
type Warning = { level: 'info' | 'warn' | 'over'; kind: string; text: string; routine_id: number | null; bot_id: number | null }
export type Forecast = {
  now: number; day_start: number; day_end: number
  caps: { routine: number | null; bot: number | null; day: number | null; person: number | null }
  today: { used: number; routines: number; other: number; projected: number; projected_routines: number; projected_other: number; left: number }
  history: DayUse[]; avg_7d: number; avg_prev_7d: number; month_estimate: number
  all: CapUse; bots: (CapUse & { bot_id: number; held: boolean })[]; routines: RoutineUse[]
  other_chats_today: number; estimated_runs: number; warnings: Warning[]
}

/** Tokens, short: 950 · 4.2k · 38k · 1.2M. */
function tok(n: number) {
  if (n >= 1e6) return `${(n / 1e6).toFixed(1)}M`
  if (n >= 1e4) return `${Math.round(n / 1e3)}k`
  if (n >= 1e3) return `${(n / 1e3).toFixed(1)}k`
  return String(Math.max(0, Math.round(n)))
}

const STATUS: Record<CapUse['status'], string> = {
  ok: 'Within its cap', near: 'Close to its cap', will_reach: 'On course to reach its cap', over: 'Reached its cap', waived: 'Let go on today', none: 'No cap',
}

const dayName = (d: string) => new Date(`${d}T12:00:00`).toLocaleDateString(undefined, { weekday: 'short', day: 'numeric', month: 'short' })

/** Used so far, where today should end, and the cap: one bar. Over the cap, the bar is scaled to what's projected. */
function CapBar({ u, label, testid }: { u: CapUse; label: string; testid?: string }) {
  const top = Math.max(u.cap ?? 0, u.projected, u.used, 1)
  const pct = (n: number) => `${Math.min(100, (n / top) * 100)}%`
  const said = `${label}: ${tok(u.used)} used, about ${tok(u.projected)} by midnight${u.cap ? ` of a ${tok(u.cap)} cap` : ', no cap'}. ${STATUS[u.status]}.`
  return (
    <div className={`fc-bar s-${u.status}`} role="img" aria-label={said} data-testid={testid} data-status={u.status}>
      <span className="fc-bar-proj" style={{ width: pct(u.projected) }} />
      <span className="fc-bar-used" style={{ width: pct(u.used) }} />
      {u.cap ? <span className="fc-bar-cap" style={{ left: pct(u.cap) }} /> : null}
    </div>
  )
}

function History({ f }: { f: Forecast }) {
  const top = Math.max(1, ...f.history.map(d => d.total))
  const last = f.history.length - 1
  return (
    <div className="fc-history" data-testid="forecast-history">
      <ol className="fc-days" aria-label={`Tokens a day, last ${f.history.length} days`}>
        {f.history.map((d, i) => {
          const label = `${i === last ? 'Today' : dayName(d.day)}: ${tok(d.total)} (routines ${tok(d.routines)}, replies and other ${tok(d.other)})`
          return (
            <li key={d.day} className={'fc-day' + (i === last ? ' today' : '')} title={label} aria-label={label} data-testid={`forecast-day-${d.day}`}>
              <span className="fc-day-stack" style={{ height: `${(d.total / top) * 100}%` }}>
                <span className="fc-day-other" style={{ flexGrow: d.other }} />
                <span className="fc-day-routines" style={{ flexGrow: d.routines }} />
              </span>
            </li>
          )
        })}
      </ol>
      <div className="fc-legend" aria-hidden="true">
        <span><i className="fc-key routines" />Routines</span><span><i className="fc-key other" />Replies &amp; other</span>
        <span className="fc-legend-end">{dayName(f.history[0]?.day ?? '')} – today</span>
      </div>
    </div>
  )
}

/** A routine's own daily budget: tighter than "Each routine" only. Saved when you leave the field. */
function Budget({ r, onSaved }: { r: RoutineUse; onSaved: (f: Forecast) => void }) {
  const [err, setErr] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  const errId = useId()
  const set = (cap: number | null) => {
    setBusy(true)
    invoke<Forecast>('forecast', { routine_id: r.id, cap }).then(f => { setErr(null); onSaved(f) }, e => setErr(String(e))).finally(() => setBusy(false))
  }
  const check = (raw: string) => {
    const v = raw.trim()
    if (!v) { if (r.own_cap) set(null); else setErr(null); return }
    const k = Number(v)
    if (!Number.isFinite(k) || k <= 0) return setErr('A budget is a number of k tokens above 0.')
    const n = Math.round(k * 1000)
    if (!Number.isSafeInteger(n) || n < 1 || n > 1e12) return setErr('Enter 0.001 to 1,000,000,000 thousand tokens.')
    if (r.global_cap && n > r.global_cap) return setErr(`It can only be tighter than Each routine (${tok(r.global_cap)}).`)
    if (n !== r.own_cap) set(n)
    else setErr(null)
  }
  return (
    <div className="fc-budget">
      <label className="fc-budget-field">
        <span className="sr-only">Daily budget for “{r.title}”, in thousands of tokens</span>
        <input key={r.own_cap ?? 'none'} className="input mono" type="number" inputMode="decimal" min={0.001} step={0.001} disabled={busy}
          max={r.global_cap ? r.global_cap / 1000 : undefined} placeholder={r.global_cap ? tok(r.global_cap) : 'None'}
          defaultValue={r.own_cap ? r.own_cap / 1000 : ''} aria-invalid={!!err} aria-describedby={err ? errId : undefined}
          data-testid={`routine-budget-${r.id}`}
          onBlur={e => e.target.validity.badInput ? setErr('Enter a number.') : check(e.target.value)} onKeyDown={e => { if (e.key === 'Enter') (e.target as HTMLInputElement).blur() }} />
        <span className="hint" aria-hidden="true">k/day</span>
      </label>
      {r.own_cap !== null && (
        <button type="button" className="btn btn-sm btn-ghost fc-budget-clear" disabled={busy} onClick={() => set(null)}
          aria-label={`Remove the budget for “${r.title}”`} data-testid={`routine-budget-clear-${r.id}`}>
          <Icon name="x" size={13} />
        </button>
      )}
      {err && <p className="fc-budget-err" id={errId} role="alert" data-testid={`routine-budget-error-${r.id}`}>{err}</p>}
    </div>
  )
}

function RoutineRow({ r, onSaved }: { r: RoutineUse; onSaved: (f: Forecast) => void }) {
  const botOf = useContext(Bots)
  const per = r.per_run === null ? (r.per_run_guess ? 'no runs yet' : '—') : `~${tok(r.per_run)} a run`
  const state = r.paused ? 'paused' : r.held ? `on hold${r.held_until && r.held_until < 4e9 ? ` until ${fullTime(r.held_until)}` : ''}` : `${r.runs_left} more today`
  return (
    <li className={`fc-routine s-${r.status}`} data-testid={`forecast-routine-${r.id}`} data-status={r.status}>
      <div className="fc-routine-main">
        <div className="fc-routine-title">{r.title || 'Untitled routine'}</div>
        <div className="fc-routine-meta">
          {botOf(r.bot_id).name} · {state} · {per}{r.per_run_guess ? ' (guessed from your other routines)' : ''}
        </div>
        <CapBar u={r} label={r.title} />
        <div className="fc-routine-nums">
          <span>{tok(r.used)} today → ~{tok(r.projected)}</span>
          <span className={`fc-pill s-${r.status}`}>{r.cap ? `${STATUS[r.status]} · ${tok(r.cap)}${r.own_cap && r.cap === r.own_cap ? ' own' : ''}` : STATUS.none}</span>
        </div>
      </div>
      <Budget r={r} onSaved={onSaved} />
    </li>
  )
}

/** Settings → Usage forecast: tokens a day, where today is heading against the caps, each routine against its own. */
export function UsageForecast({ version = 0 }: { version?: number }) {
  const st = useLoad(() => invoke<Forecast>('forecast', {}), [version], 60000)
  const [saved, setResult] = useState<{ data: Forecast; base: Forecast | null; version: number } | null>(null)
  const setSaved = (data: Forecast) => setResult({ data, base: st.data, version })
  const botOf = useContext(Bots)
  const f = saved && saved.version === version && saved.base === st.data ? saved.data : st.data
  const note = 'Estimates use the last 14 days of activity and today’s remaining schedule. The day resets at midnight on the server. Cache reads count a tenth, as the caps count them. Nothing here calls the AI. Guest and incognito chats are counted in the totals but never named.'
  if (!f) {
    return (
      <Group title="Usage forecast" note={st.error ?? note}>
        <div className="row fc-loading" data-testid="usage-forecast" aria-busy="true">{st.error ? 'Couldn’t load the forecast.' : 'Working out the forecast…'}</div>
      </Group>
    )
  }
  const t = f.today
  const showBots = f.bots.length > 1 || f.caps.bot !== null
  return (
    <Group title="Usage forecast" note={note}>
      <div className="fc" data-testid="usage-forecast">
        <section className="fc-today" data-testid="forecast-today" aria-label="Today">
          <div className="fc-stats">
            <div className="fc-stat"><span className="fc-stat-v" data-testid="forecast-used">{tok(t.used)}</span><span className="fc-stat-l">used today</span></div>
            <div className="fc-stat"><span className="fc-stat-v" data-testid="forecast-projected">~{tok(t.projected)}</span><span className="fc-stat-l">by midnight</span></div>
            <div className="fc-stat"><span className="fc-stat-v">{f.caps.day ? tok(f.caps.day) : '—'}</span><span className="fc-stat-l">{f.caps.day ? 'all-bots cap' : 'no all-bots cap'}</span></div>
            <div className="fc-stat"><span className="fc-stat-v" data-testid="forecast-month">~{tok(f.month_estimate)}</span><span className="fc-stat-l">a month at this pace</span></div>
          </div>
          <CapBar u={f.all} label="All bots today" testid="forecast-all-bar" />
          <p className="fc-split">
            Routines {tok(t.routines)} → ~{tok(t.projected_routines)} · Replies &amp; other {tok(t.other)} → ~{tok(t.projected_other)}
            {f.other_chats_today > 0 && <> · of the routines, {tok(f.other_chats_today)} in guest or incognito chats</>}
            {' · '}7-day average {tok(f.avg_7d)}{f.avg_prev_7d > 0 && <> (week before {tok(f.avg_prev_7d)})</>}
          </p>
        </section>

        {f.warnings.length > 0 && (
          <ul className="fc-warnings" data-testid="forecast-warnings" aria-label="Forecast warnings">
            {f.warnings.map((w, i) => (
              <li key={i} className={`fc-warning l-${w.level}`} data-testid="forecast-warning" data-kind={w.kind} data-level={w.level}>
                <Icon name={w.level === 'info' ? 'activity' : 'alert'} size={14} />
                <span><span className="sr-only">{w.level === 'over' ? 'Reached: ' : w.level === 'warn' ? 'Warning: ' : 'Note: '}</span>{w.text}</span>
              </li>
            ))}
          </ul>
        )}

        <History f={f} />

        {showBots && (
          <section className="fc-bots" data-testid="forecast-bots" aria-label="Each bot today">
            <h4 className="fc-h">Each bot today{f.caps.bot ? ` · cap ${tok(f.caps.bot)}` : ''}</h4>
            <ul>
              {f.bots.map(b => (
                <li key={b.bot_id} className="fc-bot" data-testid={`forecast-bot-${b.bot_id}`} data-status={b.status}>
                  <span className="fc-bot-name">{botOf(b.bot_id).name}{b.held ? ' · on hold' : ''}</span>
                  <CapBar u={b} label={botOf(b.bot_id).name} />
                  <span className="fc-bot-nums">{tok(b.used)} → ~{tok(b.projected)}</span>
                </li>
              ))}
            </ul>
          </section>
        )}

        <section className="fc-routines" aria-label="Routines today">
          <h4 className="fc-h">
            Routines today{f.caps.routine ? ` · Each routine ${tok(f.caps.routine)}` : ''}
            <span className="fc-h-note">Set a smaller daily budget in thousands of tokens. After a run reaches the budget, the next run waits for midnight or your approval.</span>
          </h4>
          {f.routines.length === 0
            ? <p className="fc-empty" data-testid="forecast-no-routines">No routines in your own chats yet.</p>
            : <ul data-testid="forecast-routines">{f.routines.map(r => <RoutineRow key={r.id} r={r} onSaved={setSaved} />)}</ul>}
        </section>
      </div>
    </Group>
  )
}
