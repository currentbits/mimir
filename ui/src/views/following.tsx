// Tasks → Following: what every bot is working on or watching, and what it finished lately, so coming back after a
// few days answers "what changed, who is waiting, what happens next" without opening each chat.
// A goal's timeline lists what was done for it, ask by ask and receipt by receipt.
import { useContext, useEffect, useRef, useState } from 'react'
import { invoke } from '../api'
import { ago, ahead, fullTime } from '../format'
import { Avatar, Empty, Icon, tell } from '../ui'
import { Bots, useLoad } from '../shared'
import { LoadingRows, StateLabel } from '../foundation'
import type { Goal, Routine, Tab } from '../types'
import { goalTask, SaveTask } from './capture'

type Next = { at: number; routine_id: number; text: string; followup: boolean }
type Last = { at: number; line: string }
type Waiting = 'you' | 'bot' | 'budget' | 'paused' | 'nobody'
type Followed = { goal: Goal; next: Next | null; last: Last; waiting_on: Waiting }
type Watch = { routine: Routine; last: { at: number; said: string; told: boolean } | null }
type Following = { goals: Followed[]; watches: Watch[]; finished: { goal: Goal; last: Last }[] }
type Event = { at: number; kind: string; bot_id: number; text: string; detail: string; run_id: number | null }
type Timeline = { goal: Goal; events: Event[]; next: Next[]; turns: number; waiting_on: Waiting } | null

const cut = (s: string, n = 90) => s.length > n ? `${s.slice(0, n).trimEnd()}…` : s

/** Who a goal is waiting on, and what happens next, in a few words. */
function standing(f: Followed): string {
  const g = f.goal
  if (g.status === 'review') return 'Ready for your review'
  if (g.status === 'blocked') return `Waiting on you${g.why ? `: ${g.why}` : ''}`
  if (f.waiting_on === 'budget') return 'Paused: it used its budget'
  if (g.status === 'paused') return 'Paused by you'
  return f.next ? `Checks again ${ahead(f.next.at)}` : 'Working on it, nothing booked'
}

/** Who a goal is waiting on, as a state label: the one thing to scan the list for is "waiting on you". */
function stateOf(f: Followed): ['running' | 'waiting' | 'blocked' | 'neutral', string] {
  const g = f.goal
  if (g.status === 'review') return ['waiting', 'Your review']
  if (g.status === 'blocked' || f.waiting_on === 'you') return ['waiting', 'Waiting on you']
  if (f.waiting_on === 'budget') return ['blocked', 'Out of budget']
  if (g.status === 'paused' || f.waiting_on === 'paused') return ['neutral', 'Paused']
  return ['running', f.next ? 'On it' : 'Working']
}

/** What was done for a chat's goal, oldest first, with who's waiting and what's next. */
export function GoalTimeline({ chatId }: { chatId: number }) {
  const botOf = useContext(Bots)
  const t = useLoad(() => invoke<Timeline>('goal_timeline', { chatId }), [chatId], 15000)
  if (!t.data) return t.error ? <p className="error">{t.error}</p> : <LoadingRows label="Loading the timeline" />
  const { events, next, turns } = t.data
  return (
    <div className="goal-tl">
      <ol>
        {events.map((e, i) => (
          <li key={i} className={'goal-tl-' + e.kind}>
            <span className="goal-tl-at" title={fullTime(e.at)}>{ago(e.at)}</span>
            <div>
              <div><b>{botOf(e.bot_id).name}</b> · {e.text}</div>
              {e.detail && <ul className="goal-tl-receipts">{e.detail.split('\n').map(l => <li key={l}><Icon name="check" size={11} />{l}</li>)}</ul>}
            </div>
          </li>
        ))}
        {next.map(n => (
          <li key={'n' + n.routine_id} className="goal-tl-next">
            <span className="goal-tl-at" title={fullTime(n.at)}>{ahead(n.at)}</span>
            <div>{n.followup ? 'Follow-up' : 'Routine'}: {cut(n.text, 140)}</div>
          </li>
        ))}
      </ol>
      {turns > 0 && <p className="hint">And {turns} {turns === 1 ? 'turn' : 'turns'} of conversation in the chat that didn’t do anything to show here (Activity has every run).</p>}
    </div>
  )
}

/** Goals, then watches, then what was finished in the last two weeks, under each other. `at`: 'finished' starts at
 *  the finished goals (Today's "Finished goals"). */
