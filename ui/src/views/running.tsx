// What's working now, as rows on Today: every run in progress, of every bot (the same bot twice at once included), each
// with only what is its own: what it's on, how long it has been at it, how far its checklist is, what it handed to
// other bots, and Stop. Its approvals are rows of their own under Needs you. All from the `running_now` command;
// incognito chats never show up there.
import { useEffect, useState } from 'react'
import { inDesktop, invoke, remoteServer } from '../api'
import { moodOf } from '../face-core'
import { StateLabel } from '../foundation'
import { LOCAL, useLoad } from '../shared'
import { Avatar, Icon } from '../ui'
import type { Run, Tab } from '../types'
import { RUN_TITLE } from './activity'
import './running.css'

type Waiting = { id: number; tool: string; summary: string; kind: string }
type Handed = { bot_id: number; bot_name: string; task: string; status: 'pending' | 'running' }

/** One run in progress, as `running_now` answers it (crates' host.rs `running_now`). */
export type RunningRun = {
  id: number; bot_id: number; bot_name: string; chat_id: number; chat_title: string
  trigger: Run['trigger']; routine_id: number | null; context: string | null; started_at: number
  parent_run: number | null; parent_bot_id: number | null; parent_bot_name: string | null
  /** What it's doing this moment; only when no other run shares its bot and chat. */
  step: string | null
  checklist: { step: string; done: boolean }[]
  steps_done: number; waiting: Waiting[]; handed: Handed[]
  /** Stop reaches exactly this run (a reply in a chat, or in the app). */
  can_stop: boolean
}

const POLL_MS = 2000
const LOCAL_NAME = inDesktop && !remoteServer() ? 'This computer' : 'Web chat'

const where = (r: RunningRun) => r.chat_id === LOCAL ? LOCAL_NAME : r.chat_title || `Chat ${r.chat_id}`

/** "Reply", "Routine", "Task from Ada". */
const kindOf = (r: RunningRun) => r.parent_bot_name ? `Task from ${r.parent_bot_name}` : RUN_TITLE[r.trigger] ?? 'Working'

/** "45s", "3m 05s", "1h 12m". */
function elapsed(secs: number) {
  const s = Math.max(0, Math.floor(secs))
  if (s < 60) return `${s}s`
  const m = Math.floor(s / 60)
  if (m < 60) return `${m}m ${String(s % 60).padStart(2, '0')}s`
  return `${Math.floor(m / 60)}h ${String(m % 60).padStart(2, '0')}m`
}
/** The same, in words for a screen reader: "3 minutes". */
const elapsedWords = (secs: number) => {
  const m = Math.floor(Math.max(0, secs) / 60)
  return m < 1 ? 'under a minute' : m < 60 ? `${m} minute${m === 1 ? '' : 's'}` : `${Math.floor(m / 60)} hour${m >= 120 ? 's' : ''} ${m % 60} min`
}

/** Every run in progress, polled, a helper's run straight after the run it helps; and the server's clock, ticking
 *  here each second while anything runs, so elapsed time stays right on a remote server. */
export function useRunning() {
  const live = useLoad(() => invoke<{ now: number; runs: RunningRun[] }>('running_now').then(d => ({ runs: d.runs, skew: Math.round(d.now - Date.now() / 1000) })), [], POLL_MS)
  const [t, setT] = useState(() => Date.now() / 1000)
  const busy = !!live.data?.runs.length
  useEffect(() => {
    if (!busy) return
    const i = window.setInterval(() => setT(Date.now() / 1000), 1000)
    return () => clearInterval(i)
  }, [busy])
  const runs = live.data?.runs ?? []
  // A task another bot does for a run shown here sits under it; one whose asker has finished stands on its own.
  const shown = new Set(runs.map(r => r.id))
  const top = runs.filter(r => r.parent_run == null || !shown.has(r.parent_run))
  const ordered = top.flatMap(r => [r, ...runs.filter(c => c.parent_run === r.id)])
  return { runs: live.data ? ordered : null, error: live.error, reload: live.reload, now: t + (live.data?.skew ?? 0) }
}

/** One run as a row: pressing it opens the chat (a reply) or the run in Activity; Stop stops exactly this run. */
export function RunRow({ r, now, openChat, onStopped }: {
  r: RunningRun; now: number; openChat: (id: number, tab: Tab, ref?: number) => void; onStopped: (msg: string) => void
}) {
  const [stopping, setStopping] = useState<string | null>(null)
  const nested = r.parent_run != null && r.parent_bot_name != null
  const secs = now - r.started_at
  const asks = r.waiting.length > 0
  const done = r.checklist.filter(c => c.done).length
  const stop = () => {
    setStopping('Stopping…')
    // By its exact id: a Stop pressed for a reply that has just ended never stops the next one.
    invoke<unknown>('stop_run', { id: r.id }).then(
      ok => { setStopping(null); onStopped(ok === false ? `${r.bot_name}’s ${kindOf(r).toLowerCase()} had already finished.` : `Stopped ${r.bot_name}’s ${kindOf(r).toLowerCase()}.`) },
      e => setStopping(`Couldn’t stop it: ${e}`))
  }
  const live = [r.step ? `${r.step}…` : asks ? '' : 'Thinking…', r.checklist.length ? `${done} of ${r.checklist.length} steps` : '',
    ...r.handed.map(h => `${h.bot_name} ${h.status === 'running' ? 'is working on' : 'will take'} “${h.task}”`)].filter(Boolean)
  return (
    <div className={'running-row' + (nested ? ' nested' : '') + (asks ? ' tone-waiting' : '')} data-testid="running-item" data-run={r.id}>
      <button type="button" className="running-open" onClick={() => r.trigger === 'message' && !r.parent_run ? openChat(r.chat_id, 'chat') : openChat(r.chat_id, 'activity', r.id)} data-testid="running-view">
        <Avatar id={r.bot_id} name={r.bot_name} size={nested ? 22 : 28} mood={asks ? 'asking' : moodOf(r.step, '')} alive />
        <span className="running-main">
          <span className="running-title"><b>{r.bot_name}</b> {kindOf(r)}{r.context && <span className="running-context"> · {r.context}</span>}</span>
          <span className="running-meta">
            {nested ? 'Helping' : 'In'} {where(r)} · <span className="running-clock" title={`Started ${new Date(r.started_at * 1000).toLocaleTimeString()}`}>
              <span aria-hidden="true">{elapsed(secs)}</span><span className="running-sr">running for {elapsedWords(secs)}</span>
            </span>
          </span>
          {live.length > 0 && <span className="running-step"><span className="running-pulse" aria-hidden="true" />{live.join(' · ')}</span>}
        </span>
        {asks && <StateLabel tone="waiting">Needs your OK</StateLabel>}
      </button>
      {r.can_stop && (
        <button type="button" className="btn btn-ghost btn-danger running-stop" disabled={stopping === 'Stopping…'} onClick={stop} data-testid="running-stop">
          <Icon name="x" size={13} />{stopping === 'Stopping…' ? 'Stopping…' : 'Stop'}<span className="running-sr"> {r.bot_name}’s {kindOf(r).toLowerCase()}</span>
        </button>
      )}
      {stopping && stopping !== 'Stopping…' && <span className="running-error" role="alert">{stopping}</span>}
    </div>
  )
}
