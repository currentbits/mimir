// Tasks: your own to-do list. Due dates, snoozing, priorities, checklists, repeats, dependencies and projects, with
// where each task came from a press away. Assigning a bot only files the task under it: nothing runs on its own.
// Handing work to a bot is always an explicit request in a project (ProjectsView).
import { useEffect, useId, useMemo, useRef, useState, type KeyboardEvent as ReactKeyboardEvent, type ReactNode } from 'react'
import type { ItemRef } from '../items'
import { invoke } from '../api'
import { fullTime } from '../format'
import { LoadingRows, StateLabel } from '../foundation'
import { useLoad } from '../shared'
import { Avatar, Icon, ask, tell } from '../ui'
import type { Bot, Chat, Tab } from '../types'
import { listProjects, listTasks, saveTask, type Project, type Task, type TaskSource } from '../work'
import { FollowingView } from './following'
import { ProjectsView, TaskRequest } from './projects'
import './tasks.css'

type Props = {
  bots: Bot[]
  chats: Chat[]
  onSource: (s: TaskSource) => void
  openChat: (chat: number, view: Tab) => void
  initialProject?: number
  librarySource?: ItemRef
  /** 'finished': Following, at what bots finished lately. */
  initial?: 'today' | 'projects' | 'following' | 'finished' | number
}

type View = 'all' | 'today' | 'upcoming' | 'waiting' | 'overdue' | 'completed' | 'projects' | 'following'
const VIEWS: { id: View; label: string; icon: string }[] = [
  { id: 'all', label: 'All', icon: 'inbox' },
  { id: 'today', label: 'Today', icon: 'home' },
  { id: 'upcoming', label: 'Upcoming', icon: 'clock' },
  { id: 'waiting', label: 'Waiting', icon: 'pause' },
  { id: 'overdue', label: 'Overdue', icon: 'alert' },
  { id: 'completed', label: 'Completed', icon: 'check' },
  { id: 'projects', label: 'Projects', icon: 'archive' },
  // What your bots are on (goals, watches) and finished lately: not your own list, but where you look for it.
  { id: 'following', label: 'Following', icon: 'eye' },
]

// ---------------- dates: due is a local calendar day, YYYY-MM-DD ----------------

const pad = (n: number) => String(n).padStart(2, '0')
const iso = (d: Date) => `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`
const parse = (s: string) => { const [y, m, d] = s.split('-').map(Number); return new Date(y, m - 1, d) }
const addDays = (s: string, n: number) => { const d = parse(s); d.setDate(d.getDate() + n); return iso(d) }
const diffDays = (a: string, b: string) => Math.round((parse(a).getTime() - parse(b).getTime()) / 86_400_000)
const WEEKDAY = new Intl.DateTimeFormat(undefined, { weekday: 'long' })
const SHORT = new Intl.DateTimeFormat(undefined, { weekday: 'short', day: 'numeric', month: 'short' })
const LONG = new Intl.DateTimeFormat(undefined, { weekday: 'short', day: 'numeric', month: 'short', year: 'numeric' })
const plural = (n: number, one: string, many = one + 's') => `${n} ${n === 1 ? one : many}`

/** "Today", "Tomorrow", "Friday", "Mon 6 Jan"; the year only when it isn't this one. */
export function dayText(due: string, today: string) {
  const n = diffDays(due, today)
  if (n === 0) return 'Today'
  if (n === 1) return 'Tomorrow'
  if (n === -1) return 'Yesterday'
  if (n > 1 && n < 7) return WEEKDAY.format(parse(due))
  return (due.slice(0, 4) === today.slice(0, 4) ? SHORT : LONG).format(parse(due))
}

/** The next Monday after today (never today), and the coming Saturday. */
const nextMonday = (today: string) => { const w = parse(today).getDay(); return addDays(today, ((8 - w) % 7) || 7) }
const weekend = (today: string) => { const w = parse(today).getDay(); return addDays(today, w === 6 ? 7 : (6 - w)) }

function useToday() {
  const [today, setToday] = useState(() => iso(new Date()))
  useEffect(() => { const t = setInterval(() => setToday(iso(new Date())), 60_000); return () => clearInterval(t) }, [])
  return today
}

// ---------------- what a task is, at a glance ----------------

const isOpen = (t: Task) => t.status !== 'done'
const isOverdue = (t: Task, today: string) => isOpen(t) && !!t.due && t.due < today
const PRIORITY_RANK = { high: 0, normal: 1, low: 2 } as const
const byUrgency = (a: Task, b: Task) =>
  PRIORITY_RANK[a.priority] - PRIORITY_RANK[b.priority] || (a.due || '9999').localeCompare(b.due || '9999') || a.id - b.id
const lastDone = (t: Task) => t.completed.length ? Math.max(...t.completed) : 0
const REPEAT_TEXT = { none: 'Doesn’t repeat', daily: 'Every day', weekly: 'Every week', monthly: 'Every month' } as const
const SOURCE_ICON: Record<TaskSource['kind'], string> = { message: 'chat', meeting: 'mic', email: 'inbox', memory: 'memory', routine: 'clock', goal: 'pin', project: 'archive' }
const SOURCE_KIND: Record<TaskSource['kind'], string> = { message: 'Message', meeting: 'Meeting', email: 'Email', memory: 'Memory', routine: 'Routine', goal: 'Goal', project: 'Project answer' }

type Group = { key: string; title: string; tone?: 'overdue'; tasks: Task[] }

function inView(view: View, t: Task, today: string): boolean {
  switch (view) {
    case 'all': return isOpen(t)
    case 'today': return isOpen(t) && !!t.due && t.due <= today
    case 'upcoming': return isOpen(t) && !!t.due && t.due > today
    case 'waiting': return t.status === 'waiting'
    case 'overdue': return isOverdue(t, today)
    case 'completed': return t.status === 'done' || t.completed.length > 0
    default: return false
  }
}

