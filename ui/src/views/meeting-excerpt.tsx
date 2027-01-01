import { useState } from 'react'
import { localInvoke } from '../api'
import { mmss } from '../format'
import { useLoad } from '../shared'
import type { Bot } from '../types'
import { Icon } from '../ui'

export type MeetingLine = { ts: number; who: string; text: string }

type Props = { id: number; start: number; end?: number; lines: MeetingLine[]; bots: Bot[] }
type Selection = { snapshot: MeetingLine[]; from: number; to: number }
type Answer = { result: 'quote'; ts: number; text: string } | { result: 'no_agreement' | 'unknown' }

// Capture a fixed window only when requested. A late transcription can arrive between older lines.
function twoMinutes(lines: MeetingLine[], until: number): Selection | null {
  const from = lines.findIndex(l => l.ts >= until - 120 && l.ts <= until)
  if (from < 0) return null
  const next = lines.findIndex(l => l.ts > until)
  return { snapshot: lines, from, to: next < 0 ? lines.length - 1 : next - 1 }
}

const emptyWindow = 'No transcript lines in those two minutes yet. Choose another moment or wait for transcription.'

/** Lives inside the local recording or its saved copy. Never route a question through the connected server. */
export function MeetingExcerpt({ id, start, end, lines, bots }: Props) {
  const [selection, select] = useState<Selection | null>(null)
  const [error, fail] = useState('')
  const [saving, save] = useState(false)
  const marks = useLoad(() => localInvoke<number[]>('meeting', { action: 'marks', id, start }), [id, start])
  const change = async (ts?: number) => {
    save(true)
    fail('')
    try {
      await localInvoke('meeting', { action: ts === undefined ? 'mark' : 'unmark', id, start, ts })
      await marks.reload()
    } catch (e) { fail(String(e)) } finally { save(false) }
  }
  const preview = (until: number) => {
    const next = twoMinutes(lines, until)
    fail(next ? '' : emptyWindow)
    select(next)
  }
  return <div className="meeting-passage">
    <div className="passage-actions">
      {end === undefined && <button className="btn btn-sm" disabled={saving} onClick={() => change()}><Icon name="clock" size={14} />Mark this moment</button>}
      <button className="btn btn-sm" disabled={!lines.length || !!selection} onClick={() => preview(end ?? Math.floor(Date.now() / 1000))}>Review last 2 minutes</button>
      {lines.length > 0 && <button className="btn btn-sm btn-ghost" disabled={!!selection} onClick={() => {
        fail('')
        select({ snapshot: lines, from: 0, to: 0 })
      }}>Choose lines</button>}
    </div>
    {!!marks.data?.length && <div className="passage-actions">
      <span className="hint">Private bookmarks</span>
      {marks.data.map(ts => <span className="passage-mark" key={ts}>
        <button className="btn btn-sm btn-ghost" disabled={!!selection} title="Review the two minutes up to this moment" onClick={() => preview(ts)}>{mmss(ts - start)}</button>
        <button className="btn btn-sm btn-ghost" disabled={saving} aria-label={`Remove bookmark at ${mmss(ts - start)}`} onClick={() => change(ts)}>×</button>
      </span>)}
    </div>}
    {(error || marks.error) && <span className="error">{error || marks.error}</span>}
    {selection && <Review id={id} start={start} bots={bots} selection={selection} select={select}
      liveLines={end === undefined ? lines : undefined} />}
  </div>
}

