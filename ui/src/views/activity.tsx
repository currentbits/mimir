import { useContext, useEffect, useRef, useState } from 'react'
import { LoadingRows } from '../foundation'
import { invoke } from '../api'
import { ago, tok, usd } from '../format'
import { Markdown } from '../markdown'
import { ask, Avatar, Empty, Icon } from '../ui'
import { when, useLoad, Bots, RUN_DOT } from '../shared'
import type { Run, Routine } from '../types'
import { explainRun, RunExplanation, type ToolCall } from './run-explanation'

type Totals = { runs: number; errors: number; tokens_in: number; tokens_out: number; cost_usd: number }

export const RUN_TITLE: Record<Run['trigger'], string> = { message: 'Reply', project: 'Project request', routine: 'Routine', rehearsal: 'Rehearsal', tidy: 'Memory tidy-up', delegated: 'Task from another bot', reported: 'Report on a handed-over task', import: 'Memory import', know_me: 'Getting to know you', check: 'Checked a suggestion', catch_up: 'Chat title' }

/** "Quiet check · Weekdays at 8:30 AM"; a deleted routine keeps its number. */
const runTitle = (r: Run, routine?: Routine) =>
  r.trigger !== 'routine' ? RUN_TITLE[r.trigger] : routine ? `${routine.quiet ? 'Quiet check' : routine.followup ? 'Follow-up' : routine.once ? 'One-off' : 'Routine'} · ${when(routine)}` : `Routine #${r.routine_id}`

export function ActivityView({ chatId, initialRun }: { chatId: number; initialRun?: number }) {
  const runs = useLoad(() => invoke<Run[]>('runs', { chatId, runId: initialRun }), [chatId, initialRun], 3000)
  const routines = useLoad(() => invoke<Routine[]>('routines', { chatId }), [chatId], 30000)
  const totals = useLoad(() => invoke<Totals>('run_totals', { chatId }), [chatId], 10000)
  const [open, setOpen] = useState<number | null>(initialRun ?? null)
  const target = useRef<HTMLButtonElement>(null)
  const found = runs.data?.some(r => r.id === initialRun)
  useEffect(() => {
    if (!initialRun || !found) return
    target.current?.focus({ preventScroll: true })
    target.current?.scrollIntoView({ block: 'center' })
  }, [initialRun, found])
  const botOf = useContext(Bots)
  const list = runs.data ?? []
  const t = totals.data
  if (!runs.data) return runs.error
    ? <p role="alert" className="error">{runs.error} <button className="btn btn-sm" onClick={runs.reload}>Retry</button></p>
    : <LoadingRows label="Loading activity" />
  if (!list.length) return <Empty icon="activity" title="No activity yet">Each reply, routine and tidy-up shows up here with its model, tokens, cost and every tool it used.</Empty>
  return (
    <>
      <div className="page-head"><div><h1 className="display">Activity</h1>
        <p className="lead">Recent runs in this chat, with totals for the last 30 days.</p></div></div>
      {initialRun && !found && <p role="status" className="hint">That run is no longer in this chat’s history.</p>}
      {t && (
        <dl className="stats" aria-label="Last 30 days">
          <div className="stat"><dt>AI runs</dt><dd>{t.runs}{t.errors ? <small className="bad"> · {t.errors} failed</small> : null}</dd></div>
          <div className="stat"><dt>Tokens in → out</dt><dd>{tok(t.tokens_in)} <small aria-hidden="true">→</small> {tok(t.tokens_out)}</dd></div>
          <div className="stat"><dt>API-equivalent cost</dt><dd>{usd(t.cost_usd)}</dd></div>
        </dl>
      )}
      {/* No run used a tool: the Tools column goes, and the run gets its width. */}
      <div className={'group' + (list.some(r => r.tool_calls) ? '' : ' no-tools')}>
        {list.length > 0 && <div className="runhead" aria-hidden="true"><span /><span>Run</span><span>Bot</span><span className="num">Tokens in → out</span><span className="num">Cost</span><span className="num">Tools</span><span /></div>}
        {list.map(r => {
          const b = botOf(r.bot_id)
          const routine = routines.data?.find(x => x.id === r.routine_id)
          // A handed-over task names the bot that asked for it.
          const asker = r.parent_run ? list.find(x => x.id === r.parent_run) : undefined
          const title = asker ? `Task from ${botOf(asker.bot_id).name}` : runTitle(r, routine)
          return (
            <div key={r.id} className="run">
              <button ref={r.id === initialRun ? target : undefined} data-run={r.id} className="runrow" onClick={() => setOpen(open === r.id ? null : r.id)} aria-expanded={open === r.id}>
                <span className={'dot ' + RUN_DOT[r.status]} />
                <span className="run-t" title={routine?.prompt}><b>{title}</b>
                  <small>{ago(r.started_at)}{r.status === 'error' ? ' · failed' : r.status === 'missed' ? ' · missed' : r.status === 'unchanged' ? ' · unchanged, no AI run' : r.ended_at ? ` · ${r.ended_at - r.started_at}s` : ' · running'}{r.model && r.status !== 'unchanged' ? ` · ${r.model}` : ''}{r.delivered ? ` · ${r.delivered.startsWith('not sent') ? 'not sent' : r.delivered}` : ''}</small></span>
                <span className="run-bot"><Avatar id={b.id} name={b.name} size={20} still /><span>{b.name}</span></span>
                <span className="num">{r.status === 'running' ? '…' : r.status === 'error' || r.status === 'missed' || r.status === 'unchanged' ? '—' : <span title={r.estimated ? 'Estimated from the text: this AI doesn’t say what it used' : r.cache_read || r.cache_write ? `${tok(r.cache_read ?? 0)} of the input came from the AI’s cache, ${tok(r.cache_write ?? 0)} was written to it` : undefined}>{r.estimated ? '≈ ' : ''}{tok(r.tokens_in)} → {tok(r.tokens_out)}</span>}</span>
                <span className="num">{r.cost_usd != null ? usd(r.cost_usd) : '—'}</span>
                <span className="num">{r.tool_calls ? `${r.tool_calls} ${r.tool_calls === 1 ? 'tool' : 'tools'}` : ''}</span>
                <Icon name="chevron" size={14} />
              </button>
              {open === r.id && <RunDetail run={r} title={title} routine={routine} routinesKnown={!!routines.data} asker={asker ? botOf(asker.bot_id).name : null} />}
            </div>
          )
        })}
      </div>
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
