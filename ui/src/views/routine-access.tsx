import { useEffect, useRef, useState } from 'react'
import { invoke } from '../api'
import { fullTime } from '../format'
import type { Delivery } from '../types'
import { toolLabel } from './settings'

const groups = { read: 'Can read', ask: 'Will ask', deny: 'Blocked', depends: 'Depends on the input' }
const delivery = { now: 'Message in this chat', digest: 'Daily digest', log: 'Activity only', card: 'Pinned chat card' }
const label = (name: string) => (name.includes('__') ? name.split('__')[0] + ' · ' : '') + toolLabel(name)
type Action = {
  tool: string; decision: keyof typeof groups; reason: string; rule: string | null; expires: number | null
  without_quiet: string | null; destination: 'site' | 'email' | null; sensitive: boolean; settings: string | null
}
type Access = {
  bot: string; provider: string; quiet: boolean; inputs: string[]; mailboxes: string[]; outside: boolean; sensitive: boolean
  delivery: Delivery; urgent: boolean; history: [number, string[]] | null; tools: Action[]
}
type Draft = { bot_id: number; cron: string; at: number | null; quiet: boolean; watch: string; delivery: Delivery; urgent: boolean }
type OpenSettings = (query: string) => void

function Rule({ action: a, openSettings }: { action: Action; openSettings?: OpenSettings }) {
  const query = a.settings === 'tool' ? toolLabel(a.tool) : a.settings
  return <div className="ra-rule" data-testid={'access-' + a.tool} data-decision={a.decision}>
    <b>{label(a.tool)}{a.sensitive && ' · Sensitive source'}</b>
    <span>{a.reason}{a.expires && <> Expires {fullTime(a.expires)}.</>}{a.without_quiet && <> Without Quiet · {a.without_quiet}.</>}</span>
    {a.rule && <span className="hint">{a.rule}{openSettings && query && <> · <button type="button" className="linkish"
      onClick={() => openSettings(query)}>View in Settings</button></>}</span>}
  </div>
}

/** A sample is checked separately so a typo never hides the general rules. */
function Destination({ actions, request, openSettings }: { actions: Action[]; request: string; openSettings?: OpenSettings }) {
  const [tool, setTool] = useState('web_fetch')
  const [value, setValue] = useState('')
  const [result, setResult] = useState<{ key: string; action?: Action; error?: string }>()
  const key = JSON.stringify([request, tool, value])
  const current = result?.key === key ? result : undefined
  const email = actions.find(a => a.tool === tool)?.destination === 'email'
  const check = () => {
    if (!value.trim()) return
    setResult({ key })
    invoke<Access>('routine_access', { ...JSON.parse(request), sample: { tool, destination: value.trim() } }).then(
      data => setResult(r => r?.key === key ? { key, action: data.tools.find(a => a.tool === tool) } : r),
      e => setResult(r => r?.key === key ? { key, error: String(e) } : r),
    )
  }
  return <details>
    <summary>Check a website or email address</summary>
    <div className="ra-sample">
      <select className="select" aria-label="Action to check" value={tool} onChange={e => { setTool(e.target.value); setValue(''); setResult(undefined) }}>
        {actions.filter(a => a.destination).map(a => <option value={a.tool} key={a.tool}>{label(a.tool)}</option>)}
      </select>
      <input className="input" aria-label={email ? 'Email address' : 'Website'} value={value} placeholder={email ? 'name@example.com' : 'example.com'}
        onChange={e => { setValue(e.target.value); setResult(undefined) }} onKeyDown={e => { if (e.key === 'Enter') { e.preventDefault(); check() } }} />
      <button type="button" className="btn" disabled={!value.trim()} onClick={check}>Check destination</button>
    </div>
    {current && <div role="status" data-testid="destination-result">
      {current.action ? <><b>{groups[current.action.decision]}</b><Rule action={current.action} openSettings={openSettings} /></> : current.error || 'Checking…'}
    </div>}
  </details>
}

