// Ask for a change to part of a file or card a bot made: select some of it (mouse, keyboard or touch), say what you
// want, and its bot changes just that part (the core keeps everything else as it was, whatever the bot writes). The
// content is rendered Markdown, so a selection snaps to the whole blocks, list items or table rows it touches, marked
// before you send, and is sent as their exact source. Without selecting, "Ask for a change" picks a block or all of it.
import { useContext, useEffect, useLayoutEffect, useRef, useState, type ReactNode } from 'react'
import { invoke } from '../api'
import { itemKey, type ItemRef } from '../items'
import { Bots } from '../shared'
import './comment.css'

/** A version of a text, as the core works it out (comment.rs `fingerprint`): its length in bytes and FNV-1a of them. */
function fingerprint(text: string): string {
  const bytes = new TextEncoder().encode(text)
  let h = 0x811c9dc5
  for (const b of bytes) h = Math.imul(h ^ b, 0x01000193)
  return `${bytes.length}-${(h >>> 0).toString(16).padStart(8, '0')}`
}

type Lines = [number, number]
type Status = {
  id: number; state: 'working' | 'asking' | 'changed' | 'unchanged' | 'failed' | 'undone'; bot_id: number; chat_id: number
  run_id: number | null; approval_id: number | null; lines: Lines | null; error: string | null; can_undo: boolean
}
/** What you picked: source lines (from 0, both included), their text, and where it starts in bytes. */
type Pick = { lines: Lines; part: string; start: number }

/** The source of lines a..b: without the last line's \r (a CRLF file stays CRLF), and its start in UTF-8 bytes. */
function pickOf(text: string, a: number, b: number): Pick {
  const src = text.split('\n')
  b = Math.min(b, src.length - 1)
  let at = 0
  for (let i = 0; i < a; i++) at += src[i].length + 1
  const part = src.slice(a, b + 1).join('\n').replace(/\r$/, '')
  return { lines: [a, b], part, start: new TextEncoder().encode(text.slice(0, at)).length }
}

const linesOf = (el: Element): Lines | null => {
  const m = /^(\d+)-(\d+)$/.exec(el.getAttribute('data-lines') ?? '')
  return m ? [Number(m[1]), Number(m[2])] : null
}

/** The smallest marked blocks: list items and table rows rather than their list or table. */
const leaves = (root: HTMLElement) => [...root.querySelectorAll('[data-lines]')].filter(e => !e.querySelector('[data-lines]'))

/** The lines a selection touches, or null if it isn't in the content. In rendered Markdown: the blocks at its two
 *  ends; in plain text (a <pre> of the text itself): the lines it covers; elsewhere in the content, the nearest block. */
function selected(root: HTMLElement, text: string, sel: Selection): Lines | null {
  if (!sel.rangeCount || sel.isCollapsed) return null
  const r = sel.getRangeAt(0)
  if (!root.contains(r.commonAncestorContainer)) return null
  const el = (n: Node) => (n.nodeType === 1 ? n as Element : n.parentElement)
  const block = (n: Node) => { const e = el(n)?.closest('[data-lines]'); return e && root.contains(e) ? linesOf(e) : null }
  const [a, b] = [block(r.startContainer), block(r.endContainer)]
  if (a || b) return [Math.min((a ?? b)![0], (b ?? a)![0]), Math.max((a ?? b)![1], (b ?? a)![1])]
  const pre = el(r.commonAncestorContainer)?.closest('pre')
  if (pre && root.contains(pre) && pre.textContent === text) {
    const before = (node: Node, off: number) => { const x = document.createRange(); x.setStart(pre, 0); x.setEnd(node, off); return x.toString().length }
    const line = (i: number) => text.slice(0, i).split('\n').length - 1
    const end = before(r.endContainer, r.endOffset)
    return [line(before(r.startContainer, r.startOffset)), line(Math.max(0, end - (text[end - 1] === '\n' ? 1 : 0)))]
  }
  // Never a guess: the block nearest the selection, which you see marked before sending.
  const top = r.getBoundingClientRect().top
  const near = leaves(root).map(e => [Math.abs(e.getBoundingClientRect().top - top), e] as const).sort((x, y) => x[0] - y[0])[0]
  return near ? linesOf(near[1]) : null
}

