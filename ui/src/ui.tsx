// Small shared UI pieces: icons, bot faces, controls, and human-friendly time/schedule text.
import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from 'react'
import { Face, type Mood } from './face'
import { pigment, type Look } from './format'
import { inDesktop, invoke, localInvoke, platform } from './api'
import { allowMic, MAX_SECS, micBlocked, record, toPcm, WARN_SECS, type Recording } from './dictate'

// ---------------- icons (24px grid, stroked) ----------------

const PATHS: Record<string, string> = {
  chat: 'M20.5 11.5a8 8 0 0 1-11.7 7.1L4 20l1.3-4.4A8 8 0 1 1 20.5 11.5Z',
  memory: 'M12 6.5C10.5 5 8.3 4.5 4 4.5v14c4.3 0 6.5.5 8 2 1.5-1.5 3.7-2 8-2v-14c-4.3 0-6.5.5-8 2Zm0 0v14',
  clock: 'M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18Zm0 4.5V12l3 2',
  activity: 'M3 12h4l3-7.5 4 15 3-7.5h4',
  settings: 'M4 7h9m4 0h3M4 17h4m4 0h8M15 5v4M10 15v4',
  plus: 'M12 5v14M5 12h14',
  search: 'M11 4a7 7 0 1 0 0 14 7 7 0 0 0 0-14Zm9 16-4-4',
  send: 'M12 19V6m-6 6 6-6 6 6',
  check: 'm5 12.5 4.5 4.5L19 7',
  x: 'M6.5 6.5l11 11m0-11-11 11',
  trash: 'M4.5 7h15M10 11v6m4-6v6M6.5 7l.8 11.5A2 2 0 0 0 9.3 20.5h5.4a2 2 0 0 0 2-2L17.5 7M9.5 7V4.5h5V7',
  pencil: 'M4.5 19.5h4l10-10-4-4-10 10v4Zm8-12 4 4',
  moon: 'M19.5 14.5A7.5 7.5 0 1 1 9.5 4.5a6 6 0 0 0 10 10Z',
  laptop: 'M5 6.5a1 1 0 0 1 1-1h12a1 1 0 0 1 1 1V15H5V6.5ZM3 18.5h18',
  globe: 'M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18Zm-9 9h18M12 3c2.5 2.5 3.5 5.5 3.5 9s-1 6.5-3.5 9c-2.5-2.5-3.5-5.5-3.5-9s1-6.5 3.5-9Z',
  telegram: 'm20.5 4.5-17 7 6 2.2m11-9.2-3 15-8-5.8m11-9.2-11 9.2v5l3-3.4',
  slack: 'M5 9.5h14M5 14.5h14M10 4.5l-1.5 15M15.5 4.5 14 19.5',
  signal: 'M12 3.5a8.5 8.5 0 0 0-7.4 12.7L3.5 20.5l4.3-1.1A8.5 8.5 0 1 0 12 3.5Z',
  whatsapp: 'M12 3.5a8.5 8.5 0 0 0-7.4 12.7L3.5 20.5l4.3-1.1A8.5 8.5 0 1 0 12 3.5ZM9 8.5c0 3.5 3 6.5 6.5 6.5l1-1.5-2-1-1 1c-1-.5-2.5-2-3-3l1-1-1-2L9 8.5Z',
  imessage: 'M12 4.5c-4.7 0-8.5 3.1-8.5 7 0 2.1 1.1 4 2.9 5.3L5.5 20l3.8-1.9c.9.2 1.8.4 2.7.4 4.7 0 8.5-3.1 8.5-7s-3.8-7-8.5-7Z',
  discord: 'M7 7.5c3.3-1.3 6.7-1.3 10 0l1.5 2.5c1 2.2 1.3 4.5 1 7-1.5 1-3 1.7-4.5 2l-1-2m-4 0-1 2c-1.5-.3-3-1-4.5-2-.3-2.5 0-4.8 1-7L7 7.5ZM9.5 13.5h.01M14.5 13.5h.01',
  key: 'M7.5 16a4 4 0 1 0 0-8 4 4 0 0 0 0 8Zm4-4h9m-3 0v3m-3-3v2',
  shield: 'M12 3.5 19 6v5.5c0 4.5-3 7.6-7 9-4-1.4-7-4.5-7-9V6l7-2.5Z',
  server: 'M5 4.5h14v6H5zM5 13.5h14v6H5zM8.5 7.5h.01M8.5 16.5h.01',
  history: 'M4 12a8 8 0 1 0 2.3-5.7L4 8.5M4 4v4.5h4.5M12 8v4l2.5 1.5',
  wand: 'M11 4.5l1.5 4 4 1.5-4 1.5-1.5 4-1.5-4-4-1.5 4-1.5 1.5-4ZM17.5 14.5l.7 1.8 1.8.7-1.8.7-.7 1.8-.7-1.8-1.8-.7 1.8-.7.7-1.8Z',
  chevron: 'm9 6 6 6-6 6',
  down: 'm6 9 6 6 6-6',
  download: 'M12 4v11M7 10l5 5 5-5M5 20h14',
  browser: 'M3.5 5.5h17v13h-17zM3.5 9.5h17M6.5 7.5h.01M9 7.5h.01',
  alert: 'M12 9v4.5m0 3h.01M10.3 4.2 2.8 17.5A2 2 0 0 0 4.5 20.5h15a2 2 0 0 0 1.7-3L13.7 4.2a2 2 0 0 0-3.4 0Z',
  bolt: 'M13 3.5 5.5 13H12l-1 7.5L18.5 11H12l1-7.5Z',
  logout: 'M14.5 4.5h4v15h-4M10 8l-4 4 4 4m-4-4h11',
  home: 'M4 10.5 12 4l8 6.5V20h-5.5v-6h-5v6H4Z',
  users: 'M9 11a3.5 3.5 0 1 0 0-7 3.5 3.5 0 0 0 0 7Zm-6 9c0-3.3 2.7-6 6-6s6 2.7 6 6M15.5 4.3a3.5 3.5 0 0 1 0 6.4M18 14.6c1.8.8 3 2.6 3 5.4',
  user: 'M12 4a4 4 0 1 0 0 8 4 4 0 0 0 0-8Zm-7 16c.8-3.5 3.6-5.5 7-5.5s6.2 2 7 5.5',
  plug: 'M9 3.5V8m6-4.5V8M6.5 8h11v2.5a5.5 5.5 0 0 1-11 0V8Zm5.5 8v4.5',
  inbox: 'M3.5 13.5h4.5l1.5 2.5h5l1.5-2.5h4.5M3.5 13.5 6.2 5.6A1.5 1.5 0 0 1 7.6 4.5h8.8a1.5 1.5 0 0 1 1.4 1.1l2.7 7.9V18a1.5 1.5 0 0 1-1.5 1.5H5A1.5 1.5 0 0 1 3.5 18v-4.5Z',
  pin: 'M9 4.5h6l-1 5.5 3 3v1.5H7V13l3-3-1-5.5ZM12 15v5',
  mic: 'M12 3.5a3 3 0 0 0-3 3V12a3 3 0 0 0 6 0V6.5a3 3 0 0 0-3-3ZM6 11.5a6 6 0 0 0 12 0M12 17.5v3',
  speaker: 'M4.5 9.5h3L12 5.5v13l-4.5-4h-3v-5ZM15.5 9.5a3.5 3.5 0 0 1 0 5M18 7a7 7 0 0 1 0 10',
  stop: 'M7.5 7.5h9v9h-9z',
  archive: 'M4 5h16v4H4zM5.5 9v10h13V9M10 13h4',
  file: 'M14 3H7a1.5 1.5 0 0 0-1.5 1.5v15A1.5 1.5 0 0 0 7 21h10a1.5 1.5 0 0 0 1.5-1.5V7.5L14 3Zm0 0v4.5h4.5M9 13h6M9 16.5h6',
  incognito: 'M7.5 11V8a4.5 4.5 0 0 1 9 0v3M5.5 11h13v9.5h-13Z',
  copy: 'M8.5 8.5V5A1.5 1.5 0 0 1 10 3.5h9A1.5 1.5 0 0 1 20.5 5v9a1.5 1.5 0 0 1-1.5 1.5h-3.5M5 8.5h9a1.5 1.5 0 0 1 1.5 1.5v9a1.5 1.5 0 0 1-1.5 1.5H5A1.5 1.5 0 0 1 3.5 19v-9A1.5 1.5 0 0 1 5 8.5Z',
  pause: 'M9 5.5v13m6-13v13',
  more: 'M6 12h.01M12 12h.01M18 12h.01',
  eye: 'M2.5 12s3.5-6.5 9.5-6.5 9.5 6.5 9.5 6.5-3.5 6.5-9.5 6.5S2.5 12 2.5 12Zm9.5 2.5a2.5 2.5 0 1 0 0-5 2.5 2.5 0 0 0 0 5Z',
  play: 'M7.5 5.5v13l11-6.5-11-6.5Z',
  retry:'M4.5 12a7.5 7.5 0 1 0 2.2-5.3L4.5 9m0-4.5V9H9',
  branch: 'M6.5 3.5v11m0 0a2.5 2.5 0 1 0 0 5 2.5 2.5 0 0 0 0-5Zm11-6a2.5 2.5 0 1 0 0-5 2.5 2.5 0 0 0 0 5Zm0 0c0 4.5-11 3-11 6',
  attach: 'm19.5 11.5-7.4 7.4a4.5 4.5 0 0 1-6.4-6.4l7.8-7.8a3 3 0 0 1 4.2 4.2l-7.8 7.8a1.5 1.5 0 0 1-2.1-2.1l7-7',
}

