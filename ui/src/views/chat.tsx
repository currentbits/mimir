import { createPortal } from 'react-dom'
import { createContext, Fragment, useContext, useEffect, useLayoutEffect, useRef, useState, type ReactNode } from 'react'
import { copyText, inDesktop, invoke, shortcut } from '../api'
import { moodOf, type Mood } from '../face'
import { ago, ahead, dayLabel, fullTime, IDLE, pigment, schedule, time } from '../format'
import { Markdown, SentFile, splitSent } from '../markdown'
import { chartPlain } from '../chart.core'
import { speak, stopSpeaking, useCanSpeak, useSpeaking } from '../speak'
import { PinnedCards } from './cards'
import { ToolCard, type ToolCardData } from './toolcard'
import { WhyNow } from './whynow'
import { useReadMarks } from './routine-advice'
import { ComputerStrip, type ComputerNow } from './computer'
import { ask, tell, Avatar, Empty, Icon, talkLabel, useHoldToTalk, type TalkState, type WebTalk } from '../ui'
import { MAX_SECS } from '../dictate'
import { InlineApprovals } from './inbox'
import { failure } from './recovery'
import { Editor } from './memory'
import { useLoad, Bots, skillSlug, when, INCOGNITO, LOCAL, CHANNEL } from '../shared'
import type { Approval, Kind, Run, Skill, Routine, Chat, Bot, Busy, Member } from '../types'
import { addressed, mentionAt } from './addressed'
import { openTask, ownChat, SaveTask, saveDraft, titleOf, type TaskDraft } from './capture'
import { TaskChats, type Task } from '../work'
import type { ItemRef } from '../items'

type Followup = { bot_id: number; revision: string; run_id: number; running: boolean; paused: boolean; text: string }
type Action = { tool: string; summary: string; decision: string; ok: boolean; result?: string }

/** The note under a reply that promised a reminder and set none (receipts.rs NO_REMINDER): it gets a Set it button. */
const NO_REMINDER = "I said I'd remind you, but no reminder was set."

type UsedMemory = { created_at?: number; origin?: string; for_bot?: number; tainted?: boolean; id: number; kind: Kind; title: string; body: string; status: 'active' | 'superseded' | 'forgotten' }

type Used = { memories: UsedMemory[]; skills: [number, string][]; pages: string[] }

/** A reply's clock from the server (unix seconds, moved to this one's clock; `key`: when it started on the server's):
 * when it started, when the long-reply line shows, when it's stopped unless you press Wait, and whether Wait can still
 * buy time. */
type ReplyClock = { key?: number; started_at: number; notice_at: number; stops_at: number; waits: number; can_wait: boolean; more: number; most: number; run: number | null }
type Message = { id: number; bot_id: number; role: string; content: string; ts: number; actions?: Action[]; run_id?: number; routine_id?: number; used?: Used; cards?: ToolCardData[]; retry?: string }

/** What a reply did, in a few words: ["memory", "Saved to memory · Dentist"]. Lookups and listings aren't worth a line. */
function actionLine(a: Action): [string, string] | null {
  const s = a.summary
  const q = (re: RegExp) => s.match(re)?.[1] ?? ''
  const line: [string, string] | null =
    a.tool === 'memory_store' ? ['memory', `${a.result?.startsWith('Not saved') ? 'Suggested for memory' : 'Saved to memory'} · ${q(/^Remember "(.*?)":/)}`]
    : a.tool === 'memory_forget' ? ['trash', `Forgot · ${q(/"(.*)"$/)}`]
    : a.tool === 'routine_create' ? ['clock', s.startsWith('Once at') ? `Reminder · ${q(/^Once at (.*?): /)}` : s.startsWith('Follow-up at') ? `Follow-up · ${q(/^Follow-up at (.*?): /)}` : `Scheduled · ${schedule(q(/^Create routine \[(.*?)\]/))}`]
    : a.tool === 'routine_delete' ? ['clock', 'Deleted a routine']
    : a.tool === 'ask_bot' ? ['user', `Asked ${q(/^Ask (.*?):/)}`]
    : a.tool === 'web_fetch' ? ['globe', `Read ${q(/^Read https?:\/\/([^/\s]+)/) || 'a page'}`]
    : a.tool === 'web_search' ? ['search', `Searched · ${q(/^Search the web: (.*)$/)}`]
    : a.tool === 'x_search' ? ['search', `Searched X · ${q(/^Search X: (.*)$/)}`]
    : a.tool === 'email_send' ? ['send', a.result?.startsWith('Not done yet') ? `Waiting for your OK · email to ${q(/^Send an email to (.*?): "/)}` : `Sent an email to ${q(/^Send an email to (.*?): "/)}`]
    : a.tool === 'calendar_create' ? ['clock', a.result?.startsWith('Not done yet') ? 'Waiting for your OK · calendar' : `Added · ${q(/^Add to .*?: (.*?".*?")/) || 'to your calendar'}`]
    : a.tool === 'skill_save' ? ['bolt', `Skill to save · ${q(/^Save as a skill: (.*)$/)}`]
    : a.tool.includes('__') ? [a.tool.startsWith('browser__') ? 'browser' : 'plug', s.split(' (')[0]]
    : null
  if (!line) return null
  if (a.decision === 'deny') return ['x', `Not allowed · ${line[1]}`]
  if (!a.ok) return ['alert', `Didn’t work · ${line[1]}`]
  return line
}