/** Each block, and all of it, for picking without a selection (keyboard, screen reader). */
function blocksOf(root: HTMLElement | null, text: string): { label: string; lines: Lines }[] {
  const last = text.replace(/\n+$/, '').split('\n').length - 1
  const all = { label: 'All of it', lines: [0, last] as Lines }
  if (!root) return [all]
  return [all, ...leaves(root).flatMap(e => {
    const l = linesOf(e)
    const t = (e.textContent ?? '').replace(/\s+/g, ' ').trim()
    return l && t ? [{ label: t.length > 70 ? t.slice(0, 70) + '…' : t, lines: l }] : []
  })]
}

/** Mark the blocks on these lines (picked, being worked on, just changed); clears earlier marks. */
function mark(root: HTMLElement | null, lines: Lines | null, how: string) {
  if (!root) return
  root.querySelectorAll('[data-cm]').forEach(e => e.removeAttribute('data-cm'))
  if (!lines) return
  for (const e of leaves(root)) {
    const l = linesOf(e)
    if (l && l[0] <= lines[1] && l[1] >= lines[0]) e.setAttribute('data-cm', how)
  }
  // Plain text has no blocks: the whole of it.
  if (!root.querySelector('[data-cm]')) root.querySelector('pre')?.setAttribute('data-cm', how)
}

/** A comment in progress or just finished, kept per item so it survives leaving the page and coming back. */
type Kept = { id: number; lines: Lines; at: number }
const store = (item: ItemRef) => `mimir-comment:${itemKey(item)}`
const kept = (item: ItemRef): Kept | null => {
  try { const k = JSON.parse(localStorage.getItem(store(item)) ?? 'null') as Kept | null; return k && Date.now() - k.at < 86_400_000 ? k : null } catch { return null }
}