export function Icon({ name, size = 16, className }: { name: keyof typeof PATHS | string; size?: number; className?: string }) {
  return (
    <svg className={'icon ' + (className ?? '')} width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor"
      strokeWidth={1.7} strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d={PATHS[name] ?? ''} />
    </svg>
  )
}

// ---------------- bots: a pigment each ----------------

export type Presence = 'live' | 'wait' | 'err' | 'off'

/** A bot's face (face.tsx). Without a mood it shows its connection: upset when a messaging app fails. */
/** `look`: a look being edited (a preview); otherwise the bot's own. */
export function Avatar({ id, size = 28, presence, mood, alive, still, beat, look }: {
  id: number; name: string; size?: number; presence?: Presence; mood?: Mood; alive?: boolean; still?: boolean; beat?: number; look?: Look
}) {
  return (
    <span className="avatar" style={{ '--pig': look ? pigment(id, look) : pigment(id), '--s': `${size}px`, width: size, height: size } as React.CSSProperties}>
      <Face id={id} mood={mood ?? (presence === 'err' ? 'sad' : 'idle')} alive={alive} still={still} beat={beat} look={look} />
      {presence && presence !== 'off' && <i className={'presence ' + presence} />}
    </span>
  )
}

// ---------------- controls ----------------

export function Switch({ checked, onChange, disabled, label }: { checked: boolean; onChange: (v: boolean) => void; disabled?: boolean; label: string }) {
  return <input type="checkbox" role="switch" className="switch" aria-label={label} checked={checked} disabled={disabled} onChange={e => onChange(e.target.checked)} />
}

