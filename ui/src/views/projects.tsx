// Projects, inside Tasks: a project is yours. It has an objective, a private memory, the chats you point at (only as
// references) and the bots you add as members. A member hears only what you send it here, explicitly: the objective,
// your request, any excerpt you attach, the saved answer you hand off (if any) and the project memory (only if you turned sharing on). No chat
// history, no other project, no tools. Every ask spends one reply from the project's budget, and every answer stays in
// the project's conversation, in order, so it can be handed on or turned into a task.
import { useEffect, useId, useMemo, useRef, useState, type FormEvent } from 'react'
import { inDesktop, invoke, remoteServer } from '../api'
import { ago, fullTime } from '../format'
import { LoadingRows, StateLabel, type Tone } from '../foundation'
import { Markdown } from '../markdown'
import { LOCAL, useLoad } from '../shared'
import { Avatar, Icon, Switch, ask } from '../ui'
import type { Bot, Chat } from '../types'
import { attachedSource as attached, choosingSource as choosing, type SourceChoice, askProject, projectHistory, saveProject, saveTask, type Project, type ProjectReply, type Task, type TaskSource } from '../work'
import type { ItemRef } from '../items'
import { SourcePicker } from './project-source'
import './projects.css'

type Props = {
  bots: Bot[]
  chats: Chat[]
  initialProject?: number
  librarySource?: ItemRef
  projects: Project[]
  tasks: Task[]
  reload: () => void
  openTask: (id: number) => void
  newTask: (projectId: number) => void
  onSource: (s: TaskSource) => void
}

const LOCAL_NAME = inDesktop && !remoteServer() ? 'This computer' : 'Web chat'
const chatName = (c: Chat) => c.chat_id === LOCAL ? LOCAL_NAME : c.title || `Chat ${c.chat_id}`
const plural = (n: number, one: string, many = one + 's') => `${n} ${n === 1 ? one : many}`
const err = (e: unknown) => String(e).replace(/^Error:\s*/, '')