function groupsFor(view: View, list: Task[], today: string): Group[] {
  const out: Group[] = []
  const add = (key: string, title: string, tasks: Task[], tone?: 'overdue') => { if (tasks.length) out.push({ key, title, tasks, tone }) }
  if (view === 'completed') {
    const done = list.filter(t => t.status === 'done').sort((a, b) => lastDone(b) - lastDone(a))
    const dayOf = (t: Task) => lastDone(t) ? iso(new Date(lastDone(t) * 1000)) : ''
    add('done-today', 'Today', done.filter(t => dayOf(t) === today))
    add('done-yesterday', 'Yesterday', done.filter(t => dayOf(t) === addDays(today, -1)))
    add('done-earlier', 'Earlier', done.filter(t => dayOf(t) !== today && dayOf(t) !== addDays(today, -1)))
    add('repeats', 'Repeating, done before', list.filter(t => t.status !== 'done').sort((a, b) => lastDone(b) - lastDone(a)))
    return out
  }
  const sorted = [...list].sort(byUrgency)
  if (view === 'upcoming') {
    const byDay = new Map<string, Task[]>()
    const later: Task[] = []
    for (const t of sorted.sort((a, b) => a.due.localeCompare(b.due) || byUrgency(a, b))) {
      if (diffDays(t.due, today) <= 7) byDay.set(t.due, [...(byDay.get(t.due) ?? []), t])
      else later.push(t)
    }
    for (const [day, tasks] of byDay) add(day, dayText(day, today), tasks)
    add('later', 'Later', later)
    return out
  }
  if (view === 'overdue' || view === 'waiting') { add(view, view === 'overdue' ? 'Overdue' : 'Waiting on someone', sorted, view === 'overdue' ? 'overdue' : undefined); return out }
  add('overdue', 'Overdue', sorted.filter(t => t.due && t.due < today), 'overdue')
  add('today', 'Today', sorted.filter(t => t.due === today))
  if (view === 'all') {
    add('tomorrow', 'Tomorrow', sorted.filter(t => t.due && diffDays(t.due, today) === 1))
    add('week', 'Next 7 days', sorted.filter(t => t.due && diffDays(t.due, today) > 1 && diffDays(t.due, today) <= 7))
    add('later', 'Later', sorted.filter(t => t.due && diffDays(t.due, today) > 7))
    add('none', 'No date', sorted.filter(t => !t.due))
  }
  return out
}

// ---------------- the page ----------------

type Open = { id: number } | { id: 'new'; project: number | null } | null
type Toast = { text: string; undo?: () => void; key: number }

