// Needs you → Following and Finished: what every bot is working on or watching, and what it finished lately, so
// coming back after a few days answers "what changed, who is waiting, what happens next" without opening each chat.
// A goal's timeline lists what was done for it, ask by ask and receipt by receipt.
import { useContext, useState } from 'react'
import { invoke } from '../api'
import { ago, ahead, fullTime } from '../format'
import { Avatar, Empty, Icon, tell } from '../ui'
import { Bots, useLoad } from '../shared'
import type { Goal, Routine, Tab } from '../types'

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

/** What was done for a chat's goal, oldest first, with who's waiting and what's next. */
export function GoalTimeline({ chatId }: { chatId: number }) {
  const botOf = useContext(Bots)
  const t = useLoad(() => invoke<Timeline>('goal_timeline', { chatId }), [chatId], 15000)
  if (!t.data) return t.error ? <p className="error">{t.error}</p> : null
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

export function FollowingView({ tab, openChat }: { tab: 'following' | 'finished'; openChat: (chat: number, view: Tab) => void }) {
  const botOf = useContext(Bots)
  const data = useLoad(() => invoke<Following>('following'), [], 15000)
  const [open, setOpen] = useState<number | null>(null)
  if (!data.data) return data.error ? <p className="error">{data.error}</p> : null
  const { goals, watches, finished } = data.data
  // Pausing or resuming a watch: the same change as its switch in the chat's Routines.
  const pause = (r: Routine) => invoke('update_routine', { chatId: r.chat_id, id: r.id, cron: r.cron, prompt: r.prompt, quiet: r.quiet, paused: !r.paused, ends: null })
    .then(data.reload, e => tell(`Couldn't ${r.paused ? 'resume' : 'pause'} it: ${e}`))
  const timeline = (chat: number) => open === chat && <div className="inbox-row-more"><GoalTimeline chatId={chat} /></div>
  const timelineBtn = (chat: number) => (
    <button className="btn btn-sm" aria-expanded={open === chat} onClick={() => setOpen(open === chat ? null : chat)}>{open === chat ? 'Hide' : 'Timeline'}</button>
  )
  if (tab === 'finished') return finished.length ? (
    <div className="group">{finished.map(({ goal: g, last }) => {
      const b = botOf(g.bot_id)
      return (
        <div key={g.id} className="follow-item">
          <div className="inbox-row">
            <Avatar id={b.id} name={b.name} size={28} still />
            <div className="inbox-main">
              <div className="inbox-title">{g.text}</div>
              <div className="inbox-desc">{b.name} · done {ago(g.done_at ?? g.updated_at)}{g.evidence ? ` · closed on: ${g.evidence.split('\n').join('; ')}` : last.line ? ` · ${cut(last.line)}` : ' · marked done by you'}</div>
            </div>
            <div className="row-ctl">{timelineBtn(g.chat_id)}<button className="btn btn-sm btn-ghost" onClick={() => openChat(g.chat_id, 'chat')}>Open the chat</button></div>
          </div>
          {timeline(g.chat_id)}
        </div>
      )
    })}</div>
  ) : <Empty icon="check" title="Nothing finished lately">Goals your bots finish show up here for two weeks, with what they were closed on.</Empty>
  if (!goals.length && !watches.length) return (
    <Empty icon="clock" title="Nothing being followed">When a bot takes on a goal (“get my refund”) or a quiet check watches something for you, it shows up here: who is on it, what changed and what happens next.</Empty>
  )
  return (
    <>
      {goals.length > 0 && <>
        <div className="section-title" style={{ marginTop: 0 }}><h2>Goals</h2><span className="count">{goals.length}</span></div>
        <div className="group">{goals.map(f => {
          const g = f.goal, b = botOf(g.bot_id)
          return (
            <div key={g.id} className="follow-item">
              <div className="inbox-row">
                <Avatar id={b.id} name={b.name} size={28} still />
                <div className="inbox-main">
                  <div className="inbox-title">{g.text}</div>
                  <div className={'inbox-desc' + (f.waiting_on === 'you' ? ' waiting-you' : '')}>{b.name} · {standing(f)}</div>
                  {f.last.line && <div className="inbox-desc">Last: {cut(f.last.line, 140)} · {ago(f.last.at)}</div>}
                </div>
                <div className="row-ctl">{timelineBtn(g.chat_id)}<button className="btn btn-sm btn-ghost" onClick={() => openChat(g.chat_id, 'chat')}>Open the chat</button></div>
              </div>
              {timeline(g.chat_id)}
            </div>
          )
        })}</div>
      </>}
      {watches.length > 0 && <>
        <div className="section-title"><h2>Watching</h2><span className="count">{watches.length}</span></div>
        <div className="group">{watches.map(({ routine: r, last }) => {
          const b = botOf(r.bot_id)
          return (
            <div key={r.id} className="inbox-row">
              <Avatar id={b.id} name={b.name} size={28} still />
              <div className="inbox-main">
                <div className="inbox-title">{cut(r.prompt)}</div>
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
    </>
  )
}
