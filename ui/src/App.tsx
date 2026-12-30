import { Component, type ReactNode, useEffect, useLayoutEffect, useRef, useState } from 'react'
import { inDesktop, invoke, localInvoke, probe, remoteServer, saveDownload, setWebToken, shortcut, webToken } from './api'
import { moodOf, type Mood } from './face'
import { ahead, setLooks } from './format'
import { ask, AskHost, tell, Avatar, Icon, Page, Segmented, SidePanel } from './ui'
import { CHANNEL, useLoad, LOCAL, HOUSEHOLD, INCOGNITO, Bots, online, presenceOf } from './shared'
import type { Tab, Status, Busy, Bot, Chat, Inbox, ComputerStatus, Pause, GroupInfo } from './types'
import { GroupDialog } from './views/group'
import { LoadingRows } from './foundation'
import { ActivityView } from './views/activity'
import { BotImport, BotPage } from './views/bot'
import { Paused, pausedText, ChatView, Menu, pauseChoices } from './views/chat'
import { ComputerView } from './views/computer'
import { inboxCounts, AnnounceApprovals, ApprovalBar, InboxView, SignInForm } from './views/inbox'
import { LibraryView } from './views/library'
import { MeetingsView } from './views/meetings'
import { MemoryView } from './views/memory'
import { Onboarding } from './views/onboarding'
import { itemKey, itemOf, type ItemRef } from './items'
import { FIND_KINDS, Palette, type FindGroup, type FindKind, type Hit, type PaletteCtx, type PaletteItem } from './palette'
import { RoutinesView } from './views/routines'
import { syncWebPush } from './views/web-push'
import { lookingHere, settleNotifications } from './notify'
import { SETTING_WORDS, SettingsView } from './views/settings'
import { SkillsView } from './views/skills'
import { TasksView } from './views/tasks'
import { TaskChats, type TaskSource } from './work'
import { TodayView } from './views/today'
import { NavIcon, RailResizer, RAIL_DEFAULT } from './shell'
import { useBackStack, useStored } from './navigation'
import './navigation.css'

type View = Tab | 'tasks' | 'today' | 'settings' | 'bot' | 'inbox' | 'computer' | 'meetings' | 'library' | 'more'
/** The chat's own tools, which open beside it. */
type Tool = Exclude<Tab, 'chat'>

/** The main area's width below which the chat's tools open as a page instead of beside the chat: the chat keeps 460 px
 *  (the desktop app's first window, 1180 px wide, has room). */
const PANEL_ROOM = 900

/** The built-in chat: on this computer, or the web chat of a self-hosted server. */
const LOCAL_NAME = inDesktop && !remoteServer() ? 'This computer' : 'Web chat'

/** What's wrong with a bot that isn't working, in words (its account, or a messaging app that won't connect). */
const troubleOf = (s?: Status): string | null =>
  s?.error ?? (s?.channels.filter(c => c.error && !c.connected)
    .map(c => (c.error!.startsWith(CHANNEL[c.kind].name) ? c.error! : `${CHANNEL[c.kind].name}: ${c.error}`)).join(' · ') || null)

/** A bot at work, as its face: the step a reply is on, else what kind of work it is. */
const busyMood = (w: Busy): Mood => w.step ? moodOf(w.step, '') : w.trigger === 'tidy' || w.trigger === 'import' || w.trigger === 'know_me' ? 'remembering' : w.trigger === 'teach' ? 'writing' : 'thinking'

const BUSY_KIND: Record<string, string> = { project: 'Helping with a project', routine: 'Running a routine', delegated: 'On a task for another bot', reported: 'Reporting back on a task', tidy: 'Tidying memory', check: 'Checking a preference', import: 'Importing memories', know_me: 'Getting to know you', teach: 'Writing a skill', catch_up: 'Naming the chat' }

const busyLabel = (w: Busy) => w.step ? `${w.step}…` : BUSY_KIND[w.trigger] ?? 'Replying…'

/** Browser on a self-hosted server: ask for the admin token first. */
export default function Root() {
  const [authed, setAuthed] = useState(inDesktop || !!webToken())
  useEffect(() => {
    const out = () => { if (!inDesktop) { setWebToken(null); setAuthed(false) } }
    window.addEventListener('mimir-unauthorized', out)
    return () => window.removeEventListener('mimir-unauthorized', out)
  }, [])
  return authed ? <App /> : <SignIn onDone={() => setAuthed(true)} />
}

function SignIn({ onDone }: { onDone: () => void }) {
  const [token, setToken] = useState('')
  const [err, setErr] = useState<string | null>(null)
  return (
    <div className="center-screen">
      <form className="signin" onSubmit={e => {
        e.preventDefault()
        probe('', token.trim()).then(() => { setWebToken(token.trim()); onDone() }, e => setErr(String(e)))
      }}>
        <img className="mark" src="/logo.png" alt="" />
        <h1>Sign in to your bots</h1>
        <p>Run <code>mimir admin-token</code> on your server to see the token.</p>
        <input className="input" type="password" aria-label="Admin token" placeholder="Admin token" value={token} onChange={e => setToken(e.target.value)} autoFocus autoComplete="current-password" />
        <button className="btn btn-primary btn-lg" style={{ justifyContent: 'center' }} disabled={!token.trim()}>Sign in</button>
        {err && <p className="error">{err}</p>}
      </form>
    </div>
  )
}

// One UI bug costs a click, not a dead window.
class Crashed extends Component<{ children: ReactNode }, { err: string | null }> {
  state = { err: null as string | null }
  static getDerivedStateFromError(e: unknown) { return { err: String(e) } }
  render() {
    if (!this.state.err) return this.props.children
    return <div className="empty"><p>Something went wrong on this screen.</p><p className="mono">{this.state.err}</p><button type="button" className="btn btn-primary" onClick={() => location.reload()}>Reload</button></div>
  }
}

function App() {
  const [onboarded, setOnboarded] = useState<boolean | null>(null)
  useEffect(() => { invoke<{ onboarded: boolean }>('info').then(i => setOnboarded(i.onboarded), () => setOnboarded(true)) }, [])
  if (onboarded === null) return null
  return <><AskHost />{onboarded ? <Crashed><Main /></Crashed> : <Onboarding onDone={() => setOnboarded(true)} />}</>
}

const TABS: { id: Tab; label: string; icon: string; hint: string }[] = [
  { id: 'chat', label: 'Chat', icon: 'chat', hint: `Chat  ${shortcut('1')}` }, { id: 'memory', label: 'Memory', icon: 'memory', hint: `Memory  ${shortcut('2')}` },
  { id: 'skills', label: 'Skills', icon: 'bolt', hint: `Skills  ${shortcut('3')}` },
  { id: 'routines', label: 'Routines', icon: 'clock', hint: `Routines  ${shortcut('4')}` }, { id: 'activity', label: 'Activity', icon: 'activity', hint: `Activity  ${shortcut('5')}` },
]

/** A link into the app: #today, #inbox, #tasks, #library, #projects, #following (in Tasks), #approval-<id> and #run-<id> (that
 *  card in the inbox), #computer, #signin (the sign-in form), #bot-<id> (that bot's chat), #chat-<id> (a chat). */
type Link = { view: View; focus?: string } | { signin: true } | { bot: number } | { chat: number } | null
const linkOf = (h: string): Link => {
  if (h === '#computer') return { view: 'computer' }
  if (h === '#today') return { view: 'today' }
  if (h === '#inbox') return { view: 'inbox' }
  if (h === '#tasks') return { view: 'tasks' }
  if (h === '#library') return { view: 'library' }
  if (h === '#projects') return { view: 'tasks', focus: 'projects' }
  if (h === '#following') return { view: 'tasks', focus: 'following' }
  const card = /^#(approval|run)-(\d+)$/.exec(h)
  if (card) return { view: 'inbox', focus: `${card[1]}-${card[2]}` }
  if (h === '#signin') return { signin: true }
  const bot = /^#bot-(\d+)$/.exec(h)
  const chat = /^#chat-(-?\d+)$/.exec(h)
  return bot ? { bot: Number(bot[1]) } : chat ? { chat: Number(chat[1]) } : null
}

/** Where you are, for Back: what's open, which chat, who you talk to there, and the tool open beside it. */
type Jump = { tab: Tab; ref: number; n: number; ts?: number }
type TrackerList = { filter: 'all' | 'changes'; visit: number }
type Spot = {
  trackerList?: TrackerList
  view: View; base: 'chat' | 'today'; chatId: number; chatBot: number | null; viaBot: boolean; botId: number
  focus?: string; phoneList: boolean; pageChatId?: number; panel: Tool | null; jump: Jump | null
}
const spotKey = (s: Spot) => JSON.stringify([
  s.view, s.base, s.chatId, s.viaBot ? s.chatBot : null, s.viaBot, s.view === 'bot' ? s.botId : 0,
  s.view === 'library' ? s.trackerList?.filter : null,
  s.view === 'inbox' || s.view === 'tasks' || s.view === 'meetings' || s.view === 'library' ? s.focus ?? '' : '', s.phoneList, s.pageChatId, s.panel, s.jump?.ref,
])