export function Segmented<T extends string>({ value, options, onChange, label, size }: {
  value: T; options: { id: T; label: ReactNode; icon?: string; hint?: string }[]; onChange: (v: T) => void; label: string; size?: 'sm'
}) {
  // One thumb glides to the selected option. First placement and resizes jump; changes slide.
  const box = useRef<HTMLDivElement>(null)
  const [placed, setPlaced] = useState(false)
  const active = options.findIndex(o => o.id === value)
  const place = (animate: boolean) => {
    const el = box.current
    const on = el?.querySelector<HTMLElement>('button.on')
    if (!el || !on) return
    if (!animate) el.classList.add('measuring')
    el.style.setProperty('--x', `${on.offsetLeft}px`)
    el.style.setProperty('--w', `${on.offsetWidth}px`)
    if (!animate) requestAnimationFrame(() => el.classList.remove('measuring'))
  }
  useLayoutEffect(() => { place(placed); setPlaced(true) }, [value, options.length]) // eslint-disable-line react-hooks/exhaustive-deps
  useLayoutEffect(() => {
    let first = true
    const ro = new ResizeObserver(() => { if (first) first = false; else place(false) })
    if (box.current) ro.observe(box.current)
    return () => ro.disconnect()
  }, []) // eslint-disable-line react-hooks/exhaustive-deps
  return (
    <div ref={box} className={'segmented' + (size ? ' ' + size : '') + (placed ? ' glide' : '')} role="tablist" aria-label={label}>
      {placed && <span className="thumb" aria-hidden="true" />}
      {options.map((o, index) => (
        <button key={o.id} type="button" role="tab" aria-selected={value === o.id} tabIndex={index === Math.max(0, active) ? 0 : -1}
          onKeyDown={e => {
            if (e.altKey || e.ctrlKey || e.metaKey) return
            const n = options.length
            const next = e.key === 'Home' ? 0 : e.key === 'End' ? n - 1
              : e.key === 'ArrowRight' ? (index + 1) % n : e.key === 'ArrowLeft' ? (index + n - 1) % n : -1
            if (next < 0) return
            e.preventDefault()
            box.current?.querySelectorAll<HTMLButtonElement>('[role=tab]')[next]?.focus()
            onChange(options[next].id)
          }} className={value === o.id ? 'on' : ''} onClick={() => onChange(o.id)} title={o.hint}>
          {o.icon && <Icon name={o.icon} size={14} />}{o.label}
        </button>
      ))}
    </div>
  )
}

