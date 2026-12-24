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
    for (const n of list ?? []) {
      const id = /^mimir-ap-(\d+)$/.exec(n.tag)?.[1]
      if (id && !pending.includes(Number(id))) n.close()
    }
  }).catch(() => {})
}
