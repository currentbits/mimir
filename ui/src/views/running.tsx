// Running now: every run in progress, of every bot (the same bot twice at once included), each with only what is its
// own: what it's on, how long it has been at it, the steps it has finished, what it handed to other bots and what it's
// waiting for you to decide. All from the `running_now` command; incognito chats never show up there.
import { useEffect, useId, useRef, useState } from 'react'
import { inDesktop, invoke, remoteServer } from '../api'
import { moodOf } from '../face-core'
import { LoadingRows, StateLabel } from '../foundation'
import { LOCAL, useLoad } from '../shared'
import { Avatar, Icon } from '../ui'
import type { Run, Tab } from '../types'
import { RUN_TITLE } from './activity'
import './running.css'

type Step = { id: number; summary: string; ok: boolean; decision: string }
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
  steps_done: number; recent: Step[]; waiting: Waiting[]; handed: Handed[]
  /** Stop reaches exactly this run (a reply in a chat, or in the app). */
  can_stop: boolean
}
type RunningData = { runs: RunningRun[]; skew: number }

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

/** The server's clock, ticking here each second while anything runs: elapsed time stays right on a remote server.
 *  `skew` is how far the server's clock is from this one, in whole seconds (so the same answer stays the same). */
function useServerNow(data: RunningData | null) {
  const [t, setT] = useState(() => Date.now() / 1000)
  const active = !!data?.runs.length
  useEffect(() => {
    if (!active) return
    const i = window.setInterval(() => setT(Date.now() / 1000), 1000)
    return () => clearInterval(i)
  }, [active])
  return t + (data?.skew ?? 0)
}

export function RunningNow({ openChat, openInbox }: { openChat: (id: number, tab: Tab, ref?: number) => void; openInbox: (focus?: string) => void }) {
  const live = useLoad(() => invoke<{ now: number; runs: RunningRun[] }>('running_now').then(d => ({ runs: d.runs, skew: Math.round(d.now - Date.now() / 1000) })), [], POLL_MS)
  const data = live.data
  const now = useServerNow(data)
  const id = useId()
  const heading = useRef<HTMLSpanElement>(null)
  const [said, setSaid] = useState('')
  const runs = data?.runs ?? []
  // A task another bot does for a run shown here sits under it; one whose asker has finished stands on its own.
  const shown = new Set(runs.map(r => r.id))
  const top = runs.filter(r => r.parent_run == null || !shown.has(r.parent_run))
  const under = (p: number) => runs.filter(r => r.parent_run === p)
  const waiting = runs.reduce((n, r) => n + r.waiting.length, 0)

  const stopped = (msg: string) => {
    setSaid(msg)
    live.reload()
    // The card (and the button that had focus) goes: focus lands on the section, not the top of the page.
    requestAnimationFrame(() => { if (!document.activeElement || document.activeElement === document.body) heading.current?.focus() })
  }

  return (
    <section className="running" aria-labelledby={id} aria-busy={!data && !live.error} data-testid="running-now">
      <div className="running-head">
        <h2 id={id}><span ref={heading} tabIndex={-1} className="running-anchor">Running now</span></h2>
        {data && <span className="running-count" data-testid="running-count" aria-label={`${runs.length} active`}>{runs.length}</span>}
        {waiting > 0 && <span className="running-note">{waiting} waiting for your OK</span>}
      </div>
      <p className="running-sr" role="status" aria-live="polite">{said}</p>
      {!data ? live.error
        ? <div className="running-failed" role="alert" data-testid="running-error">
            <span>Couldn’t see what’s running: <span className="selectable">{live.error}</span></span>
            <button type="button" className="btn btn-sm" onClick={() => live.reload()}>Try again</button>
          </div>
        : <LoadingRows label="Loading what’s running" />
        : !runs.length
          ? <div className="running-empty" data-testid="running-empty">
              <span className="running-empty-glyph" aria-hidden="true"><Icon name="bolt" size={16} /></span>
              <p><strong>Nothing is running right now.</strong> Replies, routines and tasks your bots hand each other show up here while they work.</p>
            </div>
          : <ul className="running-list" aria-label={`${runs.length} ${runs.length === 1 ? 'run' : 'runs'} in progress`}>
              {top.map(r => (
                <li key={r.id} className={'running-card' + (r.waiting.length ? ' tone-waiting' : '')} data-testid="running-item" data-run={r.id}>
                  <RunCard r={r} now={now} openChat={openChat} openInbox={openInbox} onStopped={stopped} />
                  {under(r.id).length > 0 && (
                    <ul className="running-children" aria-label={`Other bots helping ${r.bot_name}`}>
                      {under(r.id).map(c => (
                        <li key={c.id} className={'running-child' + (c.waiting.length ? ' tone-waiting' : '')} data-testid="running-item" data-run={c.id}>
                          <RunCard r={c} now={now} openChat={openChat} openInbox={openInbox} onStopped={stopped} nested />
                        </li>
                      ))}
                    </ul>
                  )}
                </li>
              ))}
            </ul>}
    </section>
  )
}

