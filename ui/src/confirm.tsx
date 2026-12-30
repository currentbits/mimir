import { useEffect, useRef, useState, type ReactNode } from 'react'
import { createPortal } from 'react-dom'

/** One line of a confirmation: who asks, the action itself first, then any note that came before it on the card. */
export type ConfirmItem = { key: number | string; who: string; action: string; notes?: string[]; why?: string }
type Confirming = { title: string; lead?: string; groups: { heading: string; items?: ConfirmItem[]; lines?: string[] }[]; ok: string; danger: boolean }

/** A confirmation with room for a list: every action whole (wrapped, never cut), scrolling between a fixed title and
 *  fixed buttons on a phone as on a desktop. Drawn over the whole window (a portal: a card can sit in a transformed,
 *  animated box). `confirm(...)` resolves true for its button, false for Cancel, Escape or a click beside it. */
export function useConfirm(): [ReactNode, (c: Confirming) => Promise<boolean>] {
  const [c, setC] = useState<Confirming | null>(null)
  const done = useRef<((ok: boolean) => void) | null>(null)
  const close = (ok: boolean) => { const d = done.current; done.current = null; setC(null); d?.(ok) }
  const confirm = (x: Confirming) => new Promise<boolean>(res => { done.current?.(false); done.current = res; setC(x) })
  useEffect(() => () => done.current?.(false), [])
  const node = c && createPortal(
    <div className="ask-backdrop" onMouseDown={e => e.target === e.currentTarget && close(false)}>
      <form className="ask-box confirm-box" role="alertdialog" aria-modal="true" aria-labelledby="confirm-title" aria-describedby={c.lead ? 'confirm-lead' : undefined}
        onSubmit={e => { e.preventDefault(); close(true) }} onKeyDown={e => {
          if (e.key === 'Escape') { e.stopPropagation(); close(false) }
          if (e.key === 'PageDown' || e.key === 'PageUp') {
            e.preventDefault()
            const body = e.currentTarget.querySelector('.confirm-body')!
            body.scrollBy(0, body.clientHeight * (e.key === 'PageDown' ? 0.9 : -0.9))
            return
          }
          if (e.key !== 'Tab') return
          const [cancel, submit] = e.currentTarget.querySelectorAll('button')
          if (e.shiftKey && e.target === cancel) { e.preventDefault(); submit.focus() }
          else if (!e.shiftKey && e.target === submit) { e.preventDefault(); cancel.focus() }
        }}>
        <h2 id="confirm-title" className="confirm-title">{c.title}</h2>
        <div className="confirm-body">
          {c.lead && <p id="confirm-lead">{c.lead}</p>}
          {c.groups.map(g => (g.items?.length || g.lines?.length) ? <section key={g.heading} className="confirm-group" aria-label={g.heading}>
            <h3>{g.heading}</h3>
            <ul>
              {g.items?.map(i => <li key={i.key} className="confirm-item">
                <span className="confirm-who">{i.who}</span>
                <span className="confirm-action selectable">{i.action}</span>
                {i.notes?.map(n => <span key={n} className="confirm-note selectable">{n}</span>)}
                {i.why && <span className="confirm-why">{i.why}</span>}
              </li>)}
              {g.lines?.map(l => <li key={l} className="confirm-line">{l}</li>)}
            </ul>
          </section> : null)}
        </div>
        <div className="ask-actions">
          <button type="button" className="btn btn-ghost" onClick={() => close(false)} autoFocus>Cancel</button>
          <button className={'btn ' + (c.danger ? 'btn-danger-solid' : 'btn-primary')}>{c.ok}</button>
        </div>
      </form>
    </div>, document.body)
  return [node, confirm]
}