/** A row in an inset grouped list (System Settings style). */
export function Row({ title, desc, children, icon }: { title: ReactNode; desc?: ReactNode; children?: ReactNode; icon?: ReactNode }) {
  return (
    <div className="row">
      {icon && <span className="row-icon">{icon}</span>}
      <div className="row-main"><div className="row-title">{title}</div>{desc && <div className="row-desc">{desc}</div>}</div>
      {children && <div className="row-ctl">{children}</div>}
    </div>
  )
}

export function Group({ title, note, children, action }: { title?: ReactNode; note?: ReactNode; children: ReactNode; action?: ReactNode }) {
  return (
    <section className="group-wrap">
      {(title || action) && <div className="group-head"><h3>{title}</h3>{action}</div>}
      <div className="group">{children}</div>
      {note && <p className="group-note">{note}</p>}
    </section>
  )
}

/** Escape leaves a page or closes the side panel, unless a dialog or menu on top takes it, or a box with text in it
 *  clears first. `skip`: a place that keeps Escape for itself (the chat's search box). */
function useEscape(onClose: () => void, skip?: string) {
  const close = useRef(onClose)
  close.current = onClose
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if (e.key !== 'Escape' || e.defaultPrevented || document.querySelector('.ask-backdrop, .confirm-box, .ctx-menu, .palette')) return
      const t = e.target
      if ((t instanceof HTMLInputElement || t instanceof HTMLTextAreaElement) && t.value) return
      if (skip && t instanceof Element && t.closest(skip)) return
      close.current()
    }
    window.addEventListener('keydown', key)
    return () => window.removeEventListener('keydown', key)
  }, [skip])
}

/** Focus goes to the heading of what just opened (or the box itself), unless something inside asked for it (Settings'
 *  search box); when it closes with focus lost, back to what opened it. */
function useFocusIn(box: React.RefObject<HTMLElement | null>) {
  const [opener] = useState(() => document.activeElement)
  useEffect(() => {
    const el = box.current
    if (el && !el.contains(document.activeElement)) {
      const h = el.querySelector<HTMLElement>('h1')
      if (h) { h.tabIndex = -1; h.focus({ preventScroll: true }) } else el.focus({ preventScroll: true })
    }
    return () => {
      const gone = document.activeElement === document.body || !document.activeElement?.isConnected
      if (gone && opener instanceof HTMLElement && opener.isConnected) opener.focus({ preventScroll: true })
    }
  }, [box, opener])
}

/** A page in the main area (Settings, Tasks, a bot's page…) in place of the chat or Today, which stay as they were,
 *  hidden. Escape leaves it for where you were. `onBack`: a back button at the top left on a phone, for pages the tab
 *  bar doesn't have. `nav`: tabs between related pages (the chat's sections); `page` resets the scroll when it changes.
 *  The strip at its top is the window's title bar in the macOS app: it drags the window. */
export function Page({ label, onClose, onBack, wide, lead, nav, page, children }: {
  label: string; onClose: () => void; onBack?: () => void; wide?: boolean; lead?: ReactNode; nav?: ReactNode; page?: string; children: ReactNode
}) {
  const box = useRef<HTMLElement>(null)
  useEscape(onClose)
  useFocusIn(box)
  useLayoutEffect(() => {
    const scroll = box.current?.querySelector('.place-scroll')
    if (scroll) scroll.scrollTop = 0
  }, [page])
  return (
    <section ref={box} tabIndex={-1} className={'place' + (wide ? ' wide' : '')} aria-label={label}>
      <div className="place-bar" data-tauri-drag-region>
        {onBack && <button type="button" className="place-back" onClick={onBack} aria-label="Back"><Icon name="chevron" size={20} /></button>}
      </div>
      <div className="place-scroll"><div className="col">
        {nav && <div className="place-nav">{nav}{lead && <span className="hint">{lead}</span>}</div>}
        {children}
      </div></div>
    </section>
  )
}

/** The chat's own tools (Memory, Skills…) beside it: their tabs, a close button, then the view. The chat stays usable
 *  next to it; Escape (unless it's for the chat's search box) or × closes it. */
export function SidePanel({ label, nav, page, onClose, children }: { label: string; nav: ReactNode; page?: string; onClose: () => void; children: ReactNode }) {
  const box = useRef<HTMLElement>(null)
  useEscape(onClose, '.chat-search')
  useFocusIn(box)
  useLayoutEffect(() => {
    const scroll = box.current?.querySelector('.side-panel-scroll')
    if (scroll) scroll.scrollTop = 0
  }, [page])
  return (
    <aside ref={box} tabIndex={-1} className="side-panel" aria-label={label}>
      <div className="side-panel-top" data-tauri-drag-region>
        {nav}
        <button type="button" className="side-panel-close" onClick={onClose} aria-label={`Close ${label}`} title="Close  esc"><Icon name="x" size={15} /></button>
      </div>
      <div className="side-panel-scroll"><div className="col">{children}</div></div>
    </aside>
  )
}

