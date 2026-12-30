import { useContext, useEffect, useRef, useState } from 'react'
import { invoke } from '../api'
import { ComparisonTable } from '../comparison'
import { exported, fingerprint, plain, type TrackerView } from '../comparison.core'
import { costText, fullTime, schedule } from '../format'
import { inline } from '../markdown'
import { Bots, LOCAL, useLoad, when } from '../shared'
import type { TrackerRow } from '../tracker-save'
import type { Projection, Routine } from '../types'
import { ask, Icon } from '../ui'
import { RoutineAccess } from './routine-access'
import './tracker.css'

type Snapshot = {
  key: number; rows: string[][]; baseline: string[][]; baseline_at: number
  view: TrackerView; notes: Record<string, string>
}
type Tracker = TrackerRow & { data: Snapshot; managed: boolean; today_mode: 'all' | 'starred' | 'off' }
type Update = (edit: Record<string, unknown>) => Promise<boolean>
type Controls = { t: Tracker; busy: boolean; update: Update }

// Always compare the whole table, even when the saved view hides some rows.
function changes({ rows, baseline, key, view }: Snapshot) {
  const picked = new Set(view.picked)
  const before = new Map(baseline.slice(1).map(row => [row[key], row]))
  const list: { name: string; detail: string; starred: boolean }[] = []
  for (const row of rows.slice(1)) {
    const old = before.get(row[key])
    const name = exported(row[key]), starred = picked.has(row[key])
    if (!old) list.push({ name, starred, detail: 'Added' })
    else {
      const differences = row.flatMap((v, j) => v === old[j] ? [] :
        [`${plain(rows[0][j]) || 'Column ' + (j + 1)} · ${exported(old[j]) || 'empty'} → ${exported(v) || 'empty'}`])
      if (differences.length) list.push({ name, starred, detail: differences.join(' · ') })
    }
    before.delete(row[key])
  }
  for (const name of before.keys()) list.push({ name: exported(name), starred: picked.has(name), detail: 'Missing from latest check' })
  return list.sort((a, b) => Number(b.starred) - Number(a.starred))
}

function Notes({ t, busy, update }: Controls) {
  const { rows, key, notes } = t.data
  const keys = rows.slice(1).map(r => r[key])
  const missing = Object.keys(notes).filter(k => !keys.includes(k))
  const [selected, choose] = useState(keys[0])
  const active = keys.includes(selected) || missing.includes(selected) ? selected : keys[0]
  const saved = Object.hasOwn(notes, active) ? notes[active] : ''
  return <details className="track-fold">
    <summary>Private notes · {Object.keys(notes).length}{missing.length > 0 && ` · ${missing.length} on missing rows`}</summary>
    <div className="track-stack">
      <p>Only saved in this tracker. Notes stay with the exact value in “{plain(rows[0][key])}” and never go into the routine or CSV.</p>
      <label className="field-label">Row<select className="select" value={active} onChange={e => choose(e.target.value)}>
        {[...keys, ...missing].map(k => <option key={k} value={k}>{k}{missing.includes(k) && ' (missing)'}</option>)}
      </select></label>
      {/* Reload changes to this note even when the table is identical. Unrelated revisions keep the draft. */}
      <NoteEditor key={JSON.stringify([active, saved])} active={active} saved={saved} keys={keys} notes={notes}
        busy={busy} update={update} choose={choose} />
    </div>
  </details>
}

function NoteEditor({ active, saved, keys, notes, busy, update, choose }: {
  active: string; saved: string; keys: string[]; notes: Snapshot['notes']; busy: boolean; update: Update; choose: (row: string) => void
}) {
  const [text, setText] = useState(saved)
  const [target, setTarget] = useState('')
  const move = async () => {
    if (target && await ask(`Move the note from “${active}” to “${target}”?`, 'Move note') &&
      await update({ action: 'move', from: active, to: target })) {
      choose(target)
    }
  }
  return <>
    <label className="field-label">Private note<textarea className="textarea" maxLength={1000} value={text} onChange={e => setText(e.target.value)} /></label>
    <div className="track-actions">
      <button type="button" className="btn" disabled={busy || (!text.trim() && !Object.hasOwn(notes, active))}
        onClick={async () => { if (await update({ action: 'note', row: active, text }) && !text.trim()) choose(keys[0]) }}>
        {text.trim() || !Object.hasOwn(notes, active) ? 'Save note' : 'Remove note'}</button>
    </div>
    {!keys.includes(active) && <div className="track-actions">
      <select className="select" aria-label="Move note to" value={target} onChange={e => setTarget(e.target.value)}>
        <option value="">Move saved note to…</option>
        {keys.filter(k => !Object.hasOwn(notes,k)).map(k => <option key={k} value={k}>{k}</option>)}
      </select>
      <button type="button" className="btn" disabled={busy || !target || text !== saved} onClick={move}>Move note</button>
    </div>}
  </>
}