type Pins = { bots: number[]; chats: number[] }

function Main() {
  const bots = useLoad(() => invoke<Bot[]>('bots'), [])
  const statuses = useLoad(() => invoke<Status[]>('statuses'), [], 2000)
  // What each bot's chat on this computer is about (written by the routine model after a reply).
  const titles = useLoad(() => invoke<{ bot_id: number; title: string }[]>('chat_titles'), [], 10000)
  // A bot another bot just made shows up in the statuses first: then the list reloads.
  useEffect(() => {
    if (bots.data && statuses.data?.some(s => !bots.data!.some(b => b.id === s.bot_id))) bots.reload()
  }, [statuses.data, bots.data]) // eslint-disable-line react-hooks/exhaustive-deps
  // What each bot is working on right now (a reply, a routine, a task from another bot, a memory tidy-up).
  const busy = useLoad(() => invoke<Busy[]>('busy'), [], 1500)
  const chats = useLoad(() => invoke<Chat[]>('chats'), [], 15000) // someone new writing to a bot adds a chat
  // Group chats' bots (a group is a chat of its own, in the list above).
  const groups = useLoad(() => invoke<GroupInfo[]>('groups'), [], 15000)
  const groupOf = (id: number) => groups.data?.find(g => g.chat_id === id)
  const membersOf = (id: number) => groupOf(id)?.members
  // Making a group chat (no chatId) or changing one.
  const [groupEdit, setGroupEdit] = useState<{ chatId?: number } | null>(null)
  // Approvals waiting come with the inbox. Each poll says whether you're looking at Mimir (phone pushes wait then).
  const inbox = useLoad(() => invoke<Inbox>('inbox', { here: lookingHere() }), [], 2000)
  const approvals = inbox.data?.approvals ?? []
  // The icon's badge (what waits for you, as a phone notification counts it), and notifications for asks answered
  // since.
  useEffect(() => {
    if (!inbox.data) return
    const asks = inbox.data.approvals.filter(a => a.chat_id !== INCOGNITO)
    settleNotifications(asks.map(a => a.id), asks.length + inbox.data.failed.length)
  }, [inbox.data])
  // Bots that aren't working (an account or a messaging app that won't connect) need you too.
  const troubled = (statuses.data ?? []).flatMap(s => { const t = troubleOf(s); return t ? [{ id: s.bot_id, text: t }] : [] })
  // Keep the badges in sync with Inbox. Suggestions can wait without a warning badge.
  const { decide: decisions, problems: failures, later } = inboxCounts(inbox.data, troubled.length)
  const needs = decisions + failures + later
  const [chatId, setChatId] = useState<number>(LOCAL)
  const [botId, setBotId] = useState<number>(1) // for the bot page; 0 = new bot
  const [incognito, setIncognito] = useState(false)
  const [chatBot, setChatBot] = useState<number | null>(null)
  const [viaBot, setViaBot] = useState(false)
  // Incognito ends when you go to another chat.
  useEffect(() => setIncognito(false), [chatId])
  // A link to the live computer (a bot asking you to take over) opens it: #computer. "Edit in Mimir" on a chat app's
  // card opens the inbox, where the card is: #approval-<id> (a webhook out's link: #inbox). A sign-in card's opens the
  // sign-in form: #signin. A task a bot did in its own chat for another bot links to that bot's chat: #bot-<id>.
  // Anything else opens on Today.
  const [view, setView] = useState<View>(() => { const l = linkOf(location.hash); return l && 'view' in l ? l.view : l && 'bot' in l ? 'chat' : 'today' })
  // A task, project list, Following (or its finished goals), meeting, Library item (itemKey), or the inbox card to show ('approval-<id>', 'run-<id>').
  const [focus, setFocus] = useState<string | undefined>(() => { const l = linkOf(location.hash); return l && 'view' in l ? l.focus : undefined })
  // A palette shortcut starts a fresh list even inside Library. Keep that list while opening
  // rows and restore the chosen filter when navigating Back between shortcuts.
  const [trackerList, setTrackerList] = useState<TrackerList>()
  const libraryVisit = useRef(0)
  // Each explicit "open the inbox" starts it afresh, even on the same card.
  const [inboxN, setInboxN] = useState(0)
  // A run or routine to show when a section opens (from Today or the inbox), once.
  const [jump, setJump] = useState<Jump | null>(null)
  // Opening a different chat’s run or routine must leave the current conversation and its draft intact.
  const [pageChatId, setPageChatId] = useState<number>()
  // The chat's tool open beside it (Memory, Skills…); it stays with the chat as you switch bot or chat.
  const [panel, setPanel] = useState<Tool | null>(null)
  // The page under the others: Today or the chat. A page closes back to it.
  const [base, setBase] = useState<'today' | 'chat'>(() => view === 'chat' ? 'chat' : 'today')
  const surface = view === 'today' || view === 'chat' ? view : base
  const [signIn, setSignIn] = useState(false)
  // On a phone the sidebar is a full screen of its own, opened from the tab bar's Chats.
  const [phoneList, setPhoneList] = useState(false)
  // A bot's right-click menu, a chat's, or pause choices (for one bot, or all of them: id null).
  const [menu, setMenu] = useState<{ x: number; y: number; id: number | null; pick?: boolean; chat?: number } | null>(null)

  const go = (v: View, pageId?: number) => {
    setPhoneList(false)
    setView(v)
    setTrackerList(undefined)
    setFocus(undefined)
    setJump(null)
    setPageChatId(pageId)
    if (v === 'today' || v === 'chat') setBase(v)
  }
  const openTasks = (target?: number | 'projects' | 'following' | 'finished') => { go('tasks'); setFocus(target?.toString()) }
  const openTracker = (id?: number, filter: TrackerList['filter'] = 'all') => {
    // Reopening the same search result must keep any unsaved note in its editor.
    if (id && view === 'library' && focus === `tracker:${id}`) return
    go('library')
    setTrackerList({ filter, visit: ++libraryVisit.current })
    if (id) setFocus(`tracker:${id}`)
  }
  // An item, or only a chat's things (`chat:<id>`, from its Memory page).
  const openLibrary = (item?: ItemRef, chat?: number) => { go('library'); setFocus(item ? itemKey(item) : chat !== undefined ? `chat:${chat}` : undefined) }
  // Following and Finished are in Tasks: older links and buttons that ask the inbox for them land there.
  const openInbox = (f?: string) => {
    if (f === 'following' || f === 'finished') return openTasks(f)
    go('inbox'); setFocus(f); setInboxN(n => n + 1)
  }

  const taskSource = (source: TaskSource) => {
    const chat = source.chat_id ?? LOCAL
    switch (source.kind) {
      case 'project': go('tasks'); setFocus('project-' + source.key.split(':')[0]); break
      case 'message': {
        const [id, ts] = source.key.split(':').map(Number)
        if (chat === LOCAL && source.bot_id) talkTo(source.bot_id)
        else openChat(chat, 'chat')
        if (id && ts) setJump({ tab: 'chat', ref: id, ts, n: Date.now() })
        break
      }
      case 'meeting':
        if (!inDesktop || remoteServer()) return void tell('Open this meeting on the computer that recorded it.')
        go('meetings')
        setFocus(source.key.split(':')[0])
        break
      case 'email': openInbox('mail-' + source.key); break
      case 'memory': openChat(chat, 'memory'); break
      case 'routine': openChat(chat, 'routines', Number(source.key)); break
      case 'goal': openTasks('following'); break
    }
  }

  // Back: the browser's, a phone's back gesture, a mouse's back button, ⌘[, or the sidebar's arrow.
  const spot: Spot = { view, trackerList, base, chatId, chatBot, viaBot, botId, focus, phoneList, pageChatId, panel, jump }
  const nav = useBackStack(spot, spotKey, s => {
    setView(s.view)
    setTrackerList(s.trackerList)
    setBase(s.base)
    setChatId(s.chatId)
    setChatBot(s.chatBot)
    setViaBot(s.viaBot)
    setBotId(s.botId)
    setFocus(s.focus)
    setPhoneList(s.phoneList)
    setPageChatId(s.pageChatId)
    setPanel(s.panel)
    if (s.view === 'inbox') setInboxN(n => n + 1)
    setJump(s.jump)
    setMenu(null)
  // A new bot's page becoming that bot's, and moving between the side panel's tabs, refine where you are: one Back
  // closes the panel.
  }, (prev, next) => (prev.view === 'bot' && next.view === 'bot' && prev.botId === 0)
    || (!!prev.panel && !!next.panel && spotKey({ ...prev, panel: next.panel }) === spotKey(next)))
  // A page closes back to the one it opened from: as Back when that's the step before, so Back doesn't reopen it.
  const closePage = () => {
    const p = nav.previous()
    if (p && spotKey(p) === spotKey({ ...spot, view: base, phoneList: false, pageChatId: undefined, jump: null })) nav.back()
    else go(base)
  }
  // A phone's back button on a page the tab bar doesn't have (from More, a bot's page): where you came from.
  const pageBack = () => nav.canBack ? nav.back() : go(base)
  const closePanel = () => {
    const p = nav.previous()
    if (p && spotKey(p) === spotKey({ ...spot, panel: null })) nav.back()
    else setPanel(null)
  }
  // Whether the main area has room for the chat and a tool beside it (not on a phone, nor in a narrow window).
  const mainRef = useRef<HTMLElement>(null)
  const [narrow, setNarrow] = useState(false)
  useLayoutEffect(() => {
    const el = mainRef.current
    if (!el) return
    const measure = () => setNarrow(el.clientWidth < PANEL_ROOM)
    measure()
    const ro = new ResizeObserver(measure)
    ro.observe(el)
    return () => ro.disconnect()
  }, [])

  useEffect(() => {
    const follow = () => {
      const l = linkOf(location.hash)
      if (!l) return
      if ('signin' in l) setSignIn(true)
      else if ('bot' in l) { setChatBot(l.bot); setChatId(LOCAL); setIncognito(false); setViaBot(true); go('chat') }
      else if ('chat' in l) openChat(l.chat, 'chat')
      else if (l.view === 'inbox') openInbox(l.focus)
      else if (l.view === 'tasks') openTasks(l.focus === 'projects' || l.focus === 'following' ? l.focus : undefined)
      else go(l.view)
      nav.mark(location.pathname + location.search)
    }
    const showTask = (event: Event) => openTasks((event as CustomEvent<number>).detail)
    follow()
    window.addEventListener('mimir-open-task', showTask)
    window.addEventListener('hashchange', follow)
    return () => {
      window.removeEventListener('hashchange', follow)
      window.removeEventListener('mimir-open-task', showTask)
    }
  }, []) // eslint-disable-line react-hooks/exhaustive-deps
  // Tell the server where its web app is reached, for links in messages (only a server keeps it).
  useEffect(() => {
    if (!inDesktop) void syncWebPush().catch(() => {})
    const at = inDesktop ? remoteServer()?.url : location.origin
    if (at && (!inDesktop || remoteServer())) invoke('public_url', { url: at }).catch(() => {})
  }, [])

  // The sidebar: its width and whether it's folded to icons (kept on this device), and what you pinned to its top.
  const [railWidth, setRailWidth] = useStored('mimir.rail.width', RAIL_DEFAULT)
  const [collapsed, setCollapsed] = useStored('mimir.rail.collapsed', false)
  const [pins, setPins] = useStored<Pins>('mimir.pins', { bots: [], chats: [] })
  const pin = (kind: keyof Pins, id: number) => setPins(p => ({ ...p, [kind]: p[kind].includes(id) ? p[kind].filter(x => x !== id) : [...p[kind], id] }))
  // The bots and chats you went to last come first when you jump (⌘K).
  const [recent, setRecent] = useStored<string[]>('mimir.recent', [])
  const touch = (key: string) => setRecent(r => [key, ...r.filter(x => x !== key)].slice(0, 12))

  // The sidebar's selection is one highlight that glides to the chosen bot or chat.
  const railRef = useRef<HTMLDivElement>(null)
  const railOn = useRef<HTMLElement | null>(null)
  useLayoutEffect(() => {
    const el = railRef.current
    if (!el) return
    // Bots and chats only: the places above them have their own highlight.
    const on = el.querySelector<HTMLElement>(':scope > .rail-item.on')
    el.classList.toggle('has-glide', !!on)
    if (!on) return
    // Glide only when the selection changes; when the list itself shifts (bots loading), jump.
    const jump = railOn.current === null || railOn.current === on
    railOn.current = on
    if (jump) el.classList.add('measuring')
    el.style.setProperty('--gy', `${on.offsetTop}px`)
    el.style.setProperty('--gh', `${on.offsetHeight}px`)
    if (jump) requestAnimationFrame(() => el.classList.remove('measuring'))
  })

  const botList = bots.data ?? []
  setLooks(botList) // every avatar of a bot shows the creature you chose for it
  const botOf = (id: number) => botList.find(b => b.id === id) ?? { id, name: `Bot ${id}` }
  const statusOf = (id: number) => statuses.data?.find(s => s.bot_id === id)
  const all = chats.data ?? []
  // The built-in chat first, then the household, then the paired chats.
  const list = (all.some(c => c.chat_id === LOCAL) ? all : [{ chat_id: LOCAL, title: LOCAL_NAME, memories: 0, channel: 'local' }, ...all])
    .toSorted((a, b) => Number(b.chat_id === LOCAL) - Number(a.chat_id === LOCAL) || Number(b.chat_id === HOUSEHOLD) - Number(a.chat_id === HOUSEHOLD))
  const chat = list.find(c => c.chat_id === chatId) ?? list[0]
  // The household is memories only: nobody chats there.
  const household = chat.channel === 'household'
  const computer = useLoad(() => invoke<ComputerStatus>('computer'), [], 20000)
  // A meeting being transcribed (this computer), for the sidebar's dot.
  const meetingNow = useLoad(() => inDesktop ? localInvoke<{ recording: boolean }>('meeting', { action: 'status' }) : Promise.resolve({ recording: false }), [], 3000)
  const recording = !!meetingNow.data?.recording
  const openBot = (id: number) => { setBotId(id); go('bot'); setMenu(null) }
  // From elsewhere (Today, the inbox): the chat as a whole, not the bot view you had open before; `ref` is the run
  // (Activity) or routine (Routines) to show there.
  const openChat = (id: number, v: Tab, ref?: number) => {
    if (v === 'chat') {
      setChatId(id)
      setViaBot(false)
      setIncognito(false)
      go(v)
      return
    }
    go(v, id)
    if (ref !== undefined && (v === 'activity' || v === 'routines')) setJump({ tab: v, ref, n: Date.now() })
  }
  // Clicking a bot opens a chat with it (on this computer); its settings are a right-click (or the gear by the
  // composer's bot picker) away.
  const talkTo = (id: number) => { setChatBot(id); setChatId(LOCAL); setIncognito(false); setViaBot(true); go('chat'); setMenu(null); touch(`b${id}`) }
  // The chat stays as it was under whatever opens over it.
  const botChat = viaBot && chat.chat_id === LOCAL
  // A bot file being read before it's added (from a file, or a bot's own for Duplicate).
  const [importing, setImporting] = useState<{ text: string; duplicateOf?: number } | null>(null)
  const pauses = useLoad(() => invoke<Pause[]>('pause'), [], 5000)
  const allPause = pauses.data?.find(p => p.bot_id === null)
  const ownPause = (id: number) => pauses.data?.find(p => p.bot_id === id)
  const pausedOf = (id: number) => {
    const u = [allPause, ownPause(id)].flatMap(p => p ? [p.until] : [])
    return u.length ? (u.includes(0) ? 0 : Math.max(...u)) : undefined
  }
  const setPause = (botId: number | null, on: boolean, until = 0) => { setMenu(null); invoke('pause', { botId, on, until }).then(pauses.reload, e => tell(String(e))) }
  const pageOpen = view !== 'today' && view !== 'chat'
  const phoneTab = phoneList || view === 'chat' ? 'chats' : view === 'today' ? 'today' : view === 'tasks' ? 'tasks' : view === 'inbox' ? 'inbox' : 'more'
  // A bot pointing at a setting ("Settings → Email") opens Settings searched for it.
  const [find, setFind] = useState('')
  useEffect(() => { if (view !== 'settings') setFind('') }, [view])
  const openSettings = (q: string) => { setFind(q); go('settings') }

  // ⌘F: on the Settings page it searches settings; in a chat, the chat; anywhere else, memory.
  const findIt = () => {
    // What's in front: a page (Settings' own search box), the side panel's search when you're in it, or the chat's (it
    // opens from its button) when the chat shows; anything else, Memory's.
    const page = !!document.querySelector('.place')
    const inPanel = document.activeElement?.closest('.side-panel')?.querySelector<HTMLInputElement>('.search input')
    const box = inPanel ?? document.querySelector<HTMLInputElement>(page ? '.place .settings-search input' : '.chat-host:not([inert]) .chat-search input')
    if (box) { box.focus(); box.select(); return }
    const open = !page && document.querySelector<HTMLButtonElement>('.chat-host:not([inert]) .chat-search-toggle')
    if (open) { open.click(); return }
    go('memory')
    setTimeout(() => document.querySelector<HTMLInputElement>('.place .search input')?.focus(), 50)
  }
  // ⌘K: search anything of yours, or do something.
  const [palette, setPalette] = useState(false)
  // The macOS menu bar and the tray send their commands here (same actions as the shortcuts below).
  const command = useRef<(id: string) => void>(() => {})
  useLayoutEffect(() => { command.current = id => {
    if (id === 'new_bot') openBot(0)
    else if (id === 'search') findIt()
    else if (id === 'inbox') openInbox()
    else if (id === 'tasks') openTasks()
    else if (['today', 'settings', 'chat', 'memory', 'skills', 'routines', 'activity', 'meetings', 'computer'].includes(id)) go(id as View)
  } })
  useEffect(() => {
    if (!inDesktop) return
    let off: (() => void) | undefined
    import('@tauri-apps/api/event').then(({ listen }) => listen<string>('menu', e => command.current(e.payload))).then(u => { off = u }, () => {})
    return () => off?.()
  }, [])
  // ⌘ on macOS, Ctrl elsewhere: 1–5 sections, 6 Today, 0 inbox, comma Settings, N new bot, F search (this chat, or
  // memory), K jump, \ fold the sidebar, [ back.
  const onKey = useRef<(e: KeyboardEvent) => void>(() => {})
  useLayoutEffect(() => { onKey.current = e => {
    if (e.defaultPrevented || document.querySelector('.ask-backdrop, .confirm-box')) return
    if (!(e.metaKey || e.ctrlKey) || e.altKey || e.shiftKey) return
    const tab = TABS[Number(e.key) - 1]
    if (tab) go(tab.id)
    else if (e.key === '6') go('today')
    else if (e.key === ',') go('settings')
    else if (e.key === '0') openInbox()
    else if (e.key === 'n') openBot(0)
    else if (e.key === 'f') findIt()
    else if (e.key === 'k') setPalette(o => !o)
    else if (e.key === '\\') setCollapsed(c => !c)
    else if (e.key === '[' && nav.canBack) nav.back()
    else return
    e.preventDefault()
  } })
  useEffect(() => {
    const k = (e: KeyboardEvent) => onKey.current(e)
    window.addEventListener('keydown', k)
    return () => window.removeEventListener('keydown', k)
  }, [])
  const chatName = (c: Chat) => c.chat_id === LOCAL ? LOCAL_NAME : c.title || `Chat ${c.chat_id}`
  const ch = CHANNEL[chat.chat_id === LOCAL ? 'local' : chat.channel] ?? CHANNEL.local

  const current = chatBot ?? botList[0]?.id ?? 1
  // A bot's row is lit while you chat with it, or while its page is open.
  const botOn = (id: number) => view === 'bot' ? botId === id : surface === 'chat' && botChat && current === id
  // A row's menu: right-click, the menu key or Shift+F10 (from the keyboard there's no pointer: it opens by the row).
  const rowMenu = (open: (at: { x: number; y: number }) => void) => ({
    onContextMenu: (e: React.MouseEvent<HTMLElement>) => {
      e.preventDefault()
      const r = e.currentTarget.getBoundingClientRect()
      open(e.clientX || e.clientY ? { x: e.clientX, y: e.clientY } : { x: r.left + 24, y: r.bottom })
    },
    onKeyDown: (e: React.KeyboardEvent<HTMLElement>) => {
      // Not every browser turns these into a contextmenu event.
      if (e.key === 'ContextMenu' || (e.shiftKey && e.key === 'F10')) {
        e.preventDefault()
        const r = e.currentTarget.getBoundingClientRect()
        open({ x: r.left + 24, y: r.bottom })
      }
    },
  })
  const botRow = (b: Bot) => {
    const st = statusOf(b.id)
    const on = online(st)
    const p = presenceOf(st)
    // Waiting on you beats working: the reply (or routine) can't go on until you answer.
    const asks = approvals.some(a => a.bot_id === b.id)
    const w: Busy | undefined = asks ? { bot_id: b.id, chat_id: 0, trigger: 'ask', step: 'Waiting for your OK' } : busy.data?.find(x => x.bot_id === b.id)
    const title = titles.data?.find(t => t.bot_id === b.id)?.title
    return (
      <button key={`b${b.id}`} type="button" className={'rail-item rail-bot' + (botOn(b.id) ? ' on' : '')}
        onClick={() => talkTo(b.id)} title={`Chat with ${b.name} · right-click for settings`}
        {...rowMenu(at => setMenu({ ...at, id: b.id }))}>
        <Avatar id={b.id} name={b.name} size={30} presence={p} mood={w ? busyMood(w) : undefined} />
        <span className="ri-text"><span className="ri-name">{b.name}</span>
          <span className={'ri-sub' + (w ? ' busy' : '')}>{w ? busyLabel(w)
            : pausedOf(b.id) !== undefined ? pausedText(pausedOf(b.id)!)
            : title && p !== 'err' && p !== 'wait' ? title
            : on.length ? on.map(c => CHANNEL[c.kind].name).join(' · ') : p === 'err' ? 'Needs attention' : p === 'wait' ? 'Connecting…' : `${LOCAL_NAME} only`}</span></span>
      </button>
    )
  }
  const openChatHere = (id: number) => { setChatId(id); setViaBot(false); go('chat'); touch(`c${id}`) }
  const chatRow = (c: Chat) => {
    const cc = CHANNEL[c.chat_id === LOCAL ? 'local' : c.channel] ?? CHANNEL.local
    return (
      <button key={`c${c.chat_id}`} type="button" className={'rail-item rail-chat' + (surface === 'chat' && !botChat && view !== 'bot' && c.chat_id === chat.chat_id ? ' on' : '')}
        onClick={() => openChatHere(c.chat_id)} title={collapsed ? chatName(c) : undefined}
        {...rowMenu(at => setMenu({ ...at, id: null, chat: c.chat_id }))}>
        <span className="ri-glyph"><Icon name={cc.icon} size={14} /></span>
        <span className="ri-text"><span className="ri-name">{chatName(c)}</span><span className="ri-sub">{c.channel === 'group' ? (membersOf(c.chat_id) ?? []).filter(m => !m.gone).map(m => m.name).join(', ') || cc.name
          : c.family ? `${cc.name} · family` : `${cc.name}${c.guest ? ' · guest' : ''}${c.household && c.guest ? ' · household' : ''}`}</span></span>
        <span className="ri-count" title={`${c.memories} memories`}>{c.memories || ''}</span>
      </button>
    )
  }
  const pinnedBots = pins.bots.flatMap(id => botList.filter(b => b.id === id))
  const pinnedChats = pins.chats.flatMap(id => list.filter(c => c.chat_id === id))
  const otherBots = botList.filter(b => !pins.bots.includes(b.id))
  const otherChats = list.filter(c => !pins.chats.includes(c.chat_id))

  const inboxOn = view === 'inbox'
  const PAGES: Partial<Record<View, string>> = { settings: 'Settings', tasks: 'Tasks', inbox: 'Inbox', library: 'Library', computer: 'Computer', meetings: 'Meetings', memory: 'Memory', skills: 'Skills', routines: 'Routines', activity: 'Activity', more: 'More' }
  const pageLabel = view === 'bot' ? (botId === 0 ? 'New bot' : botOf(botId).name) : PAGES[view]
  const talking = botOf(current)
  const tools = TABS.filter((t): t is typeof t & { id: Tool } => t.id !== 'chat')
  const section = tools.some(t => t.id === view)
  const sectionId = pageChatId ?? chat.chat_id
  const sectionChat = list.find(c => c.chat_id === sectionId)
  const sectionName = sectionChat ? chatName(sectionChat) : `Chat ${sectionId}`
  // The chat's tool beside it: in a chat you can type in (the household is memories only). Too narrow for both, it
  // takes the chat's place until closed.
  const panelShown = view === 'chat' && !!panel && !household
  const chatHidden = surface !== 'chat' || pageOpen || (panelShown && narrow)
  // A live request shows in the thread that asked (in a bot's own chat, only that bot's); while that chat is on screen
  // it's left out of the bar, which has the rest.
  const asksHere = chatHidden || household ? [] : approvals.filter(a => !a.parked
    && a.chat_id === (incognito && chat.chat_id === LOCAL ? INCOGNITO : chat.chat_id) && (!botChat || a.bot_id === current))
  // One of the chat's tools, for a chat: beside it, or as a page (with the run or routine to show, if any).
  const sectionOf = (v: Tool, id: number, j?: Jump | null) => <>
    {v === 'memory' && <MemoryView key={id} chatId={id} onChange={chats.reload} openLibrary={() => openLibrary(undefined, id)} />}
    {v === 'skills' && <SkillsView key={id} chatId={id} />}
    {v === 'routines' && <RoutinesView openSettings={openSettings} key={`routines-${id}-${j?.tab === 'routines' ? j.n : 0}`} chatId={id} bots={botList} initialRoutine={j?.tab === 'routines' ? j.ref : undefined} />}
    {v === 'activity' && <ActivityView key={`activity-${id}-${j?.tab === 'activity' ? j.n : 0}`} chatId={id} initialRun={j?.tab === 'activity' ? j.ref : undefined} />}
  </>
  const inboxLabel = ['Inbox', decisions && `${decisions} waiting for you`, failures && `${failures} problems`, later && `${later} suggestions`].filter(Boolean).join(', ')
  // The places at the top of the sidebar (a tab bar on a phone).
  const places: { id: string; label: string; icon: ReactNode; on: boolean; run: () => void; hint?: string; aria?: string; extra?: ReactNode; cls?: string }[] = [
    { id: 'today', label: 'Today', icon: <NavIcon name="today" />, on: view === 'today', run: () => go('today'), hint: shortcut('6') },
    { id: 'inbox', label: 'Inbox', icon: <Icon name="inbox" size={16} />, on: inboxOn, run: () => openInbox(), hint: shortcut('0'), aria: inboxLabel, cls: ' inbox-item' + (decisions || failures ? ' waiting' : ''),
      extra: <span className="nav-badges">
        {decisions > 0 && <span className="badge count decisions" key={`d${decisions}`} title={`${decisions} waiting for your decision`}>{decisions}</span>}
        {failures > 0 && <span className="badge danger failures" key={`f${failures}`} title={`${failures} not working`}><Icon name="alert" size={11} />{failures}</span>}
      </span> },
    { id: 'tasks', label: 'Tasks', icon: <NavIcon name="tasks" />, on: view === 'tasks', run: () => openTasks() },
    { id: 'library', label: 'Library', icon: <Icon name="file" size={16} />, on: view === 'library', run: () => openLibrary() },
    ...tools.map(t => ({ id: t.id, label: t.label, icon: <Icon name={t.icon} size={16} />, on: view === t.id, run: () => go(t.id), hint: shortcut(String(TABS.indexOf(t) + 1)) })),
  ]
  // Over the chat, floating: who you're talking to (their page, on a click) and the chat's sections.
  const top = (
    <>
      <button type="button" className="phone-back" onClick={() => setPhoneList(true)} aria-label="All chats"><Icon name="chevron" size={18} /></button>
      {botChat ? (
        <button type="button" className="chat-pill" onClick={() => openBot(talking.id)} title={`${talking.name}'s page: role, AI account, messaging apps`}>
          <Avatar id={talking.id} name={talking.name} size={22} still /><b>{talking.name}</b>
        </button>
      ) : chat.channel === 'group' ? (
        // A group chat: its bots' faces and name; a click changes who is in it.
        <button type="button" className="chat-pill" onClick={() => setGroupEdit({ chatId: chat.chat_id })} title="Change this group: its name and bots, or clear or delete it" data-testid="group-pill">
          {(() => {
            // Three faces at most, then how many more (one face and the rest counted on a phone): the group's name stays readable.
            const here = (membersOf(chat.chat_id) ?? []).filter(m => !m.gone), more = here.length - 3
            return <span className="group-faces" aria-hidden="true">{here.slice(0, more > 0 ? 2 : 3).map(m => <Avatar key={m.bot_id} id={m.bot_id} name={m.name} size={20} still />)}{more > 0 && <span className="group-more-faces wide">+{more + 1}</span>}{here.length > 1 && <span className="group-more-faces narrow">+{here.length - 1}</span>}</span>
          })()}
          <b>{chatName(chat)}</b><small className="group-tag">Group</small>
        </button>
      ) : (
        <span className="chat-pill" title={`${ch.name} · ${chat.memories} ${chat.memories === 1 ? 'memory' : 'memories'}, shared by all your bots${chat.household ? ' · reads the household' : ''}`}>
          <span className="pill-glyph"><Icon name={ch.icon} size={13} /></span><b>{chatName(chat)}</b>{chat.chat_id !== LOCAL && <small>{ch.name}</small>}
        </span>
      )}
      <div className="chat-tools">
        {!botChat && chat.chat_id !== LOCAL && !chat.family && chat.channel !== 'group' && (
          <button className={'btn btn-sm btn-ghost' + (chat.guest ? ' guest-on' : '')}
            title={chat.guest ? 'Paired by someone else: bots here have their own memory, and none of your email, calendar, meetings, saved logins or tool servers. Click if this chat is yours.' : 'Click if someone else uses this chat (a partner, a housemate): bots here then get none of your email, calendar, meetings, saved logins or tool servers.'}
            onClick={() => ask(chat.guest ? 'Make this chat yours? Bots here get your email, calendar, meetings, saved logins and tool servers.' : 'Treat this chat as a guest’s? Bots here lose your email, calendar, meetings, saved logins and tool servers.', chat.guest ? 'Make it mine' : 'Make it a guest’s')
              .then(ok => { if (ok) void invoke('chat_guest', { chatId: chat.chat_id, guest: !chat.guest }).then(chats.reload, e => tell(String(e))) })}>
            {chat.guest ? 'Guest' : 'Yours'}
          </button>
        )}
        {/* A guest's own chat can share the household's lists; a group can become one the whole household talks in. */}
        {!botChat && chat.chat_id !== LOCAL && chat.private && chat.guest && (
          <button className={'btn btn-sm btn-ghost' + (chat.household ? ' guest-on' : '')}
            title={chat.household ? 'In your household: bots here read the household’s memories, and what this guest adds comes to you as a suggestion. Click to take them out.' : 'Add this guest to your household: bots here read the household’s memories and lists, and what they add comes to you as a suggestion first.'}
            onClick={() => void invoke('chat_household', { chatId: chat.chat_id, on: !chat.household }).then(chats.reload, e => tell(String(e)))}>
            <Icon name="home" size={13} /> {chat.household ? 'In household' : 'Add to household'}
          </button>
        )}
        {!botChat && chat.chat_id !== LOCAL && chat.private === false && (
          <button className={'btn btn-sm btn-ghost' + (chat.family ? ' guest-on' : '')}
            title={chat.family ? 'A family group: everyone in your household can talk to the bots here. Like a guest’s chat, bots here get none of your email, calendar, meetings, saved logins or tool servers.' : 'Make this a family group: everyone in your household can talk to the bots here, and they read the household’s memories.'}
            onClick={() => (chat.family ? Promise.resolve(true) : ask('Make this a family group? Everyone in your household can talk to the bots here, and bots here lose your email, calendar, meetings, saved logins and tool servers (like a guest’s chat).', 'Make it a family group'))
              .then(ok => { if (ok) void invoke('chat_family', { chatId: chat.chat_id, on: !chat.family }).then(chats.reload, e => tell(String(e))) })}>
            <Icon name="home" size={13} /> {chat.family ? 'Family group' : 'Make family group'}
          </button>
        )}
        {/* Beside the chat when there's room for both; as a page otherwise (a phone, a narrow window). */}
        {tools.map(t => (
          <button key={t.id} type="button" className={'chat-tool' + (panel === t.id ? ' on' : '')} aria-label={t.label} aria-pressed={panel === t.id} title={`${t.label} for this chat`}
            onClick={() => panel === t.id ? closePanel() : narrow ? go(t.id) : setPanel(t.id)}><Icon name={t.icon} size={16} /></button>
        ))}
      </div>
    </>
  )
  // Recent bots and chats first, then the rest as the sidebar has them.
  const byRecent = (a: PaletteItem, b: PaletteItem) => {
    const i = recent.indexOf(a.key), j = recent.indexOf(b.key)
    return (i < 0 ? 99 : i) - (j < 0 ? 99 : j)
  }
  const paletteItems: PaletteItem[] = [
    ...[
      ...botList.map(b => ({ key: `b${b.id}`, label: b.name, sub: titles.data?.find(t => t.bot_id === b.id)?.title ?? 'Bot', icon: <Avatar id={b.id} name={b.name} size={24} still />, run: () => talkTo(b.id) })),
      ...list.map(c => ({ key: `c${c.chat_id}`, label: chatName(c), sub: `${(CHANNEL[c.chat_id === LOCAL ? 'local' : c.channel] ?? CHANNEL.local).name} · chat`, icon: <Icon name={(CHANNEL[c.chat_id === LOCAL ? 'local' : c.channel] ?? CHANNEL.local).icon} size={15} />, run: () => openChatHere(c.chat_id) })),
    ].toSorted(byRecent),
    { key: 'today', label: 'Today', sub: 'Briefings, opportunities and what’s next', icon: <NavIcon name="today" size={15} />, hint: shortcut('6'), run: () => go('today') },
    { key: 'inbox', label: 'Inbox', sub: needs ? `${needs} waiting for you` : 'All clear', icon: <Icon name="inbox" size={15} />, hint: shortcut('0'), run: () => openInbox() },
    { key: 'projects', label: 'Projects', sub: 'Shared work and team handoffs', icon: <NavIcon name="tasks" size={15} />, run: () => openTasks('projects') },
    { key: 'tasks', label: 'Tasks', sub: 'To-dos, projects and deadlines', icon: <NavIcon name="tasks" size={15} />, run: () => openTasks() },
    { key: 'library', label: 'Library', sub: 'Files, cards and replies you kept', icon: <Icon name="file" size={15} />, run: () => openLibrary() },
    { key: 'trackers', label: 'Trackers', sub: 'Saved comparisons in Library', icon: <Icon name="clock" size={15} />, run: () => openTracker() },
    { key: 'review-trackers', label: 'Review tracker changes', sub: 'Only trackers with changes, including those hidden from Today', icon: <Icon name="check" size={15} />, run: () => openTracker(undefined, 'changes') },
    ...tools.map(t => ({ key: t.id, label: t.label, icon: <Icon name={t.icon} size={15} />,
      sub: t.id === 'routines' ? 'Workflow templates and suggestions' : t.id === 'activity' ? 'Run history and explanations' : undefined,
      hint: shortcut(String(TABS.indexOf(t) + 1)), run: () => go(t.id) })),
    { key: 'new', label: 'New bot', icon: <Icon name="plus" size={15} />, hint: shortcut('N'), run: () => openBot(0) },
    { key: 'settings', label: 'Settings', sub: 'Preferences, usage forecasts and budgets', icon: <Icon name="settings" size={15} />, hint: shortcut(','), run: () => go('settings') },
    ...(inDesktop ? [{ key: 'meetings', label: 'Meetings', sub: recording ? 'Transcribing…' : 'Transcribe a call', icon: <Icon name="mic" size={15} />, run: () => go('meetings') }] : []),
    ...(computer.data?.enabled ? [{ key: 'computer', label: 'Computer', sub: 'Watch or take over', icon: <Icon name="laptop" size={15} />, run: () => go('computer') }] : []),
    { key: 'fold', label: collapsed ? 'Show the sidebar' : 'Fold the sidebar to icons', icon: <NavIcon name="sidebar" size={15} />, hint: shortcut('\\'), run: () => setCollapsed(c => !c) },
    allPause ? { key: 'pause', label: 'Resume all bots', icon: <Icon name="play" size={15} />, run: () => setPause(null, false) }
      : { key: 'pause', label: 'Pause all bots…', icon: <Icon name="pause" size={15} />, run: () => setMenu({ x: window.innerWidth / 2 - 95, y: 140, id: null, pick: true }) },
  ]
  // ⌘K's searches. Meetings are recorded by the desktop app, and in it they're this computer's even when it shows a
  // server: asked here, the rest there. A browser has no Meetings to open them in.
  const findAll = (query: string, kinds: FindKind[] = FIND_KINDS, limit?: number): Promise<FindGroup[]> => {
    if (!inDesktop) kinds = kinds.filter(k => k !== 'meetings')
    const ask = (k: FindKind[], local = false) => k.length ? (local ? localInvoke : invoke)<FindGroup[]>('find', { query, kinds: k, limit }) : Promise.resolve([])
    if (!inDesktop || !remoteServer()) return ask(kinds)
    return Promise.all([ask(kinds.filter(k => k !== 'meetings')), ask(kinds.filter(k => k === 'meetings'), true).catch(() => [])])
      .then(([there, here]) => [...there, ...here].toSorted((a, b) => FIND_KINDS.indexOf(a.kind) - FIND_KINDS.indexOf(b.kind)))
  }
  // Opening a result lands on its spot: the message in its chat, the task, the memory's row, the item in the Library…
  const openHit = (h: Hit) => {
    const chat = h.chat_id ?? LOCAL
    switch (h.kind) {
      case 'message': taskSource({ kind: 'message', key: `${h.id}:${h.at}`, label: '', chat_id: chat, bot_id: h.bot_id }); break
      case 'task': openTasks(h.id); break
      case 'memory': openChat(chat, 'memory'); setMark(`.mem[data-entry="${h.id}"]`); break
      case 'file': openLibrary({ kind: 'file', ws: h.ws ?? chat, path: h.path ?? '' }); break
      case 'sent': openLibrary({ kind: 'sent', chat, name: h.path ?? '' }); break
      case 'tracker': openTracker(h.id); break
      case 'card': openLibrary({ kind: 'card', chat, id: h.id }); break
      case 'meeting': go('meetings'); setFocus(String(h.id)); if (h.ts) setMark(`.tl[data-ts="${h.ts}"]`); break
      case 'routine': openChat(chat, 'routines', h.id); break
      case 'project': go('tasks'); setFocus(`project-${h.id}`); break
    }
  }
  // A memory's row or a meeting's line to show once its page has drawn it: scrolled to and marked for a moment.
  const [mark, setMark] = useState<string | null>(null)
  useEffect(() => {
    if (!mark) return
    let tries = 0, fade = 0
    const look = window.setInterval(() => {
      const el = [...document.querySelectorAll<HTMLElement>(`.place ${mark}`)].at(-1)
      if (!el && ++tries < 40) return
      window.clearInterval(look)
      setMark(null)
      if (!el) return
      // The page's own scroller only (scrollIntoView would shift the whole frame too).
      const box = el.closest<HTMLElement>('.place-scroll')
      const top = box ? box.scrollTop + el.getBoundingClientRect().top - box.getBoundingClientRect().top - (box.clientHeight - el.offsetHeight) / 2 : 0
      box?.scrollTo({ top, behavior: matchMedia('(prefers-reduced-motion: reduce)').matches ? 'auto' : 'smooth' })
      el.classList.add('found-here')
      fade = window.setTimeout(() => { el.classList.add('fading'); window.setTimeout(() => el.classList.remove('found-here', 'fading'), 700) }, 2400)
    }, 100)
    return () => { window.clearInterval(look); window.clearTimeout(fade) }
  }, [mark])
  // "ask <bot> …": the words wait in that bot's message box, unless a draft is there already (kept, and said so).
  const [prefill, setPrefill] = useState<{ text: string; done: () => void } | undefined>()
  const askBot = (id: number, text: string) => {
    const box = botChat && current === id && !incognito ? document.querySelector<HTMLTextAreaElement>('.chat-host textarea') : null
    const draft = !!box?.value.trim()
    talkTo(id)
    if (!text) return
    if (draft) void tell(`Your draft to ${botOf(id).name} is still there, so “${text}” wasn’t added. Send or clear the draft, then ask again.`)
    else setPrefill({ text, done: () => setPrefill(undefined) })
  }
  const paletteCtx: PaletteCtx = {
    bots: botList, paused: id => id === null ? !!allPause : !!ownPause(id), find: findAll, open: openHit,
    where: h => {
      const c = h.chat_id === undefined ? undefined : list.find(x => x.chat_id === h.chat_id)
      return { bot: h.bot_id ? botOf(h.bot_id).name : undefined, chat: h.chat_id === undefined ? undefined : c ? chatName(c) : `Chat ${h.chat_id}` }
    },
    newTask: title => invoke<{ id: number }>('task_save', { task: { title } }).then(t => t.id),
    undoTask: id => invoke('task_delete', { id }), openTask: id => openTasks(id),
    newRoutine: () => openChat(LOCAL, 'routines'), newBot: () => openBot(0),
    pause: id => setMenu({ x: window.innerWidth / 2 - 95, y: 140, id, pick: true }), resume: id => setPause(id, false),
    run: h => {
      const name = h.chat_id === undefined ? 'its chat' : paletteCtx.where(h).chat
      void tell(`Running “${h.title}” now. The result comes to ${name}.`)
      invoke<string>('run_routine', { chatId: h.chat_id ?? LOCAL, id: h.id })
        .then(t => { if (t === 'Nothing needed your attention.') void tell(`“${h.title}”: nothing needed your attention.`) }, e => tell(String(e)))
    },
    ask: askBot, settings: SETTING_WORDS, openSettings,
  }
  // A phone's More: everything that isn't in the tab bar.
  const more: { key: string; label: string; sub?: string; icon: ReactNode; run: () => void }[] = [
    { key: 'library', label: 'Library', sub: 'From all your bots', icon: <Icon name="file" size={16} />, run: () => openLibrary() },
    ...tools.map(t => ({ key: t.id, label: t.label, sub: `For ${chat.chat_id === LOCAL ? LOCAL_NAME : chatName(chat)}`, icon: <Icon name={t.icon} size={16} />, run: () => go(t.id) })),
    { key: 'bots', label: 'Bots', sub: `${botList.length} ${botList.length === 1 ? 'bot' : 'bots'}`, icon: <NavIcon name="bots" />, run: () => setPhoneList(true) },
    { key: 'new', label: 'New bot', icon: <Icon name="plus" size={16} />, run: () => openBot(0) },
    { key: 'search', label: 'Search or do something', icon: <Icon name="search" size={16} />, run: () => setPalette(true) },
    ...(inDesktop ? [{ key: 'meetings', label: 'Meetings', sub: recording ? 'Transcribing…' : 'Transcribe a call', icon: <Icon name="mic" size={16} />, run: () => go('meetings') }] : []),
    ...(computer.data?.enabled ? [{ key: 'computer', label: 'Computer', sub: 'Watch or take over', icon: <Icon name="laptop" size={16} />, run: () => go('computer') }] : []),
    { key: 'settings', label: 'Settings', icon: <Icon name="settings" size={16} />, run: () => go('settings') },
  ]
  const phoneTabs: { id: typeof phoneTab; label: string; icon: ReactNode; run: () => void }[] = [
    { id: 'today', label: 'Today', icon: <NavIcon name="today" size={20} />, run: () => go('today') },
    // The sidebar's screen; a page that was open closes, so a chat picked there shows.
    { id: 'chats', label: 'Chats', icon: <Icon name="chat" size={20} />, run: () => { if (pageOpen) go(base); setPhoneList(true) } },
    { id: 'inbox', label: 'Inbox', icon: <Icon name="inbox" size={20} />, run: () => openInbox() },
    { id: 'tasks', label: 'Tasks', icon: <NavIcon name="tasks" size={20} />, run: () => openTasks() },
    { id: 'more', label: 'More', icon: <Icon name="more" size={20} />, run: () => go('more') },
  ]

  return (
    <Bots.Provider value={botOf}>
    <TaskChats.Provider value={list}>
    <Paused.Provider value={pausedOf}>
    <div className={'app shell' + (phoneList ? ' list' : '') + (collapsed ? ' rail-collapsed' : '')} style={{ '--rail-w': `${railWidth}px` } as React.CSSProperties}>
      <aside className="rail" aria-label="Sidebar"
        onClick={e => { if ((e.target as Element).closest('.rail-item, .rail-tool')) setPhoneList(false) }}>
        <div className="rail-top" data-tauri-drag-region>
          <div className="brand" data-tauri-drag-region><img src="/logo.png" alt="" />Mimir{remoteServer() && <span className="where" title={remoteServer()!.url}>server</span>}</div>
          <span className="rail-tools">
            {nav.canBack && <button type="button" className="rail-tool rail-back" onClick={nav.back} aria-label="Back" title={`Back  ${shortcut('[')}`}><NavIcon name="back" size={16} /></button>}
            <button type="button" className="rail-tool rail-find" onClick={() => setPalette(true)} aria-label="Search or do something" title={`Search or do something  ${shortcut('K')}`}><Icon name="search" size={15} /></button>
            <button type="button" className="rail-tool" onClick={() => openBot(0)} aria-label="New bot" title={`New bot  ${shortcut('N')}`}><Icon name="plus" size={16} /></button>
            <button type="button" className="rail-tool rail-fold" onClick={() => setCollapsed(!collapsed)} aria-label={collapsed ? 'Show the sidebar' : 'Fold the sidebar'} aria-expanded={!collapsed}
              title={`${collapsed ? 'Show the sidebar' : 'Fold the sidebar to icons'}  ${shortcut('\\')}`}><NavIcon name="sidebar" size={16} /></button>
          </span>
        </div>
        <div className="rail-scroll" ref={railRef}>
          <span className="rail-glide" aria-hidden="true" />
          <nav className="rail-nav" aria-label="Places">
            {places.map(p => (
              <button key={p.id} type="button" className={'rail-item nav-item nav-' + p.id + (p.cls ?? '') + (p.on ? ' on' : '')} aria-current={p.on ? 'page' : undefined}
                aria-label={collapsed || p.aria ? p.aria ?? p.label : undefined} title={p.hint ? `${p.label}  ${p.hint}` : p.label} onClick={p.run}>
                <span className="nav-glyph">{p.icon}</span>
                <span className="ri-text"><span className="ri-name">{p.label}</span></span>
                {p.extra}
              </button>
            ))}
          </nav>
          {allPause && (
            <button className="rail-item" onClick={() => setPause(null, false)} title="Resume all bots">
              <span className="ri-glyph"><Icon name="pause" size={15} /></span>
              <span className="ri-text"><span className="ri-name">All bots paused</span><span className="ri-sub">{allPause.until ? `Back ${ahead(allPause.until)}` : 'Click to resume'}</span></span>
            </button>
          )}
          {(pinnedBots.length > 0 || pinnedChats.length > 0) && <div className="rail-label">Pinned</div>}
          {pinnedBots.map(botRow)}
          {pinnedChats.map(chatRow)}
          {otherBots.length > 0 && <div className="rail-label">Bots</div>}
          {otherBots.map(botRow)}
          {(otherChats.length > 0 || botList.length >= 2) && <div className="rail-label">Chats
            {botList.length >= 2 && <button type="button" className="label-add" onClick={() => setGroupEdit({})} aria-label="New group chat" title="New group chat: two to five of your bots together"><Icon name="plus" size={13} /><span>Group</span></button>}</div>}
          {otherChats.map(chatRow)}
          {list.length <= 1 && <p className="rail-hint">Telegram, Slack and Discord chats appear here once you pair them.</p>}
        </div>
        <div className="rail-foot">
          <button type="button" className={'rail-item settings-item' + (view === 'settings' ? ' on' : '')} onClick={() => go('settings')} aria-label={collapsed ? 'Settings' : undefined} title={`Settings  ${shortcut(',')}`}>
            <Icon name="settings" size={16} />
            <span className="ri-text"><span className="ri-name">Settings</span></span>
          </button>
          {inDesktop && (
            <button type="button" className={'rail-tool' + (view === 'meetings' ? ' on' : '')} onClick={() => go('meetings')} aria-label="Meetings" title={recording ? 'Meetings: transcribing…' : 'Meetings: transcribe a call'}>
              <Icon name="mic" size={16} />{recording && <span className="rec-dot" aria-label="Recording" />}
            </button>
          )}
          {computer.data?.enabled && (
            <button type="button" className={'rail-tool' + (view === 'computer' ? ' on' : '')} onClick={() => go('computer')} aria-label="Computer" title={computer.data.running ? 'Computer: watch or take over' : 'Computer: starting…'}>
              <Icon name="laptop" size={16} />
            </button>
          )}
        </div>
        <RailResizer width={railWidth} setWidth={setRailWidth} collapsed={collapsed} setCollapsed={setCollapsed} />
      </aside>

      <main ref={mainRef} className={'main' + (panelShown ? narrow ? ' panel-over' : ' has-panel' : '')}>
        <AnnounceApprovals list={approvals} />
        {view !== 'inbox' && view !== 'today' && <ApprovalBar list={approvals.filter(a => !asksHere.includes(a))} here={asksHere.length} onOpen={openInbox} />}
        {signIn && <SignInForm onClose={() => { setSignIn(false); inbox.reload() }} />}

        {surface === 'today' && (
          <div className={'page today-page' + (pageOpen ? ' covered' : '')} key="today" inert={pageOpen}>
            <button type="button" className="phone-find" onClick={() => setPalette(true)} aria-label="Search or do something"><Icon name="search" size={19} /></button>
            {!bots.data && bots.error ? <p role="alert" className="error">{bots.error} <button className="btn btn-sm" onClick={bots.reload}>Retry</button></p>
              : !bots.data ? <LoadingRows label="Loading your bots" />
              : <TodayView openTracker={openTracker} openTasks={openTasks} active={!pageOpen} inbox={inbox.data} troubled={troubled} bots={botList} inboxError={inbox.error} retryInbox={inbox.reload} chatName={chatName} openBot={openBot} openChat={openChat} openInbox={openInbox} talkTo={talkTo} />}
          </div>
        )}

        {/* The chat stays as it was (draft, scroll, incognito, a reply being written) under Today and the pages. */}
        <div className={'chat-host' + (chatHidden ? ' covered' : '')} inert={chatHidden}>
          {household ? (
            // The household is memories only: nobody chats there.
            <div className="page" key={`household-${chat.chat_id}`}>
              <div className="col fade-in"><MemoryView key={chat.chat_id} chatId={chat.chat_id} onChange={chats.reload} openLibrary={() => openLibrary(undefined, chat.chat_id)} /></div>
            </div>
          ) : (
            <ChatView key={`chat-${chat.chat_id}-${incognito && chat.chat_id === LOCAL}-${botChat ? current : 'all'}`} only={botChat} message={jump?.tab === 'chat' ? jump : undefined} prefill={prefill} chat={chat} bots={botList} onTurn={chats.reload}
              incognito={incognito && chat.chat_id === LOCAL} setIncognito={setIncognito} openBot={openBot} openSettings={openSettings} top={top}
              botId={chatBot ?? undefined} onBot={setChatBot} troubleOf={id => troubleOf(statusOf(id))} busy={busy.data ?? undefined} asks={asksHere} onDecided={inbox.reload} openLibrary={openLibrary}
              openTracker={openTracker}
              group={chat.channel === 'group' ? membersOf(chat.chat_id) ?? [] : undefined} />
          )}
        </div>

        {panelShown && panel && (
          // Follows the chat: switching bot or chat shows the same tool for the new one.
          <SidePanel label={TABS.find(t => t.id === panel)!.label} page={`${panel}-${chat.chat_id}`} onClose={closePanel}
            nav={<Segmented size="sm" label="Tools for this chat" value={panel} onChange={setPanel} options={tools} />}>
            {sectionOf(panel, chat.chat_id)}
          </SidePanel>
        )}

        {pageLabel && (
          // Keyed: each view starts at the top. The chat's sections share one page, with tabs to move between them.
          <Page key={`${section ? 'section' : view}-${sectionId}-${botId}`} page={view} label={pageLabel} onClose={closePage} wide={view === 'tasks' || view === 'library' || view === 'settings' || view === 'computer'}
            onBack={view === 'inbox' || view === 'tasks' || view === 'more' ? undefined : pageBack}
            nav={section && sectionChat?.channel !== 'household' ? <Segmented label="Sections" value={view as Tab} onChange={v => go(v, pageChatId)} options={tools} /> : undefined}
            lead={sectionId === LOCAL ? `${LOCAL_NAME}: shared by all your bots` : sectionName}>
            {section && sectionOf(view as Tool, sectionId, jump)}
            {view === 'settings' && <SettingsView onComputer={computer.reload} find={find} />}
            {view === 'computer' && <ComputerView bots={botList} chats={list} chatName={chatName} />}
            {view === 'meetings' && <MeetingsView initialMeeting={Number(focus) || undefined} bots={botList} onSent={talkTo} />}
            {view === 'tasks' && <TasksView key={focus ?? 'all'} bots={botList} chats={list} onSource={taskSource} openChat={openChat} initialProject={focus?.startsWith('project-') ? Number(focus.slice(8)) : undefined}
              librarySource={focus?.startsWith('projects:') ? itemOf(focus.slice(9)) ?? undefined : undefined}
              initial={focus?.startsWith('project') ? 'projects' : focus === 'following' || focus === 'finished' ? focus : Number(focus) || undefined} />}
            {/* One view whatever is open: opening another item, or going back to the list, is a change of focus (kept for Back). */}
            {view === 'library' && <LibraryView key={trackerList?.visit} trackerList={trackerList?.filter} tracker={focus?.startsWith('tracker:') ? Number(focus.slice(8)) : undefined} onUseInProject={key => { go('tasks'); setFocus(`projects:${key}`) }} initial={itemOf(focus)} chat={focus?.startsWith('chat:') ? Number(focus.slice(5)) : undefined} bots={botList} openChat={openChat} talkTo={talkTo}
              chatName={id => chatName(list.find(c => c.chat_id === id) ?? { chat_id: id, title: '', memories: 0, channel: 'local' })}
              onFocus={f => { const p = nav.previous(); if (p && spotKey(p) === spotKey({ ...spot, focus: f })) nav.back(); else setFocus(f) }} />}
            {view === 'inbox' && <InboxView key={inboxN} focus={focus} loadError={inbox.error} data={inbox.data} troubled={troubled} reload={inbox.reload} chats={list} chatName={chatName} openBot={openBot} openChat={openChat} openSettings={q => q ? openSettings(q) : go('settings')} />}
            {view === 'more' && (
              <div className="more-page">
                <div className="page-head"><h1 className="display">More</h1></div>
                <div className="more-list">
                  {more.map(m => (
                    <button key={m.key} type="button" className="rail-item more-item" onClick={m.run}>
                      <span className="ri-glyph">{m.icon}</span>
                      <span className="ri-text"><span className="ri-name">{m.label}</span>{m.sub && <span className="ri-sub">{m.sub}</span>}</span>
                      <Icon name="chevron" size={14} className="more-chev" />
                    </button>
                  ))}
                </div>
              </div>
            )}
            {view === 'bot' && (
              // Keyed on whether the bot has loaded too: right after "Create bot" the list hasn't caught up yet.
              <BotPage key={`${botId}:${botList.some(b => b.id === botId)}`} bot={botList.find(b => b.id === botId)} status={statusOf(botId)} canDelete={botList.length > 1}
                // Only a new bot's page moves (to the bot it made): a slow save mustn't pull you back from another bot.
                onSaved={id => { bots.reload(); statuses.reload(); if (botId === 0) setBotId(id) }}
                onDeleted={() => { bots.reload(); if (chatBot === botId) { setChatBot(null); setViaBot(false) } setPins(p => ({ ...p, bots: p.bots.filter(x => x !== botId) })); go(base) }} onChat={() => talkTo(botId)} onImport={text => setImporting({ text })} />
            )}
          </Page>
        )}
      </main>
      <nav className="tabbar" aria-label="Sections">
        {phoneTabs.map(t => (
          <button key={t.id} type="button" className={'tab-' + t.id + (phoneTab === t.id ? ' on' : '')} aria-current={phoneTab === t.id ? 'page' : undefined}
            aria-label={t.id === 'inbox' ? inboxLabel : undefined} onClick={t.run}>
            {t.icon}{t.label}
            {t.id === 'inbox' && (decisions > 0 ? <span className="badge count decisions">{decisions}</span>
              : failures > 0 && <span className="badge danger failures">{failures}</span>)}
          </button>
        ))}
      </nav>
      {menu && (menu.chat !== undefined
        ? (() => {
          const c = list.find(x => x.chat_id === menu.chat)
          if (!c) return null
          const pinned = pins.chats.includes(c.chat_id)
          return <Menu key="chat" at={menu} name={chatName(c)} onClose={() => setMenu(null)} items={[
            ['chat', 'Open chat', () => { setMenu(null); openChatHere(c.chat_id) }],
            ['memory', 'Memory', () => { setMenu(null); openChat(c.chat_id, 'memory') }],
            ...(c.channel === 'group' ? [['users', 'Change group…', () => { setMenu(null); setGroupEdit({ chatId: c.chat_id }) }] as [string, string, () => void]] : []),
            ['pin', pinned ? 'Unpin' : 'Pin to the top', () => { setMenu(null); pin('chats', c.chat_id) }],
          ]} />
        })()
        : menu.pick || menu.id === null
        ? <Menu key="pick" at={menu} name={menu.id === null ? 'Pause all bots' : `Pause ${botOf(menu.id).name}`} items={pauseChoices(until => setPause(menu.id, true, until))} onClose={() => setMenu(null)} />
        : (() => {
          const id = menu.id, name = botOf(id).name
          return <Menu key="bot" at={menu} name={name} onClose={() => setMenu(null)} items={[
            ['chat', `Chat with ${name}`, () => talkTo(id)],
            ['settings', 'Settings', () => openBot(id)],
            ['pin', pins.bots.includes(id) ? 'Unpin' : 'Pin to the top', () => { setMenu(null); pin('bots', id) }],
            ['copy', 'Duplicate…', () => { setMenu(null); invoke('export_bot', { id }).then(f => setImporting({ text: JSON.stringify(f), duplicateOf: id }), e => tell(String(e))) }],
            ['archive', 'Export…', () => {
              setMenu(null)
              invoke('export_bot', { id }).then(f => saveDownload(`${name.replace(/[^\p{L}\p{N}]+/gu, '-')}.mimir-bot.json`, JSON.stringify(f, null, 2)))
                .then(where => tell(`Saved to ${where}. It has no tokens, keys, memories or chats. Check the role and tool server settings for passwords before you share this file.`), e => tell(String(e)))
            }],
            ownPause(id) ? ['play', `Resume ${name}`, () => setPause(id, false)] : ['pause', `Pause ${name}…`, () => setMenu({ ...menu, pick: true })],
          ]} />
        })())}
      {palette && <Palette items={paletteItems} ctx={paletteCtx} onClose={() => setPalette(false)} />}
      {groupEdit && (() => {
        const g = groupEdit.chatId !== undefined ? list.find(c => c.chat_id === groupEdit.chatId) : undefined
        const done = () => { chats.reload(); groups.reload() }
        return <GroupDialog key={groupEdit.chatId ?? 'new'} bots={botList} chatId={g?.chat_id} name={g ? groupOf(g.chat_id)?.name : undefined} members={g ? membersOf(g.chat_id) : undefined} onClose={() => setGroupEdit(null)}
          onSaved={id => { setGroupEdit(null); done(); openChatHere(id) }}
          onDeleted={() => { setGroupEdit(null); done(); setPins(p => ({ ...p, chats: p.chats.filter(x => x !== g?.chat_id) })); openChatHere(LOCAL) }} />
      })()}
      {importing && <BotImport text={importing.text} duplicateOf={importing.duplicateOf} onClose={() => setImporting(null)} onAdded={id => { setImporting(null); bots.reload(); statuses.reload(); openBot(id) }} />}
    </div>
    </Paused.Provider>
    </TaskChats.Provider>
    </Bots.Provider>
  )
}
