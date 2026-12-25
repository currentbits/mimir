// Mimir's service worker: Web Push notifications, and nothing else.
//
// It keeps no copy of the app or of anything you see in it (no fetch handler, no caches, no storage): the app always
// comes from the server, and nothing private is left on the device beyond the notification itself. Mimir encrypts each
// push for this device alone (the push service can't read it); what it says is what you chose in Settings: a generic
// line per kind ("A routine failed"), or with details on, which bot and the first words. A device that hasn't sent its
// keys yet gets an empty push, which means something waits for your approval. Tapping opens the app at a fixed place;
// Allow / Deny, on a short low-risk ask with details on, send the token that push carried for exactly that, once.

const INBOX = '#inbox'
const ICON = '/icon-192.png'

self.addEventListener('install', () => self.skipWaiting())
self.addEventListener('activate', event => event.waitUntil(self.clients.claim()))

/** Only places the app has, built from a kind and a whole number: never an address from the push. */
function place(open) {
  const [kind, id] = Array.isArray(open) ? open : []
  if (!Number.isSafeInteger(id)) return INBOX
  if (kind === 'approval' && id > 0) return `#approval-${id}`
  if (kind === 'run' && id > 0) return `#run-${id}`
  if (kind === 'bot' && id > 0) return `#bot-${id}`
  if (kind === 'chat') return `#chat-${id}`
  if (kind === 'today') return '#today'
  return INBOX
}

const text = (v, n) => (typeof v === 'string' && v.trim() ? v.slice(0, n) : '')

/** What a push says, read defensively: anything missing or odd falls back to a plain line. */
function read(data) {
  if (data == null) return { title: 'Mimir', body: 'Something is waiting for your approval.', tag: 'mimir-approval', hash: INBOX }
  let m
  try { m = typeof data === 'string' ? JSON.parse(data) : data } catch { m = null }
  if (!m || typeof m !== 'object') return { title: 'Mimir', body: 'Something needs you in Mimir.', tag: 'mimir-other', hash: INBOX }
  const tag = /^mimir-[a-z]+(-\d+)?$/.test(m.tag) ? m.tag : 'mimir-other'
  // Buttons only on what shows as Mimir sent it: nothing cut here.
  const whole = typeof m.title === 'string' && m.title.length <= 80 && typeof m.body === 'string' && m.body.length <= 300
  const act = whole && m.act && Number.isSafeInteger(m.act.id) && Number.isSafeInteger(m.act.exp) && typeof m.act.d === 'string'
    && typeof m.act.allow === 'string' && typeof m.act.deny === 'string' ? m.act : null
  return {
    title: text(m.title, 80) || 'Mimir', body: text(m.body, 300) || 'Something needs you in Mimir.', tag, hash: place(m.open), act,
    badge: Number.isSafeInteger(m.badge) && m.badge >= 0 ? m.badge : null,
    pending: Array.isArray(m.pending) ? m.pending.filter(Number.isSafeInteger) : null,
    covers: Array.isArray(m.covers) ? m.covers.filter(Number.isSafeInteger) : null,
  }
}

/** A notification only about asks that are all answered now: one ask's, a summary of asks (it says which), or the
 *  plain approval line once none wait. The app's notify.ts decides the same. */
function settled(note, pending) {
  const id = /^mimir-ap-(\d+)$/.exec(note.tag)?.[1]
  if (id) return !pending.includes(Number(id))
  const covers = note.data?.covers
  if (note.tag === 'mimir-summary' && Array.isArray(covers) && covers.length) return !covers.some(c => pending.includes(c))
  return note.tag === 'mimir-approval' && pending.length === 0
}

async function badge(n) {
  try { if (n > 0) await self.navigator.setAppBadge?.(n); else await self.navigator.clearAppBadge?.() } catch { /* not here */ }
}

/** Shows a push: always something (userVisibleOnly), and clears notifications for asks answered elsewhere since. */
async function onPush(data) {
  const n = read(data)
  const actions = n.act && (self.Notification?.maxActions ?? 0) > 0
    ? [{ action: 'allow', title: 'Allow' }, { action: 'deny', title: 'Deny' }] : []
  await self.registration.showNotification(n.title, {
    body: n.body, tag: n.tag, renotify: true, icon: ICON, actions,
    data: { hash: n.hash, act: actions.length ? n.act : null, covers: n.covers },
  })
  if (n.pending) {
    for (const old of await self.registration.getNotifications()) if (settled(old, n.pending)) old.close()
  }
  if (n.badge !== null && n.badge !== undefined) await badge(n.badge)
}

self.addEventListener('push', event => {
  let data = null
  try { data = event.data ? event.data.text() : null } catch { data = '' }
  event.waitUntil(onPush(data).catch(() => self.registration.showNotification('Mimir', { body: 'Something needs you in Mimir.', icon: ICON })))
})

const SAID = { allowed: 'Allowed.', denied: 'Denied.', answered: 'Already answered.' }
const busy = new Set()

/** Allow or Deny from the notification: the push's token goes back once, and the same notification says what
 *  happened. */
async function onAction(action, data, tag) {
  const act = data?.act
  if (!act || busy.has(act.id)) return
  busy.add(act.id)
  let body
  try {
    const r = await fetch('/push/act', {
      method: 'POST', headers: { 'Content-Type': 'application/json' }, credentials: 'omit',
      body: JSON.stringify({ d: act.d, id: act.id, a: action, exp: act.exp, sig: act[action] }),
    })
    const out = await r.json().catch(() => ({}))
    body = SAID[out.done] ?? 'Open Mimir to answer this.'
  } catch {
    body = 'Couldn’t reach Mimir. Open the app.'
  } finally {
    busy.delete(act.id)
  }
  await self.registration.showNotification('Mimir', { body, tag, icon: ICON, data: { hash: data.hash } })
}

/** Opens (or focuses) the app at the notification's place. */
async function onOpen(hash) {
  const all = await self.clients.matchAll({ type: 'window', includeUncontrolled: true })
  const here = all.filter(c => new URL(c.url).origin === self.location.origin)
  // An open window: bring it forward and let the app go there itself (no reload, nothing lost).
  const win = here.find(c => c.focused) ?? here.find(c => c.visibilityState === 'visible') ?? here[0]
  if (win) {
    try { await win.focus() } catch { /* not allowed (no user activation): the message still moves it */ }
    win.postMessage({ type: 'mimir-open', hash })
    return
  }
  await self.clients.openWindow('/' + hash)
}

self.addEventListener('notificationclick', event => {
  const { notification, action } = event
  notification.close()
  const data = notification.data ?? {}
  // From place() when it was shown; a notification from an older version of this file has none: Needs you.
  const hash = /^#(inbox|today|approval-\d+|run-\d+|bot-\d+|chat--?\d+)$/.test(data.hash ?? '') ? data.hash : INBOX
  event.waitUntil(action === 'allow' || action === 'deny' ? onAction(action, data, notification.tag) : onOpen(hash))
})

// The browser replaced the subscription (expired or rotated). Keep one alive with the same server key; the app tells
// the server the new address the next time it's open (it can't from here: the sign-in lives in the page).
self.addEventListener('pushsubscriptionchange', event => {
  const key = event.oldSubscription?.options?.applicationServerKey
  if (!key) return
  event.waitUntil((async () => {
    await self.registration.pushManager.subscribe({ userVisibleOnly: true, applicationServerKey: key })
    for (const c of await self.clients.matchAll({ type: 'window', includeUncontrolled: true })) c.postMessage({ type: 'mimir-push-changed' })
  })().catch(() => {}))
})