function Refresh({ t, busy, update }: Controls) {
  const routines = useLoad(() => invoke<Routine[]>('routines', { chatId: LOCAL }), [t.routine_id])
  const costs = useLoad(() => invoke<Record<string, Projection>>('routine_costs', { chatId: LOCAL }), [t.routine_id, t.checked])
  const [choice, setChoice] = useState(0)
  const [weekly, setWeekly] = useState(false)
  const [time, setTime] = useState('08:00')
  const [prompt, setPrompt] = useState('')
  const [review, setReview] = useState(false)
  const [hour, minute] = time.split(':').map(Number)
  const cron = `${minute} ${hour} * * ${weekly ? 'Mon' : '*'}`
  const options = (routines.data ?? []).filter(r => r.bot_id === t.bot_id && !r.once)
  const selected = options.find(r => r.id === (t.routine_id || choice))
  const draft = { bot_id: t.bot_id, cron, quiet: true, delivery: 'log' as const, urgent: false, watch: '', at: null }
  const ready = choice ? !!selected : !!time && !!prompt.trim()
  const save = async () => {
    const edit = choice ? { action: 'link', routineId: choice } : { action: 'schedule', prompt: prompt.trim(), hour, minute, weekly }
    if (await update(edit)) { setReview(false); setChoice(0); setPrompt('') }
  }
  const disconnect = async () => {
    if (await ask(t.managed ? 'Disconnect and pause the routine made for this tracker?' : 'Disconnect this tracker? The existing routine will keep running.', 'Disconnect')) {
      if (await update({ action: 'disconnect' })) setReview(false)
    }
  }
  return <div className="track-stack">
    <p>Only future results with one matching table update the tracker. Use these exact headings in order.</p>
    <code>{t.data.rows[0].join(' | ')}</code>
    {routines.error && <p className="error">{routines.error}</p>}
    {!t.routine_id && <>
      <label className="field-label">Refresh source
        <select className="select" value={choice} onChange={e => { setChoice(Number(e.target.value)); setReview(false) }}>
          <option value={0}>New Quiet routine</option>
          {options.map(r => <option key={r.id} value={r.id}>{when(r)} · {r.prompt.slice(0, 80)}</option>)}
        </select>
      </label>
      {!choice && <>
        <label className="field-label">Instructions for the bot
          <textarea className="textarea" placeholder="Where should the bot look? Ask for a Markdown table with the headings above." maxLength={4000}
            value={prompt} onChange={e => { setPrompt(e.target.value); setReview(false) }} />
        </label>
        <p>Only these instructions go into the new routine. It runs in the built-in chat with Quiet on and saves results in Activity.</p>
        <div className="track-actions">
          <select className="select" aria-label="Frequency" value={weekly ? 'weekly' : 'daily'} onChange={e => { setWeekly(e.target.value === 'weekly'); setReview(false) }}>
            <option value="daily">Every day</option><option value="weekly">Every Monday</option>
          </select>
          <input type="time" className="input" aria-label="Refresh time" value={time} onChange={e => { setTime(e.target.value); setReview(false) }} />
        </div>
        {time && <p>{schedule(cron)} · Mimir’s local time · {weekly ? '4–5' : 'About 30'} AI runs per month. Cost depends on the model and inputs.</p>}
      </>}
    </>}
    {selected && <>
      <b>{when(selected)}{selected.paused && ' · Paused'}</b><p>{selected.prompt}</p>
      <p>{costText(costs.data?.[selected.id]) || 'Runs can use AI tokens. No cost estimate yet.'} Linking adds no extra runs.</p>
    </>}
    <div className="track-actions">
      {!review && <button className="btn" type="button" disabled={t.routine_id ? !selected : !ready} onClick={() => setReview(true)}>Review access</button>}
      {t.routine_id && <button className="btn" type="button" disabled={busy} onClick={disconnect}>Disconnect</button>}
    </div>
    {review && <RoutineAccess chatId={LOCAL} routineId={selected?.id} draft={selected ? undefined : draft} onClose={() => setReview(false)}
      confirm={!t.routine_id && ready ? { label: choice ? 'Link routine' : 'Schedule refresh', busy, run: save } : undefined} />}
  </div>
}

