// Group chats (#341): two to five of your bots in one chat, one answering at a time. Making and changing one (who
// answers a message is addressed.ts).
import { useEffect, useState } from 'react'
import { invoke } from '../api'
import { ask, Avatar, focusBack, Icon, keepTab } from '../ui'
import type { Bot, Member } from '../types'
import './group.css'

export const GROUP_MIN = 2, GROUP_MAX = 5

/** Make a group chat, or change one: its name and bots, and (for one that exists) clear or delete it. */
export function GroupDialog({ bots, chatId, name: was = '', members = [], onClose, onSaved, onDeleted }: {
  bots: Bot[]; chatId?: number; name?: string; members?: Member[]; onClose: () => void; onSaved: (chatId: number) => void; onDeleted?: () => void
}) {
  const [name, setName] = useState(was)
  const [picked, setPicked] = useState<number[]>(members.filter(m => !m.gone).map(m => m.bot_id).filter(id => bots.some(b => b.id === id)))
  const [err, setErr] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  // Opened from a menu, what opened it is gone: the group's own button then.
  const [opener] = useState(() => document.activeElement)
  useEffect(() => () => focusBack(opener, '[data-testid="group-pill"]'), [opener])
  const ok = picked.length >= GROUP_MIN && picked.length <= GROUP_MAX
  const toggle = (id: number) => setPicked(p => p.includes(id) ? p.filter(x => x !== id) : [...p, id])
  // In the order of the sidebar: its first bot answers a new group's first message.
  const ordered = bots.filter(b => picked.includes(b.id)).map(b => b.id)
  const save = () => {
    if (!ok || busy) return
    setBusy(true)
    invoke<number>('save_group', { chatId, name: name.trim(), bots: ordered }).then(onSaved, e => setErr(String(e))).finally(() => setBusy(false))
  }
  const title = was || 'this group'
  const clear = () => ask(`Clear the conversation in ${title}? Its messages and run log go; its memories, routines and bots stay.`, 'Clear', true)
    .then(yes => { if (yes) invoke('clear_history', { chatId }).then(() => onSaved(chatId!), e => setErr(String(e))) })
  const remove = () => ask(`Delete ${title}? Its conversation, run log, memories, routines and reminders, pinned cards and files go. Your bots stay.`, 'Delete group', true)
    .then(yes => { if (yes) invoke('delete_group', { chatId }).then(() => onDeleted?.(), e => setErr(String(e))) })
  return (
    <div className="ask-backdrop group-backdrop" onMouseDown={e => e.target === e.currentTarget && onClose()}>
      <form className="ask-box group-box" role="dialog" aria-modal="true" aria-labelledby="group-title" data-testid="group-dialog"
        onSubmit={e => { e.preventDefault(); save() }} onKeyDown={e => { if (e.key === 'Escape') { e.stopPropagation(); onClose() } keepTab(e) }}>
        <h2 id="group-title" className="group-title"><Icon name="users" size={16} />{chatId ? 'Group chat' : 'New group chat'}</h2>
        <label className="field-label"><span>Name (optional)</span>
          <input className="input" value={name} maxLength={60} placeholder={bots.filter(b => ordered.includes(b.id)).map(b => b.name).join(', ') || 'Their names'} onChange={e => setName(e.target.value)} autoFocus /></label>
        <fieldset className="group-pick" aria-describedby="group-hint">
          <legend className="field-label"><span>Bots</span></legend>
          <p className="hint" id="group-hint">Pick two to five. One answers at a time: the one you name (“Scout, …” or @Scout), else the one that spoke last.</p>
          <ul className="group-checks">
            {bots.map(b => (
              <li key={b.id}><label className="group-check">
                <input type="checkbox" checked={picked.includes(b.id)} disabled={!picked.includes(b.id) && picked.length >= GROUP_MAX} onChange={() => toggle(b.id)} />
                <Avatar id={b.id} name={b.name} size={22} still /><span>{b.name}</span>
              </label></li>
            ))}
          </ul>
        </fieldset>
        {err && <p className="error" role="alert">{err}</p>}
        <div className="ask-actions group-actions">
          {chatId !== undefined && <span className="group-more">
            <button type="button" className="btn btn-ghost" onClick={clear}>Clear</button>
            <button type="button" className="btn btn-ghost btn-danger" onClick={remove}>Delete</button>
          </span>}
          <button type="button" className="btn btn-ghost" onClick={onClose}>Cancel</button>
          <button className="btn btn-primary" disabled={!ok || busy}>{chatId ? 'Save' : 'Start group chat'}</button>
        </div>
      </form>
    </div>
  )
}
