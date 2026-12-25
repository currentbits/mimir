// Settings → Browser notifications (the web app only): this phone or computer tells you what you chose (approvals,
// failures, finished work), and how to install Mimir as an app. Mimir encrypts each push for this device, so the
// browser's push service can't read it; without "Show details" it's one generic line per kind, with it the bot and
// the first words (and Allow / Deny on small asks, where the browser shows buttons). The service worker
// (public/sw.js) shows it and opens the app. Asking the browser for permission happens only when you turn it on.
import { useCallback, useEffect, useState } from 'react'
import { inDesktop, invoke } from '../api'
import { Group, Icon, Row, Switch } from '../ui'

type Prefs = { approvals: boolean; failures: boolean; finished: boolean; details: boolean }
type Status = { public_key: string; subscribed: boolean; keys: boolean; device: string | null } & Prefs
type Install = Event & { prompt: () => Promise<void>; userChoice: Promise<{ outcome: 'accepted' | 'dismissed' }> }

/** You turned it on in this browser: keep the server in step when the browser changes its address. */
const OPT_IN = 'mimir.push'
const optedIn = () => { try { return localStorage.getItem(OPT_IN) === '1' } catch { return false } }
/** Which device Mimir knows this browser as (an id, not its address): when the browser replaces its subscription, the
 *  new one takes over that device's choices. */
const DEVICE = 'mimir.push.device'
const lastDevice = () => { try { return localStorage.getItem(DEVICE) ?? '' } catch { return '' } }
const setDevice = (id: string | null | undefined) => { try { if (id) localStorage.setItem(DEVICE, id); else localStorage.removeItem(DEVICE) } catch { /* private mode */ } }
const setOptedIn = (on: boolean) => {
  try { if (on) localStorage.setItem(OPT_IN, '1'); else { localStorage.removeItem(OPT_IN); setDevice(null) } } catch { /* private mode */ }
}

const ua = navigator.userAgent
const ios = /iPhone|iPad|iPod/.test(ua) || (/Macintosh/.test(ua) && navigator.maxTouchPoints > 1)
const android = /Android/.test(ua)
const standalone = () => matchMedia('(display-mode: standalone)').matches || (navigator as { standalone?: boolean }).standalone === true

type Support = 'ok' | 'insecure' | 'install-first' | 'unsupported'
function support(): Support {
  if (!window.isSecureContext) return 'insecure'
  const push = 'serviceWorker' in navigator && 'PushManager' in window && 'Notification' in window
  // Safari on iPhone and iPad has push only for an app added to the Home Screen (iOS 16.4 and later).
  if (ios && !standalone()) return 'install-first'
  return push ? 'ok' : 'unsupported'
}

const keyBytes = (b64url: string) => Uint8Array.from(atob(b64url.replace(/-/g, '+').replace(/_/g, '/')), c => c.charCodeAt(0))
function sameKey(sub: PushSubscription, key: Uint8Array) {
  const k = sub.options.applicationServerKey
  if (!k) return false
  const a = new Uint8Array(k)
  return a.length === key.length && a.every((x, i) => x === key[i])
}

/** What the server needs to encrypt for this browser (the subscription's own keys, made by the browser). */
const keysOf = (sub: PushSubscription) => { const k = sub.toJSON().keys; return k?.p256dh && k.auth ? { p256dh: k.p256dh, auth: k.auth } : undefined }
/** Tell Mimir about this browser's subscription, as the one it replaces if the browser changed it. */
const subscribeHere = async (sub: PushSubscription) =>
  setDevice(await invoke<string>('web_push_subscribe', { endpoint: sub.endpoint, keys: keysOf(sub), replaces: lastDevice() }))

const registration = () => ('serviceWorker' in navigator ? navigator.serviceWorker.getRegistration('/') : Promise.resolve(undefined))
const currentSub = async () => (await registration())?.pushManager.getSubscription() ?? null
const status = (endpoint = '') => invoke<Status>('web_push_status', { endpoint })
const say = (e: unknown) => (e instanceof Error ? e.message : String(e))

// ---- before Settings opens: the install offer, and taps on a notification ----