export function TasksView({ bots, chats, onSource, openChat, initial, initialProject, librarySource }: Props) {
  const today = useToday()
  const [view, setView] = useState<View>(initial === 'projects' || initial === 'today' || initial === 'following' ? initial : initial === 'finished' ? 'following' : 'all')
  const [open, setOpen] = useState<Open>(typeof initial === 'number' ? { id: initial } : null)
  const [lastProject, setLastProject] = useState(initialProject)
  const [query, setQuery] = useState('')
  const [who, setWho] = useState<'any' | 'me' | number>('any')
  const [project, setProject] = useState<'any' | 'none' | number>('any')
  const [toast, setToast] = useState<Toast | null>(null)
  const ids = { tabs: useId(), panel: useId(), detailHead: useId() }

  const load = useLoad(() => Promise.all([listTasks(), listProjects()]), [], 30_000)
  // Kept here too, so what you just did shows at once; each answer from the server replaces it.
  const [local, setLocal] = useState<{ tasks: Task[]; projects: Project[] } | null>(null)
  useEffect(() => { if (load.data) setLocal({ tasks: load.data[0], projects: load.data[1] }) }, [load.data])
  const tasks = local?.tasks ?? null
  const projects = local?.projects ?? []
  const reload = () => { void load.reload() }

  useEffect(() => {
    if (!toast) return
    const t = setTimeout(() => setToast(null), toast.undo ? 8000 : 5000)
    return () => clearTimeout(t)
  }, [toast])
  const say = (text: string, undo?: () => void) => setToast({ text, undo, key: Date.now() })

  const put = (t: Task) => setLocal(l => l && { ...l, tasks: l.tasks.some(x => x.id === t.id) ? l.tasks.map(x => x.id === t.id ? t : x) : [...l.tasks, t] })
  const save = async (patch: Partial<Task>): Promise<Task> => {
    const saved = await saveTask(patch, today)
    put(saved)
    reload()
    return saved
  }

  const complete = async (t: Task) => {
    // Shown as done at once; put back if the server says no.
    setLocal(l => l && { ...l, tasks: l.tasks.map(x => x.id === t.id ? { ...x, status: 'done' } : x) })
    try {
      const saved = await save({ id: t.id, updated_at: t.updated_at, status: 'done' })
      if (t.repeat !== 'none' && saved.status !== 'done') say(`“${t.title}” done. ${saved.due ? `Next: ${dayText(saved.due, today)}.` : 'It comes back on its own.'}`)
      else say(`“${t.title}” done.`, () => { void reopen(saved, true) })
    } catch (e) {
      put(t)
      void tell(`Couldn’t mark “${t.title}” done: ${e}`)
    }
  }
  const reopen = async (t: Task, quiet = false) => {
    try {
      const saved = await save({ id: t.id, updated_at: t.updated_at, status: 'open' })
      if (!quiet) say(`“${t.title}” is open again.`)
      return saved
    } catch (e) { void tell(`Couldn’t reopen “${t.title}”: ${e}`) }
  }
  const reschedule = async (t: Task, due: string) => {
    try {
      const saved = await save({ id: t.id, updated_at: t.updated_at, due })
      say(due ? `“${t.title}” moved to ${dayText(due, today)}.` : `“${t.title}” has no date now.`, () => { void save({ id: t.id, updated_at: saved.updated_at, due: t.due }).catch(e => tell(String(e))) })
    } catch (e) { void tell(`Couldn’t move “${t.title}”: ${e}`) }
  }
  const remove = async (t: Task): Promise<boolean> => {
    if (!await ask(`Delete “${t.title}”? Its checklist and completion history go too. This can’t be undone.`, 'Delete task', true)) return false
    try {
      await invoke<null>('task_delete', { id: t.id })
      setLocal(l => l && { ...l, tasks: l.tasks.filter(x => x.id !== t.id) })
      say(`“${t.title}” deleted.`)
      reload()
      return true
    } catch (e) { void tell(`Couldn’t delete “${t.title}”: ${e}`); return false }
  }

  const botName = (id: number) => bots.find(b => b.id === id)?.name ?? `Bot ${id}`
  const projectName = (id: number) => projects.find(p => p.id === id)?.name ?? 'A project'

  // What the filters let through, before the view picks its part.
  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase()
    return (tasks ?? []).filter(t =>
      (!q || t.title.toLowerCase().includes(q) || t.notes.toLowerCase().includes(q) || t.steps.some(s => s.text.toLowerCase().includes(q)))
      && (who === 'any' || (who === 'me' ? t.bot_id == null : t.bot_id === who))
      && (project === 'any' || (project === 'none' ? t.project_id == null : t.project_id === project)))
  }, [tasks, query, who, project])
  const counts = useMemo(() => Object.fromEntries(VIEWS.map(v => [v.id,
    v.id === 'projects' ? projects.filter(p => !p.archived).length
      : v.id === 'completed' ? filtered.filter(t => inView('completed', t, today)).length
      : filtered.filter(t => inView(v.id, t, today)).length])) as Record<View, number>, [filtered, projects, today])
  const groups = useMemo(() => groupsFor(view, filtered.filter(t => inView(view, t, today)), today), [view, filtered, today])

  // The detail closes back to the row you came from.
  const returnTo = useRef<number | null>(null)
  const openTask = (id: number) => { returnTo.current = id; setOpen({ id }) }
  const newTask = (projectId: number | null = null) => { returnTo.current = null; setOpen({ id: 'new', project: projectId }) }
  const closeDetail = () => {
    setOpen(null)
    const back = returnTo.current
    requestAnimationFrame(() => {
      const el = back != null ? document.querySelector<HTMLElement>(`[data-task="${back}"] .task-open`) : document.querySelector<HTMLElement>('[data-testid="tasks-new"]')
      el?.focus({ preventScroll: false })
    })
  }

  // Opened at Following's finished goals: only the first time it shows.
  const [atFinished, setAtFinished] = useState(initial === 'finished')
  const selectView = (v: View) => { setView(v); setAtFinished(false); if (open) setOpen(null) }
  const onTabKey = (e: ReactKeyboardEvent, index: number) => {
    const n = VIEWS.length
    const next = e.key === 'Home' ? 0 : e.key === 'End' ? n - 1 : e.key === 'ArrowRight' ? (index + 1) % n : e.key === 'ArrowLeft' ? (index + n - 1) % n : -1
    if (next < 0) return
    e.preventDefault()
    selectView(VIEWS[next].id)
    document.getElementById(`${ids.tabs}-${VIEWS[next].id}`)?.focus()
  }

  const openedTask = open && open.id !== 'new' ? tasks?.find(t => t.id === open.id) ?? null : null
  const missing = open && open.id !== 'new' && tasks && !openedTask
  const detail = open && tasks ? (
    missing ? (
      <section className="task-detail" aria-labelledby={ids.detailHead} data-testid="task-editor">
        <div className="task-detail-top">
          <button type="button" className="btn btn-ghost btn-sm task-back" onClick={closeDetail}><Icon name="chevron" size={14} className="flip" />Back</button>
        </div>
        <h2 id={ids.detailHead} tabIndex={-1} className="task-detail-title">This task is gone</h2>
        <p className="hint">It may have been deleted. Nothing else changed.</p>
      </section>
    ) : (
      <TaskEditor reload={reload} key={open.id === 'new' ? `new-${open.project}` : open.id} headingId={ids.detailHead}
        task={openedTask} presetProject={open.id === 'new' ? open.project : null}
        presetDue={open.id === 'new' ? (view === 'today' ? today : view === 'upcoming' ? addDays(today, 1) : '') : ''}
        tasks={tasks} projects={projects} bots={bots} chats={chats} today={today}
        onSource={onSource} onClose={closeDetail}
        onSave={async patch => {
          const saved = await save(patch)
          if (open.id === 'new') { returnTo.current = saved.id; say(`“${saved.title}” added.`) }
          else say('Saved.')
          closeDetail()
        }}
        onComplete={t => { void complete(t); closeDetail() }}
        onReopen={reopen}
        onDelete={async t => { if (await remove(t)) { returnTo.current = null; closeDetail() } }} />
    )
  ) : null


  return (
    <div className={'tasks' + (open ? ' has-detail' : '')} data-testid="tasks" data-view={view}>
      <header className="tasks-head">
        <div className="tasks-head-text">
          <h1 className="display">Tasks</h1>
          <p className="lead">Your own list. A bot you assign a task to only keeps it with its work; ask in a project to hand something over.</p>
        </div>
        <div className="tasks-head-actions">
          <button type="button" className="btn btn-primary" onClick={() => newTask(null)} data-testid="tasks-new">
            <Icon name="plus" size={15} />New task
          </button>
        </div>
      </header>

      <div className="tasks-tabs" role="tablist" aria-label="Task views" data-testid="tasks-tabs">
        {VIEWS.map((v, i) => (
          <button key={v.id} id={`${ids.tabs}-${v.id}`} type="button" role="tab" aria-selected={view === v.id} aria-controls={ids.panel}
            tabIndex={view === v.id ? 0 : -1} className={'tasks-tab' + (view === v.id ? ' on' : '') + (v.id === 'overdue' && counts.overdue ? ' alert' : '')}
            onClick={() => selectView(v.id)} onKeyDown={e => onTabKey(e, i)} data-testid={`tasks-tab-${v.id}`}>
            <Icon name={v.icon} size={14} />
            <span>{v.label}</span>
            {tasks && counts[v.id] > 0 && <span className="tasks-tab-count" aria-label={`, ${counts[v.id]}`}>{counts[v.id]}</span>}
          </button>
        ))}
      </div>

      <div id={ids.panel} role="tabpanel" aria-labelledby={`${ids.tabs}-${view}`} className="tasks-panel">
        {view === 'following' ? open ? detail : <FollowingView openChat={openChat} at={atFinished ? 'finished' : undefined} />
        : view === 'projects' ? (
          open ? detail : tasks ? (
            <ProjectsView librarySource={librarySource} initialProject={lastProject} bots={bots} chats={chats} projects={projects} tasks={tasks} reload={reload}
              openTask={id => { setLastProject(tasks.find(t => t.id === id)?.project_id ?? undefined); openTask(id) }} newTask={id => { setLastProject(id); newTask(id) }} onSource={onSource} />
          ) : load.error ? <Failed error={load.error} retry={reload} /> : <LoadingRows label="Loading projects" />
        ) : (
          <div className={'tasks-split' + (open ? ' open' : '')}>
            <div className="tasks-main">
              <Filters query={query} setQuery={setQuery} who={who} setWho={setWho} project={project} setProject={setProject} bots={bots} projects={projects} />
              {view !== 'completed' && <QuickAdd view={view} today={today} onAdd={async title => {
                const due = view === 'today' || view === 'overdue' ? today : view === 'upcoming' ? addDays(today, 1) : ''
                const saved = await save({ title, due, status: view === 'waiting' ? 'waiting' : 'open',
                  project_id: typeof project === 'number' ? project : null })
                say(`“${saved.title}” added${saved.due ? ` for ${dayText(saved.due, today).toLowerCase()}` : ''}.`)
              }} />}
              {!tasks ? load.error ? <Failed error={load.error} retry={reload} /> : <LoadingRows label="Loading tasks" />
                : !groups.length ? <EmptyView view={view} filteredOut={filtered.length !== tasks.length} onNew={() => newTask(null)} />
                : groups.map(g => (
                  <TaskGroup key={g.key} group={g}>
                    {g.tasks.map(t => (
                      <TaskRow key={t.id} t={t} tasks={tasks} today={today} selected={open?.id === t.id} view={view}
                        botName={botName} projectName={projectName}
                        onOpen={() => openTask(t.id)} onToggle={() => { void (t.status === 'done' ? reopen(t) : complete(t)) }}
                        onReschedule={due => { void reschedule(t, due) }} />
                    ))}
                  </TaskGroup>
                ))}
            </div>
            {detail}
          </div>
        )}
      </div>

      <div className="tasks-toast-wrap" role="status" aria-live="polite" data-testid="tasks-status">
        {toast && (
          <div className="tasks-toast" key={toast.key}>
            <span>{toast.text}</span>
            {toast.undo && <button type="button" className="tasks-toast-undo" onClick={() => { toast.undo?.(); setToast(null) }} data-testid="tasks-undo">Undo</button>}
            <button type="button" className="tasks-toast-x" aria-label="Dismiss" onClick={() => setToast(null)}><Icon name="x" size={13} /></button>
          </div>
        )}
      </div>
    </div>
  )
}

