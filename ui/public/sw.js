// Mimir's service worker: Web Push for approvals, and nothing else.
//
// It keeps no copy of the app or of anything you see in it (no fetch handler, no caches): the app always comes from
// the server, and nothing private is left on the device. A push carries no data: Mimir only says "something waits for
// your OK", so the notification is the same generic line every time, and the details stay behind your sign-in.
// Tapping it opens (or focuses) the app at Needs you (#inbox).

const INBOX = '/#inbox'

self.addEventListener('install', () => self.skipWaiting())
self.addEventListener('activate', event => event.waitUntil(self.clients.claim()))

self.addEventListener('push', event => {
  // Every push must show a notification (userVisibleOnly), and the payload, if any, is ignored on purpose.
  event.waitUntil(self.registration.showNotification('Mimir', {
    body: 'Something is waiting for your approval.',
    tag: 'mimir-approval',
    renotify: true,
    icon: '/icon-192.png',
    data: { url: INBOX },
  }))
})

self.addEventListener('notificationclick', event => {
  event.notification.close()
  event.waitUntil((async () => {
    const all = await self.clients.matchAll({ type: 'window', includeUncontrolled: true })
    const here = all.filter(c => new URL(c.url).origin === self.location.origin)
    // An open window: bring it forward and let the app go to Needs you itself (no reload, nothing lost).
    const win = here.find(c => c.focused) ?? here.find(c => c.visibilityState === 'visible') ?? here[0]
    if (win) {
      try { await win.focus() } catch { /* not allowed (no user activation): the message still moves it */ }
      win.postMessage({ type: 'mimir-open', hash: '#inbox' })
      return
    }
    await self.clients.openWindow(INBOX)
  })())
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
