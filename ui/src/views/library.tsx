// The Library: files, pinned cards, kept replies and files bots sent, from every bot and chat of yours, with their
// earlier versions to look at and bring back. Opened on an item (`initial`), it shows that one; the open item is the
// app's focus (its itemKey), so Back goes from an item to the list.
import { useEffect, useMemo, useRef, useState } from 'react'
import { copyText, invoke, saveDownload } from '../api'
import { ago, fullTime, pigment } from '../format'
import { itemKey, type ItemRef } from '../items'
import { Markdown } from '../markdown'
import { useLoad } from '../shared'
import { ask, Empty, Icon, tell } from '../ui'
import { diffLines, folded, said } from '../diff.core'
import { Commentable } from './comment'
import { TrackerDetail } from './tracker'
import type { TrackerSummary } from '../tracker-save'
import './library.css'

type Section = 'file' | 'card' | 'kept' | 'sent'
export type ShelfItem = {
  item: ItemRef; key: string; name: string; section: Section; bot_id: number | null; chat_id: number | null
  size: number; at: number; versions: number; outside: boolean; expires: number | null; chosen: boolean
}
type Opened = { item: ShelfItem; text: string | null; data?: string | null; folder?: string | null }
type Version = { id: string; at: number; outside: boolean; size: number }
type Filter = 'all' | 'tracker' | Section

const FILTERS: { id: Filter; label: string; icon: string }[] = [
  { id: 'all', label: 'All', icon: 'archive' }, { id: 'tracker', label: 'Trackers', icon: 'clock' }, { id: 'file', label: 'Files', icon: 'file' }, { id: 'card', label: 'Cards', icon: 'pin' },
  { id: 'kept', label: 'Kept', icon: 'check' }, { id: 'sent', label: 'Sent', icon: 'attach' },
]
const ICON: Record<Section, string> = { file: 'file', card: 'pin', kept: 'check', sent: 'attach' }
/** Rows shown at first, and each "Show more". */
const PAGE = 100

const size = (n: number) => n < 1024 ? `${n} bytes` : n < 1024 * 1024 ? `${Math.round(n / 1024)} KB` : `${(n / 1024 / 1024).toFixed(1)} MB`
const base = (path: string) => path.split('/').pop() ?? path
const isMarkdown = (i: ShelfItem) => i.section === 'card' || /\.(md|markdown)$/i.test(i.name)
const IMAGE = /\.(png|jpe?g|gif|webp)$/i
const imageType = (name: string) => /\.png$/i.test(name) ? 'png' : /\.gif$/i.test(name) ? 'gif' : /\.webp$/i.test(name) ? 'webp' : 'jpeg'
const days = (until: number) => Math.max(0, Math.ceil((until - Date.now() / 1000) / 86400))

/** Save what an item holds to Downloads. */
function download(o: Opened) {
  const name = o.item.section === 'card' ? `${o.item.name}.md` : base(o.item.name)
  const done = o.text != null ? saveDownload(name, o.text, 'text/plain')
    : saveDownload(name, Uint8Array.from(atob(o.data ?? ''), c => c.charCodeAt(0)), 'application/octet-stream')
  done.then(where => tell(`Saved ${name} to ${where}.`), e => tell(`Couldn't save it: ${e}`))
}