let installOffer: Install | null = null
const offerChanged = new EventTarget()
if (!inDesktop) {
  window.addEventListener('beforeinstallprompt', e => { e.preventDefault(); installOffer = e as Install; offerChanged.dispatchEvent(new Event('change')) })
  window.addEventListener('appinstalled', () => { installOffer = null; offerChanged.dispatchEvent(new Event('change')) })
  const sw = 'serviceWorker' in navigator ? navigator.serviceWorker : null
  sw?.addEventListener('message', e => {
    const m = e.data as { type?: string; hash?: string } | null
    if (m?.type === 'mimir-open' && m.hash) {
      // The app clears the hash once it follows a link, so this always reads as a change.
      if (location.hash === m.hash) history.replaceState(history.state, '', location.pathname + location.search)
      location.hash = m.hash
    } else if (m?.type === 'mimir-push-changed') void syncWebPush().catch(() => {})
  })
  sw?.startMessages()
}

/**
 * Keep this browser's subscription and the server's in step, without asking for anything: the browser replaced the
 * address, the server forgot it, its key changed, or you blocked notifications since. Settings runs it when it opens;
 * the app may run it once after signing in, too. Does nothing unless you turned notifications on in this browser.
 */
export async function syncWebPush(): Promise<void> {
  if (inDesktop || support() !== 'ok' || !optedIn()) return
  const reg = await registration()
  let sub = (await reg?.pushManager.getSubscription()) ?? null
  if (Notification.permission !== 'granted') {
    // Blocked since: nothing can arrive, so stop the server sending and forget the opt-in.
    if (sub) { await invoke('web_push_unsubscribe', { endpoint: sub.endpoint }).catch(() => {}); await sub.unsubscribe().catch(() => {}) }
    if (Notification.permission === 'denied') setOptedIn(false)
    return
  }
  if (!reg) return
  const st = await status(sub?.endpoint)
  const key = keyBytes(st.public_key)
  if (sub && !sameKey(sub, key)) {
    await invoke('web_push_unsubscribe', { endpoint: sub.endpoint }).catch(() => {})
    await sub.unsubscribe()
    sub = null
  }
  // Known, and with its keys (a device from before sends them now, and keeps its approvals-only choice until you
  // change it).
  if (sub && st.subscribed && (st.keys || !keysOf(sub))) return setDevice(st.device)
  sub ??= await reg.pushManager.subscribe({ userVisibleOnly: true, applicationServerKey: key })
  await subscribeHere(sub)
}

/**
 * Signing out of the web app: stop pushes to this browser (call it while the token still works), and remove the
 * service worker so nothing of Mimir's stays on the device. Never throws, and gives up after a few seconds.
 */
export async function webPushSignOut(): Promise<void> {
  if (inDesktop) return
  setOptedIn(false)
  const work = (async () => {
    const reg = await registration()
    const sub = await reg?.pushManager.getSubscription()
    if (sub) {
      await invoke('web_push_unsubscribe', { endpoint: sub.endpoint }).catch(() => {})
      await sub.unsubscribe().catch(() => {})
    }
    await reg?.unregister()
  })().catch(() => {})
  await Promise.race([work, new Promise(r => setTimeout(r, 3000))])
}

// ---- the settings group ----

type State = { permission: NotificationPermission; endpoint: string | null; serverHas: boolean; key: string | null; keys: boolean; prefs: Prefs }