/** An empty state: an icon by name, or anything else (a bot's face) in its place. */
export function Empty({ icon, title, children, actions }: { icon: string | ReactNode; title: ReactNode; children?: ReactNode; actions?: ReactNode }) {
  return (
    <div className="empty">
      {typeof icon === 'string' ? <span className="empty-icon"><Icon name={icon} size={22} /></span> : icon}
      <h3>{title}</h3>
      {children && <p>{children}</p>}
      {actions && <div className="empty-actions">{actions}</div>}
    </div>
  )
}

// ---------------- asking you: in the app, not the browser's own dialogs ----------------
// The desktop app's webview has no confirm() or prompt(): they return at once, unanswered. So every "Delete …?" goes
// through this one dialog, drawn by <AskHost /> (in the app's root).

type Asking = { text: string; ok: string; danger: boolean; value?: string; notice?: boolean; done: (v: string | null) => void }
let show: ((a: Asking) => void) | null = null

/** "Delete this routine?": true when you press the button, false for Cancel, Escape or a click beside it. */
export function ask(text: string, ok = 'OK', danger = false): Promise<boolean> {
  return new Promise(res => (show ? show({ text, ok, danger, done: v => res(v !== null) }) : res(window.confirm(text))))
}

/** Something went wrong with what you just pressed ("Couldn't copy: …"): said in the app, with OK. */
export function tell(text: string): Promise<void> {
  return new Promise(res => (show ? show({ text, ok: 'OK', danger: false, notice: true, done: () => res() }) : (window.alert(text), res())))
}

/** A short answer ("Who is Speaker 2?"); null when cancelled. */
export function askText(text: string, value = '', ok = 'Save'): Promise<string | null> {
  return new Promise(res => (show ? show({ text, ok, danger: false, value, done: res }) : res(window.prompt(text, value))))
}

/** Tab stays inside a dialog: past its last control comes the first, and back. */
export function keepTab(e: { key: string; shiftKey: boolean; target: EventTarget; currentTarget: HTMLElement; preventDefault: () => void }) {
  if (e.key !== 'Tab') return
  const fields = [...e.currentTarget.querySelectorAll<HTMLElement>('input,button,select,textarea')].filter(f => !(f as HTMLInputElement).disabled)
  const first = fields[0], last = fields[fields.length - 1]
  if (e.shiftKey && e.target === first) { e.preventDefault(); last.focus() }
  if (!e.shiftKey && e.target === last) { e.preventDefault(); first.focus() }
}

/** After a dialog: focus back on what opened it (else `fallback`), unless something else took it. */
export function focusBack(opener: Element | null, fallback?: string) {
  requestAnimationFrame(() => {
    if (document.activeElement && document.activeElement !== document.body) return
    const to = opener instanceof HTMLElement && opener !== document.body && opener.isConnected ? opener : fallback ? document.querySelector<HTMLElement>(fallback) : null
    to?.focus({ preventScroll: true })
  })
}

export function AskHost() {
  const [a, setA] = useState<Asking | null>(null)
  const opener = useRef<Element | null>(null)
  const [val, setVal] = useState('')
  useEffect(() => {
    // A second question while one is open replaces it; the first counts as cancelled (its caller isn't left waiting).
    show = x => { if (!document.querySelector('.ask-host')) opener.current = document.activeElement; setVal(x.value ?? ''); setA(old => { old?.done(null); return x }) }
    return () => { show = null }
  }, [])
  if (!a) return null
  const close = (v: string | null) => { setA(null); a.done(v); focusBack(opener.current) }
  return (
    <div className="ask-backdrop ask-host" onMouseDown={e => e.target === e.currentTarget && close(null)}>
      <form className="ask-box" role="alertdialog" aria-modal="true" aria-label={a.text}
        onSubmit={e => { e.preventDefault(); close(a.value !== undefined ? val : '') }} onKeyDown={e => {
          if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); close(null) }
          keepTab(e)
        }}>
        <p>{a.text}</p>
        {a.value !== undefined && <input className="input" autoFocus value={val} onChange={e => setVal(e.target.value)} aria-label={a.text} />}
        <div className="ask-actions">
          {!a.notice && <button type="button" className="btn btn-ghost" autoFocus={a.danger && a.value === undefined} onClick={() => close(null)}>Cancel</button>}
          <button className={'btn ' + (a.danger ? 'btn-danger-solid' : 'btn-primary')} autoFocus={!a.danger && a.value === undefined}>{a.ok}</button>
        </div>
      </form>
    </div>
  )
}