export function LibraryView({ initial, tracker, showTrackers, chat, bots, openChat, talkTo, chatName, onFocus, onUseInProject }: {
  onUseInProject: (key: string) => void
  initial?: ItemRef | null
  tracker?: number
  showTrackers?: boolean
  /** Only what's in this chat (from its Memory page). */
  chat?: number
  bots: { id: number; name: string }[]
  openChat: (id: number, tab: 'chat') => void
  talkTo: (bot: number) => void
  chatName: (id: number) => string
  /** Open an item (its itemKey) or go back to the list (undefined): the app keeps it for Back. */
  onFocus: (key?: string) => void
}) {
  const shelf = useLoad(() => invoke<{ items: ShelfItem[]; can_open: boolean }>('shelf'), [], 10000)
  const trackers = useLoad(() => invoke<TrackerSummary[]>('trackers'), [], 10000)
  const [filter, setFilter] = useState<Filter>(showTrackers || tracker ? 'tracker' : 'all')
  const [changesOnly, setChangesOnly] = useState(false)
  const [bot, setBot] = useState('')
  const [query, setQuery] = useState('')
  const [inChat, setInChat] = useState(chat)
  const [shownChat, setShownChat] = useState(chat)
  // Opened for a chat (its Memory page): that chat's things, until you ask for everything. Opening an item keeps it.
  if (shownChat !== chat) { setShownChat(chat); if (chat !== undefined) setInChat(chat) }
  const [more, setMore] = useState(1)
  const openKey = tracker ? 'tracker:' + tracker : initial ? itemKey(initial) : null
  const botName = (id: number | null) => bots.find(b => b.id === id)?.name ?? null
  const from = (i: ShelfItem) => botName(i.bot_id) ?? (i.chat_id != null ? chatName(i.chat_id) : 'Unknown')
  const items = useMemo(() => shelf.data?.items ?? [], [shelf.data])
  const words = query.trim().toLowerCase()
  const combined = [...items, ...(trackers.data ?? []).map(t => ({
    ...t, key: 'tracker:' + t.id, section: 'tracker' as const, name: t.title, chat_id: 0, at: t.checked, versions: 0, expires: null, outside: false,
  }))].sort((a,b) => b.at - a.at)
  const shown = combined.filter(i => (filter === 'all' || i.section === filter) && (!bot || String(i.bot_id) === bot)
    && (filter !== 'tracker' || !changesOnly || (i.section === 'tracker' && i.unreviewed > 0))
    && (inChat === undefined || i.chat_id === inChat) && (!words || i.name.toLowerCase().includes(words)))
  const botsHere = bots.filter(b => combined.some(i => i.bot_id === b.id))
  const listRef = useRef<HTMLDivElement>(null)
  const open = (i: { key: string }) => onFocus(i.key)
  // Back to the list: focus goes back to the row it came from.
  const close = () => {
    const was = openKey
    onFocus(inChat !== undefined ? `chat:${inChat}` : undefined)
    requestAnimationFrame(() => listRef.current?.querySelector<HTMLElement>(`[data-key="${CSS.escape(was ?? '')}"]`)?.focus())
  }

  const list = (
    <div className="lib-main" ref={listRef}>
      <div className="lib-filters">
        <div className="lib-tabs" role="tablist" aria-label="Show">
          {FILTERS.map(f => (
            <button key={f.id} type="button" role="tab" aria-selected={filter === f.id} className={'lib-tab' + (filter === f.id ? ' on' : '')}
              onClick={() => { setFilter(f.id); setMore(1) }} data-testid={`library-filter-${f.id}`}>
              <Icon name={f.icon} size={14} /><span>{f.label}</span>
            </button>
          ))}
        </div>
        <label className="lib-search"><Icon name="search" size={14} />
          <input className="input" type="search" value={query} onChange={e => { setQuery(e.target.value); setMore(1) }} placeholder="Find by name" aria-label="Find by name" data-testid="library-search" /></label>
        {botsHere.length > 1 && <select className="select lib-bot" aria-label="From bot" value={bot} onChange={e => { setBot(e.target.value); setMore(1) }} data-testid="library-bot">
          <option value="">All bots</option>
          {botsHere.map(b => <option key={b.id} value={b.id}>{b.name}</option>)}
        </select>}
      </div>
      {filter === 'tracker' && !!trackers.data?.length && <label className="lib-changes">
        <input type="checkbox" checked={changesOnly} onChange={e => { setChangesOnly(e.target.checked); setMore(1) }} />
        Only trackers with changes
      </label>}
      {inChat !== undefined && <p className="lib-only">
        <span>Only from <b>{chatName(inChat)}</b></span>
        <button type="button" className="linkish" onClick={() => { setInChat(undefined); if (!openKey) onFocus(undefined) }}>Show everything</button></p>}
      {trackers.error && <p className="error">{trackers.error}</p>}
      {shelf.error && <p className="error">{shelf.error}</p>}
      {!shelf.data && !shelf.error && <p className="hint" role="status">Loading…</p>}
      {shelf.data && (shown.length ? (
        <>
          <ul className="lib-list" aria-label="Library" data-testid="library-list">
            {shown.slice(0, more * PAGE).map(i => (
              <li key={i.key}>
                <button type="button" className={'lib-row' + (i.key === openKey ? ' selected' : '')} aria-current={i.key === openKey ? 'true' : undefined}
                  data-key={i.key} onClick={() => open(i)} style={{ '--pig': i.bot_id != null ? pigment(i.bot_id) : 'var(--text-3)' } as React.CSSProperties}>
                  <span className="lib-icon"><Icon name={i.section === 'tracker' ? 'clock' : ICON[i.section]} size={15} /></span>
                  <span className="lib-row-text">
                    <span className="lib-name">{i.section === 'card' || i.section === 'tracker' ? i.name : base(i.name)}</span>
                    <span className="lib-meta">
                      <span>{i.section === 'tracker' ? 'Tracker · ' + (botName(i.bot_id) ?? 'Unknown') : from(i)}</span>
                      {i.section === 'tracker' && i.unreviewed > 0 && <span className="lib-update">{i.unreviewed} to review{i.starred_changes > 0 && ` · ${i.starred_changes} starred`}</span>}
                      {i.section === 'tracker' && i.issue && <span className="lib-outside">Check failed</span>}<span title={fullTime(i.at)}>{ago(i.at)}</span>
                      {i.versions > 0 && <span>{i.versions} earlier {i.versions === 1 ? 'version' : 'versions'}</span>}
                      {i.expires && <span>goes in {days(i.expires)} {days(i.expires) === 1 ? 'day' : 'days'}</span>}
                      {i.outside && <span className="lib-outside" title="Written after reading outside content: bots treat it as someone else's words">outside content</span>}
                    </span>
                  </span>
                </button>
              </li>
            ))}
          </ul>
          {shown.length > more * PAGE && <button type="button" className="btn btn-sm lib-more" onClick={() => setMore(m => m + 1)}>Show more ({shown.length - more * PAGE} left)</button>}
        </>
      ) : filter === 'tracker' && !trackers.data?.length ? (
        <Empty icon="clock" title="Track a comparison">In the built-in chat, ask for a comparison table with at least three rows. Choose “Track this in Library” below it.</Empty>
      ) : filter === 'tracker' && changesOnly && !bot && !words && inChat === undefined ? (
        <Empty icon="check" title="All changes reviewed">Turn off the filter to see every tracker.</Empty>
      ) : combined.length ? (
        <Empty icon="search" title="Nothing here matches">Try another name, or show everything.</Empty>
      ) : (
        <Empty icon="archive" title="Nothing in the Library yet">
          When a bot writes a file, pins a card or sends you something, it shows up here. You can also keep a reply: choose
          “Keep in Library” under it in a chat.
        </Empty>
      ))}
    </div>
  )

  const opened = initial ? items.find(i => i.key === openKey) : undefined
  return (
    <div className={'shelf' + (openKey ? ' has-detail' : '')} data-testid="library">
      <div className="page-head"><div><h1 className="display">Library</h1><p className="lead">Saved comparisons, files, cards and replies from your bots.</p></div></div>
      <div className={'lib-split' + (openKey ? ' open' : '')}>
        {list}
        {tracker && <TrackerDetail key={tracker} id={tracker} latest={trackers.data?.find(t => t.id === tracker)?.revision} onClose={close}
          onChanged={trackers.reload} onGone={() => { void trackers.reload(); close() }} />}
        {initial && (shelf.data && !opened
          ? <section className="lib-detail" aria-labelledby="lib-head" data-testid="library-item">
            <div className="lib-detail-top"><button type="button" className="btn btn-ghost btn-sm lib-back" onClick={close}><Icon name="chevron" size={14} className="flip" />Back</button></div>
            <h2 id="lib-head" className="lib-title" tabIndex={-1}>This is no longer in the Library</h2>
            <p className="hint">It may have been deleted{initial.kind === 'sent' ? ', or it was sent more than 60 days ago' : ''}. Nothing else changed.</p>
          </section>
          : opened && <Viewer key={opened.key} item={opened} onUseInProject={() => onUseInProject(opened.key)} from={from(opened)} canOpen={!!shelf.data?.can_open} onClose={close}
            onChanged={() => void shelf.reload()} onGone={() => { void shelf.reload(); close() }}
            openChat={() => opened.chat_id != null ? openChat(opened.chat_id, 'chat') : opened.bot_id != null && talkTo(opened.bot_id)} />)}
      </div>
    </div>
  )
}

