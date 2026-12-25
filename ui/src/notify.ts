// Whether you're looking at Mimir (said on the inbox poll, so phone pushes and decisions-chat copies wait), and the
// app icon's badge with the phone notifications of asks answered since: for the whole app, the desktop's too.
import { inDesktop } from './api'

let used = Date.now()
for (const e of ['pointerdown', 'keydown', 'wheel', 'touchstart']) window.addEventListener(e, () => { used = Date.now() }, { passive: true, capture: true })

/** You're looking at Mimir: this window has focus and you used it in the last 2 minutes. Said on the inbox poll, so
 *  phone pushes and decisions-chat copies wait a minute (Mimir never holds them longer). */
export const lookingHere = () => document.visibilityState === 'visible' && document.hasFocus() && Date.now() - used < 120_000

/**
 * After each inbox poll: the icon's badge says how many things wait for you (cleared at 0, where browsers have badges),
 * and notifications for asks answered since (here, on another device, or in a chat app) go.
 */
export function settleNotifications(pending: number[], waiting: number) {
  const nav = navigator as Navigator & { setAppBadge?: (n: number) => Promise<void>; clearAppBadge?: () => Promise<void> }
  void (waiting > 0 ? nav.setAppBadge?.(waiting) : nav.clearAppBadge?.())?.catch(() => {})
  if (inDesktop) return
  void navigator.serviceWorker?.getRegistration('/').then(reg => reg?.getNotifications()).then(list => {
    for (const n of list ?? []) if (settled(n, pending)) n.close()
  }).catch(() => {})
}

/** A notification only about asks that are all answered now: one ask's, a summary of asks (it says which), or the
 *  plain approval line once none wait. public/sw.js decides the same. */
function settled(n: Notification, pending: number[]) {
  const id = /^mimir-ap-(\d+)$/.exec(n.tag)?.[1]
  if (id) return !pending.includes(Number(id))
  const covers = (n.data as { covers?: unknown } | null)?.covers
  if (n.tag === 'mimir-summary' && Array.isArray(covers) && covers.length) return !covers.some(c => pending.includes(c as number))
  return n.tag === 'mimir-approval' && pending.length === 0
}