// ---------------- push-to-talk ----------------

/** The key to hold for push-to-talk: Option on a Mac, Ctrl elsewhere (Alt alone would open Windows' window menu). */
const TALK_KEY = platform === 'mac' ? 'Alt' : 'Control'
export const talkLabel = platform === 'mac' ? '⌥' : 'Ctrl'

export type TalkState = 'idle' | 'listening' | 'writing'
/** A line about dictation under the box: a problem (with Try again when the recording is kept), or the way to the
 *  setting it needs. */
export type TalkNote = { text: string; retry?: boolean; setting?: boolean }
/** Dictation in a browser or on a phone: how long it's been, what to say, and its buttons. */
export type WebTalk = {
  secs: number; warn: boolean; hold: boolean; first: string | null; note: TalkNote | null
  /** The level dot (a ref): its --level follows the voice, or it pulses where the browser can't say. */
  meter: (el: HTMLSpanElement | null) => void
  /** Stop and write out what was said (the chat was covered by another page). */
  stop: () => void
  cancel: () => void; retry: () => void; dismiss: () => void
}
type Talk = {
  state: TalkState; web: WebTalk | null
  keys: { onKeyDown: (e: React.KeyboardEvent) => void; onKeyUp: (e: React.KeyboardEvent) => void; onBlur: () => void }
  press: { onPointerDown: (e: React.PointerEvent) => void; onPointerUp: (e: React.PointerEvent) => void; onPointerLeave?: () => void; onClick?: (e: React.MouseEvent) => void; onKeyDown?: (e: React.KeyboardEvent) => void; onMouseDown: (e: React.MouseEvent) => void }
}

/** Where this browser last agreed its recordings may go ("local", or the service's host): asked again if it changes. */
const AGREED = 'mimir.dictation-to'
const SILENT = 'I didn’t hear anything. Check the microphone and try again.'
/** The server's own words about a recording it refused (already plain); anything else (a library's or a network's
 *  reason) is said plainly here instead. */
const OWN = /over \d+ minutes|isn't readable|OpenAI-compatible key/

/** Dictation in a browser or on a phone (dictate.ts records and resamples; the server writes it out). A finger or a
 *  key taps to start and taps to stop; a mouse holds as on the desktop, and a short click starts it too. The words go
 *  in the box, never sent by themselves. The microphone is released on stop, Cancel, leaving the chat, the page being
 *  hidden for 30 s, an error, or 5 minutes (a warning a minute before). */
