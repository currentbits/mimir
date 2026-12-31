// "Why now?" on a routine's message: what started it and the rules it ran under, with the three ways to hear from it
// less: only when something holds (tried against its past results first), in the daily digest, or not at all for now.
import { useEffect, useState } from 'react'
import { invoke } from '../api'
import { ago, schedule } from '../format'
import { useLoad } from '../shared'
import { tell } from '../ui'
import type { Routine } from '../types'

type Why = { routine: Routine | null; started_at: number; delivered: string | null; why: string[]; runs: number; spoke: number }
type Preview = { understood: boolean; checked: number; said_something: number; would_send: number; past: { at: number; said: string; send: boolean | null }[] }

export function WhyNow({ chatId, runId, onChange }: { chatId: number; runId: number; onChange: () => void }) {
  const d = useLoad(() => invoke<Why>('why_now', { chatId, runId }), [chatId, runId])
  const [rule, setRule] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  if (d.error) return <div className="why-now"><p className="hint">{d.error}</p></div>
  if (!d.data) return null
  const { routine: r, why, runs, spoke } = d.data
  const act = async (p: Promise<unknown>, msg: string) => {
    setBusy(true)
    try {
      await p
      tell(msg)
      onChange()
    } catch (e) {
      tell(String(e))
    } finally {
      // A rejected pause can mean the routine changed. Show its current revision before another attempt.
      await d.reload()
      setBusy(false)
    }
  }
  return (
    <div className="why-now">
      <ul>{why.map((w, i) => <li key={i}>{w}</li>)}</ul>
      {r && <p className="hint">
        {r.once ? 'Once' : schedule(r.cron)} · “{r.prompt.length > 90 ? `${r.prompt.slice(0, 90)}…` : r.prompt}”
        {runs > 1 && ` · wrote to you in ${spoke} of its last ${runs} runs`}
      </p>}
      {r && !r.once && <>
        {rule === null ? <div className="er">
          <button className="btn btn-sm" disabled={busy} onClick={() => setRule(r.only_when ?? '')}>{r.only_when ? `Only when: ${r.only_when}` : 'Only when…'}</button>
          {r.delivery !== 'digest' && <button className="btn btn-sm btn-ghost" disabled={busy} title="One message a day with everything that waited" onClick={() => act(invoke('set_delivery', { chatId, id: r.id, delivery: 'digest' }), 'Moved to your daily digest')}>Move to digest</button>}
          <button className="btn btn-sm btn-ghost" disabled={busy} onClick={() => act(invoke('update_routine', { expectedRevision: r.revision, chatId, id: r.id, cron: r.cron, prompt: r.prompt, quiet: r.quiet, paused: true, ends: null }), 'Paused. Resume it in Routines.')}>Pause</button>
        </div> : <div className="only-when">
          <input className="input" autoFocus placeholder="e.g. the price is below $80, or Sam replied" aria-label="Only tell me when" maxLength={200} value={rule}
            onChange={e => setRule(e.target.value)} onKeyDown={e => { if (e.key === 'Escape') setRule(null) }} />
          <RulePreview routine={r} rule={rule} />
          <div className="er">
            <button className="btn btn-sm btn-primary" disabled={busy || rule.trim() === (r.only_when ?? '')} onClick={() => act(invoke('set_only_when', { chatId, id: r.id, rule: rule.trim() }).then(() => setRule(null)), rule.trim() ? 'It only writes when that holds' : 'It writes whenever there’s something')}>Save</button>
            {r.only_when && <button className="btn btn-sm btn-ghost" disabled={busy} onClick={() => act(invoke('set_only_when', { chatId, id: r.id, rule: '' }).then(() => setRule(null)), 'It writes whenever there’s something')}>Remove the rule</button>}
            <button className="btn btn-sm btn-ghost" onClick={() => setRule(null)}>Cancel</button>
          </div>
        </div>}
      </>}
    </div>
  )
}

/** Use the same estimate in chat and in the editor. An older response must never describe a newer rule. */
export function RulePreview({ routine, rule }: { routine: Routine; rule: string }) {
  const { chat_id: chatId, id } = routine
  const [result, setResult] = useState<{ rule: string; preview: Preview } | null>(null)
  useEffect(() => {
    if (!rule.trim()) return
    let live = true
    const timer = setTimeout(() => {
      invoke<Preview>('only_when_preview', { chatId, id, rule: rule.trim() }).then(
        preview => { if (live) setResult({ rule, preview }) }, () => {},
      )
    }, 250)
    return () => { live = false; clearTimeout(timer) }
  }, [chatId, id, rule])
  if (result?.rule !== rule) return null
  const { preview } = result
  const examples = preview.past.filter(p => p.said)
  return <div className="only-when-preview" role="status">
    <p className="hint">{!preview.checked ? 'No past results to try it on yet.'
      : preview.understood ? `Numeric matches · ${preview.would_send} of ${preview.checked} recent ${preview.checked === 1 ? 'result' : 'results'}. The bot checks the full condition when it runs.`
      : 'Mimir can only preview simple number comparisons. The bot checks this condition when it runs.'}</p>
    {preview.understood && examples.length > 0 && <ul>
      {examples.map((p, i) => <li key={i} className={p.send ? 'send' : 'held'}><span className="mono hint">{ago(p.at)}</span> {p.send ? 'Match' : 'No match'} · {p.said}</li>)}
    </ul>}
  </div>
}