function Actions({ actions, chatId, runId, onChange }: { actions: Action[]; chatId: number; runId?: number; onChange: () => void }) {
  const [open, setOpen] = useState<number | null>(null)
  const [handoff, setHandoff] = useState(false)
  const [skillOpen, setSkillOpen] = useState<number | null>(null)
  const [undone, setUndone] = useState<number[]>([])
  const lines = actions.map(a => [a, actionLine(a)] as const).filter((l): l is readonly [Action, [string, string]] => !!l[1])
  if (!lines.length) return null
  const shown = lines.slice(0, 4)
  // A routine the bot just scheduled: the chip opens the routine as saved, to check, run or undo it.
  const routineOf = (a: Action) => a.tool === 'routine_create' && a.ok ? Number(a.result?.match(/#(\d+)/)?.[1]) || null : null
  // A skill the bot proposed because you asked: the chip opens it, to Save or not.
  const skillOf = (a: Action) => a.tool === 'skill_save' && a.ok ? Number(a.result?.match(/skill #(\d+)/)?.[1]) || null : null
  // A memory the bot saved: Undo right on the chip (the same as Undo in Memory → Learned this week).
  const memOf = (a: Action) => a.tool === 'memory_store' && a.ok ? Number(a.result?.match(/^stored #(\d+)/)?.[1]) || null : null
  const undo = (id: number) => invoke<boolean>('undo_memory', { chatId, id }).then(ok => { if (ok) setUndone(u => [...u, id]); onChange() }, e => tell(`Couldn't undo that: ${e}`))
  return (
    <>
      <div className="msg-actions">
        {shown.map(([a, [icon, text]], i) => {
          const rid = routineOf(a)
          const cls = 'msg-action' + (icon === 'x' || icon === 'alert' ? ' off' : '')
          // A task handed to another bot: the chip opens what that bot did and said.
          if (a.tool === 'ask_bot' && a.ok && runId) return (
            <button key={i} type="button" className={cls + ' link' + (handoff ? ' on' : '')} onClick={() => setHandoff(h => !h)} aria-expanded={handoff}><Icon name={icon} size={12} />{text}<Icon name="chevron" size={11} className="chev" /></button>
          )
          const mid = memOf(a)
          if (mid) return undone.includes(mid)
            ? <span key={i} className={cls + ' off'}><Icon name="memory" size={12} />{text.replace('Saved to memory', 'Undone')}</span>
            : <span key={i} className={cls}><Icon name={icon} size={12} />{text}
              <button type="button" className="chip-undo" onClick={() => undo(mid)} aria-label={`Undo: ${text}`}>Undo</button></span>
          const sid = skillOf(a)
          if (sid) return (
            <button key={i} type="button" className={cls + ' link' + (skillOpen === sid ? ' on' : '')} onClick={() => setSkillOpen(skillOpen === sid ? null : sid)} aria-expanded={skillOpen === sid}><Icon name={icon} size={12} />{text}<Icon name="chevron" size={11} className="chev" /></button>
          )
          return rid
            ? <button key={i} type="button" className={cls + ' link' + (open === rid ? ' on' : '')} onClick={() => setOpen(open === rid ? null : rid)} aria-expanded={open === rid}><Icon name={icon} size={12} />{text}<Icon name="chevron" size={11} className="chev" /></button>
            : <span key={i} className={cls}><Icon name={icon} size={12} />{text}</span>
        })}
        {lines.length > shown.length && <span className="msg-action more">+{lines.length - shown.length} more in Activity</span>}
      </div>
      {open && <RoutineCard id={open} chatId={chatId} onChange={onChange} />}
      {skillOpen && <SkillCard id={skillOpen} chatId={chatId} />}
      {handoff && runId && <HandoffCard runId={runId} />}
    </>
  )
}

const count = (n: number, one: string, many = one + 's') => `${n} ${n === 1 ? one : many}`

const memoryOrigin: Record<string, string> = {
  you: 'Added by you', bot: 'Learned by a bot', tidy: 'From a tidy-up', know_me: 'From email or calendar', import: 'Imported',
}

/** What a reply drew on, as one quiet line; open, each memory can be corrected or forgotten right here. */
function UsedLine({ used, chatId, onChange }: { used: Used; chatId: number; onChange: () => void }) {
  const [open, setOpen] = useState(false)
  const botOf = useContext(Bots)
  const [editing, setEditing] = useState<number | null>(null)
  const act = (p: Promise<unknown>) => p.then(onChange, e => tell(String(e)))
  const parts = [
    used.memories.length && count(used.memories.length, 'memory', 'memories'),
    used.skills.length && count(used.skills.length, 'skill'),
    used.pages.length && `read ${count(used.pages.length, 'page')}`,
  ].filter(Boolean)
  return (
    <>
      <button type="button" className={'msg-used' + (open ? ' on' : '')} aria-expanded={open} onClick={() => setOpen(o => !o)}>
        {parts.join(' · ')}<Icon name="chevron" size={10} className="chev" />
      </button>
      {open && (
        <div className="routine-card used-card">
          {used.memories.map(m => (
            <div key={m.id} className={'used-mem' + (m.status === 'active' ? '' : ' gone')}>
              <div className="used-head">
                <span className="mem-title">{m.title}</span>
                {m.status === 'active' ? editing !== m.id && (
                  <span className="used-acts">
                    <button className="btn btn-ghost btn-sm" onClick={() => setEditing(m.id)}>Edit</button>
                    <button className="btn btn-ghost btn-danger btn-sm" onClick={() => act(invoke('forget', { chatId, id: m.id }))}>Forget</button>
                  </span>
                ) : <small>{m.status === 'forgotten' ? 'forgotten since' : 'corrected since'}</small>}
              </div>
              {!!m.created_at && <p className="hint">
                Matched words in the request · {memoryOrigin[m.origin ?? ''] ?? 'Saved'} {fullTime(m.created_at)}
                {' · '}{m.for_bot ? `${botOf(m.for_bot).name} only` : 'This chat'} · {m.tainted ? 'Unconfirmed' : 'Confirmed'}
              </p>}
              {editing === m.id
                ? <Editor initial={m} submit="Save correction" onCancel={() => setEditing(null)}
                    onSave={(kind, title, body) => act(invoke('remember', { chatId, kind, title, body, supersedes: m.id })).then(() => setEditing(null))} />
                : <p className="mem-body">{m.body}</p>}
            </div>
          ))}
          {used.skills.map(([id, name]) => <div key={'s' + id} className="used-row"><Icon name="bolt" size={12} />Skill · {name}</div>)}
          {used.pages.map((p, i) => <div key={'p' + i} className="used-row"><Icon name="globe" size={12} />{p}</div>)}
        </div>
      )}
    </>
  )
}

/** What you wrote. With a file, the bot got its text; here it's your words and the file's name. */
function Said({ text }: { text: string }) {
  // A reply to one of the bot's messages (Telegram's swipe-to-reply): the quote above what they wrote.
  const re = text.match(/^<replying_to_your_message>([\s\S]*?)<\/replying_to_your_message>\n/)
  if (re) return <><span className="msg-quote">{re[1]}</span><Said text={text.slice(re[0].length)} /></>
  // A comment on part of a file or card (comment.rs): what it's about, the part, then what you asked.
  const about = text.match(/^<about_part>\n\[About this part of (.+?), which the person selected[^\n]*\n(?:<document name="[^"\n]*">\n)?([\s\S]*?)\n(?:<\/document>\n)?\[Change only this part[^\n]*\n<\/about_part>\n/)
  if (about) return <><span className="msg-quote">About {about[1]}: “{about[2].length > 300 ? about[2].slice(0, 300) + '…' : about[2]}”</span>{text.slice(about[0].length)}</>
  const doc = text.match(/^([\s\S]*?)\n\n\[Attached: (.+?)(?:\. Its text follows|, a scanned document:)/)
  if (!doc) return <>{text}</>
  return <>{doc[1] !== '(I sent you a file.)' && <>{doc[1]}<br /></>}<span className="msg-file"><Icon name="file" size={13} />{doc[2]}</span></>
}

type Step = { id: number; tool: string; summary: string; decision: string; ok: boolean; result: string; ts: number }

/** What another bot did for this reply: its steps and its answer, with what it took. */
function HandoffCard({ runId }: { runId: number }) {
  const data = useLoad(() => invoke<{ run: Run; steps: Step[] }[]>('run_children', { runId }), [runId], 15000)
  const botOf = useContext(Bots)
  if (!data.data) return null
  if (!data.data.length) return <div className="routine-card gone">No record of that hand-off (it may be from before Mimir kept them).</div>
  return <>{data.data.map(({ run, steps }) => {
    const b = botOf(run.bot_id)
    return (
      <div key={run.id} className="routine-card handoff">
        <div className="rc-head"><Avatar id={b.id} name={b.name} size={26} {...(run.status === 'error' ? { mood: 'sad' as const, still: true } : run.ended_at ? { still: true } : { mood: 'thinking' as const })} />
          <div><b>{b.name}</b> <small className="hint">{run.status === 'error' ? 'didn’t finish' : run.ended_at ? `took ${run.ended_at - run.started_at}s` : 'working…'}{run.model ? ` · ${run.model}` : ''}</small></div></div>
        {steps.length > 0 && <ol className="run-steps">{steps.map(s => <li key={s.id} className={s.ok ? 'ok' : 'failed'}><Icon name={s.ok ? 'check' : 'x'} size={11} />{s.summary}</li>)}</ol>}
        {run.reply ? <div className="msg-body selectable"><Markdown text={(r => r.length > 1500 ? r.slice(0, 1500) + '…' : r)(splitSent(run.reply)[0])} /></div>
          : run.error ? <p className="error" style={{ margin: 0 }}>{run.error}</p> : null}
      </div>
    )
  })}</>
}

/** A skill a bot proposed in the chat because you asked it to save one: Save it, or not. */
function SkillCard({ id, chatId }: { id: number; chatId: number }) {
  const rows = useLoad(() => invoke<Skill[]>('skills', { chatId }), [chatId], 10000)
  const [err, setErr] = useState<string | null>(null)
  if (!rows.data) return null
  const k = rows.data.find(x => x.id === id)
  if (!k) return <div className="routine-card gone">Not saved.</div>
  const decide = (accept: boolean) => invoke('decide_skill', { chatId, id, accept }).then(rows.reload, e => setErr(String(e)))
  return (
    <div className="routine-card skill-card">
      <div className="rc-head">
        <span className="ri"><Icon name="bolt" size={15} /></span>
        <div className="rc-main">
          <div className="rt">{k.name}{k.status === 'active' && <span className="badge live">Saved</span>}</div>
          <div className="rm">{k.description}</div>
          <div className="skill-steps selectable"><Markdown text={k.body} /></div>
          {k.reason && <div className="rm">{k.reason}</div>}
        </div>
      </div>
      <div className="rc-actions">
        {k.status === 'proposed'
          ? <><button className="btn btn-sm" onClick={() => decide(true)}>Save</button><button className="btn btn-sm btn-ghost" onClick={() => decide(false)}>Not now</button></>
          : <span className="hint">Use it any time with <code>/{skillSlug(k.name)}</code>, in this chat or your messaging app.</span>}
        {err && <span className="error">{err}</span>}
      </div>
    </div>
  )
}

function RoutineCard({ id, chatId, onChange }: { id: number; chatId: number; onChange: () => void }) {
  const rows = useLoad(() => invoke<Routine[]>('routines', { chatId }), [chatId], 10000)
  const [busy, setBusy] = useState(false)
  const [note, setNote] = useState<string | null>(null)
  const r = rows.data?.find(x => x.id === id)
  const held = useContext(Paused)(r?.bot_id ?? 0)
  if (!rows.data) return null
  if (!r) return <div className="routine-card gone">This routine has been deleted.</div>
  const runNow = () => {
    setBusy(true); setNote(null)
    invoke<string>('run_routine', { chatId, id }).then(t => { setNote(t === 'Nothing needed your attention.' ? t : 'Ran just now. The result is below.'); onChange() }, e => setNote(String(e))).finally(() => setBusy(false))
  }
  const update = (patch: Partial<Routine>) => invoke('update_routine', { expectedRevision: r.revision, chatId, id, cron: r.cron, prompt: r.prompt, quiet: r.quiet, paused: r.paused, ...patch }).then(rows.reload, e => setNote(String(e)))
  return (
    <div className="routine-card">
      <div className="rc-head">
        <span className={'ri' + (r.quiet ? ' quiet' : '')}><Icon name={r.quiet ? 'moon' : 'clock'} size={15} /></span>
        <div className="rc-main">
          <div className="rt">{when(r)}{r.quiet && <span className="badge pending">Quiet</span>}{(r.paused || held !== undefined) && <span className="badge">Paused</span>}{r.delivery === 'digest' && <span className="badge">In digest</span>}{r.delivery === 'log' && <span className="badge">Log only</span>}{r.delivery === 'card' && <span className="badge">On a card</span>}</div>
          <div className="rp selectable">{r.prompt}</div>
          <div className="rm">{r.paused ? 'Paused' : held !== undefined ? `${pausedText(held)} with its bot` : r.once && !r.cron && r.next_fire >= IDLE ? 'Running, or waits for you in Needs you' : r.next_fire >= IDLE ? 'Runs when a matching event is on the calendar' : `Next run ${ahead(r.next_fire)}`} · change it any time in Routines</div>
        </div>
      </div>
      <div className="rc-actions">
        <button className="btn btn-sm" disabled={busy} onClick={runNow}><Icon name="bolt" size={13} />{busy ? 'Running…' : 'Run now'}</button>
        <button className="btn btn-sm btn-ghost" onClick={() => update({ paused: !r.paused })}>{r.paused ? 'Resume' : 'Pause'}</button>
        <button className="btn btn-sm btn-ghost btn-danger" onClick={() => ask(`Delete “${r.prompt.slice(0, 80)}” (${when(r)})?`, 'Delete', true).then(ok => { if (ok) void invoke('delete_routine', { chatId, id, expectedRevision: r.revision }).then(rows.reload, e => tell(`Couldn't delete it: ${e}`)) })}>Delete</button>
        {busy && <span className="typing" aria-hidden="true"><i /><i /><i /></span>}
        {note && <span className="hint">{note}</span>}
      </div>
    </div>
  )
}

const STARTERS = ['Remember that I prefer short answers.', 'What do you know about me?', 'Every weekday at 8:30, remind me of my open tasks.']

/** "[Scheduled quiet check #3 "0 8 * * *"] Look at…" → its parts. */
const SCHEDULED = /^\[Scheduled (routine|quiet check) #(\d+) "([^"]+)"[^\]]*\]\s*([\s\S]*)$/
/** "[Task from Researcher, another of the user's bots, to do in your own chat: …] Write…" → who asked, and the task. */
const HANDED = /^\[Task from (.+?), another of the user's bots[^\]]*\]\s*([\s\S]*)$/

function CopyButton({ text }: { text: string }) {
  const [done, setDone] = useState(false)
  // A chart copies as its title over its numbers' table, not its chart line.
  const copy = () => copyText(chartPlain(text)).then(() => { setDone(true); setTimeout(() => setDone(false), 1400) }, e => tell(`Couldn't copy: ${e}`))
  return (
    <button type="button" className={'msg-copy' + (done ? ' done' : '')} onClick={copy} aria-label={done ? 'Copied' : 'Copy reply'} title={done ? 'Copied' : 'Copy'}>
      <Icon name={done ? 'check' : 'copy'} size={13} />
    </button>
  )
}

/** Read a reply aloud with a voice on this device; tap again to stop. One reply at a time in the whole app. */
function ReadAloudButton({ id, text }: { id: string; text: string }) {
  const on = useSpeaking() === id
  return (
    <button type="button" className={'msg-copy' + (on ? ' speaking' : '')} onClick={() => speak(id, text)} aria-pressed={on}
      aria-label={on ? 'Stop reading aloud' : 'Read aloud'} title={on ? 'Reading aloud… tap to stop' : 'Read aloud'}>
      <Icon name={on ? 'stop' : 'speaker'} size={13} />
    </button>
  )
}

/** Dictation's line under the box in a browser or on a phone: listening (for how long, the voice's level, Cancel),
 *  writing it out, or what went wrong (with Try again while the recording is kept). Its words are a live region, so a
 *  screen reader hears each change; the running clock isn't. Its buttons come and go with it: when the focused one
 *  goes (pressed, or it moved on by itself), focus goes `back` to the box, not lost to the page. */
function Dictation({ talk, state, openSettings, back }: { talk: WebTalk; state: TalkState; openSettings?: (find: string) => void; back: () => void }) {
  const tap = matchMedia('(pointer: coarse)').matches ? 'tap' : 'click'
  const dot = useRef<HTMLSpanElement>(null)
  useEffect(() => { talk.meter(dot.current); return () => talk.meter(null) })
  const line = useRef<HTMLDivElement>(null), backTo = useRef(back)
  useLayoutEffect(() => { backTo.current = back })
  useEffect(() => {
    const el = line.current
    // A focused button taken away fires focusout while still in the page; once it's gone, focus is on nothing.
    const lost = (e: FocusEvent) => { const t = e.target as Element; setTimeout(() => { if (!t.isConnected && (!document.activeElement || document.activeElement === document.body)) backTo.current() }) }
    el?.addEventListener('focusout', lost)
    return () => el?.removeEventListener('focusout', lost)
  }, [])
  const say = state === 'listening' ? (talk.warn ? `One minute left: it stops at ${MAX_SECS / 60} minutes.` : (talk.first ? talk.first + ' ' : '') + (talk.hold ? 'Listening… let go to stop.' : `Listening… ${tap} the stop button when you’re done.`))
    : state === 'writing' ? 'Writing it out…' : talk.note?.text ?? ''
  return (
    <div ref={line} className={'dictation' + (say ? ' on' : '') + (talk.note && state === 'idle' ? ' note' : '')}>
      {state === 'listening' && <><span className="dict-level" ref={dot} aria-hidden="true" />
        <span className="dict-time" aria-hidden="true">{Math.floor(talk.secs / 60)}:{String(talk.secs % 60).padStart(2, '0')}</span></>}
      <span className="dict-say" role="status">{say}</span>
      {state !== 'idle' ? <button type="button" className="btn btn-sm btn-ghost" onClick={talk.cancel}>Cancel</button> : talk.note && <>
        {talk.note.setting && openSettings && <button type="button" className="btn btn-sm" onClick={() => openSettings('AI keys')}>Open AI keys</button>}
        {talk.note.retry && <button type="button" className="btn btn-sm" onClick={talk.retry}><Icon name="retry" size={13} />Try again</button>}
        <button type="button" className="btn btn-sm btn-ghost" onClick={talk.dismiss}>{talk.note.retry ? 'Discard' : 'OK'}</button>
      </>}
    </div>
  )
}

/** When a bot's pause ends, if it's paused (its own or everyone's; 0: until you resume). */
export const Paused = createContext<(bot: number) => number | undefined>(() => undefined)

export const pausedText = (until: number) => until ? `Paused · back ${ahead(until)}` : 'Paused'

/** Pause choices: until you resume, an hour, tomorrow 8:00, Monday 8:00. */
export function pauseChoices(pause: (until: number) => void): MenuItem[] {
  const at8 = (days: number) => { const d = new Date(); d.setDate(d.getDate() + days); d.setHours(8, 0, 0, 0); return Math.floor(d.getTime() / 1000) }
  const monday = (8 - new Date().getDay()) % 7 || 7
  return [
    ['pause', 'Until I resume', () => pause(0)],
    ['clock', 'For an hour', () => pause(Math.floor(Date.now() / 1000) + 3600)],
    ['clock', 'Until tomorrow 8:00', () => pause(at8(1))],
    ...(monday > 1 ? [['clock', 'Until Monday 8:00', () => pause(at8(monday))] as MenuItem] : []),
  ]
}

type MenuItem = [icon: string, label: string, run: () => void]

/** A small menu at a point (a bot's right-click menu in the sidebar, pause choices). Escape, a click elsewhere or
 * leaving the menu closes it; arrow keys move between its items. */
export function Menu({ at, name, items, onClose }: { at: { x: number; y: number }; name: string; items: MenuItem[]; onClose: () => void }) {
  const ref = useRef<HTMLDivElement>(null)
  useLayoutEffect(() => {
    const el = ref.current
    if (!el) return
    // Kept inside the window.
    el.style.left = `${Math.min(at.x, window.innerWidth - el.offsetWidth - 8)}px`
    el.style.top = `${Math.min(at.y, window.innerHeight - el.offsetHeight - 8)}px`
    el.querySelector<HTMLButtonElement>('button')?.focus()
    const away = (e: Event) => { if (!el.contains(e.target as Node)) onClose() }
    window.addEventListener('pointerdown', away, true)
    window.addEventListener('blur', onClose)
    return () => { window.removeEventListener('pointerdown', away, true); window.removeEventListener('blur', onClose) }
  }, [at.x, at.y]) // eslint-disable-line react-hooks/exhaustive-deps
  const onKey = (e: React.KeyboardEvent) => {
    const items = [...(ref.current?.querySelectorAll<HTMLButtonElement>('button') ?? [])]
    const i = items.indexOf(document.activeElement as HTMLButtonElement)
    if (e.key === 'Escape' || e.key === 'Tab') { e.preventDefault(); onClose() }
    else if (e.key === 'ArrowDown') { e.preventDefault(); items[(i + 1) % items.length]?.focus() }
    else if (e.key === 'ArrowUp') { e.preventDefault(); items[(i - 1 + items.length) % items.length]?.focus() }
  }
  // On the body: a view's entrance animation would otherwise make "fixed" mean fixed to that view.
  return createPortal(
    <div ref={ref} className="ctx-menu" role="menu" aria-label={name} onKeyDown={onKey} onContextMenu={e => e.preventDefault()}>
      {items.map(([icon, label, run]) => <button key={label} role="menuitem" onClick={run}><Icon name={icon} size={14} />{label}</button>)}
    </div>,
    document.body,
  )
}

export function ChatView({ chat, message, prefill, bots: allBots, onTurn, incognito = false, setIncognito, openBot, openSettings, botId: chosen, onBot, troubleOf: trouble, only = false, busy: running = [], top, asks = [], onDecided, openLibrary, openTracker, group }: {
  chat: Chat; bots: Bot[]; onTurn: () => void; incognito?: boolean; setIncognito?: (on: boolean) => void; openBot?: (id: number) => void
  message?: { ref: number; ts?: number; n: number }
  // Text to put in the message box (⌘K's "ask <bot> …"), unless something is typed there already; never sent by itself.
  prefill?: { text: string; done: () => void }
  // The floating header's content (who you're talking to, the chat's sections); the chat adds its search to it.
  top?: ReactNode
  openSettings?: (find: string) => void
  // Opened from a bot in the sidebar: only that bot's conversation, not everyone's in this chat.
  only?: boolean
  // The bot to message, when the app chose it (a click on a bot in the sidebar); the picker reports changes back.
  botId?: number; onBot?: (id: number) => void
  // What's wrong with a bot, if anything (shown above the composer, with a way to its settings).
  troubleOf?: (id: number) => string | null
  // What bots are working on right now (to pick up a reply that started before this view opened).
  busy?: Busy[]
  // This conversation's live requests, shown at the end of its thread; onDecided reloads them.
  asks?: Approval[]; onDecided?: () => void
  // Open the Library at an item (a reply you kept).
  openTracker?: (id: number) => void
  openLibrary?: (item: ItemRef) => void
  // A group chat's bots, in its order (those that left too, for the names on what they said).
  group?: Member[]
}) {
  // In a group chat, its bots: one answers at a time (group.tsx says which).
  const bots = group ? group.filter(m => !m.gone).flatMap(m => allBots.filter(b => b.id === m.bot_id)) : allBots
  const [own, setOwn] = useState<number>(bots[0]?.id ?? 1)
  // A bot that was deleted falls back to the first one.
  const picked = chosen !== undefined && bots.some(b => b.id === chosen) ? chosen : bots.some(b => b.id === own) ? own : bots[0]?.id ?? own
  const mine = only ? picked : undefined
  // The newest 200, or, once you've paged back (or jumped to an old search hit), everything from `from` on. A ref, not a
  // dep: a changed dep would blank the thread while it reloads.
  const from = useRef<number | null>(null)
  const log = useLoad(() => incognito ? Promise.resolve([] as Message[]) : invoke<Message[]>('messages', { chatId: chat.chat_id, botId: mine, fromId: from.current ?? undefined }), [chat.chat_id, incognito, mine], incognito ? 0 : 4000)
  // Incognito messages exist only here; leaving or switching it off drops them.
  const [secret, setSecret] = useState<Message[]>([])
  const cid = incognito ? INCOGNITO : chat.chat_id
  const anyBot = useContext(Bots)
  // A bot that left a group (or was deleted) keeps its name on what it said there.
  const botOf = (id: number) => { const m = group?.find(g => g.bot_id === id); return m?.gone ? { id, name: m.name } : anyBot(id) }
  const [text, setText] = useState('')
  useEffect(() => { if (prefill) { setText(t => t.trim() ? t : prefill.text); prefill.done() } }, [prefill])
  // A group chat: who will answer, by Mimir's rule (group.rs): the bots the message names, in order; else the one you
  // picked; else the one that spoke last; at the start, the group's first.
  const [pick, setPick] = useState<number | null>(null)
  const named = group ? addressed(text, bots) : []
  const lastBot = group ? (log.data ?? []).findLast(m => m.role === 'assistant' && bots.some(b => b.id === m.bot_id))?.bot_id : undefined
  const picks = pick !== null && bots.some(b => b.id === pick)
  const answers = named.length ? named : [picks ? pick : lastBot ?? bots[0]?.id ?? picked]
  // Why that one, for the message box (a reply you stopped counts as having spoken).
  const why = named.length ? 'named' : picks ? 'you picked' : lastBot !== undefined ? 'spoke last' : 'first in the group'
  const botId = group ? answers[0] : picked
  const setBotId = (id: number) => { if (group) setPick(id); else { setOwn(id); onBot?.(id) } }
  const [pending, setPending] = useState<string | null>(null)
  // The bot your message went to: the reply streams from it even if the picker moves on.
  const [to, setTo] = useState<number | null>(null)
  // A reply started before this view opened (you came back mid-reply, "Summarise with…"): shown as it's written too.
  // Not your own send's: the bots' list lags a moment behind it.
  const [sentHere, setSentHere] = useState(false)
  const replying = (chat.chat_id === LOCAL || group) && !incognito && !sentHere ? running.find(w => w.chat_id === chat.chat_id && w.trigger === 'message' && (!only || w.bot_id === botId))?.bot_id ?? null : null
  useEffect(() => { if (!pending && !running.some(w => w.chat_id === chat.chat_id && w.trigger === 'message')) setSentHere(false) }, [running, pending, chat.chat_id])
  const queueEnabled = cid === LOCAL && !group && !chat.guest
  const queueBot = to ?? replying ?? botId
  const queue = useLoad(() => queueEnabled ? invoke<Followup | null>('followup', { botId: queueBot }) : Promise.resolve(null), [queueEnabled, queueBot], queueEnabled ? 1200 : 0)
  const slot = queueEnabled && queue.data?.bot_id === queueBot ? queue.data : null
  // The slot snapshot can still describe a turn whose reply has arrived.
  // Never let a late poll turn a new @mention into a steer for the old bot.
  const [resuming, setResuming] = useState(false)
  const working = !!pending || replying !== null || resuming
  // What you sent while the reply was being written: it changes course to take them in (steering).
  const [steered, setSteered] = useState<string[]>([])
  useEffect(() => { if (!working) setSteered([]) }, [working])
  // In a group's round, the bot answering now, as the server says (each takes its turn).
  const [turn, setTurn] = useState<number | null>(null)
  const replier = turn ?? to ?? replying ?? botId
  useEffect(() => { if (!working) setTurn(null) }, [working])
  // "/" lists the bot's skills: "/book-padel Thursday" asks it to use that one.
  const skillList = useLoad(() => incognito ? Promise.resolve([] as Skill[]) : invoke<Skill[]>('skills', { chatId: chat.chat_id }), [chat.chat_id, incognito], 30000)
  const slashing = /^\/[^\s]*$/.test(text)
  const skillHits = slashing ? (skillList.data ?? []).filter(k => k.status === 'active' && (k.bot_id === botId || k.bot_id === 0) && skillSlug(k.name).startsWith(text.slice(1).toLowerCase().replace(/_/g, '-'))).slice(0, 6) : []
  const [draft, setDraft] = useState('')
  const [step, setStep] = useState<string | null>(null)
  const [done, setDone] = useState<{ summary: string; ok: boolean; decision: string }[]>([])
  const [checklist, setChecklist] = useState<{ step: string; done: boolean }[]>([])
  // What the working bot is doing with the bots' computer (using it, waiting for it), for the strip under its steps.
  const [computer, setComputer] = useState<ComputerNow | null>(null)
  const [err, setErr] = useState<string | null>(null)
  // In a group, the bot whose reply failed: the error's fix opens that one, not the one the picker shows now.
  const [errBot, setErrBot] = useState<number | null>(null)
  const [failed, setFailed] = useState<string | null>(null)
  // Dictated words go in at the cursor, with a space either side where needed; never sent by themselves. Where the
  // cursor goes after them is placed once the box has them. (A phone's keyboard isn't brought up for it.)
  const caret = useRef<number | null>(null)
  const talk = useHoldToTalk(w => {
    const el = box.current
    setText(t => {
      const [a, b] = el && el.value === t ? [el.selectionStart, el.selectionEnd] : [t.length, t.length]
      const before = t.slice(0, a), after = t.slice(b)
      const words = (before && !/\s$/.test(before) ? ' ' : '') + w + (after && !/^[\s.,!?;:]/.test(after) ? ' ' : '')
      caret.current = before.length + words.length
      return before + words + after
    })
    if (inDesktop || matchMedia('(pointer: fine)').matches) el?.focus()
  }, e => setErr(`Couldn't dictate: ${e}`))
  const speaking = useSpeaking(), canSpeak = useCanSpeak()
  // A new recording stops a reply being read aloud (the desktop's push-to-talk and the browser's dictation alike).
  useEffect(() => { if (talk.state === 'listening') stopSpeaking() }, [talk.state])
  const mic = useRef<HTMLButtonElement>(null)
  // Where focus goes when dictation's line lets go of it: the box where a pointer types into it, else the microphone
  // (a phone's keyboard isn't brought up for it).
  const backToBox = () => (matchMedia('(pointer: fine)').matches && !box.current?.disabled ? box.current : mic.current ?? box.current)?.focus()
  // Leaving the chat stops a reply being read aloud; so does covering it with Today or a page (it stays there, inert,
  // as it was), which also stops a recording, its words still going in this chat's box.
  const stopTalk = useRef(talk.web?.stop)
  useEffect(() => { stopTalk.current = talk.web?.stop })
  useEffect(() => {
    const host = document.querySelector('.chat-host')
    const away = host && new MutationObserver(() => { if (host.hasAttribute('inert')) { stopSpeaking(); stopTalk.current?.() } })
    if (host && away) away.observe(host, { attributes: true, attributeFilter: ['inert'] })
    return () => { away?.disconnect(); stopSpeaking() }
  }, [])
  // The bot's face reacts for a moment when a reply ends: pleased, or startled when you stopped it.
  const [react, setReact] = useState<Mood | null>(null)
  const flash = (m: Mood, ms = 1500) => { setReact(m); setTimeout(() => setReact(r => (r === m ? null : r)), ms) }
  const scroller = useRef<HTMLDivElement>(null)
  // Touch has no hover for the icons beside a message: a long press opens them as a menu instead (iOS Safari has no
  // contextmenu event, so it's timed from the press). Moving or scrolling first is a scroll, not a press.
  const pressing = useRef<{ x: number; y: number; t: number; moved: boolean } | null>(null)
  const [msgMenu, setMsgMenu] = useState<{ x: number; y: number; name: string; items: MenuItem[]; from?: HTMLElement } | null>(null)
  // The message whose text you chose to select (on touch, messages don't select on a long press: that opens the menu).
  const [selecting, setSelecting] = useState<number | null>(null)
  // Replies saved as tasks from that menu: the icon beside them opens the task.
  const [saved, setSaved] = useState<Record<number, Task>>({})
  const ownHere = ownChat(useContext(TaskChats).find(c => c.chat_id === chat.chat_id))
  // Follow new messages only if you're at the bottom; otherwise offer a way down.
  const atBottom = useRef(true)
  const [unseen, setUnseen] = useState<false | 'message' | 'request'>(false)
  const onScroll = () => {
    const el = scroller.current
    if (!el) return
    atBottom.current = el.scrollHeight - el.scrollTop - el.clientHeight < 80
    if (atBottom.current) setUnseen(false)
    if (pressing.current) pressing.current.moved = true
  }
  // All the way down: the composer floats over the thread's end, so scrolling a marker into view would hide the last message.
  const toEnd = (smooth = false) => scroller.current?.scrollTo({ top: scroller.current.scrollHeight, behavior: smooth ? 'smooth' : 'auto' })
  const box = useRef<HTMLTextAreaElement>(null)
  const file = useRef<HTMLInputElement>(null)
  // Where you type: the app's own chat, or a group chat of the app's.
  const isGroup = !!group, local = chat.chat_id === LOCAL || isGroup
  const msgs = incognito ? secret : log.data ?? []
  // A new bot's turn in a group's round: the one before it has saved its reply, so show it.
  useEffect(() => { if (turn !== null) void log.reload() }, [turn]) // eslint-disable-line react-hooks/exhaustive-deps
  // Where the thread was when you sent: once your message is saved (with the round's first reply), its bubble goes.
  const [sentFrom, setSentFrom] = useState(0)
  useReadMarks(chat.chat_id, scroller, msgs)
  const conv = useLoad(() => invoke<{ tainted: boolean; title: string | null; so_far: string | null }>('conversation', { botId, chatId: cid }), [botId, cid], 4000)
  // Where the conversation had got to, as it was when you opened it (the routine model writes it); gone once you write.
  const [back, setBack] = useState<{ title: string; line: string } | null | undefined>(undefined)
  useEffect(() => setBack(undefined), [botId, cid])
  useEffect(() => { if (back === undefined && conv.data) setBack(!incognito && conv.data.so_far ? { title: conv.data.title ?? '', line: conv.data.so_far } : null) }, [conv.data, back, incognito])
  const [fresh, setFresh] = useState<string | null>(null)
  const freshNote = (note: string, ms: number) => { conv.reload(); setBack(null); setFresh(note); setTimeout(() => setFresh(f => (f === note ? null : f)), ms) }
  const startFresh = async () => {
    if (slot?.text && !await ask('Start fresh and remove the queued message?', 'Start fresh', true)) return
    invoke('new_conversation', { botId, chatId: chat.chat_id }).then(() => {
      void queue.reload()
      freshNote('Fresh conversation. Your memories are kept.', 2600)
    }, e => setErr(String(e)))
  }
  // A new conversation that opens with the chat up to this message, to try another direction from there.
  const branchFrom = (m: Message) => invoke('branch', { botId: m.bot_id, chatId: chat.chat_id, messageId: m.id }).then(() => {
    if (!only) setBotId(m.bot_id)
    freshNote(`New conversation from that message: ${botOf(m.bot_id).name} picks up from there. Your memories are kept.`, 4000)
    box.current?.focus()
  }, e => setErr(String(e)))
  // Messages that arrive while you watch animate in; the first load and your own send's results don't
  // (their bubbles are already on screen).
  const [animFrom, setAnimFrom] = useState(Infinity)
  const [chipsFrom, setChipsFrom] = useState(Infinity)
  // By message id, not count: a long chat shows only its last 200, so the count stops changing.
  const lastId = msgs.at(-1)?.id ?? 0
  const seen = useRef<number | null>(null)
  const ownSend = useRef(false)
  useLayoutEffect(() => {
    if (!log.data && !incognito) return
    if (seen.current !== null && lastId > seen.current) (ownSend.current ? setChipsFrom : setAnimFrom)(seen.current)
    ownSend.current = false
    seen.current = lastId
  }, [log.data, lastId])
  const [lit, setLit] = useState<number | null>(null)
  const anim = (m: Message) => (m.id > animFrom ? ' msg-in' : m.id > chipsFrom ? ' acts-in' : '') + (m.id === lit ? ' msg-hit' : '')

  // Earlier messages: null until you ask (a full first page means there may be more).
  const [earlier, setEarlier] = useState<boolean | null>(null)
  const hasEarlier = !incognito && (earlier ?? (log.data?.length ?? 0) >= 200)
  // How far the bottom was, so messages going in above don't move what you're looking at.
  const keep = useRef<number | null>(null)
  const showEarlier = () => {
    if (!msgs[0]) return
    invoke<Message[]>('messages', { chatId: chat.chat_id, botId: mine, beforeId: msgs[0].id }).then(page => {
      setEarlier(page.length >= 200)
      if (!page.length) return
      const el = scroller.current
      if (el) keep.current = el.scrollHeight - el.scrollTop
      from.current = page[0].id
      return log.reload()
    }, e => setErr(String(e)))
  }
  useLayoutEffect(() => {
    const el = scroller.current
    if (keep.current === null || !el) return
    el.scrollTop = el.scrollHeight - keep.current
    keep.current = null
  }, [msgs[0]?.id]) // eslint-disable-line react-hooks/exhaustive-deps

  // Search this chat: a hit loads what's needed and scrolls to it, lit for a moment.
  const [query, setQuery] = useState('')
  const [searching, setSearching] = useState(false)
  // The routine message whose "Why now?" is open.
  const [whyOpen, setWhyOpen] = useState<number | null>(null)
  const [hits, setHits] = useState<{ id: number; ts: number; bot_id: number; role: string; excerpt: string }[] | null>(null)
  useEffect(() => {
    const q = query.trim()
    if (!q || incognito) { setHits(null); return }
    const t = setTimeout(() => invoke<typeof hits>('chat_search', { chatId: chat.chat_id, botId: mine, query: q }).then(setHits, e => setErr(String(e))), 200)
    return () => clearTimeout(t)
  }, [query, chat.chat_id, mine, incognito])
  const target = useRef<number | null>(null)
  const jump = (id: number) => {
    setQuery(''); setSearching(false)
    target.current = id
    setLit(id)
    setTimeout(() => setLit(l => (l === id ? null : l)), 2400)
    if (msgs[0] && id >= msgs[0].id) return goTo()
    from.current = id
    setEarlier(true)
    log.reload()
  }
  const goTo = () => {
    const el = target.current !== null && document.getElementById(`m${target.current}`)
    if (!el) return
    target.current = null
    atBottom.current = false
    el.scrollIntoView({ block: 'center', behavior: 'smooth' })
  }
  useLayoutEffect(goTo, [log.data]) // eslint-disable-line react-hooks/exhaustive-deps

  // Follow a task back to its message. After clearing a chat, SQLite can reuse a message id.
  const opened = useRef<number | null>(null)
  useEffect(() => {
    if (!message || !log.data || incognito || opened.current === message.n) return
    const saved = log.data.find(m => m.id === message.ref)
    if (!saved && log.data[0]?.id > message.ref && from.current !== message.ref) {
      from.current = message.ref
      setEarlier(true)
      void log.reload()
      return
    }
    opened.current = message.n
    if (saved?.ts === message.ts && saved) jump(saved.id)
    else void tell('The original message is no longer in this chat.')
  }, [message, log.data, incognito]) // eslint-disable-line react-hooks/exhaustive-deps

  const shown = useRef(0)
  useLayoutEffect(() => {
    if (atBottom.current || pending) toEnd()
    else if (lastId > shown.current && shown.current > 0) setUnseen(u => u || 'message')
    shown.current = lastId
  }, [lastId, pending, draft.length]) // eslint-disable-line react-hooks/exhaustive-deps
  // At the bottom, stay there as the page grows: pinned cards, a request or a table can come in after the messages.
  useEffect(() => {
    const el = scroller.current?.firstElementChild
    if (!el) return
    const grew = new ResizeObserver(() => { if (atBottom.current) toEnd() })
    grew.observe(el)
    return () => grew.disconnect()
  }, [])
  // A new request at the thread's end: in view if you're at the bottom, else the jump button says one is waiting.
  const askIds = asks.map(a => a.id)
  const asked = useRef<number[]>([])
  useLayoutEffect(() => {
    if (askIds.some(id => !asked.current.includes(id))) { if (atBottom.current) toEnd(); else setUnseen('request') }
    asked.current = askIds
  }, [askIds.join()]) // eslint-disable-line react-hooks/exhaustive-deps
  // While a reply is being written, show it as it streams in.
  // How long it's been working (shown after a few seconds): from when the server started it once it says, so the timer
  // survives leaving the chat and coming back.
  const [since, setSince] = useState(0)
  const [now, setNow] = useState(0)
  const [clock, setClock] = useState<ReplyClock | null>(null)
  useEffect(() => {
    if (!working) return
    const from = Math.floor(Date.now() / 1000)
    setSince(from); setNow(from)
    const tick = setInterval(() => setNow(Math.floor(Date.now() / 1000)), 1000)
    return () => clearInterval(tick)
  }, [working])
  const started = clock ? clock.started_at : since
  useEffect(() => {
    if (!working) return
    // The next look is 150 ms after the last answer, so a slow server doesn't get them stacked up.
    let t = 0, off = false
    const poll = () => invoke<{ bot_id?: number; draft: string | null; step: string | null; done: { summary: string; ok: boolean; decision: string }[]; checklist?: { step: string; done: boolean }[]; computer?: ComputerNow | null; clock?: ReplyClock | null; now?: number }>('live', { botId: replier, chatId: cid })
      // done and checklist are new arrays every time: set them only when they say something new.
      .then(l => {
        setDraft(l?.draft ?? ''); setStep(l?.step ?? null)
        // The server's clock in this one's terms (they may differ by a few seconds).
        const skew = l?.now ? l.now - Math.floor(Date.now() / 1000) : 0
        const k0 = l?.clock ? { ...l.clock, key: l.clock.started_at, started_at: l.clock.started_at - skew, notice_at: l.clock.notice_at - skew, stops_at: l.clock.stops_at - skew } : null
        setClock(o => JSON.stringify(o) === JSON.stringify(k0) ? o : k0)
        const d = l?.done ?? []; setDone(o => JSON.stringify(o) === JSON.stringify(d) ? o : d)
        const c = l?.checklist ?? []; setChecklist(o => JSON.stringify(o) === JSON.stringify(c) ? o : c)
        const k = l?.computer ?? null; setComputer(o => JSON.stringify(o) === JSON.stringify(k) ? o : k)
        if (isGroup && l?.bot_id) setTurn(t => t === l.bot_id ? t : l.bot_id!)
      }, () => {})
      .finally(() => { if (!off) t = window.setTimeout(poll, 150) })
    t = window.setTimeout(poll, 150)
    return () => { off = true; clearTimeout(t); setDraft(''); setStep(null); setDone([]); setChecklist([]); setComputer(null); setClock(null) }
  }, [working, replier, cid, isGroup])
  // A long reply: a slim line above the composer once it passes twice the bot's usual time, with Stop and Wait.
  // What a Wait gave (for this reply), said until the limit comes up again.
  const [waited, setWaited] = useState<{ n: number; of: number } | null>(null)
  const long = working && clock && now >= clock.notice_at ? clock : null
  // Coming up to its limit: from a fifth of what a Wait gives before it (2 minutes).
  const near = !!long && long.stops_at - now <= Math.max(1, Math.floor(long.more / 5))
  const said = !long ? '' : near && !long.can_wait ? `I'll stop at ${time(new Date(long.stops_at * 1000))}: that's the longest a reply can take.`
    : near ? `I'll stop at ${time(new Date(long.stops_at * 1000))} unless you press Wait.`
    : waited && waited.of === long.key ? `OK, up to ${waited.n} more minute${waited.n === 1 ? '' : 's'}.` : ''
  // For a screen reader, said once when the line shows and then only when it says something new (a Wait took, the
  // limit is near): never the minutes ticking by.
  const heard = !long ? '' : said || `${botOf(replier).name} is still working on it.`
  const stopLong = () => (long?.run != null && !incognito ? invoke('stop_run', { id: long.run }) : invoke('stop', { botId: replier, chatId: cid })).catch(e => setErr(`Couldn't stop it: ${e}`))
  // Without its run (incognito has none), only this chat's: never another chat's reply.
  const waitLong = () => invoke<number | false>('wait_run', long?.run != null && !incognito ? { id: long.run } : { botId: replier, chatId: cid })
    .then(n => n === false ? note('Already finished.') : setWaited({ n, of: long?.key ?? 0 }), e => setErr(`Couldn't give it more time: ${e}`))
  useLayoutEffect(() => {
    const t = box.current
    if (t) { t.style.height = 'auto'; t.style.height = `${Math.min(t.scrollHeight, 160)}px` }
    if (t && caret.current !== null) { t.setSelectionRange(caret.current, caret.current); caret.current = null }
  }, [text])

  // Photos pasted or dropped into the composer, shown as thumbnails until sent.
  const [photos, setPhotos] = useState<{ url: string; data: string; ext: string }[]>([])
  // A PDF, Word, Excel or text file to send with the message (one at a time); the bot gets its text.
  const [doc, setDoc] = useState<{ name: string; data: string } | null>(null)
  // Text only, and not incognito (nothing there to take it in): a photo or file waits until the reply is done.
  const steerable = working && !incognito && !photos.length && !doc
  const [dragging, setDragging] = useState(false)
  const addPhotos = (files: Iterable<File>) => {
    for (const f of files) {
      const ext = ({ 'image/png': 'png', 'image/jpeg': 'jpg', 'image/gif': 'gif', 'image/webp': 'webp' } as Record<string, string>)[f.type]
      if (!ext) {
        if (f.type === 'application/pdf' || f.type.startsWith('text/') || /\.(pdf|docx|xlsx|pptx|txt|md|csv|json|log)$/i.test(f.name)) {
          const r = new FileReader()
          r.onload = () => { const url = String(r.result); setDoc({ name: f.name, data: url.slice(url.indexOf(',') + 1) }) }
          r.readAsDataURL(f)
        }
        continue
      }
      const r = new FileReader()
      r.onload = () => { const url = String(r.result); setPhotos(p => [...p, { url, data: url.slice(url.indexOf(',') + 1), ext }].slice(0, 4)) }
      r.readAsDataURL(f)
    }
  }
  // Leaving an incognito chat mid-reply stops that reply (its result would have nowhere to go).
  const busy = useRef<{ botId: number; pending: boolean }>({ botId, pending: false })
  busy.current = { botId, pending: !!pending }
  useEffect(() => () => { if (incognito && busy.current.pending) invoke('stop', { botId: busy.current.botId, chatId: INCOGNITO }).catch(() => {}) }, [incognito])
  const sendIncognito = (t: string) => {
    setText(''); setPending(t); setErr(null); setFailed(null); atBottom.current = true
    const now = () => Math.floor(Date.now() / 1000)
    const asked: Message = { id: 0, bot_id: botId, role: 'user', content: t, ts: now() }
    invoke<string>('send_incognito', { botId, text: t, history: secret.map(m => [m.role, m.content]) })
      .then(reply => setSecret(s => [...s, { ...asked, id: s.length + 1 }, { id: s.length + 2, bot_id: botId, role: 'assistant', content: reply, ts: now() }]),
        e => /stopped/i.test(String(e)) ? setSecret(s => [...s, { ...asked, id: s.length + 1 }, { id: s.length + 2, bot_id: botId, role: 'assistant', content: '_Stopped._', ts: now() }]) : (setErr(String(e)), setFailed(t)))
      .finally(() => { ownSend.current = true; setPending(null); conv.reload() })
  }
  /** "@Name rest": the bot it names (longest name first, so "Follow-up keeper" beats "Follow") and the rest. */
  const mentioned = (t: string): [Bot, string] | null => {
    if (!t.startsWith('@') || bots.length < 2) return null
    const low = t.slice(1).toLowerCase()
    const b = [...bots].sort((x, y) => y.name.length - x.name.length)
      .find(b => low.startsWith(b.name.toLowerCase()) && /^([\s,:]|$)/.test(low.slice(b.name.length)))
    return b ? [b, t.slice(1 + b.name.length).replace(/^[\s,:]+/, '')] : null
  }
  const [editing, setEditing] = useState<{ revision: string; text: string } | null>(null)
  const [changing, setChanging] = useState(false)
  const edit = editing?.revision === slot?.revision ? editing : null
  const changeQueue = async (value: string, action: 'queue' | 'edit' | 'save' | 'remove') => {
    if (!slot || changing) return
    setChanging(true)
    setErr(null)
    try {
      // Pause before opening the editor. Finishing the current turn while typing
      // must never send the old draft, even if another window is open.
      const saved = await invoke<Followup | null>('update_followup', { botId: slot.bot_id, revision: slot.revision, text: value, pause: action === 'edit' })
      if (action === 'queue') {
        setText(t => t === value ? '' : t)
        // The next turn can start without an idle poll between the two replies.
        setSentHere(false)
      }
      setEditing(action === 'edit' && saved ? { revision: saved.revision, text: saved.text } : null)
    } catch (e) { setErr(String(e)) }
    finally { await queue.reload(); setChanging(false) }
  }
  const resumeQueue = async () => {
    if (!slot || changing) return
    setChanging(true)
    setErr(null)
    setResuming(true)
    try { await invoke('send_followup', { botId: slot.bot_id, revision: slot.revision }) }
    catch (e) { if (!/^(Error: )?(stopped|cut off:)/i.test(String(e))) setErr(String(e)) }
    finally { setResuming(false); await queue.reload(); setChanging(false); log.reload(); conv.reload(); onTurn() }
  }
  const send = async (value = text) => {
    if (working) {
      const t = value.trim()
      if (!t || !steerable) return
      setText('')
      // Not taken (it was just finishing): back in the box, to send once it's done.
      invoke<boolean>('steer', { botId: replier, chatId: cid, text: t }).then(took => took ? setSteered(s => [...s, t]) : setText(x => x || t), e => { setText(x => x || t); setErr(String(e)) })
      return
    }
    setBack(null)
    // In a group, "@Scout" stays in the message: it says who it's for, there as in the thread.
    const at = incognito || group ? null : mentioned(value.trim())
    const t = at ? at[1].trim() : value.trim()
    if (!t && !photos.length && !doc) return
    if (incognito) return sendIncognito(t)
    if (group && bots.length < 2) return
    // "@Researcher …" goes to that bot (and the picker follows). In one bot's own chat, its thread opens when the reply is in
    // (switching now would drop this view, and the reply with it).
    const to = at ? at[0].id : group ? addressed(t, bots)[0] ?? botId : botId
    setSentFrom(lastId)
    if (at && !only) setBotId(to)
    setTo(to); setSentHere(true)
    const shown = photos.length ? `📷 ${t || 'Photo'}` : doc ? `${t || '(I sent you a file.)'}\n\n[Attached: ${doc.name}. Its text follows` : t
    const attached = photos, file = doc
    setText(''); setPhotos([]); setDoc(null); setPending(shown); setErr(null); setErrBot(null); setFailed(null); atBottom.current = true
    const images = await Promise.all(attached.map(p => invoke<string>('save_media', { data: p.data, ext: p.ext }))).catch(e => { setErr(String(e)); return null })
    if (!images) { setPending(null); return }
    // The file's text goes with the message, marked as outside content (the conversation is marked too).
    const said = images.length ? `📷 ${t || '(I sent you a photo.)'}` : t
    // A scanned PDF comes back as its pages, saved as photos to go with the message.
    const read = file ? await invoke<string | { text: string; images: string[] }>('read_document', { botId: to, chatId: group ? chat.chat_id : LOCAL, name: file.name, data: file.data, text: said }).catch(e => { setErr(String(e)); setFailed(t); return null }) : said
    if (read === null) { setPending(null); return }
    const [message, pages] = typeof read === 'string' ? [read, []] : [read.text, read.images]
    // A group's round: the bots answer one at a time; at its limit, who was still to answer is named.
    // A reply in it that failed ends the round and names that bot; Try again only while your message isn't saved (the
    // first reply saves it), so it's never there twice.
    const sent = group
      ? invoke<{ replies: number; waiting: string[]; failed: { bot_id: number; name: string; error: string } | null }>('send_group', { chatId: chat.chat_id, text: message, botId: addressed(t, bots).length ? undefined : to, images: [...images, ...pages] })
        .then(r => {
          if (r.failed) { setErr(`${r.failed.name} couldn’t answer, so the bots stopped there: ${r.failed.error}`); setErrBot(r.failed.bot_id); if (!r.replies) setFailed(t) }
          else if (r.waiting.length) note(`That’s ${r.replies} replies in a row, so the bots stopped there. Ask ${r.waiting.join(' or ')} if you want ${r.waiting.length === 1 ? 'its' : 'their'} answer too.`, 8000)
        })
      : invoke<string>('send_local', { botId: to, text: message, images: [...images, ...pages] })
    // Your own Stop: in a group the round says exactly "stopped" (any other error is a failure to show).
    const stopped = (e: unknown) => group ? /^(Error: )?stopped$/.test(String(e)) : /stopped/i.test(String(e))
    sent
      // Cut off by Mimir (its time limit, nothing happening): the thread has what it wrote and why, so no error and no
      // surprised face (that's for your own Stop).
      .then(() => flash('happy'), e => { if (/^(Error: )?cut off:/.test(String(e))) return; if (stopped(e)) flash('surprised', 900); else { setErr(String(e)); setFailed(t) } })
      // Swap the pending bubbles for the saved messages in one frame: no flash in between.
      .finally(() => { ownSend.current = true; void queue.reload(); log.reload().finally(() => { setPending(null); setTo(null); setPick(null) }); conv.reload(); onTurn(); if (only && to !== botId) onBot?.(to) })
  }
  // "@Na…" completes to a bot's name: at the start of the message, or anywhere in a group's.
  const frag = incognito || bots.length < 2 ? null : group ? mentionAt(text) : /^@[^\s]*$/.test(text) ? text.slice(1) : null
  const mentionHits = frag === null ? [] : bots.filter(b => b.name.toLowerCase().startsWith(frag.toLowerCase()) && (!group || b.name.toLowerCase() !== frag.toLowerCase()))
  // The name the arrow keys are on (Enter or Tab fills it in); back to the first as you type.
  const [hitAt, setHitAt] = useState({ frag: null as string | null, i: 0 })
  const hit = hitAt.frag === frag ? hitAt.i : 0
  const onHit = mentionHits[Math.min(hit, mentionHits.length - 1)]
  const complete = (b: Bot) => {
    if (group) setText(t => `${t.slice(0, t.length - (frag?.length ?? 0) - 1)}@${b.name} `)
    else { setText(`@${b.name} `); if (!only) setBotId(b.id) }
    box.current?.focus()
  }
  // What Read aloud knows a reply by (incognito replies have no saved id of their own).
  const readId = (m: Message) => `${m.id}:${m.ts}`
  const branchable = (m: Message) => m.role === 'assistant' && local && !group && !incognito && !working && (!only || m.bot_id === botId)
  const note = (t: string, ms = 1800) => { setFresh(t); setTimeout(() => setFresh(f => (f === t ? null : f)), ms) }
  // A reply kept in the Library: a file in the workspace its bot uses here. Kept already, it opens.
  const [kept, setKept] = useState<{ item: ItemRef; path: string } | null>(null)
  const keepable = (m: Message) => !incognito && !!openLibrary && m.id > 0 && !chat.guest && chat.channel !== 'api'
  const keepReply = (m: Message) => invoke<{ item: ItemRef; path: string; existed: boolean }>('shelf_keep', { chatId: chat.chat_id, messageId: m.id }).then(k => {
    if (k.existed) return openLibrary?.(k.item)
    setKept(k)
    setTimeout(() => setKept(x => (x === k ? null : x)), 10000)
  }, e => tell(`Couldn't keep it: ${e}`))
  const openMenu = (x: number, y: number, m: Message, text: string, task: TaskDraft | null, from?: HTMLElement) => {
    setSelecting(null)
    setMsgMenu({ x, y, from, name: m.role === 'user' ? 'Your message' : `${botOf(m.bot_id).name}'s reply`, items: menuItems(m, text, task, from) })
  }
  // Opened from its button (a keyboard, a screen reader), focus goes back there; a long press leaves it alone (focusing
  // the composer would bring up the keyboard).
  const closeMenu = (from = msgMenu?.from) => { from?.focus(); setMsgMenu(null) }
  const press = (m: Message, text: string, task: TaskDraft | null) => {
    // Held still long enough (our timer, or Android's own long press, whichever is first): the menu opens.
    const held = () => {
      const p = pressing.current
      if (!p || p.moved) return false
      clearTimeout(p.t)
      pressing.current = null
      // The finger is still down: the click its lift may make mustn't land on the menu that just opened under it.
      const stop = (ev: Event) => { ev.preventDefault(); ev.stopPropagation() }
      const off = () => { window.removeEventListener('click', stop, true); window.removeEventListener('pointerdown', off, true) }
      window.addEventListener('click', stop, true)
      window.addEventListener('pointerdown', off, true)
      window.addEventListener('pointerup', () => setTimeout(off, 120), { capture: true, once: true })
      openMenu(p.x, p.y, m, text, task)
      return true
    }
    const drop = () => { clearTimeout(pressing.current?.t); pressing.current = null }
    return selecting === m.id ? {} : {
      onPointerDown: (e: React.PointerEvent) => {
        // A mouse has the icons; links, buttons and ticks inside a message keep their own press.
        if (e.pointerType === 'mouse' || (e.target as Element).closest('a, button, input, select, textarea, summary, label')) return
        drop()
        pressing.current = { x: e.clientX, y: e.clientY, t: window.setTimeout(held, 500), moved: false }
      },
      onPointerMove: (e: React.PointerEvent) => {
        const p = pressing.current
        if (p && Math.hypot(e.clientX - p.x, e.clientY - p.y) > 10) { p.moved = true; clearTimeout(p.t) }
      },
      onPointerUp: drop,
      onPointerCancel: drop,
      // Android's own long-press menu (and text selection) would open too: the message's menu stands in for it.
      onContextMenu: (e: React.MouseEvent) => { if (held() || msgMenu) e.preventDefault() },
    }
  }
  const selectText = (id: number) => {
    setSelecting(id)
    requestAnimationFrame(() => { const el = document.querySelector(`#m${id}.msg-user, #m${id} .msg-bubble`); if (el) getSelection()?.selectAllChildren(el) })
  }
  const menuItems = (m: Message, text: string, task: TaskDraft | null, from?: HTMLElement): MenuItem[] => {
    const close = (run: () => unknown) => () => { closeMenu(from); void run() }
    const done = saved[m.id]
    return [
      ['copy', 'Copy', close(() => copyText(chartPlain(text)).then(() => note('Copied.'), e => tell(`Couldn't copy: ${e}`)))],
      ...(m.role === 'assistant' && canSpeak ? [[speaking === readId(m) ? 'stop' : 'speaker', speaking === readId(m) ? 'Stop reading aloud' : 'Read aloud', close(() => speak(readId(m), text))] as MenuItem] : []),
      ...(done ? [['check', 'Open task', close(() => openTask(done.id))] as MenuItem]
        : task ? [['plus', 'Save as task', close(() => saveDraft(task).then(t => { setSaved(s => ({ ...s, [m.id]: t })); note('Saved as a task.') }, e => tell(`Couldn't save it as a task: ${e}`)))] as MenuItem] : []),
      ...(branchable(m) ? [['branch', 'Branch from here', close(() => branchFrom(m))] as MenuItem] : []),
      ...(m.role === 'assistant' && keepable(m) ? [['archive', 'Keep in Library', close(() => keepReply(m))] as MenuItem] : []),
      ['pencil', 'Select text', close(() => selectText(m.id))],
    ]
  }
  // cont: the same bot's reply right after its last one: one face and name for the run.
  const bubble = (m: Message, last = false, cont = false) => {
    const sched = m.role === 'user' ? m.content.match(SCHEDULED) : null
    if (sched) return (
      <div id={`m${m.id}`} className={'msg-trigger' + anim(m)} title={sched[4]}>
        <Icon name={sched[1] === 'quiet check' ? 'moon' : 'clock'} size={13} />
        <span>{sched[1] === 'quiet check' ? 'Quiet check' : 'Routine'} · {schedule(sched[3])} — {sched[4]}</span>
      </div>
    )
    const handed = m.role === 'user' ? m.content.match(HANDED) : null
    if (handed) return (
      <div id={`m${m.id}`} className={'msg-trigger' + anim(m)} title={handed[2]}>
        <Icon name="user" size={13} />
        <span>Task from {handed[1]} — {handed[2]}</span>
      </div>
    )
    const taskOf = (text: string, label: string): TaskDraft | null => incognito || !ownHere || !titleOf(text) ? null : {
      title: titleOf(text), notes: text,
      source: { kind: 'message', key: `${m.id}:${m.ts}`, label, chat_id: chat.chat_id, bot_id: m.bot_id, ...(m.run_id ? { run_id: m.run_id } : {}) },
    }
    const capture = (task: TaskDraft | null) => saved[m.id]
      ? <button type="button" className="msg-copy done" onClick={() => openTask(saved[m.id].id)} aria-label="Open task" title={`Saved as a task: ${saved[m.id].title}. Open it`}><Icon name="check" size={13} /></button>
      : task && <SaveTask compact chatId={chat.chat_id} task={task} />
    // The way in for a keyboard or screen reader on touch, where the icons are hidden.
    const more = (text: string, task: TaskDraft | null) => <button type="button" className="msg-more" aria-label="Actions for this message"
      onClick={e => { const r = e.currentTarget.getBoundingClientRect(); openMenu(r.left, r.bottom, m, text, task, e.currentTarget) }}><Icon name="more" size={14} /></button>
    if (m.role === 'user') {
      const said = m.content.split('\n\n[Attached:')[0], task = taskOf(said, 'Your message')
      return (
        <div id={`m${m.id}`} className={'msg-user' + anim(m) + (selecting === m.id ? ' text-select' : '')} title={fullTime(m.ts)} style={{ '--pig': pigment(m.bot_id) } as React.CSSProperties} {...press(m, said, task)}>
          <Said text={m.content} />
          {capture(task)}
          {more(said, task)}
        </div>
      )
    }
    const b = botOf(m.bot_id)
    const [text, files] = splitSent(m.content)
    const task = text ? taskOf(text, chat.title ? `${b.name} in ${chat.title}` : b.name) : null
    return (
      <div id={`m${m.id}`} className={'msg-bot' + (cont ? ' cont' : '') + anim(m)} style={{ '--pig': pigment(b.id) } as React.CSSProperties} data-read-run={m.routine_id && m.run_id && !incognito ? m.run_id : undefined}>
        {cont ? <span /> : <Avatar id={b.id} name={b.name} size={28} still />}
        <div className="msg-main">
          {!cont && <div className="msg-head"><b>{b.name}</b><time title={fullTime(m.ts)}>{ago(m.ts)}</time></div>}
          {text && (
            <div className="msg-line">
              <div className={'msg-bubble msg-body' + (selecting === m.id ? ' text-select' : '')} title={cont ? fullTime(m.ts) : undefined} {...press(m, text, task)}><Markdown text={text}
                tracker={text.includes('|') && cid === LOCAL && !group && keepable(m) && openTracker ? { bot: m.bot_id, message: m.id, open: openTracker } : undefined} /></div>
              <span className="msg-tools">
                {branchable(m) && <button type="button" className="msg-copy" onClick={() => branchFrom(m)} aria-label="Branch from here" title="Branch from here: a new conversation that picks up from this message"><Icon name="branch" size={13} /></button>}
                {capture(task)}
                <CopyButton text={text} />
                {canSpeak && <ReadAloudButton id={readId(m)} text={text} />}
                {keepable(m) && <button type="button" className="msg-copy" onClick={() => void keepReply(m)} aria-label="Keep in Library" title="Keep in Library: save this reply as a file"><Icon name="archive" size={13} /></button>}
                {more(text, task)}
              </span>
            </div>
          )}
          {m.cards?.map(c => <ToolCard key={c.key} card={c} onMessage={t => { setText(t); box.current?.focus() }} />)}
          {files.map(f => <SentFile key={f} chatId={chat.chat_id} name={f} />)}
          {/* Only under the latest message: once anything follows, it's been answered one way or another. */}
          {m.content.includes(NO_REMINDER) && m === msgs[msgs.length - 1] && <button type="button" className="btn btn-sm" onClick={() => send(`@${b.name} Set the reminder you said you would.`)} disabled={working}>Set it</button>}
          {/* A reply Mimir's restart cut off: sent again only if you ask (it may have done part of it already). */}
          {m.retry && local && !incognito && m === msgs[msgs.length - 1] && <button type="button" className="btn btn-sm" onClick={() => send(bots.length > 1 ? `@${b.name} ${m.retry}` : m.retry)} disabled={working}><Icon name="retry" size={13} />Try again</button>}
          {m.actions && <Actions actions={m.actions} chatId={chat.chat_id} runId={m.run_id} onChange={() => { log.reload(); onTurn() }} />}
          {m.used && <UsedLine used={m.used} chatId={chat.chat_id} onChange={() => log.reload()} />}
          {m.routine_id && m.run_id && !incognito && <>
            <button type="button" className="why-now-btn" aria-expanded={whyOpen === m.id} onClick={() => setWhyOpen(o => o === m.id ? null : m.id)}>Why now?</button>
            {whyOpen === m.id && <WhyNow chatId={chat.chat_id} runId={m.run_id} onChange={onTurn} />}
          </>}
          {last && setting && openSettings && !working && (
            <div className="msg-actions">
              <button className="btn btn-sm" onClick={() => openSettings(setting)}><Icon name="settings" size={13} />Open Settings → {setting}</button>
              <button className="btn btn-sm btn-ghost" onClick={() => send('It’s connected now. Please try again.')}><Icon name="retry" size={13} />Try again</button>
            </div>
          )}
        </div>
      </div>
    )
  }
  const me = botOf(botId)
  const them = botOf(replier)
  // The last reply says a setting isn't connected yet (bots name it in these words): a way there, and back.
  const setting = msgs.at(-1)?.role === 'assistant' ? msgs.at(-1)!.content.match(/Settings → (Email|Calendar|Web search|Browser)\b/)?.[1] : undefined

  return (
    <div className="page view-in" ref={scroller} onScroll={onScroll}>
      <div className="chat">
        <header className="chat-top" data-tauri-drag-region>
          {top}
          {!incognito && (msgs.length > 0 || hasEarlier) && (searching ? (
          <div className="chat-search">
            <label className="search"><Icon name="search" size={14} />
              <input className="input" type="search" placeholder="Search this chat" aria-label="Search this chat" value={query} autoFocus
                onChange={e => setQuery(e.target.value)} onBlur={() => { if (!query.trim()) setSearching(false) }}
                onKeyDown={e => { if (e.key === 'Escape') { if (!query) setSearching(false); setQuery('') } }} /></label>
            {hits && query.trim() && (
              <div className="transcript">{hits.length ? hits.map(h => (
                <button key={h.id} type="button" className="tl hit" onClick={() => jump(h.id)} title={fullTime(h.ts)}>
                  <span className="mono">{ago(h.ts)}</span><b>{h.role === 'user' ? 'You' : botOf(h.bot_id).name}</b><span>{h.excerpt}</span>
                </button>
              )) : <span className="hint">Nothing in this chat matches.</span>}</div>
            )}
          </div>
          ) : (
            <button type="button" className="chat-tool chat-search-toggle" onClick={() => setSearching(true)} aria-label="Search this chat" title={`Search this chat  ${shortcut('F')}`}><Icon name="search" size={16} /></button>
          ))}
        </header>
        {!incognito && <PinnedCards chatId={chat.chat_id} botId={mine} botName={id => botOf(id).name} />}
        <div className="thread selectable">
          {hasEarlier && msgs.length > 0 && <button type="button" className="btn btn-sm btn-ghost show-earlier" onClick={showEarlier}>Show earlier messages</button>}
          {back && msgs.length > 0 && <p className="so-far" role="note">{back.title && <b>{back.title}</b>}<span>So far: {back.line}</span></p>}
          {msgs.length === 0 && !working && (
            incognito ? (
              <Empty icon="incognito" title="Incognito chat">
                {me.name} won't see or save your memories here, and nothing from this chat is kept: not in history, memory or the run log. It ends when you switch it off or leave.
              </Empty>
            ) : group ? (
              bots.length < 2 ? <Empty icon="users" title="This group needs two bots">Add a bot with the group button at the top, so one of them can answer.</Empty>
              : <Empty icon={<span className="group-faces" aria-hidden="true">{bots.map(b => <Avatar key={b.id} id={b.id} name={b.name} size={36} still />)}</span>} title={bots.length > 3 ? `Talk to these ${bots.length} bots` : `Talk to ${bots.slice(0, -1).map(b => b.name).join(', ')} and ${bots[bots.length - 1]?.name}`}>
                One answers at a time: the one you name (“{bots[1].name}, …” or @{bots[1].name}) or pick, else the one that spoke last. A bot can bring in another; after four replies it’s your turn.
              </Empty>
            ) : local ? (
              <Empty icon={<Avatar id={me.id} name={me.name} size={72} alive beat={text.length} mood={text.trim() ? 'listening' : 'idle'} />} title={`Say hello to ${me.name}`} actions={<div className="starters">{STARTERS.map(s => <button key={s} className="starter" onClick={() => send(s)}>{s}</button>)}</div>}>
                Tell it about yourself or ask for something. Whatever it learns is saved to Memory, where you can see and change it.
              </Empty>
            ) : (
              <Empty icon={CHANNEL[chat.channel]?.icon ?? 'chat'} title="No messages yet">Messages with this {CHANNEL[chat.channel]?.name ?? ''} chat show up here.</Empty>
            )
          )}
          {msgs.map((m, i) => {
            const prev = msgs[i - 1]
            // A new day, or a pause of over an hour: when it was, in the middle.
            const sep = !prev || dayLabel(m.ts) !== dayLabel(prev.ts) || m.ts - prev.ts > 3600
            return (
              <Fragment key={m.id}>
                {sep && <div className="day-sep" role="separator"><span>{dayLabel(m.ts)} {time(new Date(m.ts * 1000))}</span></div>}
                {bubble(m, i === msgs.length - 1, !sep && m.role === 'assistant' && prev.role === 'assistant' && prev.bot_id === m.bot_id)}
                {/* A bot that brought another in: a quiet line, before that one's reply. */}
                {group && m.actions?.filter(a => a.tool === 'bring_in' && a.ok).map((a, j) => (
                  <div key={`j${j}`} className="msg-trigger" title={a.summary.replace(/^Ask .*? to join: /, '')}><Icon name="users" size={13} /><span>{botOf(m.bot_id).name} asked {a.summary.match(/^Ask (.*?) to join/)?.[1] ?? 'another bot'} to join</span></div>
                ))}
              </Fragment>
            )
          })}
          {working && (
            <>
              {pending && !(group && msgs.some(m => m.role === 'user' && m.id > sentFrom)) && <div className="msg-user msg-in" style={{ '--pig': pigment(them.id) } as React.CSSProperties}><Said text={pending} /></div>}
              {steered.map((t, i) => <div key={i} className="msg-user msg-in" style={{ '--pig': pigment(them.id) } as React.CSSProperties}><Said text={t} /></div>)}
              <div className="msg-bot msg-in" style={{ '--pig': pigment(them.id), animationDelay: '120ms' } as React.CSSProperties}>
                <Avatar id={them.id} name={them.name} size={28} alive mood={moodOf(step, draft)} />
                <div className="msg-main"><div className="msg-head"><b>{them.name}</b>{draft && <time>writing…</time>}
                  {/* The long-reply line above the box says it from then on. */}
                  {!long && now - started >= 5 && <time className="elapsed">{now - started >= 60 ? `${Math.floor((now - started) / 60)}m ${(now - started) % 60}s` : `${now - started}s`}</time>}</div>
                  {checklist.length > 0 && (
                    <ol className="steps checklist" aria-label={`Checklist: ${checklist.filter(c => c.done).length} of ${checklist.length} done`}>
                      {checklist.map((c, i) => <li key={i} className={c.done ? 'ok' : 'open'}>{c.done ? <Icon name="check" size={11} /> : <span className="box" />}{c.step}</li>)}
                    </ol>
                  )}
                  {(done.length > 0 || step) && (
                    <ol className="steps" aria-label="What it's doing">
                      {done.map((d, i) => <li key={i} className={d.ok ? 'ok' : 'failed'}><Icon name={d.ok ? 'check' : 'x'} size={11} />{d.summary}</li>)}
                      {step && <li className="now" key={'now' + done.length}><span className="typing" aria-hidden="true"><i /><i /><i /></span><span className="shine">{step}…</span></li>}
                    </ol>
                  )}
                  {computer && !incognito && <ComputerStrip now={computer} botName={them.name} />}
                  {draft ? <div className="msg-line"><div className="msg-bubble msg-body"><Markdown text={draft} caret /></div></div>
                    : !step && <div className="msg-line"><div className="msg-bubble"><span className="typing" aria-label="Thinking"><i /><i /><i /></span></div></div>}</div>
              </div>
            </>
          )}
          {onDecided && <InlineApprovals list={asks} onDecided={onDecided} />}
          {err && (() => {
            const f = failure(err)
            return (
              <div className="send-failed">
                <div className="sf-text"><b>{errBot !== null && `${botOf(errBot).name}: `}{f.title}</b>
                  <details className="inbox-raw"><summary>Details</summary><code className="selectable">{err}</code></details></div>
                {f.fix === 'bot' && openBot && <button className="btn btn-sm" onClick={() => openBot(errBot ?? botId)}>{f.fixLabel}</button>}
                {failed && <button className="btn btn-sm" onClick={() => send(failed)}><Icon name="retry" size={13} />Try again</button>}
              </div>
            )
          })()}
        </div>
        <div className="composer-wrap">
          {unseen && <button className="jump" onClick={() => { setUnseen(false); toEnd(true) }}><Icon name="down" size={13} />{unseen === 'request' ? 'A request is waiting for your OK' : 'New message'}</button>}
          {incognito && <div className="guarded incog" role="status"><Icon name="incognito" size={14} /><span>Incognito: nothing here is saved.</span>
            {!pending && <button className="btn btn-sm btn-ghost" onClick={() => setIncognito?.(false)}>End</button>}</div>}
          {local && !incognito && conv.data?.tainted && !pending && (
            <div className="guarded" role="status">
              <Icon name="shield" size={14} />
              <span>{group ? 'A bot here' : me.name} read outside content (a web page, a file, a tool’s result) in this conversation, so what changes your memory or data asks you first, unless you chose Always for it or set {group ? 'that bot' : me.name} to “Don’t ask me first”.</span>
              <button className="btn btn-sm btn-ghost" onClick={startFresh} title="Start a fresh conversation. Memories are kept.">Start fresh</button>
            </div>
          )}
          {(() => {
            const t = trouble?.(botId)
            return t && !pending && (
              <div className="guarded trouble" role="status"><Icon name="alert" size={14} /><span><b>{me.name} needs attention.</b> {t}</span>
                {openBot && <button className="btn btn-sm btn-ghost" onClick={() => openBot(me.id)}>Settings</button>}</div>
            )
          })()}
          {long && (
            <div className="guarded long" data-testid="long-reply">
              <Icon name="clock" size={14} />
              <span>Still working, {Math.max(1, Math.floor((now - started) / 60))} min.{step && !near && !said ? ` ${step}` : ''}{said && <> {said}</>}</span>
              <button type="button" className="btn btn-sm btn-ghost" onClick={stopLong}>Stop</button>
              {long.can_wait && <button type="button" className="btn btn-sm" onClick={waitLong}>Wait</button>}
            </div>
          )}
          <div className="sr-only" role="status" aria-live="polite">{heard}</div>
          {fresh && <div className="guarded ok" role="status"><Icon name="check" size={14} /><span>{fresh}</span></div>}
          {kept && <div className="guarded ok" role="status" data-testid="kept-note"><Icon name="check" size={14} /><span>Kept in the Library as {kept.path}.</span>
            <button className="btn btn-sm btn-ghost" onClick={() => { openLibrary?.(kept.item); setKept(null) }}>Open it</button></div>}
          {group && bots.length < 2 ? (
            <p className="composer-note">This group needs two bots to answer. Add one with the group button at the top.</p>
          ) : local ? (
            <>
              {!incognito && doc && (
                <div className="attach-row">
                  <span className="attach-file"><Icon name="file" size={13} />{doc.name}
                    <button type="button" aria-label="Remove file" onClick={() => setDoc(null)}><Icon name="x" size={11} /></button></span>
                </div>
              )}
              {!incognito && photos.length > 0 && (
                <div className="attach-row">
                  {photos.map((p, i) => (
                    <span className="attach" key={i}><img src={p.url} alt="" />
                      <button type="button" aria-label="Remove photo" onClick={() => setPhotos(ps => ps.filter((_, j) => j !== i))}><Icon name="x" size={11} /></button></span>
                  ))}
                </div>
              )}
              {mentionHits.length > 0 && (
                <div className="mention-pick" role="listbox" id="mention-list" aria-label="Message which bot?">
                  {mentionHits.map(b => (
                    <button key={b.id} id={`mention-${b.id}`} type="button" role="option" aria-selected={b === onHit} className={b === onHit ? 'on' : undefined} onClick={() => complete(b)}>
                      <Avatar id={b.id} name={b.name} size={18} still />{b.name}
                    </button>
                  ))}
                </div>
              )}
              {/* Who answers, said while you type (the placeholder says it before): the face alone isn't enough. */}
              {group && text.trim() && !working && <p className="composer-note" data-testid="group-order" aria-live="polite">{named.length > 1 ? `${named.map(id => botOf(id).name).join(', then ')} will answer, in that order.` : `${botOf(botId).name} will answer${named.length ? '' : ' (pick another, or name one with @)'}.`}</p>}
              {skillHits.length > 0 && (
                <div className="slash-menu" role="listbox" aria-label="Skills">{skillHits.map(k => (
                  <button key={k.id} type="button" role="option" aria-selected="false" onClick={() => { setText(`/${skillSlug(k.name)} `); box.current?.focus() }}>
                    <code>/{skillSlug(k.name)}</code><span className="hint">{k.description}</span>
                  </button>
                ))}</div>
              )}
              {slot?.text && <div className="followup" data-testid="followup">
                <div className="followup-copy" role="status">
                  <strong>{slot.running && !slot.paused ? 'After this reply' : 'Paused'} · {botOf(slot.bot_id).name}</strong>
                  {!edit && <span>{slot.text}</span>}
                </div>
                {edit ? <>
                  <textarea aria-label="Edit follow-up" value={edit.text} autoFocus onChange={e => setEditing({ ...edit, text: e.target.value })} />
                  <button type="button" className="btn btn-sm" disabled={changing || !edit.text.trim()} onClick={() => changeQueue(edit.text, 'save')}>Save follow-up</button>
                  <button type="button" className="btn btn-sm btn-ghost" disabled={changing} onClick={() => changeQueue(slot.text, 'save')}>Cancel</button>
                </> : <>
                  {!working && !slot.running && <button type="button" className="btn btn-sm" disabled={changing} onClick={resumeQueue}>Send now</button>}
                  {slot.running && slot.paused && <button type="button" className="btn btn-sm" disabled={changing} onClick={() => changeQueue(slot.text, 'save')}>Send after reply</button>}
                  <button type="button" className="btn btn-sm btn-ghost" disabled={changing} onClick={() => changeQueue(slot.text, 'edit')}>Edit</button>
                  <button type="button" className="btn btn-sm btn-ghost" disabled={changing} onClick={() => changeQueue('', 'remove')}>Remove</button>
                </>}
              </div>}
              {working && steerable && text.trim() && <div className="reply-actions">
                <button type="button" className="btn btn-sm" disabled={changing} onClick={() => send()}>Change current reply</button>
                {queueEnabled && !slot?.text && <button type="button" className="btn btn-sm" disabled={changing || !slot?.running} onClick={() => changeQueue(text, 'queue')}>Send after reply</button>}
              </div>}
              <form className={'composer' + (dragging ? ' dropping' : '') + (incognito ? ' incog' : '')} onSubmit={e => { e.preventDefault(); send() }} style={{ '--pig': pigment(me.id) } as React.CSSProperties}
                // Photos are saved to disk, so incognito doesn't take them.
                onDragOver={e => { if (!incognito && e.dataTransfer.types.includes('Files')) { e.preventDefault(); setDragging(true) } }}
                onDragLeave={() => setDragging(false)}
                onDrop={e => { e.preventDefault(); setDragging(false); if (!incognito) addPhotos(e.dataTransfer.files) }}>
                <span className="bot-pick" title={group && named.length ? 'Named in your message' : bots.length > 1 ? 'Choose a bot' : me.name}>
                  <Avatar id={me.id} name={me.name} size={28} alive beat={text.length}
                    mood={working ? moodOf(step, draft) : react ?? (talk.state !== 'idle' || text.trim() ? 'listening' : err ? 'sad' : 'idle')} />
                  {bots.length > 1 && (
                    <select value={botId} disabled={working || named.length > 0} onChange={e => setBotId(Number(e.target.value))} aria-label={group ? 'Who answers' : 'Bot to message'}>
                      {bots.map(b => <option key={b.id} value={b.id}>{b.name}</option>)}
                    </select>
                  )}
                </span>
                {!incognito && (
                  <>
                    <button type="button" className="composer-btn" onClick={() => file.current?.click()} aria-label="Attach a photo or file" title="Attach a photo or file (or paste or drop one here)"><Icon name="attach" size={17} /></button>
                    <input ref={file} type="file" hidden multiple accept="image/png,image/jpeg,image/gif,image/webp,.pdf,.docx,.xlsx,.pptx,.txt,.md,.csv,.json,.log"
                      onChange={e => { if (e.target.files) addPhotos([...e.target.files]); e.target.value = '' }} />
                  </>
                )}
                <textarea ref={box} rows={1} placeholder={incognito ? `Message ${me.name} incognito` : working ? 'Add to what you asked, or change it' : group ? `${me.name} answers (${why})` : `Message ${me.name}`} value={text} onChange={e => setText(e.target.value)} disabled={working && !steerable} autoFocus
                  aria-autocomplete="list" aria-controls={onHit ? 'mention-list' : undefined} aria-activedescendant={onHit ? `mention-${onHit.id}` : undefined}
                  onPaste={e => { if (incognito) return; const imgs = [...e.clipboardData.files].filter(f => f.type.startsWith('image/')); if (imgs.length) { e.preventDefault(); addPhotos(imgs) } }}
                  onKeyUp={talk.keys.onKeyUp} onBlur={talk.keys.onBlur}
                  onKeyDown={e => {
                    talk.keys.onKeyDown(e)
                    if (e.key === 'Tab' && skillHits[0]) { e.preventDefault(); setText(`/${skillSlug(skillHits[0].name)} `); return }
                    if (onHit && (e.key === 'ArrowDown' || e.key === 'ArrowUp')) { e.preventDefault(); setHitAt({ frag, i: (hit + (e.key === 'ArrowDown' ? 1 : mentionHits.length - 1)) % mentionHits.length }); return }
                    if (onHit && ((e.key === 'Tab' && !e.shiftKey) || (e.key === 'Enter' && !e.shiftKey && !e.nativeEvent.isComposing))) { e.preventDefault(); complete(onHit); return }
                    if (e.key === 'Enter' && !e.shiftKey && !e.nativeEvent.isComposing) { e.preventDefault(); send() }
                  }} />
                {inDesktop && !working && (
                  <button type="button" className={'composer-btn' + (talk.state === 'listening' ? ' on' : '')} aria-label="Hold to talk" title={`Hold to talk (or hold ${talkLabel} while typing)`} {...talk.press}><Icon name="mic" size={16} /></button>
                )}
                {talk.web && (!working || steerable || talk.state !== 'idle') && (
                  <button ref={mic} type="button" className={'composer-btn mic' + (talk.state === 'listening' ? ' on' : '')} aria-pressed={talk.state === 'listening'} data-testid="dictate"
                    aria-label={talk.state === 'listening' ? 'Stop dictating' : 'Dictate'} title={talk.state === 'listening' ? 'Stop dictating' : 'Dictate: speak, and the words go in the box'} {...talk.press}>
                    <Icon name={talk.state === 'listening' ? 'stop' : 'mic'} size={16} />
                  </button>
                )}
                {!working && setIncognito && !group && (
                  <button type="button" className={'incog-toggle' + (incognito ? ' on' : '')} aria-pressed={incognito} onClick={() => setIncognito(!incognito)}
                    title={incognito ? 'Back to the normal chat' : 'Incognito chat: no memory, nothing saved'}><Icon name="incognito" size={18} /></button>
                )}
                {working
                  ? <button type="button" className="send stop" aria-label="Stop" title="Stop" onClick={() => invoke('stop', { botId: replier, chatId: cid }).catch(e => setErr(`Couldn't stop it: ${e}`))}><span className="stop-square" /></button>
                  : <button className="send" aria-label="Send" disabled={!text.trim() && !photos.length}><Icon name="send" size={15} /></button>}
              </form>
              {!talk.web && talk.state !== 'idle' && <p className="composer-note">{talk.state === 'listening' ? 'Listening… let go to stop' : 'Writing it out…'}</p>}
              {talk.web && <Dictation talk={talk.web} state={talk.state} openSettings={openSettings} back={backToBox} />}
            </>
          ) : (
            <p className="composer-note">Reply from {CHANNEL[chat.channel]?.name ?? 'the app'}; this is a read-only view.</p>
          )}
        </div>
      </div>
      {msgMenu && <Menu at={msgMenu} name={msgMenu.name} items={msgMenu.items} onClose={() => closeMenu()} />}
    </div>
  )
}