function useWebTalk(add: (words: string) => void): Talk {
  const [state, setState] = useState<TalkState>('idle')
  const [secs, setSecs] = useState(0)
  const [note, setNote] = useState<TalkNote | null>(null)
  const [first, setFirst] = useState<string | null>(null)
  const [hold, setHold] = useState(false)
  const rec = useRef<Recording | null>(null)
  // A newer start, Cancel or leaving the chat makes an answer still on its way stale: it's dropped, never put in a box.
  const gen = useRef(0)
  // Starting (a question, the browser's permission), recording or writing out: one at a time.
  const busy = useRef(false)
  // Where this recording may go, and a recording that couldn't be written out yet (kept in memory for Try again).
  const to = useRef('')
  const kept = useRef<{ pcm: string; to: string } | null>(null)
  const pressed = useRef(0), began = useRef(0), byMouse = useRef(false)
  const meter = useRef<HTMLSpanElement | null>(null)
  const added = useRef(add)
  useLayoutEffect(() => { added.current = add })

  const finish = () => { busy.current = false; setState('idle') }
  const cancel = () => {
    gen.current++
    rec.current?.cancel()
    rec.current = null
    kept.current = null
    busy.current = false
    setState('idle'); setHold(false); setFirst(null); setNote(null)
  }
  useEffect(() => () => { gen.current++; rec.current?.cancel(); rec.current = null }, [])

  /** Where the voice will go, asked the first time it leaves the server (and again when that changes); null: not now. */
  const agreed = async (): Promise<string | null> => {
    const { goes_to } = await invoke<{ goes_to: string | null }>('transcribe_dictation', { engine: true })
    if (!goes_to) {
      setNote({ text: 'To dictate here, the server needs speech to text: add an OpenAI-compatible key in Settings → AI keys.', setting: true })
      return null
    }
    if (localStorage.getItem(AGREED) === goes_to) return goes_to
    if (goes_to === 'local') setFirst('Your voice stays on your server.')
    else if (!await ask(`To write out what you say, your recording goes to ${goes_to} (the service your OpenAI-compatible key is for). Mimir doesn’t keep it. Dictate this way?`, 'Dictate')) return null
    localStorage.setItem(AGREED, goes_to)
    return goes_to
  }

  const send = async (k: { pcm: string; to: string }, g: number): Promise<void> => {
    kept.current = k
    setState('writing'); setNote(null)
    try {
      const { text } = await invoke<{ text: string }>('transcribe_dictation', { pcm: k.pcm, to: k.to })
      if (g !== gen.current) return
      kept.current = null
      finish()
      if (text.trim()) added.current(text.trim())
      else setNote({ text: SILENT })
    } catch (e) {
      if (g !== gen.current) return
      if (/has changed/.test(String(e))) {
        localStorage.removeItem(AGREED)
        const now = await agreed().catch(() => null)
        if (g !== gen.current) return
        if (now) return send({ pcm: k.pcm, to: now }, g)
        kept.current = null
        return finish()
      }
      finish()
      setNote({ retry: true, text: e instanceof TypeError ? 'Couldn’t reach Mimir. Your recording is kept.'
        : OWN.test(String(e)) ? `Couldn’t write it out: ${e}.`
        : `${k.to === 'local' ? 'The server' : `The speech service (${k.to})`} couldn’t write it out this time. Your recording is kept.` })
    }
  }

  const stop = () => {
    const r = rec.current
    if (!r) return
    rec.current = null
    const g = gen.current
    setState('writing'); setHold(false); setFirst(null)
    r.stop().then(toPcm).then(({ pcm, silent }) => {
      if (g !== gen.current) return
      if (!silent) return send({ pcm, to: to.current }, g)
      finish()
      setNote({ text: SILENT })
    }).catch(() => { if (g === gen.current) { finish(); setNote({ text: 'That recording couldn’t be read. Try again.' }) } })
  }

  const start = async () => {
    if (busy.current) return
    setNote(null)
    kept.current = null
    const blocked = micBlocked()
    // The same words as for notifications.
    if (blocked === 'https') return setNote({ text: 'Dictation needs Mimir to be reached over https:// (or on this computer as localhost).' })
    if (blocked) return setNote({ text: 'This browser can’t record from a microphone.' })
    busy.current = true
    const g = ++gen.current
    let where: string | null
    try { where = await agreed() } catch (e) {
      if (g === gen.current) {
        busy.current = false
        setNote({ text: e instanceof TypeError ? 'Couldn’t reach Mimir. Check the connection and try again.' : 'Dictation isn’t available right now. Try again in a moment.' })
      }
      return
    }
    if (!where || g !== gen.current) { if (g === gen.current) busy.current = false; return }
    try {
      const r = await record(() => stop())
      if (g !== gen.current) return r.cancel()
      rec.current = r
      to.current = where
      began.current = Date.now()
      setSecs(0); setHold(pressed.current > 0); setState('listening')
    } catch (e) {
      if (g !== gen.current) return
      busy.current = false
      setFirst(null)
      const name = (e as DOMException)?.name
      setNote({ text: name === 'NotAllowedError' || name === 'SecurityError' ? allowMic()
        : name === 'NotFoundError' || name === 'OverconstrainedError' ? 'No microphone found. Connect one (or check it’s switched on), then try again.'
        : name === 'NotReadableError' || name === 'AbortError' ? 'The microphone is busy in another app, or wouldn’t start. Close that app and try again.'
        : 'The microphone wouldn’t start. Try again.' })
    }
  }

  // While recording: the clock, the level, the 5-minute stop, the screen kept on, and a stop if the page stays hidden.
  useEffect(() => {
    if (state !== 'listening') return
    let lock: WakeLockSentinel | null = null, over = false
    navigator.wakeLock?.request('screen').then(l => { if (over) void l.release(); else lock = l }, () => {})
    let hidden = document.hidden ? Date.now() : 0
    const seen = () => { hidden = document.hidden ? Date.now() : 0 }
    document.addEventListener('visibilitychange', seen)
    const tick = setInterval(() => {
      const s = (Date.now() - began.current) / 1000
      setSecs(Math.floor(s))
      const l = rec.current?.level() ?? -1
      meter.current?.style.setProperty('--level', String(Math.max(0, l)))
      meter.current?.classList.toggle('pulse', l < 0)
      if (s >= MAX_SECS || (hidden && Date.now() - hidden >= 30_000)) stop()
    }, 100)
    return () => { over = true; clearInterval(tick); document.removeEventListener('visibilitychange', seen); void lock?.release().catch(() => {}) }
  }, [state]) // eslint-disable-line react-hooks/exhaustive-deps

  const toggle = () => { if (rec.current) stop(); else void start() }
  const busyNow = () => state !== 'idle'
  return {
    state,
    web: { secs, warn: secs >= WARN_SECS, hold, first, note, meter: el => { meter.current = el }, stop, cancel, dismiss: () => { kept.current = null; setNote(null) },
      retry: () => { const k = kept.current; if (k && !busy.current) { busy.current = true; void send(k, ++gen.current) } } },
    // Escape in the box drops a recording; the hold-a-key shortcut is the desktop app's.
    keys: { onKeyDown: e => { if (e.key === 'Escape' && busyNow()) { e.preventDefault(); cancel() } }, onKeyUp: () => {}, onBlur: () => {} },
    press: {
      onPointerDown: e => {
        byMouse.current = e.pointerType === 'mouse'
        if (!byMouse.current || e.button !== 0) return
        if (rec.current) return stop()
        pressed.current = Date.now()
        e.currentTarget.setPointerCapture?.(e.pointerId)
        void start()
      },
      onPointerUp: e => {
        if (e.pointerType !== 'mouse') return
        const at = pressed.current
        pressed.current = 0
        setHold(false)
        // Held, not clicked: letting go stops, as on the desktop. A short click leaves it recording until the next.
        if (at && rec.current && began.current >= at && Date.now() - at >= 400) stop()
      },
      // A finger or pen, or Enter / Space (no pointer at all): tap to start, tap to stop.
      onClick: e => { if (e.detail === 0 || !byMouse.current) toggle(); byMouse.current = false },
      onKeyDown: e => { if (e.key === 'Escape' && busyNow()) { e.preventDefault(); cancel() } },
      // Focus stays in the text box (a phone keeps its keyboard as it was).
      onMouseDown: e => e.preventDefault(),
    },
  }
}