/** One item: what it holds, what you can do with it, and its earlier versions. */
function Viewer({ item, from, canOpen, onClose, onChanged, onGone, openChat, onUseInProject }: {
  onUseInProject: () => void
  item: ShelfItem; from: string; canOpen: boolean; onClose: () => void; onChanged: () => void; onGone: () => void; openChat: () => void
}) {
  const load = useLoad(() => invoke<Opened | null>('shelf_item', { item: item.item }), [item.key])
  // Changed (a bot's rewrite, a version brought back): loaded again in place, without blanking it first.
  const { reload } = load
  useEffect(() => { void reload() }, [reload, item.at, item.versions])
  // A tick shows at once, until the next load brings the card as saved.
  const [ticked, setTicked] = useState<{ of: Opened; text: string } | null>(null)
  const o = load.data && ticked?.of === load.data ? { ...load.data, text: ticked.text } : load.data
  const head = useRef<HTMLHeadingElement>(null)
  useEffect(() => { head.current?.focus({ preventScroll: true }) }, [])
  const [showVersions, setShowVersions] = useState(false)
  const card = item.item.kind === 'card' ? item.item : null
  const tick = (line: number, text: string) => card && invoke<{ body: string }>('card_tick', { chatId: card.chat, id: card.id, line, text })
    .then(k => { if (load.data) setTicked({ of: load.data, text: k.body }); onChanged() }, e => { tell(String(e)); void load.reload() })
  const remove = async () => {
    const n = item.versions
    const what = item.section === 'card' ? `the card “${item.name}”` : base(item.name)
    const versions = n ? ` Its ${n} earlier ${n === 1 ? 'version goes' : 'versions go'} with it.` : ''
    const after = item.section === 'sent' ? ' The reply it came with will say it’s gone.' : item.section === 'card' ? ' It leaves its chat too.' : ''
    if (!await ask(`Delete ${what}?${versions}${after} This can’t be undone.`, 'Delete', true)) return
    invoke('shelf_delete', { item: item.item }).then(onGone, e => tell(`Couldn't delete it: ${e}`))
  }
  const where = item.item.kind === 'file' ? item.item.ws : null

  // The item's text, rendered in this one place: a file or card (not one that was only sent) can be asked about in part.
  const text = o?.text == null ? null : isMarkdown(item) ? <Markdown text={o.text} onTick={card ? tick : undefined} /> : <pre className="lib-text">{o.text}</pre>
  const rendered = !o ? null
    : o.text != null ? (item.item.kind === 'sent' ? text : <Commentable title={item.name} item={item.item} text={o.text} onChanged={() => { void load.reload(); onChanged() }}>{text}</Commentable>)
    : IMAGE.test(item.name) ? <img className="lib-image" src={`data:image/${imageType(item.name)};base64,${o.data}`} alt={base(item.name)} />
    : <p className="hint">This file can’t be shown here. <button type="button" className="linkish" onClick={() => download(o)}>Download it</button> to open it.</p>

  return (
    <section className="lib-detail" aria-labelledby="lib-head" data-testid="library-item" data-key={item.key}>
      <div className="lib-detail-top">
        <button type="button" className="btn btn-ghost btn-sm lib-back" onClick={onClose}><Icon name="chevron" size={14} className="flip" />Back</button>
      </div>
      <h2 id="lib-head" ref={head} className="lib-title" tabIndex={-1}>{item.section === 'card' ? item.name : base(item.name)}</h2>
      <p className="lib-about">
        <span>{from}</span><span title={fullTime(item.at)}>{item.section === 'sent' ? 'sent' : 'changed'} {ago(item.at)}</span>
        {item.section !== 'card' && <span>{size(item.size)}</span>}
        {item.expires && <span>kept until {fullTime(item.expires)}</span>}
      </p>
      {item.name.includes('/') && <p className="hint lib-path">{item.name}</p>}
      {item.outside && <p className="hint warn"><Icon name="alert" size={13} />Written after reading outside content (a web page, an email, a file someone sent). Bots treat it as someone else’s words.</p>}
      <div className="lib-actions">
        <button type="button" className="btn btn-sm" onClick={openChat}><Icon name="chat" size={13} />Open its chat</button>
        {o?.text?.trim() && <button type="button" className="btn btn-sm" onClick={onUseInProject}><Icon name="attach" size={13} />Use in project</button>}
        {o?.text != null && <button type="button" className="btn btn-sm lib-small" aria-label="Copy" title="Copy" onClick={() => copyText(o.text ?? '').then(() => tell('Copied.'), e => tell(`Couldn't copy: ${e}`))}><Icon name="copy" size={13} /><span>Copy</span></button>}
        {o && <button type="button" className="btn btn-sm lib-small" aria-label="Download" title="Download" onClick={() => download(o)}><Icon name="download" size={13} /><span>Download</span></button>}
        {canOpen && where != null && <button type="button" className="btn btn-sm" onClick={() => invoke('open_workspace', { chatId: where }).catch(e => tell(String(e)))}><Icon name="archive" size={13} />Open folder</button>}
        <button type="button" className="btn btn-sm btn-ghost btn-danger lib-small" aria-label="Delete" title="Delete" onClick={() => void remove()}><Icon name="trash" size={13} /><span>Delete</span></button>
      </div>
      {load.error && !o && <p className="error">{load.error}</p>}
      {o?.folder && <p className="hint lib-folder">In <code className="selectable">{o.folder}</code>{item.chosen && <>, a folder you chose: only what your bots wrote there shows here</>}</p>}
      <div className="lib-body selectable" data-testid="library-body">{rendered}</div>
      {item.section === 'card' && <p className="hint">Tick an item and it stays ticked when the bot updates the card.</p>}
      {item.versions > 0 && o?.text != null && (
        <div className="lib-versions">
          <button type="button" className="lib-versions-toggle" aria-expanded={showVersions} onClick={() => setShowVersions(s => !s)} data-testid="library-versions">
            <Icon name="history" size={14} />{item.versions} earlier {item.versions === 1 ? 'version' : 'versions'}<Icon name="down" size={12} className={showVersions ? 'up' : ''} />
          </button>
          {showVersions && <Versions item={item} now={o.text} onRestored={() => { void load.reload(); onChanged() }} />}
        </div>
      )}
    </section>
  )
}