/** Wraps a rendered file or card whose source is `text`, so part of it can be asked about. `onChanged` reloads it. */
export function Commentable({ item, text, title, onChanged, children }: { title?: string; item: ItemRef; text: string; onChanged: () => void; children: ReactNode }) {
  const root = useRef<HTMLDivElement>(null)
  const content = useRef<HTMLDivElement>(null)
  const field = useRef<HTMLInputElement>(null)
  const opener = useRef<HTMLButtonElement>(null)
  const back = useRef<HTMLElement | null>(null)
  const botOf = useContext(Bots)
  // The floating button by a selection, and the box.
  const [float, setFloat] = useState<{ pick: Pick; x: number; y: number } | null>(null)
  const [box, setBox] = useState<{ pick: Pick; version: string; choices: { label: string; lines: Lines }[] } | null>(null)
  const [original, setOriginal] = useState(false)
  const [words, setWords] = useState('')
  // The bots that could change it (null: not known yet).
  const [bots, setBots] = useState<{ id: number; name: string }[] | null>(null)
  const [bot, setBot] = useState<number | null>(null)
  const [err, setErr] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  const [status, setStatus] = useState<Status | null>(null)
  const [work, setWork] = useState<Kept | null>(() => kept(item))
  const [flash, setFlash] = useState(false)
  const key = itemKey(item)

  // A selection inside: the button below its end (on a phone, clear of the system's own menu above it and its handles).
  useEffect(() => {
    let t = 0
    const look = () => {
      window.clearTimeout(t)
      t = window.setTimeout(() => {
        const sel = document.getSelection()
        const el = content.current
        const lines = el && sel ? selected(el, text, sel) : null
        if (!lines || !sel || !root.current) return setFloat(f => (f && document.activeElement?.classList.contains('cm-float') ? f : null))
        const rects = sel.getRangeAt(0).getClientRects()
        const end = rects[rects.length - 1] ?? sel.getRangeAt(0).getBoundingClientRect()
        const box = root.current.getBoundingClientRect()
        const touch = matchMedia('(pointer: coarse)').matches
        setFloat({ pick: pickOf(text, lines[0], lines[1]), x: Math.max(0, Math.min(end.left - box.left, box.width - 170)), y: end.bottom - box.top + (touch ? 30 : 6) })
      }, 120)
    }
    document.addEventListener('selectionchange', look)
    return () => { document.removeEventListener('selectionchange', look); window.clearTimeout(t) }
  }, [text])

  // What's picked, worked on or just changed, marked in place.
  useLayoutEffect(() => {
    const el = content.current
    if (status?.state === 'changed' && flash) mark(el, status.lines, 'changed')
    else if (work && (!status || status.state === 'working' || status.state === 'asking')) mark(el, work.lines, 'working')
    else mark(el, box?.pick.lines ?? float?.pick.lines ?? null, 'picked')
  })

  // Follow a comment until it's done, here or after coming back.
  useEffect(() => {
    if (!work) return
    let live = true
    let was: Status['state'] | null = null
    // Not changed yet: your answer in the chat may still get it changed, so look now and then.
    let idle = 0
    const poll = () => invoke<Status>('comment_status', { id: work.id }).then(s => {
      if (!live) return
      setStatus(s)
      if (s.state === 'changed' && was !== 'changed') { onChanged(); setFlash(true); window.setTimeout(() => live && setFlash(false), 4000) }
      was = s.state
    }, () => { if (live) { localStorage.removeItem(store(item)); setWork(null) } })
    void poll()
    const t = window.setInterval(() => { if (was === 'working' || was === 'asking' || was === null || (was === 'unchanged' && ++idle % 4 === 0)) void poll() }, 1500)
    return () => { live = false; window.clearInterval(t) }
  }, [work?.id, key]) // eslint-disable-line react-hooks/exhaustive-deps

  const open = (pick: Pick | null) => {
    back.current = document.activeElement instanceof HTMLElement && document.activeElement !== document.body ? document.activeElement : opener.current
    setFloat(null)
    setErr(null)
    // Nothing selected: all of it, until you pick a smaller part.
    const choices = pick ? [] : blocksOf(content.current, text)
    setOriginal(false)
    setBox({ pick: pick ?? pickOf(text, ...choices[0].lines), version: fingerprint(text), choices })
    invoke<{ id: number; name: string }[]>('comment_bots', { item }).then(b => { setBots(b); setBot(v => v ?? b[0]?.id ?? null) }, e => setErr(String(e)))
  }
  useEffect(() => { if (box) field.current?.focus() }, [box !== null]) // eslint-disable-line react-hooks/exhaustive-deps
  const close = () => {
    const composer = matchMedia('(max-width: 760px)').matches ? root.current?.closest('.chat')?.querySelector<HTMLTextAreaElement>('.composer textarea') : null
    setBox(null)
    setWords('')
    // After the box is gone and "Ask for a change" is back in its place.
    requestAnimationFrame(() => {
      const to = back.current && document.contains(back.current) && !back.current.classList.contains('cm-float') ? back.current : opener.current
      if (composer?.isConnected && !composer.disabled && composer.offsetWidth) composer.focus()
      else to?.focus()
    })
  }
  const send = () => {
    const pick = box?.pick
    if (!box || !pick || !words.trim() || busy) return
    if (box.version !== fingerprint(text)) return setErr('It changed; look again.')
    setBusy(true)
    invoke<Status>('comment', { item, botId: bot ?? undefined, start: pick.start, text: pick.part, version: box.version, words: words.trim() }).then(s => {
      const k = { id: s.id, lines: pick.lines, at: Date.now() }
      localStorage.setItem(store(item), JSON.stringify(k))
      setStatus(s)
      setWork(k)
      document.getSelection()?.removeAllRanges()
      close()
    }, e => setErr(String(e))).finally(() => setBusy(false))
  }
  const dismiss = () => { if (status?.state === 'unchanged' || status?.state === 'failed') void invoke('comment_dismiss', { id: status.id }).catch(() => {}); localStorage.removeItem(store(item)); setWork(null); setStatus(null); opener.current?.focus() }
  const undo = () => status && invoke<Status>('comment_undo', { id: status.id }).then(s => { setStatus(s); onChanged() }, e => setErr(String(e)))

  const who = status ? botOf(status.bot_id).name : ''
  const chatLink = status ? (status.chat_id === 0 ? `#bot-${status.bot_id}` : `#chat-${status.chat_id}`) : ''
  const part = box?.pick.part.replace(/^\s*(?:[-*+]\s+)?(?:\[[ xX]\]\s+)?/, '').replace(/\s+/g, ' ').trim() ?? ''
  const asking = bots?.find(b => b.id === bot)?.name

  return (
    <div className="cm" ref={root}>
      {status && work && <p className={`cm-note cm-${status.state}`} role="status">
        {status.state === 'working' && <><span className="cm-dot" aria-hidden="true" />{who} is changing the marked part…</>}
        {status.state === 'asking' && <>{who} needs your OK first. <a className="cm-link" href={`#approval-${status.approval_id}`}>Open it</a></>}
        {status.state === 'changed' && <>{who} changed the marked part.{status.can_undo && <> <button type="button" className="cm-link" onClick={undo}>Undo</button></>}</>}
        {status.state === 'unchanged' && <>{who} didn’t change it. <a className="cm-link" href={chatLink}>See the answer</a></>}
        {status.state === 'failed' && <>That didn’t work{status.error ? `: ${status.error}` : ''}. <a className="cm-link" href={chatLink}>See the chat</a></>}
        {status.state === 'undone' && <>Put back as it was.</>}
        {status.state !== 'working' && status.state !== 'asking' && <button type="button" className="cm-x" aria-label="Done" title="Done" onClick={dismiss}>×</button>}
      </p>}
      <div ref={content} className="cm-content">{children}</div>
      {float && !box && <button type="button" className="cm-float btn btn-sm" style={{ left: float.x, top: float.y }}
        onPointerDown={e => { if (e.pointerType === 'mouse') e.preventDefault() }} onClick={() => open(float.pick)}>Ask for a change</button>}
      {box ? (
        <div className="cm-box" role="group" aria-label="Ask for a change" onKeyDown={e => { if (e.key === 'Escape') { e.stopPropagation(); close() } }}>
          {box.choices.length > 0 && <label className="cm-which">Which part
            <select className="input" value={box.choices.findIndex(c => c.lines[0] === box.pick.lines[0] && c.lines[1] === box.pick.lines[1])} onChange={e => { const c = box.choices[Number(e.target.value)]; if (c) setBox({ ...box, pick: pickOf(text, c.lines[0], c.lines[1]) }) }}>
              {box.choices.map((c, i) => <option key={i} value={i}>{c.label}</option>)}
            </select></label>}
          <div className="cm-mobile">
            <strong>Editing {part ? `“${part.slice(0, 55)}${part.length > 55 ? '…' : ''}”` : 'selection'}{title && ` in ${title}`}</strong>
            <button type="button" className="cm-link" aria-expanded={original} onClick={() => setOriginal(v => !v)}>{original ? 'Hide original' : 'Show original'}</button>
          </div>
          <blockquote className={'cm-quote' + (original ? ' shown' : '')} aria-label="The part to change">{box.pick.part}</blockquote>
          {!box.pick.part.trim() && <p className="hint">That part is empty; pick another.</p>}
          <input ref={field} className="input" value={words} onChange={e => setWords(e.target.value)} aria-label="What should change?"
            placeholder="What should change?" onKeyDown={e => { if (e.key === 'Enter' && !e.nativeEvent.isComposing) { e.preventDefault(); send() } }} />
          {bots?.length === 0 && <p className="hint">None of your bots can change this one: it’s in a group’s chat, or the bot that keeps it is paused or not allowed to write.</p>}
          {err && <p className="error" role="alert">{err}</p>}
          <div className="cm-acts">
            {(bots?.length ?? 0) > 1 && <select className="input cm-bot" aria-label="Which bot" value={bot ?? ''} onChange={e => setBot(Number(e.target.value))}>
              {bots?.map(b => <option key={b.id} value={b.id}>{b.name}</option>)}</select>}
            <button type="button" className="btn btn-sm" onClick={close}>Cancel</button>
            <button type="button" className="btn btn-sm btn-primary" disabled={busy || !box.pick.part.trim() || !words.trim() || !asking} onClick={send}>{asking ? `Ask ${asking}` : 'Ask'}</button>
          </div>
        </div>
      ) : !(work && status && (status.state === 'working' || status.state === 'asking')) && (
        <button type="button" ref={opener} className="cm-open" onClick={() => open(float?.pick ?? null)}>Ask for a change</button>
      )}
      {err && !box && <p className="error" role="alert">{err}</p>}
    </div>
  )
}