// ---------------- filters and quick add ----------------

function Filters({ query, setQuery, who, setWho, project, setProject, bots, projects }: {
  query: string; setQuery: (q: string) => void
  who: 'any' | 'me' | number; setWho: (w: 'any' | 'me' | number) => void
  project: 'any' | 'none' | number; setProject: (p: 'any' | 'none' | number) => void
  bots: Bot[]; projects: Project[]
}) {
  const live = projects.filter(p => !p.archived || p.id === project)
  return (
    <div className="tasks-filters" role="search" aria-label="Filter tasks">
      <label className="tasks-search">
        <Icon name="search" size={14} />
        <input className="input" type="search" value={query} onChange={e => setQuery(e.target.value)} placeholder="Search tasks"
          aria-label="Search tasks" data-testid="tasks-search" />
      </label>
      <select className="select tasks-filter" aria-label="Assigned to" value={String(who)} data-testid="tasks-filter-bot"
        onChange={e => setWho(e.target.value === 'any' || e.target.value === 'me' ? e.target.value : Number(e.target.value))}>
        <option value="any">Anyone</option>
        <option value="me">Me</option>
        {bots.map(b => <option key={b.id} value={b.id}>{b.name}</option>)}
      </select>
      <select className="select tasks-filter" aria-label="Project" value={String(project)} data-testid="tasks-filter-project"
        onChange={e => setProject(e.target.value === 'any' || e.target.value === 'none' ? e.target.value : Number(e.target.value))}>
        <option value="any">All projects</option>
        <option value="none">No project</option>
        {live.map(p => <option key={p.id} value={p.id}>{p.name}{p.archived ? ' (archived)' : ''}</option>)}
      </select>
    </div>
  )
}

function QuickAdd({ view, today, onAdd }: { view: View; today: string; onAdd: (title: string) => Promise<void> }) {
  const [text, setText] = useState('')
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const when = view === 'today' || view === 'overdue' ? 'today' : view === 'upcoming' ? dayText(addDays(today, 1), today).toLowerCase() : ''
  return (
    <form className="tasks-quick" onSubmit={async e => {
      e.preventDefault()
      const title = text.trim()
      if (!title || busy) return
      setBusy(true); setError(null)
      try { await onAdd(title); setText('') } catch (err) { setError(String(err)) } finally { setBusy(false) }
    }}>
      <span className="tasks-quick-icon" aria-hidden="true"><Icon name="plus" size={15} /></span>
      <input className="tasks-quick-input" value={text} onChange={e => setText(e.target.value)} disabled={busy}
        placeholder={when ? `Add a task for ${when}` : view === 'waiting' ? 'Add something you’re waiting on' : 'Add a task'}
        aria-label="Quick add a task" data-testid="tasks-quick-add" />
      {text.trim() && <button className="btn btn-sm btn-primary" disabled={busy} data-testid="tasks-quick-add-submit">Add</button>}
      {error && <p className="tasks-quick-error" role="alert">{error}</p>}
    </form>
  )
}

// ---------------- the list ----------------

function TaskGroup({ group, children }: { group: Group; children: ReactNode }) {
  const id = useId()
  return (
    <section className={'tasks-group' + (group.tone ? ' ' + group.tone : '')} aria-labelledby={id} data-testid="tasks-group" data-group={group.key}>
      <h2 id={id} className="tasks-group-head"><span>{group.title}</span><span className="tasks-group-count">{group.tasks.length}</span></h2>
      <ul className="tasks-list">{children}</ul>
    </section>
  )
}

