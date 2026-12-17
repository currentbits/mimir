// "Why now?" on a routine's message: what started it and the rules it ran under, with the three ways to hear from it
// less: only when something holds (tried against its past results first), in the daily digest, or not at all for now.
import { useState } from 'react'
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
  const [preview, setPreview] = useState<Preview | null>(null)
  const [busy, setBusy] = useState(false)
  if (d.error) return <div className="why-now"><p className="hint">{d.error}</p></div>
  if (!d.data) return null
  const { routine: r, why, runs, spoke } = d.data
  const done = (msg: string) => { tell(msg); void d.reload(); onChange() }
  const act = (p: Promise<unknown>, msg: string) => { setBusy(true); p.then(() => done(msg), e => tell(String(e))).finally(() => setBusy(false)) }
  const tryRule = (text: string) => {
    setRule(text)
    setPreview(null)
    if (r && text.trim()) invoke<Preview>('only_when_preview', { chatId, id: r.id, rule: text.trim() }).then(setPreview, () => {})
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
          <button className="btn btn-sm" disabled={busy} onClick={() => tryRule(r.only_when ?? '')}>{r.only_when ? `Only when: ${r.only_when}` : 'Only when…'}</button>
          {r.delivery !== 'digest' && <button className="btn btn-sm btn-ghost" disabled={busy} title="One message a day with everything that waited" onClick={() => act(invoke('set_delivery', { chatId, id: r.id, delivery: 'digest' }), 'Moved to your daily digest')}>Move to digest</button>}
          <button className="btn btn-sm btn-ghost" disabled={busy} onClick={() => act(invoke('update_routine', { chatId, id: r.id, cron: r.cron, prompt: r.prompt, quiet: r.quiet, paused: true, ends: null }), 'Paused. Resume it in Routines.')}>Pause</button>
        </div> : <div className="only-when">
          <input className="input" autoFocus placeholder="e.g. the price is below $80, or Sam replied" aria-label="Only tell me when" value={rule}
            onChange={e => tryRule(e.target.value)} onKeyDown={e => { if (e.key === 'Escape') setRule(null) }} />
          {preview && rule.trim() && <div className="only-when-preview">
            <p className="hint">{!preview.checked ? 'No past results to try it on yet.'
              : preview.understood ? `Of its last ${preview.checked} runs, ${preview.would_send} would have come through (it wrote to you in ${preview.said_something}).`
              : `Mimir can't check this one against past results; the bot judges it on each run. It wrote to you in ${preview.said_something} of its last ${preview.checked}.`}</p>
            {preview.understood && preview.past.filter(p => p.said).length > 0 && <ul>
              {preview.past.filter(p => p.said).map((p, i) => <li key={i} className={p.send ? 'send' : 'held'}><span className="mono hint">{ago(p.at)}</span> {p.send ? 'would come' : 'held back'}: {p.said}</li>)}
            </ul>}
          </div>}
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
