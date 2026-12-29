import { useContext, useEffect, useRef, useState } from 'react'
import { LoadingRows } from '../foundation'
import { invoke } from '../api'
import { ago, tok, usd } from '../format'
import { Markdown, splitSent } from '../markdown'
import { MARK } from '../chart.core'
import { ask, Avatar, Empty, Icon } from '../ui'
import { when, useLoad, Bots, RUN_DOT } from '../shared'
import type { Run, Routine } from '../types'
import { explainRun, RunExplanation, type ToolCall } from './run-explanation'
import { failure } from './recovery'
import { markRead } from './routine-advice'

type Totals = { runs: number; errors: number; tokens_in: number; tokens_out: number; cost_usd: number }

/** What started a run, in a word or two. */
export const RUN_TITLE: Record<Run['trigger'], string> = { message: 'Reply', meeting: 'Meeting question', project: 'Project request', routine: 'Routine', rehearsal: 'Rehearsal', tidy: 'Memory tidy-up', delegated: 'Task from another bot', reported: 'Report on a handed-over task', import: 'Memory import', know_me: 'Getting to know you', check: 'Checked a suggestion', catch_up: 'Chat title' }

/** Runs Mimir does for itself rather than for something asked (the server's HOUSEKEEPING): Activity tucks them away. */
export const HOUSEKEEPING = new Set<Run['trigger']>(['tidy', 'catch_up', 'import', 'check', 'know_me'])

/** What kind of run it was: "Reply", "Quiet check · Weekdays at 8:30 AM", "Task from Scout". A deleted routine keeps its number. */
export function runKind(r: Run, routine?: Routine, botName?: (id: number) => string): string {
  if (r.trigger === 'delegated' && r.parent_bot != null && botName) return `Task from ${botName(r.parent_bot)}`
  if (r.trigger !== 'routine') return RUN_TITLE[r.trigger]
  return routine ? `${routine.quiet ? 'Quiet check' : routine.followup ? 'Follow-up' : routine.once ? 'One-off' : 'Routine'} · ${when(routine)}` : `Routine #${r.routine_id}`
}

/** A run's title as one plain line: what it was asked (the person's message, the task, the routine's prompt, as the
 *  server cuts it), else what kind of run it was. Today's Finished rows and Inbox's failed ones can use it too. */
export const runTitle = (r: Run, routine?: Routine, botName?: (id: number) => string) => r.asked || runKind(r, routine, botName)