function TaskRow({ t, tasks, today, selected, view, botName, projectName, onOpen, onToggle, onReschedule }: {
  t: Task; tasks: Task[]; today: string; selected: boolean; view: View
  botName: (id: number) => string; projectName: (id: number) => string
  onOpen: () => void; onToggle: () => void; onReschedule: (due: string) => void
}) {
  const done = t.status === 'done'
  const blockers = t.depends_on.map(id => tasks.find(x => x.id === id)).filter((x): x is Task => !!x && x.status !== 'done' && (x.repeat === 'none' || !x.completed.length))
  const stepsDone = t.steps.filter(s => s.done).length
  const overdue = isOverdue(t, today)
  const showRepeatHistory = view === 'completed' && !done
  return (
    <li className={'task-row' + (done ? ' done' : '') + (selected ? ' selected' : '') + ` prio-${t.priority}`}
      data-testid="task-row" data-task={t.id} data-status={t.status}>
      {showRepeatHistory ? (
        <span className="task-check repeat" aria-hidden="true"><Icon name="retry" size={13} /></span>
      ) : (
        <button type="button" role="checkbox" aria-checked={done} className="task-check" onClick={onToggle} data-testid="task-check"
          aria-label={done ? `Reopen “${t.title}”` : `Mark “${t.title}” done`} title={done ? 'Reopen' : 'Mark done'}>
          <Icon name="check" size={13} />
        </button>
      )}
      <button type="button" className="task-open" onClick={onOpen} aria-current={selected || undefined} data-testid="task-open">
        <span className="task-title">
          {t.priority === 'high' && <span className="task-prio" aria-label="High priority" title="High priority">!</span>}
          {t.title || 'Untitled task'}
        </span>
        <span className="task-meta">
          {showRepeatHistory ? <span className="task-chip">Done {plural(t.completed.length, 'time')} · last {fullTime(lastDone(t))}</span>
            : done ? lastDone(t) > 0 && <span className="task-chip">Done {fullTime(lastDone(t))}</span>
            : t.due && <span className={'task-chip due' + (overdue ? ' overdue' : t.due === today ? ' today' : '')}>
              <Icon name="clock" size={12} />{overdue ? `${dayText(t.due, today)} · ${plural(diffDays(today, t.due), 'day')} late` : dayText(t.due, today)}
            </span>}
          {t.status === 'waiting' && <StateLabel tone="waiting">Waiting</StateLabel>}
          {!done && blockers.length > 0 && <StateLabel tone="blocked">Blocked by {blockers.length === 1 ? `“${cut(blockers[0].title, 28)}”` : plural(blockers.length, 'task')}</StateLabel>}
          {t.repeat !== 'none' && <span className="task-chip"><Icon name="retry" size={12} />{REPEAT_TEXT[t.repeat]}</span>}
          {t.steps.length > 0 && <span className="task-chip"><Icon name="check" size={12} />{stepsDone}/{t.steps.length}</span>}
          {t.priority === 'low' && <span className="task-chip">Low priority</span>}
          {t.project_id != null && <span className="task-chip"><Icon name="archive" size={12} />{projectName(t.project_id)}</span>}
          {t.source && <span className="task-chip"><Icon name={SOURCE_ICON[t.source.kind]} size={12} />{cut(t.source.label || SOURCE_KIND[t.source.kind], 32)}</span>}
          {t.bot_id != null && <span className="task-chip bot"><Avatar id={t.bot_id} name={botName(t.bot_id)} size={16} still />{botName(t.bot_id)}</span>}
        </span>
      </button>
      {!done && <Snooze t={t} today={today} onPick={onReschedule} />}
    </li>
  )
}

const cut = (s: string, n: number) => s.length > n ? s.slice(0, n - 1).trimEnd() + '…' : s

/** Snooze or reschedule: a few likely days, or any date. */
function Snooze({ t, today, onPick }: { t: Task; today: string; onPick: (due: string) => void }) {
  const [open, setOpen] = useState(false)
  const box = useRef<HTMLDivElement>(null)
  const menuId = useId()
  useEffect(() => {
    if (!open) return
    const away = (e: PointerEvent) => { if (!box.current?.contains(e.target as Node)) setOpen(false) }
    document.addEventListener('pointerdown', away)
    requestAnimationFrame(() => box.current?.querySelector<HTMLElement>('[role=menuitem]')?.focus())
    return () => document.removeEventListener('pointerdown', away)
  }, [open])
  const close = () => { setOpen(false); box.current?.querySelector<HTMLElement>('.task-snooze')?.focus() }
  const pick = (due: string) => { close(); if (due !== t.due) onPick(due) }
  const options: { id: string; label: string; due: string }[] = [
    { id: 'today', label: 'Today', due: today },
    { id: 'tomorrow', label: 'Tomorrow', due: addDays(today, 1) },
    { id: 'weekend', label: 'This weekend', due: weekend(today) },
    { id: 'next-week', label: 'Next week', due: nextMonday(today) },
  ].filter(o => o.due !== t.due)
  return (
    <div className="task-snooze-wrap" ref={box} onKeyDown={e => {
      if (!open) return
      if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); close() }
      if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
        e.preventDefault()
        const items = [...(box.current?.querySelectorAll<HTMLElement>('[role=menuitem]') ?? [])]
        const i = items.indexOf(document.activeElement as HTMLElement)
        items[(i + (e.key === 'ArrowDown' ? 1 : items.length - 1)) % items.length]?.focus()
      }
    }}>
      <button type="button" className="task-snooze" aria-haspopup="menu" aria-expanded={open} aria-controls={open ? menuId : undefined}
        aria-label={`Reschedule “${t.title}”`} title="Snooze or reschedule" onClick={() => setOpen(o => !o)} data-testid="task-snooze">
        <Icon name="clock" size={15} />
      </button>
      {open && (
        <div className="task-menu" role="menu" id={menuId} aria-label={`Reschedule “${t.title}”`} data-testid="task-snooze-menu">
          {options.map(o => (
            <button key={o.id} type="button" role="menuitem" tabIndex={-1} onClick={() => pick(o.due)} data-testid={`task-snooze-${o.id}`}>
              <span>{o.label}</span><small>{SHORT.format(parse(o.due))}</small>
            </button>
          ))}
          <label className="task-menu-date">
            <span>Pick a date</span>
            <input type="date" className="input" min={today} defaultValue={t.due || ''} data-testid="task-snooze-date"
              onChange={e => { if (e.target.value) pick(e.target.value) }} />
          </label>
          {t.due && <button type="button" role="menuitem" tabIndex={-1} className="task-menu-clear" onClick={() => pick('')} data-testid="task-snooze-clear">
            <span>Remove the date</span>
          </button>}
        </div>
      )}
    </div>
  )
}

