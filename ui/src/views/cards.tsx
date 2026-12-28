// Cards a bot keeps up to date, pinned at the top of a chat: a shopping list, bills due, a project's state.
// Text, checklists, tables and links only (the Markdown renderer never builds HTML). A tick writes back as your edit.
import { useCallback, useEffect, useState } from 'react'
import { invoke } from '../api'
import { ago, fullTime, pigment } from '../format'
import { ask, Icon, tell } from '../ui'
import { Markdown } from '../markdown'
import type { Goal } from '../types'
import { GoalTimeline } from './following'
import { Commentable } from './comment'

type Card = { id: number; bot_id: number; chat_id: number; routine_id: number | null; title: string; body: string; by_you: boolean; updated_at: number; prev_at: number; changes: string[] }

const tokens = (n: number) => n >= 10000 ? `${Math.round(n / 1000)}k` : String(n)

/** The chat's goal, polled like its cards. */
function useGoal(chatId: number) {
  const [goal, setGoal] = useState<Goal | null>(null)
  const load = useCallback(() => invoke<Goal | null>('goal', { chatId }).then(setGoal, () => {}), [chatId])
  useEffect(() => { void load(); const t = setInterval(load, 10000); return () => clearInterval(t) }, [load])
  return { goal, setGoal, load }
}

/** Mark a goal done, saying first what stops with it (its follow-ups and routines). True if it was. */
export async function closeGoal(chatId: number, g: Goal): Promise<boolean> {
  const stops = await invoke<{ id: number; prompt: string; next_fire: number; followup: boolean }[]>('goal_routines', { chatId }).catch(() => [])
  const list = stops.map(r => `• ${r.followup ? 'Follow-up' : 'Routine'} ${fullTime(r.next_fire)}: ${r.prompt.length > 80 ? `${r.prompt.slice(0, 80)}…` : r.prompt}`).join('\n')
  if (!await ask(`Mark “${g.text}” done?${stops.length ? `\n\nThese stop:\n${list}` : '\n\nNothing else is scheduled for it.'}`, 'Mark done')) return false
  await invoke('goal_status', { chatId, status: 'done' })
  return true
}

/** The goal pinned above the cards: yours to pause, resume, mark done or remove, whatever the bot is doing. Waiting
 *  for your review, it says what the bot did and what only you can tell, with It's done / Not yet. In a bot's own chat
 *  (`botId`), only that bot's goal, as with the cards. */
function GoalCard({ chatId, botId, botName }: { chatId: number; botId?: number; botName: (id: number) => string }) {
  const { goal: g, setGoal, load } = useGoal(chatId)
  const [showTimeline, setShowTimeline] = useState(false)
  if (!g || (botId !== undefined && g.bot_id !== botId)) return null
  const status = (s: Goal['status']) => invoke<Goal>('goal_status', { chatId, status: s }).then(setGoal, e => tell(String(e)))
  const done = () => closeGoal(chatId, g).then(load, e => tell(`Couldn't mark it done: ${e}`))
  const remove = () => ask(`Remove the goal “${g.text}”? The follow-ups it booked go with it, and tasks it handed to other bots stop.`, 'Remove', true)
    .then(ok => { if (ok) void invoke('goal_delete', { chatId }).then(load, e => tell(`Couldn't remove it: ${e}`)) })
  const on = g.status === 'active' || g.status === 'blocked' || g.status === 'review'
  const shown: Record<Goal['status'], string> = { active: 'active', paused: 'paused', blocked: 'needs you', review: 'ready for your review', done: 'done' }
  return (
    <details className={'pinned-card' + (g.status === 'review' ? ' goal-review' : '')} open style={{ '--pig': pigment(g.bot_id) } as React.CSSProperties}>
      <summary>
        <Icon name="bolt" size={13} /><span className="pinned-title">{g.text}</span>
        <span className="mono hint" title={fullTime(g.updated_at)}>{shown[g.status]} · {botName(g.bot_id)} · {ago(g.updated_at)}</span>
        <span className="pinned-acts">
        <button className="btn btn-ghost btn-sm" title="What was done for it, and what’s next" aria-label="The goal's timeline" aria-pressed={showTimeline} onClick={e => { e.preventDefault(); setShowTimeline(!showTimeline) }}><Icon name="clock" size={13} /></button>
        {on && <button className="btn btn-ghost btn-sm" title="Pause: its follow-ups wait, and tasks it handed over stop" aria-label="Pause the goal" onClick={e => { e.preventDefault(); void status('paused') }}><Icon name="pause" size={13} /></button>}
        {g.status === 'paused' && <button className="btn btn-ghost btn-sm" title="Go on (its budget starts over)" aria-label="Resume the goal" onClick={e => { e.preventDefault(); void status('active') }}><Icon name="play" size={13} /></button>}
        {g.status !== 'done' && g.status !== 'review' && <button className="btn btn-ghost btn-sm" title="It's done: its follow-ups are removed" aria-label="Mark the goal done" onClick={e => { e.preventDefault(); void done() }}><Icon name="check" size={13} /></button>}
        <button className="btn btn-ghost btn-danger btn-sm" title="Remove this goal" aria-label="Remove this goal" onClick={e => { e.preventDefault(); void remove() }}><Icon name="trash" size={13} /></button>
        </span>
      </summary>
      {g.status === 'review' && <div className="goal-check">
        <p><b>Is it done?</b> {botName(g.bot_id)} did this, but {g.why || 'only you can say whether it’s done'}.</p>
        {g.evidence && <ul>{g.evidence.split('\n').map(l => <li key={l}>{l}</li>)}</ul>}
        <div className="goal-check-actions">
          <button className="btn btn-sm" onClick={() => void status('active')} title={`${botName(g.bot_id)} keeps at it`}>Not yet</button>
          <button className="btn btn-sm btn-primary" onClick={() => void done()}>It’s done</button>
        </div>
      </div>}
      <p className="hint">Done when {g.done_when}.{g.budget > 0 && ` ${tokens(g.spent)} of ${tokens(g.budget)} tokens used.`}{g.why && g.status !== 'review' && ` ${g.why[0].toUpperCase()}${g.why.slice(1)}.`}{g.tainted && ' Written after reading outside content: bots treat it as such.'}</p>
      {g.status === 'done' && g.evidence && <p className="hint">Closed on: {g.evidence.split('\n').join('; ')}</p>}
      {g.progress && <Markdown text={g.progress} />}
      {showTimeline && <GoalTimeline chatId={chatId} />}
    </details>
  )
}