/** The first line of an answer, plain, as a task title. */
function titleFrom(text: string, max = 90) {
  const line = text.split('\n').map(l => l.replace(/^\s{0,3}(#{1,6}|>|[-*+]|\d+\.)\s+/, '').replace(/[*_`~]+/g, '').trim()).find(Boolean) ?? ''
  return line.length > max ? line.slice(0, max - 1).trimEnd() + '…' : line
}

/** Whether a member can be asked now, and if not, why not (shown as it is). */
function blockedWhy(p: Project): string | null {
  if (p.archived) return 'This project is archived, so it’s read-only. Restore it to ask members again.'
  if (!p.members.length) return 'Add a member in Setup first. Bots only answer projects they’re members of.'
  if (p.budget <= 0) return 'Team asks are off: the reply budget is 0. Set a budget in Setup to ask members.'
  if (p.used >= p.budget) return `The reply budget is spent (${p.used} of ${p.budget}). Raise it in Setup to ask again.`
  return null
}

const TASK_TONE: Record<Task['status'], Tone> = { open: 'neutral', waiting: 'waiting', done: 'done' }
const TASK_STATE: Record<Task['status'], string> = { open: 'Open', waiting: 'Waiting', done: 'Done' }

// ---------------- the page ----------------

export function ProjectsView({ librarySource, initialProject, bots, chats, projects, tasks, reload, openTask, newTask, onSource }: Props) {
  const [showArchived, setShowArchived] = useState(false)
  const [selected, setSelected] = useState<number | 'new' | null>(initialProject ?? null)
  const listed = projects.filter(p => showArchived || !p.archived).sort((a, b) => Number(a.archived) - Number(b.archived) || b.updated_at - a.updated_at)
  const archivedCount = projects.filter(p => p.archived).length
  const current = typeof selected === 'number' ? projects.find(p => p.id === selected) ?? null : null
  const headId = useId()

  return (
    <div className={'proj' + (selected !== null ? ' has-detail' : '')} data-testid="projects">
      <aside className="proj-side" aria-labelledby={headId}>
        <div className="proj-side-head">
          <h2 id={headId}>Projects</h2>
          <button type="button" className="btn btn-primary btn-sm" onClick={() => setSelected('new')} data-testid="project-new">
            <Icon name="plus" size={14} />New project
          </button>
        </div>
        {librarySource && <p className="hint">Pick a project to preview your Library item. Nothing is attached yet.</p>}
        {listed.length ? (
          <ul className="proj-list" data-testid="project-list">
            {listed.map(p => {
              const open = tasks.filter(t => t.project_id === p.id && t.status !== 'done').length
              return (
                <li key={p.id}>
                  <button type="button" className={'proj-item' + (selected === p.id ? ' on' : '') + (p.archived ? ' archived' : '')}
                    aria-current={selected === p.id ? 'true' : undefined} onClick={() => setSelected(p.id)} data-testid={`project-item-${p.id}`}>
                    <span className="proj-item-name">{p.name || 'Untitled project'}</span>
                    <span className="proj-item-meta">
                      {p.archived ? 'Archived' : p.objective ? p.objective : 'No objective yet'}
                    </span>
                    <span className="proj-item-foot">
                      <span className="proj-faces" aria-label={p.members.length ? `${plural(p.members.length, 'member')}` : 'No members'}>
                        {p.members.slice(0, 4).map(id => <Avatar key={id} id={id} name={bots.find(b => b.id === id)?.name ?? `Bot ${id}`} size={18} still />)}
                        {!p.members.length && <span className="proj-dim">No members</span>}
                      </span>
                      {open > 0 && <span className="badge">{plural(open, 'open task')}</span>}
                    </span>
                  </button>
                </li>
              )
            })}
          </ul>
        ) : (
          <p className="hint proj-none">{projects.length ? 'Every project is archived.' : 'No projects yet. A project keeps an objective, its own memory and the bots you choose to work on it.'}</p>
        )}
        {archivedCount > 0 && (
          <label className="proj-archived-toggle">
            <Switch checked={showArchived} onChange={setShowArchived} label="Show archived projects" />
            <span>Show archived ({archivedCount})</span>
          </label>
        )}
      </aside>

      <section className="proj-main" aria-label={current ? current.name : selected === 'new' ? 'New project' : 'Project'}>
        {selected === 'new' ? (
          <ProjectForm onCancel={() => setSelected(null)} onSaved={p => { reload(); setSelected(p.id) }} />
        ) : current ? (
          <ProjectDetail librarySource={librarySource} key={current.id} project={current} bots={bots} chats={chats} tasks={tasks.filter(t => t.project_id === current.id)}
            reload={reload} openTask={openTask} newTask={newTask} onSource={onSource} back={() => setSelected(null)} />
        ) : (
          <div className="proj-pick">
            <span className="empty-icon" aria-hidden="true"><Icon name="branch" size={22} /></span>
            <h3>{projects.length ? 'Pick a project' : 'Start a project'}</h3>
            <p>Check the project details, any attached passage and your request before asking a member.</p>
            {!projects.length && <button type="button" className="btn btn-primary" onClick={() => setSelected('new')}>New project</button>}
          </div>
        )}
      </section>
    </div>
  )
}

// ---------------- a new project ----------------

function ProjectForm({ onCancel, onSaved }: { onCancel: () => void; onSaved: (p: Project) => void }) {
  const [name, setName] = useState('')
  const [objective, setObjective] = useState('')
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const nameRef = useRef<HTMLInputElement>(null)
  useEffect(() => { nameRef.current?.focus() }, [])
  const submit = (e: FormEvent) => {
    e.preventDefault()
    if (!name.trim()) { setError('Give the project a name.'); nameRef.current?.focus(); return }
    setBusy(true); setError(null)
    saveProject({ name: name.trim(), objective: objective.trim(), members: [], chats: [], memory: '', share_memory: false, budget: 10, archived: false })
      .then(onSaved, e => setError(err(e))).finally(() => setBusy(false))
  }
  return (
    <form className="proj-card proj-form" onSubmit={submit} data-testid="project-form" noValidate>
      <div className="proj-detail-top">
        <button type="button" className="btn btn-ghost btn-sm proj-back" onClick={onCancel}><Icon name="chevron" size={14} />Projects</button>
      </div>
      <h3 className="proj-title">New project</h3>
      <label className="field-label"><span>Project name</span>
        <input ref={nameRef} className="input" value={name} onChange={e => setName(e.target.value)} maxLength={120} required aria-invalid={!!error && !name.trim()} data-testid="project-name" />
      </label>
      <label className="field-label"><span>Objective</span>
        <textarea className="textarea" value={objective} onChange={e => setObjective(e.target.value)} rows={3} placeholder="What this project is for. Every member you ask sees this." data-testid="project-objective" />
      </label>
      <p className="hint">You choose members, memory sharing and a reply budget next. It starts with no members and a budget of 10 replies.</p>
      {error && <p className="error" role="alert">{error}</p>}
      <div className="proj-actions">
        <button type="button" className="btn" onClick={onCancel}>Cancel</button>
        <button type="submit" className="btn btn-primary" disabled={busy} data-testid="project-save">{busy ? 'Saving…' : 'Save project'}</button>
      </div>
    </form>
  )
}

// ---------------- one project ----------------

type Tab = 'team' | 'tasks' | 'setup'

function ProjectDetail({ librarySource, project: p, bots, chats, tasks, reload, openTask, newTask, onSource, back }: {
  librarySource?: ItemRef; project: Project; bots: Bot[]; chats: Chat[]; tasks: Task[]; reload: () => void
  openTask: (id: number) => void; newTask: (projectId: number) => void; onSource: (s: TaskSource) => void; back: () => void
}) {
  const [tab, setTab] = useState<Tab>('team')
  const history = useLoad(() => projectHistory(p.id), [p.id])
  const botName = (id: number) => bots.find(b => b.id === id)?.name ?? `Bot ${id}`
  const [error, setError] = useState<string | null>(null)
  const tabsId = useId()
  const openTasks = tasks.filter(t => t.status !== 'done').length

  const archive = async (archived: boolean) => {
    if (archived && !await ask(`Archive “${p.name}”? The project keeps its conversation, memory and tasks. Restore it to ask members again.`, 'Archive')) return
    setError(null)
    saveProject({ id: p.id, updated_at: p.updated_at, archived }).then(reload, e => setError(err(e)))
  }

  const tabs: { id: Tab; label: string; count?: number }[] = [
    { id: 'team', label: 'Team', count: history.data?.length },
    { id: 'tasks', label: 'Tasks', count: openTasks || undefined },
    { id: 'setup', label: 'Setup' },
  ]

  return (
    <div className="proj-detail" data-testid={`project-${p.id}`}>
      <div className="proj-detail-top">
        <button type="button" className="btn btn-ghost btn-sm proj-back" onClick={back}><Icon name="chevron" size={14} />Projects</button>
        <span className="proj-top-actions">
          {p.archived
            ? <button type="button" className="btn btn-sm" onClick={() => archive(false)} data-testid="project-restore"><Icon name="retry" size={14} />Restore</button>
            : <button type="button" className="btn btn-ghost btn-sm" onClick={() => archive(true)} data-testid="project-archive"><Icon name="archive" size={14} />Archive</button>}
        </span>
      </div>
      <header className="proj-head">
        <h3 className="proj-title">{p.name || 'Untitled project'}{p.archived && <span className="badge">Archived</span>}</h3>
        <p className={'proj-objective' + (p.objective ? '' : ' empty')}>{p.objective || 'No objective yet. Add one in Setup: members are told it with every request.'}</p>
        <Budget p={p} />
      </header>
      {error && <p className="error" role="alert">{error}</p>}

      <div className="segmented proj-tabs" role="tablist" aria-label="Project sections">
        {tabs.map(t => (
          <button key={t.id} type="button" role="tab" id={`${tabsId}-${t.id}`} aria-controls={`${tabsId}-${t.id}-panel`} aria-selected={tab === t.id}
            tabIndex={tab === t.id ? 0 : -1} className={tab === t.id ? 'on' : ''} onClick={() => setTab(t.id)} data-testid={`project-tab-${t.id}`}
            onKeyDown={e => {
              const i = tabs.findIndex(x => x.id === t.id), n = tabs.length
              const j = e.key === 'ArrowRight' ? (i + 1) % n : e.key === 'ArrowLeft' ? (i + n - 1) % n : e.key === 'Home' ? 0 : e.key === 'End' ? n - 1 : -1
              if (j < 0) return
              e.preventDefault(); setTab(tabs[j].id)
              document.getElementById(`${tabsId}-${tabs[j].id}`)?.focus()
            }}>
            {t.label}{t.count ? <span className="proj-tab-count">{t.count}</span> : null}
          </button>
        ))}
      </div>

      <div role="tabpanel" id={`${tabsId}-${tab}-panel`} aria-labelledby={`${tabsId}-${tab}`} className="proj-panel">
        {tab === 'team' && <Team librarySource={librarySource} p={p} bots={bots} botName={botName} history={history} reload={reload} openTask={openTask} tasks={tasks} goSetup={() => setTab('setup')} />}
        {tab === 'tasks' && <ProjectTasks p={p} tasks={tasks} botName={botName} openTask={openTask} newTask={newTask} />}
        {tab === 'setup' && <Setup p={p} bots={bots} chats={chats} reload={reload} onSource={onSource} />}
      </div>
    </div>
  )
}

function Budget({ p }: { p: Project }) {
  const off = p.budget <= 0
  const left = Math.max(0, p.budget - p.used)
  const pct = off ? 0 : Math.min(100, Math.round((p.used / p.budget) * 100))
  return (
    <div className={'proj-budget' + (off ? ' off' : left === 0 ? ' spent' : left <= Math.max(1, p.budget * 0.2) ? ' low' : '')} data-testid="project-budget">
      <span className="proj-budget-text">
        {off ? 'Team asks off (budget 0)' : <><b>{p.used}</b> of {plural(p.budget, 'reply', 'replies')} used · {left} left</>}
      </span>
      {!off && <span className="proj-meter" role="meter" aria-label="Replies used" aria-valuemin={0} aria-valuemax={p.budget} aria-valuenow={p.used}><i style={{ width: `${pct}%` }} /></span>}
    </div>
  )
}

// ---------------- the team: the conversation, the handoff and what gets sent ----------------

function Team({ librarySource, p, bots, botName, history, reload, openTask, tasks, goSetup }: {
  librarySource?: ItemRef; p: Project; bots: Bot[]; botName: (id: number) => string
  history: { data: ProjectReply[] | null; error: string | null; reload: () => Promise<void> }
  reload: () => void; openTask: (id: number) => void; tasks: Task[]; goSetup: () => void
}) {
  const replies = useMemo(() => [...(history.data ?? [])].sort((a, b) => a.created_at - b.created_at || a.id - b.id), [history.data])
  const members = p.members.filter(id => bots.some(b => b.id === id))
  const [botId, setBotId] = useState<number>(members[0] ?? 0)
  const [prompt, setPrompt] = useState('')
  const [parent, setParent] = useState<number | null>(null)
  const [source, setSource] = useState<SourceChoice>(() => librarySource ? { preview: librarySource } : null)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [made, setMade] = useState<Record<number, number>>({})
  const promptRef = useRef<HTMLTextAreaElement>(null)
  const endRef = useRef<HTMLDivElement>(null)
  const why = blockedWhy(p)
  const parentReply = parent != null ? replies.find(r => r.id === parent) ?? null : null
  const ids = { bot: useId(), prompt: useId(), shared: useId() }

  useEffect(() => { if (!members.includes(botId)) { setSource(null); setBotId(members[0] ?? 0) } }, [members.join(','), botId]) // eslint-disable-line react-hooks/exhaustive-deps

  const handOff = (r: ProjectReply) => {
    setParent(r.id)
    const next = members.find(id => id !== r.bot_id)
    if (next != null && botId === r.bot_id) { setSource(null); setBotId(next) }
    requestAnimationFrame(() => { promptRef.current?.focus(); promptRef.current?.scrollIntoView({ block: 'center', behavior: matchMedia('(prefers-reduced-motion: reduce)').matches ? 'auto' : 'smooth' }) })
  }

  const send = (e: FormEvent) => {
    e.preventDefault()
    if (why || busy || choosing(source)) return
    if (!botId) { setError('Choose a member to ask.'); return }
    if (!prompt.trim()) { setError('Write what you’re asking.'); promptRef.current?.focus(); return }
    setBusy(true); setError(null)
    askProject(p, botId, prompt.trim(), parent, undefined, attached(source))
      .then(() => { setPrompt(''); setParent(null); setSource(null); history.reload().then(() => endRef.current?.scrollIntoView({ block: 'nearest' })); reload() }, e => setError(err(e)))
      .finally(() => setBusy(false))
  }

  // An outcome becomes a task in this project, assigned to the member who wrote it, with its answer as notes.
  const toTask = (r: ProjectReply) => {
    const existing = tasks.find(t => t.id === r.task_id)?.id ?? made[r.id] ?? tasks.find(t => t.source?.kind === 'project' && t.source.key === `${p.id}:${r.id}`)?.id
    if (existing) { openTask(existing); return }
    const title = titleFrom(r.answer) || `Follow up on ${botName(r.bot_id)}’s answer`
    saveTask({ title, notes: Array.from(r.answer).slice(0, 10000).join(''), project_id: p.id,
      bot_id: members.includes(r.bot_id) ? r.bot_id : null,
      source: { kind: 'project', key: `${p.id}:${r.id}`, label: p.name, bot_id: r.bot_id } })
      .then(t => { setMade(m => ({ ...m, [r.id]: t.id })); reload(); openTask(t.id) }, e => setError(err(e)))
  }

  return (
    <div className="proj-team">
      <ol className="proj-convo" aria-label="Team conversation, oldest first" data-testid="project-conversation">
        {history.error && !history.data && <li className="proj-convo-note"><p className="error" role="alert">Couldn’t load the conversation: {history.error}</p><button type="button" className="btn btn-sm" onClick={() => history.reload()}>Try again</button></li>}
        {!history.data && !history.error && <li className="proj-convo-note"><LoadingRows label="Loading the conversation" /></li>}
        {history.data && !replies.length && (
          <li className="proj-convo-note proj-dim">No one has been asked yet. Each request and answer stays here, in order, for you to hand on or turn into tasks.</li>
        )}
        {replies.map(r => {
          const from = r.parent_id != null ? replies.find(x => x.id === r.parent_id) : null
          const taskId = tasks.find(t => t.id === r.task_id)?.id ?? made[r.id] ?? tasks.find(t => t.source?.kind === 'project' && t.source.key === `${p.id}:${r.id}`)?.id
          return (
            <li key={r.id} id={`project-reply-${r.id}`} className={'proj-turn' + (parent === r.id ? ' handing' : '')} data-testid={`project-reply-${r.id}`}>
              <div className="proj-ask">
                <span className="proj-who">You asked <b>{botName(r.bot_id)}</b></span>
                <time dateTime={new Date(r.created_at * 1000).toISOString()} title={fullTime(r.created_at)}>{ago(r.created_at)}</time>
                {r.parent_id != null && (
                  <a className="proj-from" href={`#project-reply-${r.parent_id}`}>
                    <Icon name="branch" size={12} />Building on {from ? `${botName(from.bot_id)}’s answer` : 'an earlier answer'}
                  </a>
                )}
                <p className="proj-prompt selectable">{r.prompt}</p>
              </div>
              <div className="proj-answer">
                <Avatar id={r.bot_id} name={botName(r.bot_id)} size={26} still />
                <div className="proj-answer-main">
                  <span className="proj-who"><b>{botName(r.bot_id)}</b></span>
                  <div className="md selectable"><Markdown text={r.answer} /></div>
                  <div className="proj-turn-actions">
                    {!p.archived && members.length > 0 && (
                      <button type="button" className="btn btn-ghost btn-sm" onClick={() => handOff(r)} aria-pressed={parent === r.id} data-testid={`project-handoff-${r.id}`}>
                        <Icon name="send" size={13} />{parent === r.id ? 'Handing off' : 'Hand off'}
                      </button>
                    )}
                    <button type="button" className="btn btn-ghost btn-sm" onClick={() => toTask(r)} data-testid={`project-totask-${r.id}`}>
                      <Icon name={taskId ? 'check' : 'plus'} size={13} />{taskId ? 'Open task' : 'Make a task'}
                    </button>
                  </div>
                </div>
              </div>
            </li>
          )
        })}
      </ol>
      <div ref={endRef} />

      <form className="proj-card proj-composer" onSubmit={send} aria-label="Ask a member" data-testid="project-ask">
        <h4 className="proj-sub">Ask a member</h4>
        {why ? (
          <div className="notice" role="status"><Icon name="alert" size={14} /><span>{why}{!p.archived && <> <button type="button" className="proj-linkish" onClick={goSetup}>Open Setup</button></>}</span></div>
        ) : (
          <>
            <div className="proj-composer-row">
              <label className="field-label" htmlFor={ids.bot}><span>Member</span>
                <select id={ids.bot} className="select" value={botId} disabled={busy} onChange={e => { setSource(null); setBotId(Number(e.target.value)) }} data-testid="project-ask-bot">
                  {members.map(id => <option key={id} value={id}>{botName(id)}</option>)}
                </select>
              </label>
              {parentReply && (
                <div className="proj-handoff" data-testid="project-ask-parent">
                  <span className="proj-handoff-label">Hands on</span>
                  <span className="chip on"><Icon name="branch" size={12} />{botName(parentReply.bot_id)}’s answer
                    <button type="button" className="proj-chip-x" onClick={() => setParent(null)} aria-label={`Don’t hand on ${botName(parentReply.bot_id)}’s answer`}><Icon name="x" size={11} /></button>
                  </span>
                </div>
              )}
            </div>
            <label className="field-label" htmlFor={ids.prompt}><span>Request</span>
              <textarea id={ids.prompt} ref={promptRef} disabled={busy} className="textarea" rows={3} value={prompt} onChange={e => setPrompt(e.target.value)}
                placeholder={parentReply ? `What should ${botName(botId)} do with ${botName(parentReply.bot_id)}’s answer?` : `What do you want from ${botName(botId)}?`}
                onKeyDown={e => { if (e.key === 'Enter' && (e.metaKey || e.ctrlKey)) send(e) }} aria-describedby={ids.shared} data-testid="project-ask-prompt" />
            </label>
            <SourcePicker choice={source} change={s => { setError(null); setSource(s) }} busy={busy} bot={botName(botId)} />
            <Shared excerpt={attached(source)?.text} id={ids.shared} p={p} bot={botName(botId)} prompt={prompt} parent={parentReply} parentBot={parentReply ? botName(parentReply.bot_id) : ''} />
            {error && <p className="error" role="alert">{error}</p>}
            <div className="proj-actions">
              <span className="hint proj-cost">Uses 1 of {p.budget - p.used} replies left</span>
              <button type="submit" className="btn btn-primary" disabled={busy || choosing(source) || !prompt.trim()} data-testid="project-ask-send">
                {busy ? `Asking ${botName(botId)}…` : `Ask ${botName(botId)}`}
              </button>
            </div>
          </>
        )}
      </form>
    </div>
  )
}

/** Exactly what goes to the member, before you send it: each part as it is, and what is not sent. */
function Shared({ id, p, bot, prompt, parent, parentBot, expanded, excerpt }: { excerpt?: string; expanded?: boolean; id: string; p: Project; bot: string; prompt: string; parent: ProjectReply | null; parentBot: string }) {
  const parts: { key: string; label: string; text: string; empty: string }[] = [
    { key: 'name', label: 'Project name', text: p.name, empty: '' },
    { key: 'objective', label: 'Project objective', text: p.objective, empty: 'None set' },
    { key: 'prompt', label: 'Your request', text: prompt.trim(), empty: 'Not written yet' },
  ]
  if (excerpt) parts.push({ key: 'excerpt', label: 'Attached text', text: excerpt, empty: '' })
  if (parent) parts.push({ key: 'answer', label: `${parentBot}’s saved answer`, text: Array.from(parent.answer).slice(0, 8000).join(''), empty: '' })
  if (p.share_memory) parts.push({ key: 'memory', label: 'Project memory', text: p.memory, empty: 'Empty' })
  const notSent = ['surrounding chat history', 'unselected source text', 'other answers in this project', 'other projects', 'any tools']
  if (!p.share_memory) notSent.unshift('project memory (sharing is off)')
  if (!parent) notSent.push('earlier answers (hand one off to include it)')
  return (
    <details open={expanded} className="proj-shared" id={id} data-testid="project-shared">
      <summary>
        <Icon name="eye" size={14} />
        <span className="proj-shared-title">Project details sent to {bot}</span>
        <span className="proj-shared-list">{parts.map(x => x.label).join(' · ')}</span>
      </summary>
      <dl className="proj-shared-body">
        {parts.map(x => (
          <div key={x.key} className="proj-shared-part" data-testid={`project-shared-${x.key}`}>
            <dt>{x.label}</dt>
            <dd className={x.text ? 'selectable' : 'proj-dim'}>{x.text || x.empty}</dd>
          </div>
        ))}
      </dl>
      <p className="proj-shared-not"><Icon name="shield" size={13} /><span><b>Not sent:</b> {notSent.join(', ')}. {bot} answers without tools.</span></p>
    </details>
  )
}

// A task contributes only what the person previews. The server receives a revision
// and the previous failed request id alongside the prompt, never the task object.
type AssignmentReply = Pick<ProjectReply, 'id' | 'prompt' | 'answer'> & { status: 'pending' | 'ok' | 'error' }

export function TaskRequest({ task, p, member, stale, reload }: { task: Task; p: Project; member: Bot; stale: boolean; reload: () => void }) {
  const request = useLoad(async () => ({ reply: await invoke<AssignmentReply | null>('task_request', { id: task.id }) }), [task.id], 3500)
  const [draft, setDraft] = useState<string | null>(null)
  const [include, setInclude] = useState(false)
  const [source, setSource] = useState<SourceChoice>(null)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')
  const shared = useId()
  const r = stale ? null : request.data?.reply
  const prompt = (draft ?? '').trim() + (include ? '\n\n' + task.steps.map(x => `- [${x.done ? 'x' : ' '}] ${x.text}`).join('\n') : '')
  const blocked = stale ? 'The task or its assignment changed. Reopen the task to check who will receive this request.' : blockedWhy(p)
  const send = async () => {
    setBusy(true)
    setError('')
    try {
      await askProject(p, member.id, prompt, null, { id: task.id, updated_at: task.updated_at, previous: r?.id ?? null }, attached(source))
      setSource(null)
      setDraft(null)
    } catch (e) { setError(err(e)) }
    finally { await request.reload(); reload(); setBusy(false) }
  }
  return <div className="task-request" data-testid="task-request">
    {request.error && <p className="error" role="alert">{request.error}</p>}
    {request.data && <>
      <strong role="status">{r?.status === 'ok' ? 'Ready for review' : r?.status === 'pending' || busy ? `Waiting for ${member.name}`
        : r ? `${member.name} couldn’t finish` : stale ? 'Request on hold' : `Assigned to ${member.name} · No request sent`}</strong>
      {r?.status === 'ok' ? <details>
        <summary>See {member.name}’s answer</summary>
        <p className="selectable">{r.prompt}</p>
        <div className="md selectable"><Markdown text={r.answer} /></div>
      </details> : r?.status !== 'pending' && task.status !== 'done' && <>
        {blocked && <p className="hint">{blocked}</p>}
        {draft === null ? !blocked && <button className="btn btn-sm" type="button" onClick={() => setDraft(r?.prompt ?? task.title)}>Prepare request</button> : <>
          <label>Request for {member.name}
            <textarea rows={3} value={draft} disabled={busy} onChange={e => setDraft(e.target.value)} />
          </label>
          {!!task.steps.length && <label><input type="checkbox" checked={include} disabled={busy} onChange={e => setInclude(e.target.checked)} /> Include checklist</label>}
          <p className="hint">Task notes and original messages stay out. {p.budget - p.used} of {p.budget} requests left in {p.name}.</p>
          <SourcePicker choice={source} change={s => { setError(''); setSource(s) }} busy={busy} bot={member.name} />
          <Shared excerpt={attached(source)?.text} id={shared} p={p} bot={member.name} prompt={prompt} parent={null} parentBot="" expanded />
          {Array.from(prompt).length > 4000 && <p className="error">Shorten the request to 4,000 characters.</p>}
          <div className="proj-turn-actions">
            <button type="button" className="btn btn-primary" disabled={busy || choosing(source) || !!blocked || !draft.trim() || Array.from(prompt).length > 4000} aria-describedby={shared} onClick={send}>Ask {member.name}</button>
            <button type="button" className="btn" disabled={busy} onClick={() => { setDraft(null); setSource(null); setInclude(false); setError('') }}>Cancel</button>
          </div>
        </>}
      </>}
      {error && r?.status !== 'ok' && <p className="error" role="alert">{error}</p>}
    </>}
  </div>
}

// ---------------- tasks ----------------

function ProjectTasks({ p, tasks, botName, openTask, newTask }: { p: Project; tasks: Task[]; botName: (id: number) => string; openTask: (id: number) => void; newTask: (projectId: number) => void }) {
  const [showDone, setShowDone] = useState(false)
  const order = { waiting: 0, open: 1, done: 2 }
  const sorted = [...tasks].sort((a, b) => order[a.status] - order[b.status] || (a.due || '9999').localeCompare(b.due || '9999') || b.updated_at - a.updated_at)
  const done = sorted.filter(t => t.status === 'done').length
  const shown = showDone ? sorted : sorted.filter(t => t.status !== 'done')
  return (
    <div className="proj-tasks" data-testid="project-tasks">
      <div className="proj-section-head">
        <h4 className="proj-sub">Tasks</h4>
        {!p.archived && <button type="button" className="btn btn-sm" onClick={() => newTask(p.id)} data-testid="project-new-task"><Icon name="plus" size={14} />New task</button>}
      </div>
      {shown.length ? (
        <ul className="proj-task-list">
          {shown.map(t => (
            <li key={t.id}>
              <button type="button" className={'proj-task' + (t.status === 'done' ? ' done' : '')} onClick={() => openTask(t.id)} data-testid={`project-task-${t.id}`}>
                <span className="proj-task-main">
                  <span className="proj-task-title">{t.title || 'Untitled task'}</span>
                  <span className="proj-task-meta">
                    {[t.due && `Due ${t.due}`, t.bot_id != null && botName(t.bot_id), t.steps.length && `${t.steps.filter(s => s.done).length}/${t.steps.length} steps`, t.priority === 'high' && 'High priority'].filter(Boolean).join(' · ') || 'No due date'}
                  </span>
                </span>
                <StateLabel tone={TASK_TONE[t.status]}>{TASK_STATE[t.status]}</StateLabel>
              </button>
            </li>
          ))}
        </ul>
      ) : (
        <p className="hint proj-none">{tasks.length ? 'Everything here is done.' : 'No tasks yet. Add one, or turn a member’s answer into a task from Team.'}</p>
      )}
      {done > 0 && <button type="button" className="btn btn-ghost btn-sm" onClick={() => setShowDone(v => !v)} aria-expanded={showDone}>{showDone ? 'Hide done' : `Show done (${done})`}</button>}
    </div>
  )
}

// ---------------- setup ----------------

function Setup({ p, bots, chats, reload, onSource }: { p: Project; bots: Bot[]; chats: Chat[]; reload: () => void; onSource: (s: TaskSource) => void }) {
  const version = useRef(p.updated_at)
  const [draft, setDraft] = useState(() => ({ name: p.name, objective: p.objective, memory: p.memory, members: p.members, share_memory: p.share_memory, chats: p.chats, budget: String(p.budget) }))
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [saved, setSaved] = useState(false)
  const ro = p.archived
  const set = <K extends keyof typeof draft>(k: K, v: (typeof draft)[K]) => { setDraft(d => ({ ...d, [k]: v })); setSaved(false) }
  const toggle = (k: 'members' | 'chats', id: number) => set(k, draft[k].includes(id) ? draft[k].filter(x => x !== id) : [...draft[k], id])
  const budget = Number(draft.budget)
  const budgetBad = draft.budget.trim() === '' || !Number.isInteger(budget) || budget < 0
  const dirty = draft.name !== p.name || draft.objective !== p.objective || draft.memory !== p.memory || draft.share_memory !== p.share_memory
    || draft.members.join() !== p.members.join() || draft.chats.join() !== p.chats.join() || draft.budget !== String(p.budget)
  const ids = { name: useId(), objective: useId(), memory: useId(), budget: useId(), members: useId(), chats: useId() }

  const submit = (e: FormEvent) => {
    e.preventDefault()
    if (!draft.name.trim()) { setError('Give the project a name.'); return }
    if (budgetBad) { setError('The reply budget is a whole number, 0 or more.'); return }
    setBusy(true); setError(null)
    saveProject({ id: p.id, updated_at: version.current, name: draft.name.trim(), objective: draft.objective.trim(), memory: draft.memory, members: draft.members, share_memory: draft.share_memory, chats: draft.chats, budget })
      .then(saved => { version.current = saved.updated_at; setDraft({ name: saved.name, objective: saved.objective, memory: saved.memory, members: saved.members, share_memory: saved.share_memory, chats: saved.chats, budget: String(saved.budget) }); setSaved(true); reload() }, e => setError(err(e))).finally(() => setBusy(false))
  }

  const knownChats = chats.filter(c => c.chat_id === 0 || (!c.guest && c.private && !c.family))
  const missingChats = p.chats.filter(id => !chats.some(c => c.chat_id === id))

  return (
    <form className="proj-setup" onSubmit={submit} data-testid="project-setup" noValidate>
      {ro && <div className="notice" role="status"><Icon name="archive" size={14} /><span>Archived projects are read-only. Restore it to change its setup.</span></div>}
      <fieldset className="proj-card proj-fields" disabled={ro}>
        <legend className="proj-sub">About</legend>
        <label className="field-label" htmlFor={ids.name}><span>Project name</span>
          <input id={ids.name} className="input" value={draft.name} onChange={e => set('name', e.target.value)} maxLength={120} data-testid="project-name" />
        </label>
        <label className="field-label" htmlFor={ids.objective}><span>Objective</span>
          <textarea id={ids.objective} className="textarea" rows={3} value={draft.objective} onChange={e => set('objective', e.target.value)} data-testid="project-objective" />
          <span className="hint">Sent with every request to a member.</span>
        </label>
      </fieldset>

      <fieldset className="proj-card proj-fields" disabled={ro} aria-describedby={ids.members}>
        <legend className="proj-sub">Members</legend>
        <p className="hint" id={ids.members}>Only members can be asked, and only by you, from this page. Adding a bot gives it no tools and none of your chats.</p>
        {bots.length ? (
          <ul className="proj-checks" data-testid="project-members">
            {bots.map(b => (
              <li key={b.id}>
                <label className="proj-check">
                  <input type="checkbox" checked={draft.members.includes(b.id)} onChange={() => toggle('members', b.id)} data-testid={`project-member-${b.id}`} />
                  <Avatar id={b.id} name={b.name} size={22} still />
                  <span>{b.name}</span>
                </label>
              </li>
            ))}
          </ul>
        ) : <p className="hint proj-dim">No bots yet.</p>}
      </fieldset>

      <fieldset className="proj-card proj-fields" disabled={ro}>
        <legend className="proj-sub">Private memory</legend>
        <label className="field-label" htmlFor={ids.memory}><span>Project memory</span>
          <textarea id={ids.memory} className="textarea" rows={5} value={draft.memory} onChange={e => set('memory', e.target.value)} placeholder="Notes, decisions and facts for this project. Private to you." data-testid="project-memory" />
        </label>
        <label className="proj-switch-row">
          <span className="proj-switch-text">
            <b>Share this memory when you ask a member</b>
            <span className="hint">{draft.share_memory ? 'On: the memory above goes with each request, word for word.' : 'Off: members never see it.'}</span>
          </span>
          <Switch checked={draft.share_memory} onChange={v => set('share_memory', v)} disabled={ro} label="Share project memory with members" />
        </label>
      </fieldset>

      <fieldset className="proj-card proj-fields" disabled={ro} aria-describedby={ids.chats}>
        <legend className="proj-sub">Chats it refers to</legend>
        <p className="hint" id={ids.chats}>For you to jump to. References only: nothing from these chats is sent to members.</p>
        {knownChats.length || missingChats.length ? (
          <ul className="proj-checks" data-testid="project-chats">
            {knownChats.map(c => (
              <li key={c.chat_id} className="proj-chat-ref">
                <label className="proj-check">
                  <input type="checkbox" checked={draft.chats.includes(c.chat_id)} onChange={() => toggle('chats', c.chat_id)} data-testid={`project-chat-${c.chat_id}`} />
                  <Icon name="chat" size={14} />
                  <span>{chatName(c)}</span>
                </label>
                {p.chats.includes(c.chat_id) && (
                  <button type="button" className="btn btn-ghost btn-sm proj-open"
                    onClick={() => onSource({ kind: 'message', key: `chat:${c.chat_id}`, label: chatName(c), chat_id: c.chat_id })} aria-label={`Open ${chatName(c)}`}>Open</button>
                )}
              </li>
            ))}
            {missingChats.map(id => (
              <li key={id} className="proj-chat-ref">
                <label className="proj-check">
                  <input type="checkbox" checked={draft.chats.includes(id)} onChange={() => toggle('chats', id)} />
                  <Icon name="chat" size={14} /><span className="proj-dim">Chat {id} (gone)</span>
                </label>
              </li>
            ))}
          </ul>
        ) : <p className="hint proj-dim">No chats yet.</p>}
      </fieldset>

      <fieldset className="proj-card proj-fields" disabled={ro}>
        <legend className="proj-sub">Reply budget</legend>
        <label className="field-label proj-budget-field" htmlFor={ids.budget}><span>Most replies from members</span>
          <input id={ids.budget} className="input" type="number" inputMode="numeric" min={0} step={1} value={draft.budget} onChange={e => set('budget', e.target.value)} aria-invalid={budgetBad} data-testid="project-budget-input" />
        </label>
        <p className="hint">{p.used} used so far. Each ask is one reply. 0 turns team asks off.</p>
      </fieldset>

      {error && <p className="error" role="alert">{error}</p>}
      {!ro && (
        <div className="proj-actions proj-savebar">
          {saved && !dirty && <span className="hint" role="status"><Icon name="check" size={13} /> Saved</span>}
          <button type="button" className="btn" disabled={!dirty || busy} onClick={() => { version.current = p.updated_at; setDraft({ name: p.name, objective: p.objective, memory: p.memory, members: p.members, share_memory: p.share_memory, chats: p.chats, budget: String(p.budget) }); setError(null) }}>Undo changes</button>
          <button type="submit" className="btn btn-primary" disabled={!dirty || busy} data-testid="project-save">{busy ? 'Saving…' : 'Save project'}</button>
        </div>
      )}
    </form>
  )
}