function EmptyView({ view, filteredOut, onNew }: { view: View; filteredOut: boolean; onNew: () => void }) {
  const text: Record<View, [string, string]> = {
    all: ['Nothing on your list', 'Add what you need to do. Give it a date and it shows up in Today when it’s due.'],
    today: ['Nothing due today', 'Tasks due today, and any that are late, collect here.'],
    upcoming: ['Nothing coming up', 'Tasks with a date after today show here, day by day.'],
    waiting: ['Not waiting on anyone', 'Mark a task as waiting when it’s in someone else’s hands.'],
    overdue: ['Nothing late', 'You’re on top of things.'],
    completed: ['Nothing done yet', 'What you finish, and every time a repeating task was done, shows here.'],
    projects: ['', ''], following: ['', ''],
  }
  const [title, desc] = filteredOut ? ['No tasks match', 'Try another search, person or project.'] : text[view]
  return (
    <div className="tasks-empty" data-testid="tasks-empty">
      <span className="tasks-empty-icon" aria-hidden="true"><Icon name={filteredOut ? 'search' : view === 'overdue' ? 'check' : 'inbox'} size={20} /></span>
      <h3>{title}</h3>
      <p>{desc}</p>
      {!filteredOut && view !== 'completed' && view !== 'overdue' && <button type="button" className="btn btn-sm" onClick={onNew}><Icon name="plus" size={14} />New task</button>}
    </div>
  )
}

function Failed({ error, retry }: { error: string; retry: () => void }) {
  return (
    <div className="tasks-failed" role="alert" data-testid="tasks-error">
      <span>Couldn’t load your tasks: <span className="selectable">{error}</span></span>
      <button type="button" className="btn btn-sm" onClick={retry}>Try again</button>
    </div>
  )
}

// ---------------- one task: view and edit ----------------

type Draft = {
  title: string; notes: string; due: string; priority: Task['priority']; waiting: boolean; repeat: Task['repeat']
  steps: { text: string; done: boolean }[]; depends_on: number[]; bot_id: number | null; project_id: number | null
}
const draftOf = (t: Task | null, project: number | null, due: string): Draft => t ? {
  title: t.title, notes: t.notes, due: t.due, priority: t.priority, waiting: t.status === 'waiting', repeat: t.repeat,
  steps: t.steps.map(s => ({ ...s })), depends_on: [...t.depends_on], bot_id: t.bot_id, project_id: t.project_id,
} : { title: '', notes: '', due, priority: 'normal', waiting: false, repeat: 'none', steps: [], depends_on: [], bot_id: null, project_id: project }