/** Dictation into a text box: the desktop app's own (push-to-talk, below), or the browser's (above). */
export function useHoldToTalk(add: (words: string) => void, fail: (e: string) => void): Talk {
  const desktop = useDesktopTalk(add, fail), web = useWebTalk(add)
  return inDesktop ? desktop : web
}

/** Push-to-talk (desktop): hold the key on its own and speak; on release, whisper.cpp on this computer writes the words
 *  into the box. Nothing is sent. The key with another one (⌥E for é, Ctrl+C) types as usual and drops the recording. */
function useDesktopTalk(add: (words: string) => void, fail: (e: string) => void): Talk {
  const [state, setState] = useState<'idle' | 'listening' | 'writing'>('idle')
  const timer = useRef<number | undefined>(undefined)
  const started = useRef<Promise<boolean> | null>(null)
  const stop = (keep: boolean) => {
    clearTimeout(timer.current)
    timer.current = undefined
    const s = started.current
    if (!s) return
    started.current = null
    setState(keep ? 'writing' : 'idle')
    // After the start has gone through, or the microphone would stay open.
    s.then(ok => ok ? localInvoke<string>('dictate', { action: 'stop' }) : '')
      .then(w => { if (keep && w.trim()) add(w.trim()) }, e => { if (keep) fail(String(e)) })
      .finally(() => setState('idle'))
  }
  const onKeyDown = (e: React.KeyboardEvent) => {
    if (!inDesktop) return
    if (e.key !== TALK_KEY) { stop(false); return }
    if (e.repeat || timer.current || started.current) return
    // A short hold, so a quick tap or a shortcut doesn't start the microphone.
    timer.current = window.setTimeout(() => {
      timer.current = undefined
      setState('listening')
      started.current = localInvoke('dictate', { action: 'start' }).then(() => true, err => { fail(String(err)); return false })
    }, 250)
  }
  const onKeyUp = (e: React.KeyboardEvent) => { if (e.key === TALK_KEY) stop(true) }
  // The microphone button: hold it while you speak, as with the key.
  const begin = () => {
    if (!inDesktop || started.current) return
    setState('listening')
    started.current = localInvoke('dictate', { action: 'start' }).then(() => true, err => { fail(String(err)); return false })
  }
  return { state, web: null, keys: { onKeyDown, onKeyUp, onBlur: () => stop(false) }, press: {
    onPointerDown: begin, onPointerUp: () => stop(true), onPointerLeave: () => stop(true),
    // Focus stays in the text box: moving it would blur the box, and its blur drops the recording just started.
    onMouseDown: (e: React.MouseEvent) => e.preventDefault(),
  } }
}