function Review({ id, start, bots, selection, select, liveLines }: Pick<Props, 'id' | 'start' | 'bots'> & {
  selection: Selection; select: (next: Selection | null) => void; liveLines?: MeetingLine[]
}) {
  const { snapshot, from, to } = selection
  const added = (liveLines?.length ?? 0) - snapshot.length
  const [bot, choose] = useState(bots[0]?.id)
  const [question, ask] = useState('')
  const [answer, setAnswer] = useState<Answer | null>(null)
  const [error, fail] = useState('')
  const [sending, send] = useState(false)
  const recipient = bot ?? bots[0]?.id
  // Keep the response paired with the requested bot, including while the next account is loading.
  const account = useLoad(async () => recipient ? {
    bot: recipient, label: await localInvoke<string>('meeting', { action: 'excerpt_account', botId: recipient }),
  } : null, [recipient])
  const label = account.data?.bot === recipient ? account.data?.label : null
  const lines = snapshot.slice(from, to + 1)
  const oversized = lines.length > 100 || new TextEncoder().encode(lines.map(l => l.text).join('')).length > 16000
  const time = (ts: number) => mmss(Math.max(0, ts - start))
  const options = snapshot.map((l, i) => <option key={i} value={i}>{time(l.ts)} · {l.text.slice(0, 60)}</option>)
  const revise = (next: Selection | null) => {
    if (!next) { fail(emptyWindow); return }
    select(next)
    setAnswer(null)
    fail('')
  }
  const submit = async () => {
    if (!label || sending || oversized || !question.trim()) return
    send(true)
    fail('')
    setAnswer(null)
    try {
      setAnswer(await localInvoke<Answer>('meeting', { action: 'ask_excerpt', request: {
        id, start, lines, question: question.trim(), bot_id: recipient, account: label,
      } }))
    } catch (e) { fail(String(e)) } finally { send(false) }
  }
  return <section className="passage-review" aria-label="Review excerpt">
    <div className="passage-actions"><strong>Review excerpt</strong><span className="hint">{lines.length} {lines.length === 1 ? 'line' : 'lines'}</span>
      {liveLines && added > 0 && <button className="btn btn-sm" disabled={sending}
        onClick={() => revise(twoMinutes(liveLines, Math.floor(Date.now() / 1000)))}>
        {added} new {added === 1 ? 'line' : 'lines'} · Refresh last 2 minutes
      </button>}
      <button className="btn btn-sm btn-ghost" disabled={sending} onClick={() => select(null)}>Close excerpt</button></div>
    <div className="passage-range">
      <label>From<select className="select" disabled={sending} value={from} onChange={e => {
        const i = Number(e.target.value)
        revise({ snapshot, from: i, to: Math.max(i, to) })
      }}>{options}</select></label>
      <label>Through<select className="select" disabled={sending} value={to} onChange={e => {
        revise({ snapshot, from, to: Number(e.target.value) })
      }}>{options.slice(from)}</select></label>
    </div>
    <div className="passage-words selectable">{lines.map((l, i) => <div key={i}><span className="mono">{time(l.ts)}</span><span>{l.text}</span></div>)}</div>
    {oversized && <p className="error">Narrow the selection to at most 100 lines and 16 KB.</p>}
    <label>Question<input className="input" placeholder="Which date did we agree on?" maxLength={500} disabled={sending} value={question}
      onChange={e => { ask(e.target.value); setAnswer(null); fail('') }} /></label>
    {bots.length > 0 ? <label>Bot on this computer<select className="select" disabled={sending} value={recipient} onChange={e => {
      choose(Number(e.target.value)); setAnswer(null); fail('')
    }}>{bots.map(b => <option key={b.id} value={b.id}>{b.name}</option>)}</select></label> : <span className="hint">Set up a bot on this computer to ask a question.</span>}
    {label && <div className="passage-destination"><strong>Goes to {label}</strong>
      <div className="hint">Only your question and the words above are shared. Times, speaker labels, notes and chat history stay out. Tools and follow-ups are off. Uses AI tokens.</div></div>}
    <div className="passage-actions">
      <button className="btn btn-primary" disabled={sending || !label || oversized || !question.trim()} onClick={submit}>{sending ? 'Asking…' : 'Ask about excerpt'}</button>
    </div>
    {(account.error || error) && <div className="error" role="alert">{account.error || error}</div>}
    {answer && <div className="passage-answer selectable" role="status">{answer.result === 'quote'
      ? <><strong>{time(answer.ts)}</strong> “{answer.text}”</>
      : answer.result === 'no_agreement' ? 'No agreement in this excerpt.' : 'No answer in this excerpt.'}</div>}
  </section>
}
