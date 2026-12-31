import { useEffect, useRef, useState } from 'react'
import { invoke } from '../api'
import { fullTime, IDLE } from '../format'
import { useLoad } from '../shared'
import type { Routine } from '../types'
import { keepTab } from '../ui'

/** Review the actual next pair on the server's clock, including any previous skips. */
export function SkipRun({ r, reload, close }: { r: Routine; reload: () => Promise<void>; close: (at?: number) => void }) {
  const preview = useLoad(() => invoke<number[]>('routine_preview', { cron: r.cron, ends: r.ends, first: r.next_fire }), [r])
  const [busy, setBusy] = useState(false)
  const [stale, setStale] = useState(false)
  const [error, setError] = useState('')
  const cancel = useRef<HTMLButtonElement>(null)
  const [first, resume] = preview.data ?? []
  const problem = stale || (preview.data && first !== r.next_fire)
    ? 'This run changed or is no longer available. Close and check the latest schedule.'
    : preview.error || (preview.data && (!resume || resume >= IDLE) ? 'This is the last scheduled run. There’s no later run to resume on.' : '')
  useEffect(() => {
    if (!busy && (problem || error)) cancel.current?.focus()
  }, [busy, problem, error])
  const save = async () => {
    if (busy || problem || !resume) return
    setBusy(true)
    setError('')
    try {
      const skipped = await invoke<boolean>('skip_routine', {
        chatId: r.chat_id, id: r.id, botId: r.bot_id, prompt: r.prompt, cron: r.cron, expected: r.next_fire, resume,
      })
      if (!skipped) setStale(true)
      await reload()
      if (skipped) close(resume)
    } catch (e) { setError(String(e)) } finally { setBusy(false) }
  }
  return <div className="ask-backdrop" onMouseDown={e => { if (!busy && e.target === e.currentTarget) close() }}>
    <form className="ask-box move-reminder" role="dialog" aria-modal="true" aria-labelledby="skip-title" aria-describedby="skip-source skip-preview"
      onSubmit={e => { e.preventDefault(); void save() }} onKeyDown={e => {
        if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); if (!busy) close() }
        else keepTab(e)
      }}>
      <h2 id="skip-title">Skip next run?</h2>
      <p className="selectable" id="skip-source">{r.prompt}</p>
      <div id="skip-preview" role="status">
        {problem ? <span className="error">{problem}</span> : !resume ? 'Checking schedule…' : <>
          <dl className="skip-times">
            <dt>Skip</dt><dd><time dateTime={new Date(first * 1000).toISOString()}>{fullTime(first)}</time></dd>
            <dt>Resume</dt><dd><time dateTime={new Date(resume * 1000).toISOString()}>{fullTime(resume)}</time></dd>
          </dl>
          <div className="hint">Times are shown on this device. The regular schedule stays the same.</div>
        </>}
        {error && <div className="error">{error}</div>}
      </div>
      <div className="ask-actions">
        <button ref={cancel} type="button" className="btn btn-ghost" autoFocus disabled={busy} onClick={() => close()}>{problem ? 'Close' : 'Cancel'}</button>
        {!problem && <button className="btn btn-primary" disabled={busy || !resume}>{busy ? 'Skipping…' : 'Skip next run'}</button>}
      </div>
    </form>
  </div>
}
