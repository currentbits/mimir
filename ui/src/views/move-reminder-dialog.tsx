import { useEffect, useRef, useState } from 'react'
import { invoke } from '../api'
import { fullTime, IDLE } from '../format'
import { keepTab } from '../ui'
import type { Routine } from '../types'

function localTime(at: number) {
  const d = new Date(at * 1000)
  return new Date(+d - d.getTimezoneOffset() * 60000).toISOString().slice(0, 16)
}

export function MoveReminder({ r, reload, close }: { r: Routine; reload: () => Promise<void>; close: (at?: number) => void }) {
  const original = localTime(r.next_fire)
  const [value, setValue] = useState(original)
  const [busy, setBusy] = useState(false)
  const [stale, setStale] = useState(false)
  const [error, setError] = useState('')
  const [now, setNow] = useState(() => Date.now())
  const cancel = useRef<HTMLButtonElement>(null)
  useEffect(() => {
    const timer = setInterval(() => setNow(Date.now()), 30000)
    return () => clearInterval(timer)
  }, [])
  useEffect(() => {
    if (stale && !busy) cancel.current?.focus()
  }, [stale, busy])
  // Shortcuts start at the saved time. Calendar days keep the wall time across clock changes.
  const [shortcut, setShortcut] = useState<number | null>(null)
  const change = (text: string, exact: number | null = null) => {
    setValue(text)
    setShortcut(exact)
    setError('')
  }
  const later = (days: number) => {
    const d = new Date(r.next_fire * 1000)
    if (days) d.setDate(d.getDate() + days)
    else d.setTime(+d + 3600000)
    change(localTime(+d / 1000), +d / 1000)
  }
  const at = shortcut ?? new Date(value).getTime() / 1000
  const problem = !Number.isFinite(at) || at * 1000 <= now || at >= IDLE ? 'Choose a future time before 2100.'
    : localTime(at) !== value ? 'That time doesn’t exist on your local clock. Choose another time.' : ''
  const valid = !busy && !stale && !problem && (shortcut !== null || value !== original)
  const save = async () => {
    if (!valid) return
    setBusy(true)
    try {
      const moved = await invoke<boolean>('move_reminder', { chatId: r.chat_id, id: r.id, botId: r.bot_id, prompt: r.prompt, expected: r.next_fire, at })
      if (!moved) setStale(true)
      await reload()
      if (moved) close(at)
    } catch (e) { setError(String(e)) } finally { setBusy(false) }
  }
  return <div className="ask-backdrop" onMouseDown={e => { if (!busy && e.target === e.currentTarget) close() }}>
    <form className="ask-box move-reminder" role="dialog" aria-modal="true" aria-labelledby="move-title" aria-describedby="move-source"
      onSubmit={e => { e.preventDefault(); void save() }} onKeyDown={e => {
        if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); if (!busy) close() }
        else keepTab(e)
      }}>
      <h2 id="move-title">Move reminder</h2>
      <p className="selectable" id="move-source">{r.prompt}</p>
      <div className="hint">Scheduled for {fullTime(r.next_fire)}{r.paused && ' · Stays paused'}</div>
      <div className="move-choices">
        {([[0, '+1 hour'], [1, '+1 day'], [7, '+1 week']] as const).map(([days, label]) =>
          <button type="button" className="btn btn-sm" key={days} disabled={busy || stale} onClick={() => later(days)}>{label}</button>)}
      </div>
      <label className="field-label">New time on this device
        <input className="input" type="datetime-local" value={value} autoFocus required disabled={busy || stale}
          onChange={e => { setNow(Date.now()); change(e.target.value) }} aria-invalid={!!problem} aria-describedby="move-preview" />
      </label>
      <div id="move-preview" role="status" className={problem || error || stale ? 'error' : 'hint'}>
        {stale ? 'This reminder changed or is no longer pending. Close and check the latest time.' : error || problem || (valid ? `Move to ${fullTime(at)}` : 'Only the time will change.')}
      </div>
      <div className="ask-actions">
        <button ref={cancel} type="button" className="btn btn-ghost" disabled={busy} onClick={() => close()}>{stale ? 'Close' : 'Cancel'}</button>
        {!stale && <button className="btn btn-primary" disabled={!valid}>{busy ? 'Moving…' : 'Move reminder'}</button>}
      </div>
    </form>
  </div>
}