export function RoutineAccess({ chatId, chatName, routineId, draft, onClose, onRehearse, openSettings, confirm }: {
  confirm?: { label: string; busy: boolean; run: () => void }
  chatId: number; chatName?: string; routineId?: number; draft?: Draft; onClose: () => void; onRehearse?: () => void; openSettings?: OpenSettings
}) {
  const panel = useRef<HTMLElement>(null)
  const [outside, setOutside] = useState(false)
  const [sensitive, setSensitive] = useState(false)
  const [refresh, setRefresh] = useState(0)
  const [result, setResult] = useState<{ key: string; data?: Access; error?: string }>()
  const request = JSON.stringify({ chat_id: chatId, routine_id: routineId, draft, outside, sensitive })
  const key = JSON.stringify([request, refresh])
  const { data, error } = result?.key === key ? result : {}
  useEffect(() => { panel.current?.focus({ preventScroll: true }); panel.current?.scrollIntoView({ block: 'nearest' }) }, [])
  useEffect(() => {
    let live = true
    const timer = window.setTimeout(() => {
      invoke<Access>('routine_access', JSON.parse(request)).then(
        data => { if (live) setResult({ key, data }) },
        e => { if (live) setResult({ key, error: String(e) }) },
      )
    }, 180)
    return () => { live = false; clearTimeout(timer) }
  }, [key, request])
  return <section ref={panel} tabIndex={-1} className="routine-access" aria-label="Routine access" data-testid="routine-access">
    <div className="ra-head">
      <strong>{draft ? 'Draft access' : 'Routine access'}</strong>
      <button type="button" className="btn btn-ghost" onClick={() => setRefresh(x => x + 1)}>Refresh</button>
      <button type="button" className="btn btn-ghost" onClick={onClose}>Close</button>
    </div>
    <p>Checks Mimir’s saved rules only. No sources are opened, no AI tokens are used and no permissions change.</p>
    {error ? <p className="error" role="alert">{error}</p> : !data ? <p role="status">Checking access…</p> : <>
      <div>
        <b>{data.bot} · {data.provider} · {chatName || (chatId === 0 ? 'Built-in chat' : 'Chat ' + chatId)}</b>
        <p>{delivery[data.delivery]}{data.urgent && ' · Urgent matches can come through immediately'}</p>
        <p>{data.inputs.join(' · ') || 'No automatic source read at the trigger.'} {data.mailboxes.join(', ')}</p>
        {data.quiet && <p>Quiet is on. Expand Blocked to see what turning it off would change.</p>}
        {data.outside && <p>Outside content rules apply.</p>}
        {data.sensitive && <p>Sensitive source rules apply.</p>}
      </div>
      {routineId && <p>{data.history ? <><b>Last successful rehearsal · {fullTime(data.history[0])}</b><br />
        {data.history[1].map(label).join(', ') || 'No tool calls'}</> : 'No successful rehearsal yet.'}</p>}
      <div>
        <b>Possible actions</b>
        <p>The bot chooses tools as it runs. Mimir checks each step again with its actual inputs.</p>
      </div>
      <div>
        {Object.entries(groups).map(([id, title]) => {
          const actions = data.tools.filter(a => a.decision === id)
          return <details key={id} data-testid={'access-group-' + id}>
            <summary>{title} · {actions.length}</summary>
            {actions.length ? actions.map(a => <Rule key={a.tool} action={a} openSettings={openSettings} />) : 'No tools in this group.'}
          </details>
        })}
        <Destination actions={data.tools} request={request} openSettings={openSettings} />
      </div>
    </>}
    <div>
      <b>Try a scenario</b>
      <label><input type="checkbox" checked={outside} onChange={e => setOutside(e.target.checked)} />After reading outside content</label>
      <label><input type="checkbox" checked={sensitive} onChange={e => setSensitive(e.target.checked)} />After reading a sensitive source</label>
    </div>
    {confirm && data && <div className="ra-live">
      <p>Scenarios above apply only to this preview. The routine uses real inputs and can use AI tokens.</p>
      <button type="button" className="btn btn-primary" disabled={confirm.busy} onClick={confirm.run}>{confirm.label}</button>
    </div>}
    {onRehearse && data && <div className="ra-live">
      <p>A rehearsal uses the saved routine and real inputs. It may read connected accounts and use AI tokens. Sends and changes are only described. Scenarios above don’t apply.</p>
      <button type="button" className="btn" onClick={onRehearse}>Rehearse with real inputs</button>
    </div>}
  </section>
}
