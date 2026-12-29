import { useState } from 'react'
import { invoke } from './api'
import { plain, savedView, type TableView } from './comparison.core'
import { Icon } from './ui'

export type TrackerSource = { bot: number; message: number; open: (id: number) => void }
export type TrackerRow = {
  id: number; revision: number; title: string; bot_id: number; checked: number; changed: number; routine_id: number | null; issue: string | null
}
export type TrackerSummary = TrackerRow & { unreviewed: number; starred_changes: number }
export type TrackerUpdate = Pick<TrackerSummary, 'id' | 'title' | 'bot_id' | 'checked' | 'unreviewed' | 'starred_changes'> & {
  today_mode: 'all' | 'starred'; failed: boolean
}
export function TrackButton({ source, rows, view }: { source: TrackerSource; rows: string[][]; view: TableView }) {
  const [open, setOpen] = useState(false)
  const [choices, setChoices] = useState<TrackerRow[]>([])
  const [title, setTitle] = useState(() => rows[0].map(plain).join(' · ').slice(0, 100))
  const [key, setKey] = useState(0)
  const [id, setId] = useState(0)
  const [error, setError] = useState('')
  const [busy, setBusy] = useState(false)
  const existing = choices.find(t => t.id === id)
  const save = async () => {
    if (busy) return
    setBusy(true)
    try {
      const fields = existing ? { id, revision: existing.revision } : { title, key, view: savedView(rows, key, view) }
      const saved = await invoke<number>('save_tracker', { ...fields, botId: source.bot, messageId: source.message, rows })
      setOpen(false)
      source.open(saved)
    } catch (e) { setError(String(e)) } finally { setBusy(false) }
  }
  if (!open) return <button type="button" className="btn btn-ghost btn-sm track-this" onClick={() => {
    setOpen(true); setError(''); setId(0)
    invoke<TrackerRow[]>('trackers').then(list => setChoices(list.filter(t => t.bot_id === source.bot)), e => setError(String(e)))
  }}><Icon name="archive" size={14} />Track this in Library</button>
  return <div className="track-save" data-testid="track-save">
    {choices.length > 0 && <label className="field-label">Save to
      <select className="select" value={id} onChange={e => { setId(Number(e.target.value)); setError('') }}>
        <option value={0}>New tracker</option>
        {choices.map(t => <option key={t.id} value={t.id}>Update {t.title}</option>)}
      </select>
    </label>}
    {existing ? <span>Replace the current values in “{existing.title}”. The reviewed snapshot, notes and saved view stay in place. Column headings must match.</span> : <>
      <label className="field-label">Tracker name<input className="input" maxLength={100} value={title} onChange={e => setTitle(e.target.value)} /></label>
      <label className="field-label">Match rows by
        <select className="select" value={key} onChange={e => setKey(Number(e.target.value))}>
          {rows[0].map((h,i) => <option key={i} value={i}>{plain(h) || 'Column ' + (i + 1)}</option>)}
        </select>
      </label>
      <span>Choose a unique, stable identifier. Saves all {rows.length - 1} rows, including hidden ones, with your current filter, sort and stars. No automatic checks until you set them up.</span>
    </>}
    {error && <span role="alert" className="error">{error}</span>}
    <div className="track-actions">
      <button type="button" className="btn btn-primary" disabled={busy || (!existing && !title.trim())} onClick={save}>{existing ? 'Update tracker' : 'Save tracker'}</button>
      <button type="button" className="btn btn-ghost" disabled={busy} onClick={() => setOpen(false)}>Cancel</button>
    </div>
  </div>
}