/** The earlier versions: pick one to see what's different from now, and bring it back (with an Undo). */
function Versions({ item, now, onRestored }: { item: ShelfItem; now: string; onRestored: () => void }) {
  const list = useLoad(() => invoke<Version[]>('shelf_versions', { item: item.item }), [item.key, item.versions, now])
  const [pick, setPick] = useState<string | null>(null)
  const [text, setText] = useState<{ id: string; text: string; outside: boolean } | null>(null)
  const [whole, setWhole] = useState(false)
  const [undo, setUndo] = useState<{ id: string; at: string } | null>(null)
  const [busy, setBusy] = useState(false)
  useEffect(() => {
    if (!pick) return
    invoke<{ text: string; outside: boolean }>('shelf_version', { item: item.item, version: pick }).then(v => setText({ id: pick, ...v }), e => tell(String(e)))
  }, [pick, item.item])
  const restore = (id: string, at: string, again = false) => {
    setBusy(true)
    invoke<string>('shelf_restore', { item: item.item, version: id })
      .then(replaced => { setPick(null); setText(null); setUndo(again ? null : { id: replaced, at }); onRestored() }, e => tell(`Couldn't bring it back: ${e}`))
      .finally(() => setBusy(false))
  }
  const lines = text && text.id === pick ? diffLines(text.text, now) : null
  return (
    <div className="lib-version-box">
      {undo && <div className="lib-undo" role="status"><Icon name="check" size={14} /><span>Brought back the version from {undo.at}. The one it replaced is kept.</span>
        <button type="button" className="btn btn-sm" disabled={busy} onClick={() => restore(undo.id, undo.at, true)} data-testid="library-undo">Undo</button></div>}
      {list.error && <p className="error">{list.error}</p>}
      <ul className="lib-version-list" aria-label="Earlier versions">
        {list.data?.map(v => (
          <li key={v.id}>
            <button type="button" className={'lib-version' + (pick === v.id ? ' on' : '')} aria-pressed={pick === v.id} onClick={() => { setPick(pick === v.id ? null : v.id); setWhole(false) }}>
              <span>{fullTime(v.at)}</span>
              <span className="hint">{ago(v.at)}{v.outside ? ' · outside content' : ''}</span>
            </button>
          </li>
        ))}
      </ul>
      {pick && lines && text && (
        <div className="lib-version-view" data-testid="library-version">
          <p className="lib-diff-said"><b>Since this version:</b> {said(lines).replace('The same as now', 'nothing changed')}</p>
          <ol className="lib-diff" aria-label="What changed since this version">
            {folded(lines).map((l, k) => l.kind === 'skip'
              ? <li key={k} className="skip">{l.count} unchanged {l.count === 1 ? 'line' : 'lines'}</li>
              : <li key={k} className={l.kind}><span className="lib-diff-mark" aria-label={l.kind === 'add' ? 'added' : l.kind === 'del' ? 'removed' : undefined}>{l.kind === 'add' ? '+' : l.kind === 'del' ? '−' : ''}</span>{l.text || ' '}</li>)}
          </ol>
          <button type="button" className="btn btn-sm btn-ghost lib-whole" aria-expanded={whole} onClick={() => setWhole(w => !w)}>{whole ? 'Hide this version' : 'Show this version whole'}</button>
          {whole && <div className="lib-body lib-old selectable">{isMarkdown(item) ? <Markdown text={text.text} /> : <pre className="lib-text">{text.text}</pre>}</div>}
          {text.outside && <p className="hint warn"><Icon name="alert" size={13} />{text.id.startsWith('L') ? 'Mimir didn’t note where this version came from, so it counts as outside content.' : 'This version holds outside content.'} Brought back, it stays marked.</p>}
          <div className="lib-actions">
            <button type="button" className="btn btn-sm btn-primary" disabled={busy} onClick={() => restore(pick, fullTime(list.data?.find(v => v.id === pick)?.at ?? 0))} data-testid="library-restore">Bring this version back</button>
          </div>
        </div>
      )}
    </div>
  )
}