export function PinnedCards({ chatId, botId, botName }: { chatId: number; botId?: number; botName: (id: number) => string }) {
  const [cards, setCards] = useState<Card[]>([])
  const load = useCallback(() => invoke<Card[]>('cards', { chatId }).then(setCards, () => {}), [chatId])
  useEffect(() => { void load(); const t = setInterval(load, 10000); return () => clearInterval(t) }, [load])
  const shown = cards.filter(k => botId === undefined || k.bot_id === botId)
  const tick = (k: Card) => (line: number, text: string) =>
    invoke<Card>('card_tick', { chatId, id: k.id, line, text }).then(n => setCards(cs => cs.map(c => c.id === n.id ? n : c)), e => { tell(String(e)); void load() })
  const remove = (k: Card) => ask(`Remove the card “${k.title}”?${k.routine_id ? ' Its routine makes a new one on its next run.' : ''}`, 'Remove', true)
    .then(ok => { if (ok) void invoke('card_delete', { chatId, id: k.id }).then(load, e => tell(`Couldn't remove it: ${e}`)) })
  return (
    <div className="pinned-cards">
      <GoalCard chatId={chatId} botId={botId} botName={botName} />
      {shown.map(k => (
        <details key={k.id} className="pinned-card" open style={{ '--pig': pigment(k.bot_id) } as React.CSSProperties}>
          <summary>
            <Icon name="pin" size={13} /><span className="pinned-title">{k.title}</span>
            {/* A routine's card is a snapshot: say when it was true, not just when it was touched. */}
            <span className="mono hint" title={fullTime(k.updated_at)}>{k.by_you ? 'you' : botName(k.bot_id)} · {k.routine_id && !k.by_you ? `as of ${ago(k.updated_at)}` : ago(k.updated_at)}</span>
            <span className="pinned-acts"><button className="btn btn-ghost btn-danger btn-sm" title="Remove this card" aria-label="Remove this card" onClick={e => { e.preventDefault(); void remove(k) }}><Icon name="trash" size={13} /></button></span>
          </summary>
          <Commentable title={k.title} item={{ kind: 'card', chat: chatId, id: k.id }} text={k.body} onChanged={load}><Markdown text={k.body} onTick={tick(k)} /></Commentable>
          {k.changes.length > 0 && <div className="card-changes" title={`Compared with the version from ${fullTime(k.prev_at)}`}>
            <span className="hint">Changed since {ago(k.prev_at)}</span>
            <ul>{k.changes.map((c, i) => <li key={i}>{c}</li>)}</ul>
          </div>}
        </details>
      ))}
    </div>
  )
}