/** The start of a reply as one plain line: no Markdown marks, links as their words, no tables or sent-file lines. */
const replyLine = (text: string) => splitSent(text)[0].split('\n').filter(l => !l.trim().startsWith('|') && !l.trim().startsWith(MARK)).join('\n')
  .replace(/```[\s\S]*?```/g, ' ').replace(/!?\[([^\]]*)\]\([^)]*\)/g, '$1')
  .replace(/^\s{0,3}(#{1,6}|>|[-*+]|\d+\.)\s+/gm, '').replace(/[*_`~]+/g, '').replace(/\s+/g, ' ').trim().slice(0, 240)

const STOPPED = ['Stopped by you', 'Paused']

/** What came of a run, in a few words: the start of its reply, what went wrong, "Nothing new", "Working…". */
export function runOutcome(r: Run): { text: string; bad?: boolean } {
  const err = r.error?.trim()
  if (r.status === 'running') return { text: 'Working…' }
  if (r.status === 'unchanged') return { text: 'Nothing new' }
  if (r.status === 'error' && err === 'Paused') return { text: 'Its bot was paused before it finished' }
  if (r.status === 'error' && err === 'Stopped by you') return { text: r.trigger === 'message' ? 'You stopped it' : 'Stopped before it finished' }
  if (r.status !== 'ok' || r.delivered?.startsWith('not sent')) return { text: failure(r.error, r.status, r.delivered).title, bad: true }
  if (r.reply == null) return { text: 'Done' }
  return { text: replyLine(r.reply) || 'Nothing new' }
}

export function ActivityView({ chatId, initialRun }: { chatId: number; initialRun?: number }) {
  const runs = useLoad(() => invoke<Run[]>('runs', { chatId, runId: initialRun }), [chatId, initialRun], 3000)
  const routines = useLoad(() => invoke<Routine[]>('routines', { chatId }), [chatId], 30000)
  const totals = useLoad(() => invoke<Totals>('run_totals', { chatId }), [chatId], 10000)
  const [open, setOpen] = useState<number | null>(initialRun ?? null)
  const [chores, setChores] = useState(false)
  const target = useRef<HTMLButtonElement>(null)
  const found = runs.data?.some(r => r.id === initialRun)
  useEffect(() => {
    if (!initialRun || !found) return
    // Opened straight to a routine's result (from Today, the briefing, a link or a notification): that's reading it.
    if (runs.data?.find(r => r.id === initialRun)?.trigger === 'routine') void markRead(chatId, initialRun).catch(() => {})
    target.current?.focus({ preventScroll: true })
    target.current?.scrollIntoView({ block: 'center' })
  }, [initialRun, found]) // eslint-disable-line react-hooks/exhaustive-deps -- once, when it's found
  const botOf = useContext(Bots)
  const name = (id: number) => botOf(id).name
  const list = runs.data ?? []
  const t = totals.data
  if (!runs.data) return runs.error
    ? <p role="alert" className="error">{runs.error} <button className="btn btn-sm" onClick={runs.reload}>Retry</button></p>
    : <LoadingRows label="Loading activity" />
  if (!list.length) return <Empty icon="activity" title="No activity yet">Each thing you ask here, and each routine, shows up with what came of it.</Empty>
  // Housekeeping stays tucked away unless asked for, or a link points at one of its runs.
  const chore = list.filter(r => HOUSEKEEPING.has(r.trigger))
  const choreFailed = chore.filter(r => r.status === 'missed' || r.status === 'error' && !STOPPED.includes(r.error?.trim() ?? '')).length
  const shown = chores ? list : list.filter(r => !HOUSEKEEPING.has(r.trigger) || r.id === initialRun)
  return (
    <>
      <div className="page-head"><div><h1 className="display">Activity</h1>
        <p className="lead">What was asked in this chat, and what came of it.</p></div></div>
      {initialRun && !found && <p role="status" className="hint">That run is no longer in this chat’s history.</p>}
      {t && t.runs > 0 && (
        <p className="activity-totals" data-testid="activity-totals">
          30 days: {t.runs} {t.runs === 1 ? 'run' : 'runs'}{t.errors ? <span className="bad">, {t.errors} failed</span> : null} · {tok(t.tokens_in + t.tokens_out)} tokens · <span title="What it would cost at API prices">{usd(t.cost_usd)}<span className="run-sr"> at API prices</span></span>
        </p>
      )}
      {shown.length ? (
        <div className="group">
          {shown.map(r => {
            const b = botOf(r.bot_id)
            const routine = routines.data?.find(x => x.id === r.routine_id)
            const kind = runKind(r, routine, name)
            const title = r.asked || kind
            const out = runOutcome(r)
            return (
              <div key={r.id} className="run">
                <button ref={r.id === initialRun ? target : undefined} data-run={r.id} className="runrow" onClick={() => { if (open !== r.id && r.trigger === 'routine') void markRead(chatId, r.id).catch(() => {}); setOpen(open === r.id ? null : r.id) }} aria-expanded={open === r.id}>
                  <span className={'dot ' + RUN_DOT[r.status]} />
                  <span className="run-t">
                    <b>{title}</b>
                    <span className={'run-out' + (out.bad ? ' bad' : '')}>{out.text}</span>
                    <small>{title !== kind && <>{kind} · </>}<Avatar id={b.id} name={b.name} size={14} still /> {b.name} · {ago(r.started_at)}</small>
                  </span>
                  <Icon name="chevron" size={14} />
                </button>
                {open === r.id && <RunDetail run={r} title={kind} routine={routine} routinesKnown={!!routines.data} asker={r.parent_bot != null ? name(r.parent_bot) : null} />}
              </div>
            )
          })}
        </div>
      ) : (
        <p className="hint" data-testid="activity-only-housekeeping">Nothing asked here yet: so far only Mimir’s own housekeeping, such as tidying memory and naming this chat.</p>
      )}
      {chore.length > 0 && (
        <button type="button" className="btn btn-sm btn-ghost activity-chores" aria-expanded={chores} onClick={() => setChores(!chores)} data-testid="activity-housekeeping">
          {chores ? 'Hide housekeeping' : `Show housekeeping (${chore.length})`}{choreFailed > 0 && <span className="bad"> · {choreFailed} failed</span>}
        </button>
      )}
      <ClearHistory chatId={chatId} onDone={() => runs.reload()} />
    </>
  )
}

/** Delete this chat's conversation and run log (memories and routines stay). */
function ClearHistory({ chatId, onDone }: { chatId: number; onDone: () => void }) {
  const [msg, setMsg] = useState<string | null>(null)
  const clear = async () => {
    if (!await ask('Delete this chat’s history: the conversation, the run log and what each action did, corrections, and the AI apps’ own copies? Memories and routines stay.', 'Delete history', true)) return
    invoke<number>('clear_history', { chatId }).then(n => { setMsg(`Deleted (${n} messages).`); onDone() }, e => setMsg(String(e)))
  }
  return (
    <p className="hint clear-history">
      <button type="button" className="btn btn-sm btn-ghost btn-danger" onClick={clear}><Icon name="trash" size={13} />Delete this chat’s history</button>
      {msg && <span>{msg}</span>}
    </p>
  )
}

function RunDetail({ run, title, routine, routinesKnown, asker }: { run: Run; title: string; routine?: Routine; routinesKnown: boolean; asker: string | null }) {
  const calls = useLoad(() => invoke<ToolCall[]>('tool_calls', { runId: run.id }), [run.id], 3000)
  const items = calls.data ?? []
  const [stop, setStop] = useState<string | null>(null)
  const why = explainRun(run, { title, routine, routinesKnown, calls: calls.data ?? undefined, asker })
  return (
    <div className="run-detail" data-testid="run-detail">
      <RunExplanation run={run} explanation={why} />
      {run.status === 'running' && run.trigger === 'message' && (
        <div className="run-stop">
          <button className="btn btn-sm" disabled={stop === 'Stopping…'} onClick={() => { setStop('Stopping…'); invoke<unknown>('stop_run', { id: run.id }).then(r => setStop(r === false ? 'It had already finished.' : 'Stopped.'), e => setStop(String(e))) }}>
            <Icon name="x" size={13} />Stop this reply</button>
          {stop && stop !== 'Stopping…' && <span className="hint">{stop}</span>}
        </div>
      )}
      {/* The explanation says why it failed, missed or stopped; the log's own words are in its Details. */}
      {run.status === 'ok' && run.reply?.trim() && (
        <div className="run-reply" data-testid="run-reply"><div className="run-reply-label">{run.trigger === 'message' || run.trigger === 'project' ? 'Replied' : 'Said'}</div><div className="msg-body"><Markdown text={run.reply} /></div></div>
      )}
      {calls.error && <p role="alert" className="error">Couldn’t load its steps: {calls.error} <button className="btn btn-sm" onClick={calls.reload}>Retry</button></p>}
      {items.length > 0 && <h4 className="run-steps-title">Steps</h4>}
      {items.length > 0 && (
        <ol className="timeline" data-testid="run-steps">
          {items.map(c => (
            <li key={c.id} className={c.ok ? 'ok' : 'failed'}>
              <div className="tl-sum">{c.summary}{c.decision === 'plan' || c.decision === 'grant' ? <span className="badge">{c.decision === 'plan' ? 'In your plan' : 'Your grant'}</span>
                : c.decision !== 'allow' && <span className={'badge ' + (c.decision === 'ask' || c.decision === 'loop' || c.decision === 'approved later' ? 'pending' : c.decision === 'rehearsal' ? '' : 'danger')}>{c.decision === 'ask' || c.decision === 'loop' ? 'Asked you' : c.decision === 'approved later' ? 'Approved later' : c.decision === 'rehearsal' ? 'Rehearsal' : 'Blocked'}</span>}</div>
              <div className="tl-res">{c.result}</div>
            </li>
          ))}
        </ol>
      )}
    </div>
  )
}