export function FollowingView({ openChat, at }: { openChat: (chat: number, view: Tab) => void; at?: 'finished' }) {
  const botOf = useContext(Bots)
  const data = useLoad(() => invoke<Following>('following'), [], 15000)
  const [open, setOpen] = useState<number | null>(null)
  const finishedHead = useRef<HTMLHeadingElement>(null)
  const loaded = !!data.data
  useEffect(() => {
    if (at !== 'finished' || !loaded || !finishedHead.current) return
    finishedHead.current.scrollIntoView({ block: 'start' })
    finishedHead.current.focus({ preventScroll: true })
  }, [at, loaded])
  if (!data.data) return data.error ? <p className="error">{data.error}</p> : <LoadingRows label="Loading what your bots follow" />
  const { goals, watches, finished } = data.data
  // Pausing or resuming a watch: the same change as its switch in the chat's Routines.
  const pause = (r: Routine) => invoke('update_routine', { expectedRevision: r.revision, chatId: r.chat_id, id: r.id, cron: r.cron, prompt: r.prompt, quiet: r.quiet, paused: !r.paused, ends: null })
    .then(data.reload, e => tell(`Couldn't ${r.paused ? 'resume' : 'pause'} it: ${e}`))
  const timeline = (chat: number) => open === chat && <div className="inbox-row-more"><GoalTimeline chatId={chat} /></div>
  const timelineBtn = (chat: number) => (
    <button className="btn btn-sm" aria-expanded={open === chat} aria-label={open === chat ? 'Hide the timeline' : 'Show the timeline'} onClick={() => setOpen(open === chat ? null : chat)}>{open === chat ? 'Hide' : 'Timeline'}</button>
  )
  if (!goals.length && !watches.length && !finished.length) return (
    <div className="following" data-testid="following">
      <Empty icon="clock" title="Nothing being followed">When a bot takes on a goal (“get my refund”) or a quiet check watches something for you, it shows up here: who is on it, what changed and what happens next. Finished goals stay here for two weeks.</Empty>
    </div>
  )
  const count = (n: number, of: [string, string]) => <span className="count">{n}<span className="inbox-sr"> {n === 1 ? of[0] : of[1]}</span></span>
  return (
    <div className="following" data-testid="following">
      <p className="hint">Every goal and watch your bots are on: who is waiting, what changed, what happens next.</p>
      {!goals.length && !watches.length && <p className="hint">Nothing is being followed right now.</p>}
      {goals.length > 0 && <>
        <div className="section-title"><h2>Goals</h2>{count(goals.length, ['goal', 'goals'])}</div>
        <div className="group">{goals.map(f => {
          const g = f.goal, b = botOf(g.bot_id), [tone, state] = stateOf(f)
          return (
            <div key={g.id} className="follow-item">
              <div className="inbox-row">
                <Avatar id={b.id} name={b.name} size={28} still />
                <div className="inbox-main">
                  <div className="inbox-title"><StateLabel tone={tone}>{state}</StateLabel> {g.text}</div>
                  <div className={'inbox-desc' + (f.waiting_on === 'you' ? ' waiting-you' : '')}>{b.name} · {standing(f)}</div>
                  {f.last.line && <div className="inbox-desc">Last: {cut(f.last.line, 140)} · {ago(f.last.at)}</div>}
                </div>
                <div className="row-ctl">{timelineBtn(g.chat_id)}{(g.status === 'blocked' || g.status === 'review' || f.waiting_on === 'you') && <SaveTask chatId={g.chat_id} task={goalTask(g)} />}<button className="btn btn-sm btn-ghost" aria-label={`Open the chat for “${cut(g.text, 60)}”`} onClick={() => openChat(g.chat_id, 'chat')}>Open the chat</button></div>
              </div>
              {timeline(g.chat_id)}
            </div>
          )
        })}</div>
      </>}
      {watches.length > 0 && <>
        <div className="section-title"><h2>Watching</h2>{count(watches.length, ['watch', 'watches'])}</div>
        <div className="group">{watches.map(({ routine: r, last }) => {
          const b = botOf(r.bot_id)
          return (
            <div key={r.id} className="inbox-row">
              <Avatar id={b.id} name={b.name} size={28} still />
              <div className="inbox-main">
                <div className="inbox-title"><StateLabel tone={r.paused ? 'neutral' : 'running'}>{r.paused ? 'Paused' : 'Watching'}</StateLabel> {cut(r.prompt)}</div>
                <div className="inbox-desc">{b.name} · {last ? `${last.said}${last.told ? ' (told you)' : ''} · ${ago(last.at)}` : 'Hasn’t looked yet'} · {r.paused ? 'Paused' : r.goal_held ? 'Waits with its goal' : `Next ${fullTime(r.next_fire)}`}</div>
              </div>
              <div className="row-ctl">
                <button className="btn btn-sm" onClick={() => void pause(r)}>{r.paused ? 'Resume' : 'Pause'}</button>
                <button className="btn btn-sm btn-ghost" onClick={() => openChat(r.chat_id, 'routines')}>Adjust</button>
              </div>
            </div>
          )
        })}</div>
      </>}
      <div className="section-title"><h2 ref={finishedHead} tabIndex={-1}>Finished lately</h2>{finished.length > 0 && count(finished.length, ['goal', 'goals'])}</div>
      {finished.length ? (
        <div className="group">{finished.map(({ goal: g, last }) => {
          const b = botOf(g.bot_id)
          return (
            <div key={g.id} className="follow-item">
              <div className="inbox-row">
                <Avatar id={b.id} name={b.name} size={28} still />
                <div className="inbox-main">
                  <div className="inbox-title"><StateLabel tone="done">Done</StateLabel> {g.text}</div>
                  <div className="inbox-desc">{b.name} · done {ago(g.done_at ?? g.updated_at)}{g.evidence ? ` · closed on: ${g.evidence.split('\n').join('; ')}` : last.line ? ` · ${cut(last.line)}` : ' · marked done by you'}</div>
                </div>
                <div className="row-ctl">{timelineBtn(g.chat_id)}<button className="btn btn-sm btn-ghost" aria-label={`Open the chat for “${cut(g.text, 60)}”`} onClick={() => openChat(g.chat_id, 'chat')}>Open the chat</button></div>
              </div>
              {timeline(g.chat_id)}
            </div>
          )
        })}</div>
      ) : <p className="hint">Goals your bots finish show up here for two weeks, with what they were closed on.</p>}
    </div>
  )
}