export function TrackerDetail({ id, latest, onClose, onChanged, onGone }: {
  id: number; latest?: number; onClose: () => void; onChanged: () => void; onGone: () => void
}) {
  const load = useLoad(() => invoke<Tracker>('tracker', { id }), [id])
  const t = load.data
  const botOf = useContext(Bots)
  const [error, setError] = useState('')
  const [busy, setBusy] = useState(false)
  const [setup, setSetup] = useState(false)
  const [baseline, setBaseline] = useState(false)
  const title = useRef<HTMLHeadingElement>(null)
  const loaded = !!t
  useEffect(() => { title.current?.focus() }, [loaded])
  const update: Update = async edit => {
    if (!t || busy) return false
    setBusy(true)
    setError('')
    try {
      await invoke('update_tracker', { ...edit, id, revision: t.revision })
      if (edit.action === 'delete') onGone()
      else { await load.reload(); onChanged() }
      return true
    } catch (e) { setError(String(e)); return false } finally { setBusy(false) }
  }
  const remove = async () => {
    const extra = t?.managed ? ' Its refresh routine will be paused.' : t?.routine_id ? ' Its linked routine will keep running.' : ''
    if (await ask('Delete this tracker, snapshots and notes?' + extra, 'Delete', true)) await update({ action: 'delete' })
  }
  const diff = t ? changes(t.data) : []
  const reload = () => { setError(''); void load.reload(); onChanged() }
  return <section className="lib-detail tracker" aria-label="Saved tracker" data-testid="tracker">
    <div className="lib-detail-top"><button className="btn btn-ghost lib-back" onClick={onClose}><Icon name="chevron" className="flip" />Back</button></div>
    {(error || load.error) && <p className="error" role="alert">{error || load.error} <button className="btn" onClick={reload}>Reload</button></p>}
    {t && <>
      <div>
        <span className="hint">Tracker · {botOf(t.bot_id).name} · {t.routine_id ? 'Linked routine' : 'Manual updates'}</span>
        <h2 className="lib-title" ref={title} tabIndex={-1}>{t.title}</h2>
      </div>
      {latest && latest > t.revision && <div className="track-actions" role="status">A newer version is ready. <button className="btn" onClick={reload}>Load latest</button></div>}
      {t.issue && <p className="track-warning" role="status">{t.issue} Showing the last good snapshot.</p>}
      <div className="track-stats">
        <div><b>{t.data.rows.length - 1}</b>Rows</div>
        <div><b>{diff.length}</b>Changed</div>
        <div><b>{t.data.view.picked.length}</b>Starred</div>
      </div>
      <p className="hint">Last successful check · {fullTime(t.checked)}<br />Last change · {fullTime(t.changed)}</p>
      <details className="track-fold" open={diff.length > 0}>
        <summary>Changes since your last review · {diff.length}</summary>
        <p>Across all rows since {fullTime(t.data.baseline_at)}.</p>
        {diff.length ? <>
          <ul className="track-diff">{diff.map((item,i) => <li key={i}><b>{item.starred && <span className="track-star" aria-label="Starred" role="img">★ </span>}{item.name}</b> {item.detail}</li>)}</ul>
          <button className="btn" disabled={busy} onClick={() => update({ action: 'review' })}>Mark all reviewed</button>
        </> : <p>No changes to review.</p>}
      </details>
      {t.today_mode && <div className="track-stack track-today">
        <label className="field-label">Show on Today
          <select className="select" value={t.today_mode} disabled={busy}
            onChange={e => void update({ action: 'today', mode: e.target.value })}>
            <option value="all">All changes</option>
            <option value="starred">Starred rows only</option>
            <option value="off">Off</option>
          </select>
        </label>
        <p className="hint">{t.today_mode === 'starred' && !t.data.view.picked.length
          ? 'Star a row and save the view to see its changes on Today.'
          : 'This controls the Today list. Your refresh schedule and notifications stay the same.'}</p>
      </div>}
      <details className="track-fold" onToggle={e => setBaseline(e.currentTarget.open)}>
        <summary>Reviewed snapshot · {fullTime(t.data.baseline_at)}</summary>
        {baseline && <div className="md"><ComparisonTable key={fingerprint(t.data.baseline)} rows={t.data.baseline} render={inline} /></div>}
      </details>
      <div className="md">
        {/* A saved shortlist can change in another window even when the table values stay the same. */}
        <ComparisonTable key={fingerprint(t.data.rows) + JSON.stringify(t.data.view)} rows={t.data.rows} render={inline}
          tracked={{ key: t.data.key, view: t.data.view, notes: t.data.notes, busy, save: view => update({ action: 'view', view }) }} />
      </div>
      <Notes key={fingerprint(t.data.rows)} t={t} busy={busy} update={update} />
      <details className="track-fold" onToggle={e => setSetup(e.currentTarget.open)}>
        <summary>{t.routine_id ? 'Refresh routine' : 'Set up automatic refresh'}</summary>
        {setup && <Refresh t={t} busy={busy} update={update} />}
      </details>
      <p className="hint">For a manual update, choose “Track this in Library” on another table from {botOf(t.bot_id).name} and select this tracker. Opening saved values uses no AI tokens.</p>
      <div className="track-actions"><button type="button" className="btn btn-ghost btn-danger" disabled={busy} onClick={remove}>Delete tracker</button></div>
    </>}
  </section>
}
