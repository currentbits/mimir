import { useContext, useEffect, useRef, useState } from 'react'
import { invoke } from '../api'
import { fullTime } from '../format'
import { Bots, useLoad } from '../shared'
import { Icon } from '../ui'
import { choosingSource as choosing, type ProjectSource, type SourceLabel as Label, type SourcePassage as Passage, type SourceChoice } from '../work'

const kind = { card: 'Card', kept: 'Kept reply', file: 'File', sent: 'Sent file', memory: 'Memory' }

function Origin({ label }: { label: Label }) {
  const botOf = useContext(Bots)
  return <div className="source-origin">
    <strong>{label.name}</strong>
    <span>{kind[label.section]} · {label.bot_id != null && <>{botOf(label.bot_id).name} · </>}{fullTime(label.at)}</span>
    {label.outside && <span>Includes outside content</span>}
  </div>
}

function Choices({ change }: { change: (s: SourceChoice) => void }) {
  const list = useLoad(() => invoke<Label[]>('project_sources'), [])
  const [query, setQuery] = useState('')
  const rows = list.data?.filter(l => (l.name + ' ' + kind[l.section]).toLowerCase().includes(query.trim().toLowerCase()))
  return <>
    <strong>Choose a source</strong>
    <p className="hint">Preview one kept reply, card, text file or shared built-in chat memory. Only the passage you attach goes to the member.</p>
    <input type="search" className="input" placeholder="Find by name or type" aria-label="Find a source" value={query} onChange={e => setQuery(e.target.value)}
      onKeyDown={e => { if (e.key === 'Enter') e.preventDefault() }} />
    {list.error ? <p role="alert" className="error">{list.error}</p> : !rows ? <span role="status">Loading sources…</span>
      : rows.length ? <div className="source-list">{rows.map(l =>
        <button type="button" key={l.key} onClick={() => change({ preview: l.item })}>
          <Origin label={l} /><Icon name="chevron" size={14} />
        </button>)}</div> : <p className="hint">{query ? 'No matching sources.' : 'Keep a reply in the Library to use it here.'}</p>}
  </>
}

function Preview({ item, change }: { item: ProjectSource['item']; change: (s: SourceChoice) => void }) {
  // A preview stays fixed across tab switches. Only a deliberate reopen loads a newer version.
  const [data, setData] = useState<Passage>()
  const [error, setError] = useState('')
  const [selection, setSelection] = useState('')
  const field = useRef<HTMLTextAreaElement>(null)
  useEffect(() => {
    let live = true
    invoke<Passage>('project_source', { item }).then(v => { if (live) setData(v) }, e => { if (live) setError(String(e)) })
    return () => { live = false }
  }, [item])
  // Touch selection handles and keyboard shortcuts can change a textarea range
  // without a React mouse or key event. Read the actual range in both cases.
  useEffect(() => {
    const t = field.current
    if (!t) return
    const read = () => setSelection(t.value.slice(t.selectionStart, t.selectionEnd))
    t.addEventListener('select', read)
    t.addEventListener('selectionchange', read)
    return () => {
      t.removeEventListener('select', read)
      t.removeEventListener('selectionchange', read)
    }
  }, [data])
  if (error) return <p role="alert" className="error">{error}</p>
  if (!data) return <span role="status">Opening source…</span>
  const count = Array.from(selection).length
  return <>
    <Origin label={data.label} />
    <label className="field-label">Highlight the passage to share
      <textarea className="textarea selectable" rows={6} readOnly ref={field} value={data.text} data-testid="source-text"
        onSelect={({ currentTarget: t }) => setSelection(t.value.slice(t.selectionStart, t.selectionEnd))} />
    </label>
    <div className="source-actions">
      <button type="button" className="btn btn-sm" onClick={() => { field.current?.focus(); field.current?.select(); setSelection(data.text) }}>Select all</button>
      <span className="hint" role="status">{count.toLocaleString()} of 8,000 characters</span>
    </div>
    {count > 8000 ? <p className="error">Select a shorter passage.</p> : selection.trim() && <>
      <strong>Selected text</strong><blockquote className="source-quote">{selection}</blockquote>
    </>}
    <button type="button" className="btn btn-sm btn-primary" disabled={!selection.trim() || count > 8000}
      onClick={() => change({ ...data, text: selection })}>Attach selection</button>
  </>
}

export function SourcePicker({ choice, change, bot, busy }: {
  choice: SourceChoice; change: (s: SourceChoice) => void; bot: string; busy: boolean
}) {
  if (!choice) return <button type="button" className="btn btn-sm source-open" disabled={busy} onClick={() => change('choose')}>
    <Icon name="attach" size={14} />Attach source</button>
  return <section className="source-picker" aria-label="Request source" data-testid="source-picker">
    {choice === 'choose' ? <Choices change={change} /> : 'preview' in choice ? <Preview item={choice.preview} change={change} /> : <>
      <strong>Attached for {bot}</strong>
      <Origin label={choice.label} />
      <blockquote className="source-quote selectable">{choice.text}</blockquote>
      <p className="hint">Only this text goes with this request. Deleting the original later can’t recall it.</p>
    </>}
    <div className="source-actions">
      {choice !== 'choose' && <button type="button" disabled={busy} className="btn btn-sm" onClick={() => change('choose')}>Choose another</button>}
      <button type="button" disabled={busy} className="btn btn-sm btn-ghost" onClick={() => change(null)}>{choosing(choice) ? 'Cancel selection' : 'Remove source'}</button>
    </div>
  </section>
}