export function WebPush() {
  const [sup] = useState(support)
  const [st, setSt] = useState<State | null>(null)
  const [busy, setBusy] = useState(false)
  const [msg, setMsg] = useState<string | null>(null)
  const [loadErr, setLoadErr] = useState<string | null>(null)

  const load = useCallback(async () => {
    if (sup !== 'ok') return
    try {
      await syncWebPush().catch(e => setMsg(`Couldn’t reconnect notifications: ${say(e)}`))
      const sub = await currentSub()
      const s = await status(sub?.endpoint)
      setSt({
        permission: Notification.permission, endpoint: sub?.endpoint ?? null, serverHas: s.subscribed, key: s.public_key, keys: s.keys,
        prefs: { approvals: s.approvals, failures: s.failures, finished: s.finished, details: s.details },
      })
      setLoadErr(null)
    } catch (e) {
      setLoadErr(say(e))
    }
  }, [sup])

  useEffect(() => {
    void load()
    if (sup !== 'ok') return
    // You may allow or block notifications in the browser's or the phone's settings while Mimir is open.
    const again = () => { if (document.visibilityState === 'visible') void load() }
    document.addEventListener('visibilitychange', again)
    let perm: PermissionStatus | null = null
    navigator.permissions?.query({ name: 'notifications' as PermissionName }).then(p => { perm = p; p.onchange = () => void load() }, () => {})
    return () => { document.removeEventListener('visibilitychange', again); if (perm) perm.onchange = null }
  }, [load, sup])

  const on = !!st && st.permission === 'granted' && !!st.endpoint && st.serverHas

  const enable = async () => {
    setBusy(true)
    setMsg(null)
    try {
      // First, while this is still your tap: Safari asks only from a click.
      const permission = Notification.permission === 'default' ? await Notification.requestPermission() : Notification.permission
      if (permission !== 'granted') {
        // Blocked: the row itself says how to allow them again.
        if (permission === 'default') setMsg('Notifications weren’t allowed. Turn this on again when you’re ready.')
        return
      }
      const reg = await navigator.serviceWorker.register('/sw.js', { scope: '/', updateViaCache: 'none' })
      await navigator.serviceWorker.ready
      const key = keyBytes(st?.key ?? (await status()).public_key)
      let sub = await reg.pushManager.getSubscription()
      if (sub && !sameKey(sub, key)) { await sub.unsubscribe(); sub = null }
      try {
        sub ??= await reg.pushManager.subscribe({ userVisibleOnly: true, applicationServerKey: key })
      } catch (e) {
        throw new Error(`This browser couldn’t set up push (${say(e)}). Some browsers turn it off: in Brave, allow Google services for push messaging in its privacy settings.`)
      }
      try {
        await subscribeHere(sub)
      } catch (e) {
        // Don't leave a subscription behind that the server doesn't know.
        await sub.unsubscribe().catch(() => {})
        throw new Error(`Mimir couldn’t save this device: ${say(e)}`)
      }
      setOptedIn(true)
      setMsg('On. Send a test to check it reaches you.')
    } catch (e) {
      setMsg(say(e))
    } finally {
      setBusy(false)
      void load()
    }
  }

  const disable = async () => {
    setBusy(true)
    setMsg(null)
    setOptedIn(false)
    try {
      const sub = await currentSub()
      const endpoint = sub?.endpoint ?? st?.endpoint
      let told = true
      if (endpoint) await invoke('web_push_unsubscribe', { endpoint }).catch(() => { told = false })
      await sub?.unsubscribe()
      setMsg(told ? null : 'Off on this device. Mimir couldn’t be told just now; it stops trying once the browser refuses its next ping.')
    } catch (e) {
      setMsg(`Couldn’t turn it off: ${say(e)}`)
    } finally {
      setBusy(false)
      void load()
    }
  }

  const test = async () => {
    if (!st?.endpoint) return
    setBusy(true)
    try {
      await invoke('web_push_test', { endpoint: st.endpoint })
      setMsg('Sent. It should arrive within a few seconds; if not, check this browser is allowed to show notifications in the system settings.')
    } catch (e) {
      setMsg(`Couldn’t send a test: ${say(e)}`)
    } finally {
      setBusy(false)
    }
  }

  /** One of this browser's choices, saved at once. */
  const choose = async (patch: Partial<Prefs>) => {
    if (!st?.endpoint) return
    setBusy(true)
    setMsg(null)
    try {
      await invoke('web_push_prefs', { endpoint: st.endpoint, ...patch })
      setSt({ ...st, prefs: { ...st.prefs, ...patch } })
    } catch (e) {
      setMsg(`Couldn’t save that: ${say(e)}`)
    } finally {
      setBusy(false)
    }
  }

  if (inDesktop) return null

  const note = msg ?? loadErr ?? 'For this browser only: turn it on on each device you want to hear from. Mimir encrypts each notification for this device, so the browser’s push service can’t read it. Nothing is sent in quiet hours, and while you’re using Mimir it waits a minute.'
  const blocked = st?.permission === 'denied'
  const desc = sup === 'insecure' ? 'Needs Mimir to be reached over https:// (or on this computer as localhost).'
    : sup === 'install-first' ? 'On iPhone and iPad, add Mimir to your Home Screen first (see below), open it from there, and turn this on in its Settings. Needs iOS 16.4 or later.'
    : sup === 'unsupported' ? 'This browser can’t receive web notifications. Try Chrome, Edge, Firefox or Safari.'
    : loadErr ? 'Couldn’t check with Mimir. It retries when you come back to this page.'
    : !st ? 'Checking…'
    : blocked ? blockedHelp()
    : on && !st.keys ? 'On for approvals only: this browser didn’t give Mimir what it needs to say more. Turn it off and on again to choose.'
    : on ? 'On for this browser. Choose what it tells you:'
    : st.endpoint && !st.serverHas ? 'Mimir no longer has this device. Turn it on again to reconnect.'
    : 'Off for this browser.'

  return (
    <Group title="Browser notifications" note={note}>
      <Row icon={<Icon name="inbox" size={15} />} title="Notifications in this browser" desc={desc}>
        {on && <button type="button" className="btn btn-sm btn-ghost" disabled={busy} onClick={() => void test()}>Send a test</button>}
        <Switch label="Notifications in this browser" checked={on} disabled={busy || sup !== 'ok' || !st || (blocked && !on)}
          onChange={v => void (v ? enable() : disable())} />
      </Row>
      {on && st.keys && CHOICES.map(([k, title, says]) => (
        <Row key={k} title={title} desc={says}>
          <Switch label={title} checked={st.prefs[k]} disabled={busy} onChange={v => void choose({ [k]: v })} />
        </Row>
      ))}
      <InstallRow />
    </Group>
  )
}