function TaskEditor({ reload, task, presetProject, presetDue, tasks, projects, bots, chats, today, headingId, onSource, onClose, onSave, onComplete, onReopen, onDelete }: {
  reload: () => void; task: Task | null; presetProject: number | null; presetDue: string; tasks: Task[]; projects: Project[]; bots: Bot[]; chats: Chat[]; today: string
  headingId: string; onSource: (s: TaskSource) => void; onClose: () => void
  onSave: (patch: Partial<Task>) => Promise<void>; onComplete: (t: Task) => void; onReopen: (t: Task) => Promise<Task | undefined>; onDelete: (t: Task) => Promise<void>
}) {
  const [revision, setRevision] = useState(task?.updated_at)
  const [initial] = useState(() => draftOf(task, presetProject, presetDue))
  const [d, setD] = useState<Draft>(initial)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [note, setNote] = useState<string | null>(null)
  const [newStep, setNewStep] = useState('')
  const titleRef = useRef<HTMLInputElement>(null)
  const headRef = useRef<HTMLHeadingElement>(null)
  const f = { title: useId(), notes: useId(), due: useId(), prio: useId(), repeat: useId(), bot: useId(), project: useId(), steps: useId(), deps: useId() }
  const set = <K extends keyof Draft>(k: K, v: Draft[K]) => setD(x => ({ ...x, [k]: v }))
  const dirty = JSON.stringify(d) !== JSON.stringify(initial)

  useEffect(() => { if (task) headRef.current?.focus({ preventScroll: true }); else titleRef.current?.focus() }, []) // eslint-disable-line react-hooks/exhaustive-deps

  const proj = d.project_id != null ? projects.find(p => p.id === d.project_id) ?? null : null
  // Only a project's members can hold its tasks; the server checks this too.
  const botChoices = proj ? bots.filter(b => proj.members.includes(b.id)) : bots
  // Keep the original recipient and draft visible if the project changes during review.
  const [assignment] = useState(() => {
    const member = proj && botChoices.find(b => b.id === task?.bot_id)
    return task && proj && member ? { task, project: proj, member } : null
  })
  const stale = task?.updated_at !== revision || !botChoices.some(b => b.id === assignment?.member.id)
  const depChoices = tasks.filter(x => x.id !== task?.id && x.project_id === d.project_id && !x.depends_on.includes(task?.id ?? -1))
  const blockers = d.depends_on.map(id => tasks.find(x => x.id === id)).filter((x): x is Task => !!x && x.status !== 'done' && (x.repeat === 'none' || !x.completed.length))
  const projectChoices = projects.filter(p => !p.archived || p.id === d.project_id)
  const chatName = (id?: number) => id == null ? '' : chats.find(c => c.chat_id === id)?.title || ''

  const changeProject = (id: number | null) => {
    const p = id != null ? projects.find(x => x.id === id) : null
    const keepBot = d.bot_id == null || !p || p.members.includes(d.bot_id)
    const deps = d.depends_on.filter(dep => tasks.find(t => t.id === dep)?.project_id === id)
    const notes: string[] = []
    if (!keepBot) notes.push(`${bots.find(b => b.id === d.bot_id)?.name ?? 'That bot'} isn’t in ${p?.name}, so it’s assigned to you now.`)
    if (deps.length !== d.depends_on.length) notes.push('Dependencies on tasks outside this project were removed.')
    setD(x => ({ ...x, project_id: id, bot_id: keepBot ? x.bot_id : null, depends_on: deps }))
    setNote(notes.join(' ') || null)
  }

  const addStep = () => {
    const text = newStep.trim()
    if (!text) return
    set('steps', [...d.steps, { text, done: false }])
    setNewStep('')
  }

  // Reopen changes only the status and history. Keep any unsaved edits, and advance
  // this draft's revision only when the server accepted the version it started from.
  const reopenHere = async (t: Task) => {
    setBusy(true)
    const saved = await onReopen({ ...t, updated_at: revision ?? t.updated_at })
    if (saved) setRevision(saved.updated_at)
    setBusy(false)
  }
  const submit = async () => {
    const title = d.title.trim()
    if (!title) { setError('Give the task a title.'); titleRef.current?.focus(); return }
    setBusy(true); setError(null)
    const patch: Partial<Task> = {
      title, notes: d.notes, due: d.due, priority: d.priority, repeat: d.repeat,
      steps: d.steps.filter(s => s.text.trim()).map(s => ({ text: s.text.trim(), done: s.done })),
      depends_on: d.depends_on, bot_id: d.bot_id, project_id: d.project_id,
    }
    if (task) {
      patch.id = task.id
      patch.updated_at = revision
      // Done stays done; otherwise waiting is a switch.
      if (task.status !== 'done') patch.status = d.waiting ? 'waiting' : 'open'
    } else patch.status = d.waiting ? 'waiting' : 'open'
    try { await onSave(patch) } catch (e) { setError(String(e)); setBusy(false) }
  }
  const leave = async () => { if (!dirty || await ask('Discard your changes to this task?', 'Discard', true)) onClose() }

  const done = task?.status === 'done'
  const history = [...(task?.completed ?? [])].sort((a, b) => b - a)

  return (
    <section className="task-detail" aria-labelledby={headingId} data-testid="task-editor" data-task-id={task?.id ?? 'new'}
      onKeyDown={e => { if (e.key === 'Escape' && !e.defaultPrevented && !document.querySelector('.ask-backdrop')) { e.preventDefault(); void leave() } }}>
      <div className="task-detail-top">
        <button type="button" className="btn btn-ghost btn-sm task-back" onClick={() => void leave()} data-testid="task-cancel">
          <Icon name="chevron" size={14} className="flip" />Back
        </button>
        {task && <span className="task-detail-state">
          {done ? <StateLabel tone="done">Done</StateLabel> : task.status === 'waiting' ? <StateLabel tone="waiting">Waiting</StateLabel>
            : blockers.length ? <StateLabel tone="blocked">Blocked</StateLabel> : isOverdue(task, today) ? <StateLabel tone="blocked">Overdue</StateLabel> : <StateLabel tone="neutral">Open</StateLabel>}
        </span>}
      </div>
      <h2 id={headingId} ref={headRef} tabIndex={-1} className="task-detail-title">{task ? 'Edit task' : 'New task'}</h2>

      <form className="task-form" noValidate onSubmit={e => { e.preventDefault(); void submit() }}>
        <label className="field-label" htmlFor={f.title}>
          <span>Task title</span>
          <input id={f.title} ref={titleRef} className="input task-title-input" value={d.title} onChange={e => set('title', e.target.value)}
            placeholder="What needs doing?" required aria-invalid={error === 'Give the task a title.' || undefined} data-testid="task-title" />
        </label>

        <div className="task-form-row">
          <div className="field-label">
            <label htmlFor={f.due}>Due date</label>
            <input id={f.due} type="date" className="input" value={d.due} onChange={e => set('due', e.target.value)} data-testid="task-due" />
            <div className="task-quick-dates" role="group" aria-label="Quick due dates">
              {[['Today', today], ['Tomorrow', addDays(today, 1)], ['Next week', nextMonday(today)]].map(([label, value]) => (
                <button key={label} type="button" className={'chip' + (d.due === value ? ' on' : '')} aria-pressed={d.due === value} onClick={() => set('due', value)}>{label}</button>
              ))}
              {d.due && <button type="button" className="chip" onClick={() => set('due', '')}>No date</button>}
            </div>
          </div>
          <label className="field-label" htmlFor={f.prio}>
            <span>Priority</span>
            <select id={f.prio} className="select" value={d.priority} onChange={e => set('priority', e.target.value as Task['priority'])} data-testid="task-priority">
              <option value="high">High</option>
              <option value="normal">Normal</option>
              <option value="low">Low</option>
            </select>
          </label>
        </div>

        <div className="task-form-row">
          <label className="field-label" htmlFor={f.repeat}>
            <span>Repeat</span>
            <select id={f.repeat} className="select" value={d.repeat} onChange={e => set('repeat', e.target.value as Task['repeat'])} data-testid="task-repeat">
              {(Object.keys(REPEAT_TEXT) as Task['repeat'][]).map(r => <option key={r} value={r}>{REPEAT_TEXT[r]}</option>)}
            </select>
            {d.repeat !== 'none' && <span className="hint">Marking it done moves it to its next date{d.due ? '' : ', counted from today'}.</span>}
          </label>
          {!done && (
            <label className="task-toggle">
              <input type="checkbox" checked={d.waiting} onChange={e => set('waiting', e.target.checked)} data-testid="task-waiting" />
              <span><b>Waiting on someone</b><small>It’s in someone else’s hands for now.</small></span>
            </label>
          )}
        </div>

        <label className="field-label" htmlFor={f.notes}>
          <span>Notes</span>
          <textarea id={f.notes} className="textarea" rows={3} value={d.notes} onChange={e => set('notes', e.target.value)} placeholder="Anything worth remembering" data-testid="task-notes" />
        </label>

        <fieldset className="task-fieldset">
          <legend id={f.steps}>Checklist{d.steps.length > 0 && <span className="task-legend-count">{d.steps.filter(s => s.done).length}/{d.steps.length}</span>}</legend>
          {d.steps.length > 0 && (
            <ul className="task-steps" aria-labelledby={f.steps}>
              {d.steps.map((s, i) => (
                <li key={i} className={'task-step' + (s.done ? ' done' : '')} data-testid="task-step">
                  {/* The label is its touch area on a phone. */}
                  <label className="task-step-check"><input type="checkbox" checked={s.done} aria-label={`Step ${i + 1} done`}
                    onChange={e => set('steps', d.steps.map((x, j) => j === i ? { ...x, done: e.target.checked } : x))} /></label>
                  <input className="task-step-text" value={s.text} aria-label={`Step ${i + 1}`}
                    onChange={e => set('steps', d.steps.map((x, j) => j === i ? { ...x, text: e.target.value } : x))} />
                  <button type="button" className="task-step-x" aria-label={`Remove step ${i + 1}`} onClick={() => set('steps', d.steps.filter((_, j) => j !== i))}>
                    <Icon name="x" size={13} />
                  </button>
                </li>
              ))}
            </ul>
          )}
          <div className="task-step-add">
            <input className="input" value={newStep} onChange={e => setNewStep(e.target.value)} placeholder="Add a step" aria-label="Add a step"
              onKeyDown={e => { if (e.key === 'Enter') { e.preventDefault(); addStep() } }} data-testid="task-step-add" />
            <button type="button" className="btn btn-sm" onClick={addStep} disabled={!newStep.trim()}>Add</button>
          </div>
        </fieldset>

        <div className="task-form-row">
          <label className="field-label" htmlFor={f.project}>
            <span>Project</span>
            <select id={f.project} className="select" value={d.project_id ?? ''} data-testid="task-project"
              onChange={e => changeProject(e.target.value ? Number(e.target.value) : null)}>
              <option value="">No project</option>
              {projectChoices.map(p => <option key={p.id} value={p.id}>{p.name}{p.archived ? ' (archived)' : ''}</option>)}
            </select>
          </label>
          <label className="field-label" htmlFor={f.bot}>
            <span>Assigned to</span>
            <select id={f.bot} className="select" value={d.bot_id ?? ''} data-testid="task-bot"
              onChange={e => set('bot_id', e.target.value ? Number(e.target.value) : null)}>
              <option value="">Me</option>
              {botChoices.map(b => <option key={b.id} value={b.id}>{b.name}</option>)}
              {d.bot_id != null && !botChoices.some(b => b.id === d.bot_id) && <option value={d.bot_id}>{bots.find(b => b.id === d.bot_id)?.name ?? `Bot ${d.bot_id}`} (not in this project)</option>}
            </select>
          </label>
        </div>
        {task && assignment && !dirty ? <TaskRequest task={stale ? assignment.task : task} p={proj ?? assignment.project} member={assignment.member} stale={stale} reload={reload} /> : <p className="task-assign-note" data-testid="task-assign-note">
          <Icon name="shield" size={13} />
          <span>{d.bot_id != null
            ? `This files the task with ${bots.find(b => b.id === d.bot_id)?.name ?? 'the bot'}. It won’t start working on it; ask in ${proj ? proj.name : 'a project'} to hand it over.`
            : proj ? `Only ${proj.name}’s members can be assigned its tasks.` : 'Assigning a bot only organizes the task. Handing work over happens in a project.'}</span>
        </p>}
        {note && <p className="hint warn" role="status"><Icon name="alert" size={13} />{note}</p>}

        <fieldset className="task-fieldset">
          <legend id={f.deps}>Depends on</legend>
          {depChoices.length === 0 ? <p className="hint">{proj ? `No other tasks in ${proj.name} to wait for.` : 'No other tasks outside projects to wait for.'} A task can only depend on tasks in the same project.</p> : (
            <ul className="task-deps" aria-labelledby={f.deps} data-testid="task-deps">
              {depChoices.sort(byUrgency).map(x => (
                <li key={x.id}>
                  <label className={x.status === 'done' ? 'done' : ''}>
                    <input type="checkbox" checked={d.depends_on.includes(x.id)} data-testid={`task-dep-${x.id}`}
                      onChange={e => set('depends_on', e.target.checked ? [...d.depends_on, x.id] : d.depends_on.filter(id => id !== x.id))} />
                    <span>{x.title}</span>
                    {x.status === 'done' && <small>Done</small>}
                  </label>
                </li>
              ))}
            </ul>
          )}
          {blockers.length > 0 && !done && <p className="hint">Waiting for {blockers.map(b => `“${b.title}”`).join(', ')} to be done first.</p>}
        </fieldset>

        {task?.source && (
          <div className="task-source">
            <span className="task-section-label">From</span>
            <button type="button" className="task-source-link" onClick={() => onSource(task.source!)} data-testid="task-source">
              <Icon name={SOURCE_ICON[task.source.kind]} size={15} />
              <span><b>{task.source.label || SOURCE_KIND[task.source.kind]}</b>
                <small>{SOURCE_KIND[task.source.kind]}{chatName(task.source.chat_id) ? ` · ${chatName(task.source.chat_id)}` : ''}{task.source.bot_id != null ? ` · ${bots.find(b => b.id === task.source!.bot_id)?.name ?? ''}` : ''}</small>
              </span>
              <Icon name="chevron" size={13} />
            </button>
          </div>
        )}

        {task && history.length > 0 && (
          <details className="task-history" data-testid="task-history">
            <summary><Icon name="history" size={14} />Completed {plural(history.length, 'time')}<Icon name="chevron" size={13} /></summary>
            <ol>{history.map((ts, i) => <li key={`${ts}-${i}`}><time dateTime={new Date(ts * 1000).toISOString()}>{fullTime(ts)}</time></li>)}</ol>
          </details>
        )}

        {error && <p className="tasks-form-error" role="alert" data-testid="task-error">{error}</p>}

        <div className="task-actions">
          {task && <button type="button" className="btn btn-ghost btn-danger" onClick={() => void onDelete(task)} disabled={busy} data-testid="task-delete">
            <Icon name="trash" size={14} />Delete
          </button>}
          <span className="grow" />
          {task && (done
            ? <button type="button" className="btn" onClick={() => void reopenHere(task)} disabled={busy} data-testid="task-reopen"><Icon name="retry" size={14} />Reopen</button>
            : <button type="button" className="btn" onClick={() => onComplete(task)} disabled={busy || dirty} title={dirty ? 'Save your changes first' : undefined} data-testid="task-complete">
              <Icon name="check" size={14} />{task.repeat !== 'none' ? 'Done for now' : 'Mark done'}
            </button>)}
          <button type="submit" className="btn btn-primary" disabled={busy} data-testid="task-save">{busy ? 'Saving…' : 'Save task'}</button>
        </div>
        {task && <p className="task-updated">Last changed {fullTime(task.updated_at)}</p>}
      </form>
    </section>
  )
}