function RunCard({ r, now, nested, openChat, openInbox, onStopped }: {
  r: RunningRun; now: number; nested?: boolean
  openChat: (id: number, tab: Tab, ref?: number) => void; openInbox: (focus?: string) => void; onStopped: (msg: string) => void
}) {
  const [stopping, setStopping] = useState<string | null>(null)
  const secs = now - r.started_at
  const asks = r.waiting.length > 0
  const done = r.checklist.filter(c => c.done).length
  const title = useId()
  const stop = () => {
    setStopping('Stopping…')
    // By its exact id: a Stop pressed for a reply that has just ended never stops the next one.
    invoke<unknown>('stop_run', { id: r.id }).then(
      ok => { setStopping(null); onStopped(ok === false ? `${r.bot_name}’s ${kindOf(r).toLowerCase()} had already finished.` : `Stopped ${r.bot_name}’s ${kindOf(r).toLowerCase()}.`) },
      e => setStopping(`Couldn’t stop it: ${e}`))
  }
  return (
    <article className="running-run" aria-labelledby={title}>
      <div className="running-top">
        <Avatar id={r.bot_id} name={r.bot_name} size={nested ? 22 : 28} mood={asks ? 'asking' : moodOf(r.step, '')} alive />
        <div className="running-main">
          <h3 id={title} className="running-title"><span className="running-bot">{r.bot_name}</span><span className="running-kind">{kindOf(r)}</span></h3>
          <p className="running-meta">
            <span>{nested ? 'Helping' : 'In'} {where(r)}</span>
            <span aria-hidden="true"> · </span>
            <span className="running-clock" title={`Started ${new Date(r.started_at * 1000).toLocaleTimeString()}`}>
              <span aria-hidden="true">{elapsed(secs)}</span><span className="running-sr">running for {elapsedWords(secs)}</span>
            </span>
          </p>
        </div>
        <StateLabel tone={asks ? 'waiting' : 'running'}>{asks ? 'Needs your OK' : 'Running'}</StateLabel>
      </div>

      {r.context && <p className="running-context" title={r.context}>{r.context}</p>}

      {(r.step || (!asks && !r.recent.length)) && (
        <p className="running-step">
          <span className="running-pulse" aria-hidden="true" />{r.step ? `${r.step}…` : 'Thinking…'}
        </p>
      )}

      {r.checklist.length > 0 && (
        <div className="running-checklist">
          <span className="running-label">{done} of {r.checklist.length} steps</span>
          <ol>
            {r.checklist.map((c, i) => (
              <li key={i} className={c.done ? 'done' : ''}>{c.done ? <Icon name="check" size={12} /> : <span className="running-todo" aria-hidden="true" />}<span>{c.step}</span><span className="running-sr">{c.done ? ' (done)' : ' (to do)'}</span></li>
            ))}
          </ol>
        </div>
      )}

      {r.recent.length > 0 && (
        <div className="running-done">
          <span className="running-label">{r.steps_done === 1 ? '1 step done' : `${r.steps_done} steps done`}{r.steps_done > r.recent.length ? ` · latest ${r.recent.length}` : ''}</span>
          <ol>
            {r.recent.map(s => (
              <li key={s.id} className={s.ok ? 'ok' : 'failed'}>
                <Icon name={s.ok ? 'check' : 'x'} size={12} /><span>{s.summary}</span>
                {!s.ok && <span className="running-sr"> (failed)</span>}
                {(s.decision === 'ask' || s.decision === 'loop') && <span className="badge pending">Asked you</span>}
              </li>
            ))}
          </ol>
        </div>
      )}

      {r.handed.length > 0 && (
        <ul className="running-handed" aria-label="Handed to other bots">
          {r.handed.map((h, i) => (
            <li key={i}><Avatar id={h.bot_id} name={h.bot_name} size={18} still /><span><b>{h.bot_name}</b> {h.status === 'running' ? 'is working on' : 'will take'} “{h.task}”</span></li>
          ))}
        </ul>
      )}

      {asks && (
        <ul className="running-asks" aria-label="Waiting for your OK">
          {r.waiting.map(w => (
            <li key={w.id}>
              <Icon name="alert" size={14} />
              <span className="running-ask-text">{w.summary || w.tool}</span>
              <button type="button" className="btn btn-sm btn-primary" onClick={() => openInbox(`approval-${w.id}`)} data-testid="running-review">
                Review<span className="running-sr"> {w.summary || w.tool}</span>
              </button>
            </li>
          ))}
        </ul>
      )}

      <div className="running-actions">
        <button type="button" className="btn btn-sm btn-ghost" onClick={() => r.trigger === 'message' && !r.parent_run ? openChat(r.chat_id, 'chat') : openChat(r.chat_id, 'activity', r.id)} data-testid="running-view">
          <Icon name="eye" size={13} />View<span className="running-sr"> {r.bot_name}’s {kindOf(r).toLowerCase()}</span>
        </button>
        {r.can_stop && (
          <button type="button" className="btn btn-sm btn-ghost btn-danger" disabled={stopping === 'Stopping…'} onClick={stop} data-testid="running-stop">
            <Icon name="x" size={13} />{stopping === 'Stopping…' ? 'Stopping…' : 'Stop'}<span className="running-sr"> {r.bot_name}’s reply</span>
          </button>
        )}
        {stopping && stopping !== 'Stopping…' && <span className="running-error" role="alert">{stopping}</span>}
      </div>
    </article>
  )
}