/** What this browser may tell you about, each its own choice. */
const CHOICES: [keyof Prefs, string, string][] = [
  ['approvals', 'Approvals', 'When something waits for your OK.'],
  ['failures', 'Failures', 'When a routine starts failing or gets paused for it, and when Mimir stops a reply that took too long.'],
  ['finished', 'Finished work', 'When a routine has something to tell you, or a reply you asked for took 5 minutes or more.'],
  ['details', 'Show details', 'Which bot and routine or chat, and the first words. Anyone who can see your lock screen can read them. On small requests that are easy to undo, Allow and Deny appear too, on Android and in Chrome, Edge and Firefox (on an iPhone, tapping opens the app), and some phones let anyone holding them tap those without unlocking.'],
]

/** How to allow notifications again once they're blocked: the browser won't ask a second time. */
function blockedHelp() {
  if (ios) return 'Notifications are blocked. Allow them in the iPhone’s Settings → Notifications → Mimir, then come back here.'
  if (android) return standalone()
    ? 'Notifications are blocked. Long-press the Mimir icon → App info → Notifications, allow them, then come back here.'
    : 'Notifications are blocked. Tap the icon left of the address → Permissions → Notifications, allow them, then come back here.'
  return 'Notifications are blocked for this site. Click the icon left of the address, allow Notifications, then come back here.'
}

/** Mimir as an app on the Home Screen or dock: the browser's own install button when it offers one, else the steps. */
function InstallRow() {
  const [offer, setOffer] = useState(installOffer)
  const [installed, setInstalled] = useState(standalone)
  useEffect(() => {
    const changed = () => { setOffer(installOffer); setInstalled(standalone()) }
    offerChanged.addEventListener('change', changed)
    return () => offerChanged.removeEventListener('change', changed)
  }, [])
  const install = async () => {
    if (!offer) return
    await offer.prompt()
    const { outcome } = await offer.userChoice
    installOffer = null
    setOffer(null)
    if (outcome === 'accepted') setInstalled(true)
  }
  if (installed) return <Row icon={<Icon name="home" size={15} />} title="Installed" desc="You’re using Mimir as an app on this device." />
  const steps = !window.isSecureContext ? 'Installing needs Mimir to be reached over https://.'
    : offer ? 'Opens like an app, from your Home Screen, dock or Start menu.'
    : ios ? 'Tap Share (the square with an arrow), then Add to Home Screen. In Chrome, Share is in the address bar. Open Mimir from its icon from then on.'
    : android ? 'Open the browser menu (⋮), then Install app or Add to Home screen.'
    : 'In Chrome or Edge, click the install icon at the end of the address bar. In Safari on a Mac, choose File → Add to Dock.'
  return (
    <Row icon={<Icon name="home" size={15} />} title={ios || android ? 'Add to your Home Screen' : 'Install as an app'} desc={steps}>
      {offer && <button type="button" className="btn btn-sm" onClick={() => void install()}>Install</button>}
    </Row>
  )
}
