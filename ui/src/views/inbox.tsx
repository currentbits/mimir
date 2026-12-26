import { useContext, useEffect, useRef, useState, type FocusEvent, type ReactNode } from 'react'
import { createPortal } from 'react-dom'
import { invoke } from '../api'
import { ago, ahead, amountOf, fullTime, IDLE } from '../format'
import { Markdown, openLink } from '../markdown'
import { ask, tell, Avatar, Empty, Icon, Row } from '../ui'
import { runTitle } from './activity'
import { closeGoal } from './cards'
import { goalTask, ownChat, SaveTask, titleOf } from './capture'
import { toolLabel } from './settings'
import { UnreadRoutines } from './routine-advice'
import { Bots, INCOGNITO } from '../shared'
import { LoadingRows, StateLabel, type Tone } from '../foundation'
import './inbox.css'
import type { Approval, BudgetUse, Chat, Hold, Inbox, Run, Tab } from '../types'

/** What an approval would do, in a few words, and whether it can become an "always allow". Only what the card above it
 *  doesn't already say: who asks, what and where are there; Always and its reach are said under Allow for…. */
function approvalRisk(a: Approval): { icon: string; label: string; tone: string; always: boolean } {
  if (a.kind === 'signin') return { icon: 'key', label: 'Sign in here in Mimir, never in a chat. Mimir keeps it for this bot on this site only; the bot never sees it.', tone: 'login', always: false }
  if (a.kind === 'takeover') return { icon: 'laptop', label: 'Only you should do this step. Take over on the live screen, then press Give back.', tone: 'login', always: false }
  if (a.kind === 'login') return { icon: 'key', label: 'Types a saved login on this site.', tone: 'login', always: true }
  if (a.kind === 'send' && a.tool === 'send_file') return { icon: 'send', label: 'Others will see the file (a group, or a guest\'s chat).', tone: 'rule', always: true }
  if (a.kind === 'send') return { icon: 'send', label: 'It goes out from your account, as you.', tone: 'rule', always: true }
  if (a.kind === 'remind') return { icon: 'user', label: 'Goes to someone else’s chat in your household. Asked once for each person.', tone: 'rule', always: true }
  if (a.kind === 'bot') return { icon: 'user', label: 'The new bot uses the same AI account.', tone: 'rule', always: true }
  if (a.kind === 'shell') return { icon: 'alert', label: 'Runs in the bot’s working folder, sandboxed: no network, nothing written outside it. Asks every time.', tone: 'rule', always: false }
  if (a.kind === 'target') return { icon: 'shield', label: 'One of your Never or ask first rules asks (named first). Change them in Settings → Permissions.', tone: 'guarded', always: false }
  if (a.kind === 'userfile') return { icon: 'file', label: 'A file of yours, in the working folder you chose for this bot. Asks every time.', tone: 'rule', always: false }
  if (a.kind === 'plan') return { icon: 'check', label: 'One OK for the whole plan: its tools won\'t ask again during this reply. A step that names no site covers every site.', tone: 'rule', always: true }
  if (a.kind === 'unasked') return { icon: 'shield', label: 'Asking because who or what it acts on wasn’t in your message.', tone: 'guarded', always: true }
  if (a.kind === 'drift') return { icon: 'shield', label: 'Unlike this routine’s earlier runs (why comes first). Allowed, it counts as usual from now on.', tone: 'guarded', always: false }
  if (a.kind === 'loop') return { icon: 'retry', label: 'Deny tells it to stop and say where it got stuck.', tone: 'rule', always: true }
  if (a.kind === 'guest') return { icon: 'user', label: 'Asked in a guest\'s chat. Always would change your rules in every chat.', tone: 'rule', always: true }
  if (a.kind === 'sensitive') return { icon: 'shield', label: 'This run read something you marked sensitive (named first), so everything going out asks.', tone: 'guarded', always: true }
  if (a.kind === 'guarded') return { icon: 'shield', label: 'Asking because the bot read outside content (a web page, a file, a tool’s result).', tone: 'guarded', always: true }
  const t = a.tool, server = t.includes('__') ? t.split('__')[0] : null
  const label =
    t === 'web_fetch' || t === 'browser__browser_navigate' ? 'Goes to a site outside Mimir.'
    : /forget|delete|remove|drop/.test(t) ? 'Deletes something.'
    : t === 'ask_bot' ? 'The other bot does it with its own tools.'
    : server && server !== 'browser' ? 'A tool server: it can change things outside Mimir.'
    : 'Changes your data.'
  const icon = label.startsWith('Goes') ? 'globe' : label.startsWith('Deletes') ? 'trash' : label.startsWith('The other') ? 'user' : server ? 'plug' : 'pencil'
  return { icon, label, tone: label.startsWith('Deletes') ? 'delete' : 'rule', always: true }
}

/** Let an item play its exit before the action that removes it: `leave(id, run)`, `leaving.has(id)`. */
export function useLeave() {
  const [leaving, setLeaving] = useState<Set<number>>(new Set())
  const leave = (id: number, run: () => Promise<unknown>, ms = 240) => {
    setLeaving(s => new Set(s).add(id))
    setTimeout(() => run().finally(() => setLeaving(s => { const n = new Set(s); n.delete(id); return n })), ms)
  }
  return { leaving, leave }
}

/** The Always button's words: the whole tool, the tool on one site, or what a plan or a loop card stops asking. */
const alwaysLabel = (a: Approval) => a.site ? `Always on ${a.site}` : a.kind === 'plan' ? 'Always approve plans' : `Always: ${toolLabel(a.tool).toLowerCase()}`

/** Always means never asking, not even after outside content; in a guest's chat it's a plain allow (still guarded). */
const neverAsks = (a: Approval) => a.kind !== 'guest'

/** Tools that open a site: a card for one without a site (an address with a user name in it) covers every site. */
const SITED = ['web_fetch', 'computer_open', 'browser__browser_navigate']
/** Tools whose extra after-outside-content check (data carried out in an address, a search, keys or typing) Always
 *  turns off too (tools::gate::leaks_out). */
const LEAKS = [...SITED, 'web_search', 'x_search', 'computer_key', 'computer_click', 'computer_type', 'browser__browser_type', 'browser__browser_fill_form']

/** What a card's tool covers, said whole: on its site, or on any site when it opens sites and names none. */
const coverage = (a: Approval) => `${toolLabel(a.tool).toLowerCase()}${a.site ? ` on ${a.site}` : SITED.includes(a.tool) ? ' on any site' : ''}`

/** What pressing Always on this card really does: a rule for the whole tool (or plans, or the tool on one site), for
 *  every bot and chat, and which checks it turns off. Said before it's set; the gate's own order decides what still
 *  asks (your files, commands, Never or ask first rules and a routine's drift hold over Always). */
function alwaysEffects(a: Approval): { lead: string; off: string[]; still: string[] } {
  const still = ['Your Never or ask first rules still hold; changes to your own files, commands and a routine acting unlike its earlier runs still ask.']
  if (a.kind === 'guest') return {
    lead: `Every bot may ${coverage(a)} in every chat, not only this guest’s, with no end.`,
    off: ['The everyday ask for it, as a plain allow rule.'],
    still: ['After a bot reads outside content it still asks.', ...still],
  }
  if (a.kind === 'plan') return {
    lead: 'Bots approve their own plans, in every chat, with no end: no plan card is shown.',
    off: [
      'Your OK on each plan. During a reply with a plan, every tool the plan lists runs without asking wherever it would have asked you in a conversation that read no outside content.',
      'A plan step that names no site covers every site.',
    ],
    still: ['After outside content a plan covers nothing, and each step asks.', ...still],
  }
  const what = a.site ? `${toolLabel(a.tool).toLowerCase()} on ${a.site} (every page there, any request)` : `${coverage(a)}, for anything, not only this request`
  const off = ['Asking after a bot reads outside content (a web page, a file, a message), which could be what’s asking.']
  if (a.kind === 'remind') off.unshift('Asking before a reminder or routine for anyone in your household: every person, not only this one, and every routine it creates.')
  if (a.kind === 'send' && a.tool === 'send_file') off.unshift('Asking before a file goes to a group, a channel or a guest’s chat, any of them.')
  else if (a.kind === 'send') off.unshift('Asking before each email: any address, with any text, as you.')
  if (a.kind === 'bot') off.unshift('Asking before a bot makes another bot, with any role.')
  if (a.kind === 'login') off.unshift(`Asking before a saved login is typed${a.site ? ` on ${a.site}` : ''}.`)
  if (a.kind === 'sensitive') off.push('Asking after a run reads something you marked sensitive.')
  if (a.kind === 'unasked') off.push('Asking when it doesn’t look like what you asked for.')
  if (LEAKS.includes(a.tool)) off.push('The check for an address, a search, keys or typing that could carry your data out.')
  off.push('The check for a bot repeating the same step over and over.')
  return { lead: `Every bot, in every chat, with no end, may ${what}.`, off, still }
}

type Scope = 'run' | 'task' | 'day' | 'always'
const LONGER: Scope[] = ['run', 'task', 'day', 'always']

/** What each longer-lasting answer covers, said before you pick it: who, where, until when, and what still asks. */
function scopeWords(a: Approval, bot: string): Record<Scope, { label: string; desc: string }> {
  const what = coverage(a)
  const until = new Date((Math.floor(Date.now() / 1000) + 86400) * 1000).toLocaleString(undefined, { weekday: 'short', hour: 'numeric', minute: '2-digit' })
  const always = alwaysEffects(a)
  return {
    run: { label: 'Until this reply ends', desc: `${bot} may ${what} again without asking until this reply ends. Steps after outside content still ask.` },
    task: { label: 'For this task', desc: `${bot} may ${what} for this goal in this chat. Access ends when the goal pauses or ends. Separate routines and steps after outside content still ask.` },
    day: { label: 'For 24 hours', desc: `${bot} may ${what} in this chat without asking until ${until}. Other bots, other chats and anything after outside content still ask.` },
    always: { label: alwaysLabel(a), desc: `${always.lead}${neverAsks(a) && a.kind !== 'plan' ? ' Not even after outside content.' : ''} You confirm what it turns off next. Undo it in Settings → Permissions.` },
  }
}

/** One line of a confirmation: who asks, the action itself first, then any note that came before it on the card. */
type ConfirmItem = { key: number; who: string; action: string; notes?: string[]; why?: string }
type Confirming = { title: string; lead?: string; groups: { heading: string; items?: ConfirmItem[]; lines?: string[] }[]; ok: string; danger: boolean }

/** A confirmation with room for a list: every action whole (wrapped, never cut), scrolling between a fixed title and
 *  fixed buttons on a phone as on a desktop. Drawn over the whole window (a portal: a card can sit in a transformed,
 *  animated box). `confirm(...)` resolves true for its button, false for Cancel, Escape or a click beside it. */
function useConfirm(): [ReactNode, (c: Confirming) => Promise<boolean>] {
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

/** A card's text split into the action and the notes the core puts before it (a Never or ask first rule, a routine's drift, a
 *  sensitive source, a loop), so a list shows what would be done first. Nothing is dropped: action + notes is the
 *  whole text. */
function splitNote(summary: string): { action: string; notes: string[] } {
  const notes: string[] = []
  let s = summary
  for (;;) {
    const m = s.match(/^(Your rule “[^”]*” asks\.|Unlike this routine's earlier runs \(.*?\)\.|This run read from .+?, which you marked sensitive\.|The bot keeps repeating this step\. Let it go on\?) +(?=\S)/s)
    if (!m) break
    notes.push(m[1]); s = s.slice(m[0].length)
  }
  return { action: s, notes }
}

/** Tools that send something out as you (by email, messages, a file to others) or type a saved login. */
const OUTBOUND = ['email_send', 'mail_send', 'messages_send', 'send_file', 'computer_signin']

/** Why a card is left out of Allow all, or null when one OK for all of them is safe: only plain asks that send nothing
 *  out and delete nothing. The rest exist because something needs a look, or reach someone: each on its own card. */
function needsOwnLook(a: Approval): string | null {
  switch (a.kind ?? 'rule') {
    case 'signin': return 'Signing in: only you type it, in Mimir.'
    case 'takeover': return 'Taking over the computer: a step only you can do.'
    case 'send': return a.tool === 'send_file' ? 'Sends a file where others see it.' : 'Sends an email as you.'
    case 'login': return 'Types a saved login on a site.'
    case 'sensitive': return 'Asked after reading something you marked sensitive.'
    case 'drift': return 'A routine doing this unlike its earlier runs.'
    case 'guarded': return 'Asked after outside content, which could be what’s asking.'
    case 'unasked': return 'Doesn’t look like what you asked for.'
    case 'target': return 'One of your Never or ask first rules asks for it.'
    case 'userfile': return 'Changes or deletes a file of yours.'
    case 'shell': return 'Runs a command.'
    case 'loop': return 'The bot keeps repeating this step.'
    case 'remind': return 'Sends to someone else’s chat.'
    case 'bot': return 'Makes a new bot.'
    case 'plan': return 'Approves a whole plan at once.'
    case 'guest': return 'Asked in a guest’s chat.'
    case 'rule': break
    default: return 'Review this request individually.'
  }
  if (a.guest) return 'Asked in a guest’s chat.'
  if (a.tool.includes('__')) return 'A tool server can take actions outside Mimir.'
  if (OUTBOUND.includes(a.tool)) return 'Sends something out as you.'
  if (approvalRisk(a).tone === 'delete') return 'Deletes something.'
  return null
}

/** Characters that silently reverse or reorder the text after them show as ⁇, as the core shows them on the card
 *  (gate.rs card_text), so what you read is what goes. */
const plain = (s = '') => s.replace(/[\u202a-\u202e\u2066-\u2069\u200e\u200f\u061c]/g, '⁇')
const squash = (s: string) => s.replace(/\s+/g, ' ').trim()

/** An email card read from its draft: the notes the core put before the email (a Never or ask first rule, a sensitive source, a
 *  routine's drift, a helper asking for another bot), the verb, and the email as one line without its text. Null unless the summary is exactly that email, as
 *  gate.rs describe_email writes it (its text may be cut short there: the draft has all of it); then the card shows its
 *  summary whole, as before. */
export function emailOf(a: Approval): { before: string; verb: string; line: string } | null {
  const d = a.draft
  if (!d || (a.tool !== 'email_send' && a.tool !== 'email_draft')) return null
  const verb = a.tool === 'email_send' ? 'Send' : 'Draft'
  const head = plain(`${verb} an email to ${d.to_shown ?? d.to ?? ''}${d.cc?.trim() ? ` (cc ${d.cc_shown ?? d.cc})` : ''}${d.account?.trim() ? ` from ${d.account}` : ''}: "${d.subject ?? ''}" — `)
  const at = a.summary.indexOf(head)
  if (at < 0) return null
  let rest = a.summary.slice(at + head.length), cut = false
  for (const end of [/… \(\+\d+ more characters not shown\)$/, /…\[truncated\]$/]) {
    const m = rest.match(end)
    if (m) { rest = rest.slice(0, m.index); cut = true }
  }
  const body = squash(plain(d.body)), said = squash(rest)
  if (cut ? !body.startsWith(said) : body !== said) return null
  return { before: a.summary.slice(0, at).trim(), verb, line: plain(`${verb === 'Send' ? 'Email' : 'Draft an email to'} ${d.to_shown ?? d.to}${d.cc?.trim() ? ` (cc ${d.cc_shown ?? d.cc})` : ''}: “${d.subject ?? ''}”`) }
}

/** Who an email is from and to, as labelled lines (look-alike addresses flagged by the core in to_shown / cc_shown). */
function EmailHead({ d, subject }: { d: Record<string, string>; subject?: boolean }) {
  return (
    <dl className="email-head selectable">
      {d.account?.trim() && <><dt>From</dt><dd>{plain(d.account)}</dd></>}
      <dt>To</dt><dd>{plain(d.to_shown ?? d.to)}</dd>
      {d.cc?.trim() && <><dt>Cc</dt><dd>{plain(d.cc_shown ?? d.cc)}</dd></>}
      {subject && <><dt>Subject</dt><dd>{plain(d.subject)}</dd></>}
    </dl>
  )
}

type Decide = (id: number, approve: boolean, always?: 'tool' | 'site' | Exclude<Scope, 'always'>, more?: { edits?: Record<string, string>; reason?: string }) => void

/** What you've typed on a card (an email's edits, why you say no), kept while the card is off screen: moving to another
 *  page, or answering from Inbox instead of the chat, doesn't lose it. Gone once the card is answered. */
type Typed = { edits: Record<string, string> | null; why: string | null }
const typed = new Map<string, Typed>()
// With its time: another server's request can have the same number.
const typedKey = (a: Approval) => `${a.id}-${a.created_at}`

/** One approval: what it does, and Deny / Allow for… / Allow once. Shared by the chat that asked and the inbox.
 *  Allow once is always the main button, however often you allowed this before: how often you said yes isn't a yes
 *  for longer. The longer answers are the core's (`a.choices`), each said in full before you pick it. An email's
 *  subject and text can be edited first (who it's to can't); Deny can say why, for the bot. */
export function ApprovalCard({ a, where, leaving, decide }: {
  a: Approval; where?: string; leaving: boolean; decide: Decide
}) {
  const botOf = useContext(Bots)
  const b = botOf(a.bot_id)
  const risk = approvalRisk(a)
  const longer = LONGER.filter(s => a.choices ? a.choices.includes(s) : s === 'always' && risk.always)
  const [edits, setEdits] = useState(() => typed.get(typedKey(a))?.edits ?? null)
  const [why, setWhy] = useState(() => typed.get(typedKey(a))?.why ?? null)
  const key = typedKey(a)
  useEffect(() => { if (edits || why !== null) typed.set(key, { edits, why }); else typed.delete(key) }, [key, edits, why])
  // Coming back to a half-typed reason doesn't take the focus; pressing Deny… does.
  const [asked, setAsked] = useState(false)
  const [picking, setPicking] = useState(false)
  const d = a.draft
  // Only what changed goes back; approving sends what's on the card.
  const changed = edits && d ? Object.fromEntries(Object.entries(edits).filter(([k, v]) => v !== d[k])) : {}
  const approve = (always?: 'tool' | 'site' | Exclude<Scope, 'always'>) => decide(a.id, true, always, Object.keys(changed).length ? { edits: changed } : undefined)
  const [confirming, confirm] = useConfirm()
  // Always is a rule for the whole tool (or plans), for every bot and chat: what it turns off is said, and confirmed,
  // before it's set, whatever made this card ask.
  const always = async () => {
    const e = alwaysEffects(a)
    if (!await confirm({ title: `${alwaysLabel(a)}?`, lead: e.lead, ok: 'Always allow', danger: true, groups: [
      { heading: 'This turns off', lines: e.off },
      { heading: 'Still asks', lines: [...e.still, 'Undo it in Settings → Permissions.'] },
    ] })) return
    approve(a.site ? 'site' : 'tool')
  }
  const pick = (s: Scope) => s === 'always' ? void always() : approve(s)
  const deny = () => decide(a.id, false, undefined, why?.trim() ? { reason: why.trim() } : undefined)
  const words = scopeWords(a, b.name)
  const mail = d ? emailOf(a) : null
  // Before the email: the core's notes; with a summary not in the expected form, all of it (nothing is dropped).
  const lead = mail ? mail.before : d ? a.summary : ''
  return (
    <div className={'approval tone-' + risk.tone + (leaving ? ' leaving' : '')}>
      <Avatar id={b.id} name={b.name} size={32} mood="asking" />
      <div className="approval-main">
        <div className="ask">{b.name} {a.kind === 'takeover' ? 'needs you on the computer' : a.kind === 'signin' ? 'needs you to sign in' : 'needs your OK'}{where && ` · ${where}`}</div>
        {d && (edits || mail) ? <>
          {lead && <div className="what what-note selectable">{lead}</div>}
          {mail && <div className="what">{mail.verb} an email</div>}
          {edits ? <div className="draft-edit">
            <EmailHead d={d} />
            <label className="draft-field"><span>Subject</span>
              <input className="input" aria-label="Subject" value={edits.subject ?? ''} onChange={e => setEdits({ ...edits, subject: e.target.value })} /></label>
            <label className="draft-field"><span>Text</span>
              <textarea className="textarea" aria-label="Text" rows={8} value={edits.body ?? ''} onChange={e => setEdits({ ...edits, body: e.target.value })} /></label>
          </div> : <>
            <EmailHead d={d} subject />
            <div className="email-body selectable">{plain(d.body)}</div>
          </>}
        </> : <div className="what selectable">{a.summary}</div>}
        <div className="risk"><Icon name={risk.icon} size={12} />{risk.label}</div>
        {a.kind === 'rule' && (a.allowed_before ?? 0) >= 2 && longer.length > 0 && <div className="learned">You’ve allowed this {a.allowed_before} times. To be asked less, pick how long under Allow for….</div>}
        {a.delivery?.includes('failed:') && <div className="parked">Its card couldn't be sent on {a.delivery.split('failed:')[1].split(':')[0]}, so answer it here.</div>}
        {a.parked && <div className="parked">From a routine. It runs when you approve; it waits {((w: string) => w.startsWith('in ') ? `for ${w.slice(3)}` : `until ${w}`)(ahead(a.expires_at))}.</div>}
        {picking && why === null && <div className="scopes" role="group" aria-label="Allow for how long">
          {longer.map(s => (
            <button key={s} type="button" className={'scope' + (s === 'always' ? ' scope-always' : '')} onClick={() => pick(s)}>
              <b>{words[s].label}</b><span>{words[s].desc}</span>
            </button>
          ))}
        </div>}
      </div>
      {a.kind === 'signin' ? <div className="choices">
        <button className="btn" onClick={() => decide(a.id, false)}>Can’t now</button>
        <a className="btn btn-primary" href="#signin">Sign in</a>
      </div> : a.kind === 'takeover' ? <div className="choices">
        <button className="btn" onClick={() => decide(a.id, false)}>Can’t now</button>
        <button className="btn" onClick={() => decide(a.id, true)}>Done</button>
        <a className="btn btn-primary" href="#computer">Open the computer</a>
      </div> : why !== null ? <form className="choices deny-why" onSubmit={e => { e.preventDefault(); deny() }}>
        <input className="input" autoFocus={asked} placeholder="Why? (optional; the bot reads it)" aria-label="Why not" value={why} onChange={e => setWhy(e.target.value)}
          onKeyDown={e => { if (e.key === 'Escape') setWhy(null) }} />
        <button type="button" className="btn" onClick={() => setWhy(null)}>Back</button>
        <button type="submit" className="btn btn-danger">Deny</button>
      </form> : <div className="choices">
        <button className="btn" onClick={() => { setAsked(true); setWhy('') }}>Deny…</button>
        {d && <button className="btn" onClick={() => setEdits(edits ? null : { subject: d.subject ?? '', body: d.body ?? '' })}>{edits ? 'Undo edits' : 'Edit'}</button>}
        {longer.length > 0 && <button className="btn" aria-expanded={picking} onClick={() => setPicking(!picking)}>{picking ? 'Back' : 'Allow for…'}</button>}
        <button className="btn btn-primary" onClick={() => approve()}>{a.kind === 'plan' ? 'Approve plan' : Object.keys(changed).length ? (a.tool === 'email_send' ? 'Send as edited' : 'Allow as edited') : 'Allow once'}</button>
      </div>}
      {!a.parked && <Countdown until={a.expires_at} />}
      {confirming}
    </div>
  )
}

/** Decide on approvals with the leave animation, then refresh. */
function useDecide(onDecided: () => unknown) {
  const [err, setErr] = useState<string | null>(null)
  const { leaving, leave } = useLeave()
  const decide: Decide = (id, approve, always, more) =>
    leave(id, () => invoke('decide', { id, approve, always: always ?? null, edits: more?.edits ?? null, reason: more?.reason ?? null }).then(() => { for (const k of typed.keys()) if (k.startsWith(`${id}-`)) typed.delete(k); setErr(null); return onDecided() }, e => setErr(String(e))))
  return { err, leaving, decide }
}

/** Answer several at once. Deny covers every card (each bot is told no). Allow covers only plain asks that send
 *  nothing out and delete nothing, each once: the rest are left for their own cards, and the confirmation says which
 *  and why. Every action is listed whole before anything is decided. */
function DecideAll({ list, decide }: { list: Approval[]; decide: (id: number, approve: boolean) => unknown }) {
  const botOf = useContext(Bots)
  const [confirming, confirm] = useConfirm()
  if (list.length < 2) return null
  const safe = list.filter(a => !needsOwnLook(a))
  const skipped = list.filter(a => needsOwnLook(a))
  const item = (a: Approval, why?: string): ConfirmItem => ({ key: a.id, who: botOf(a.bot_id).name, ...splitNote(a.summary), why })
  const allow = async () => {
    if (!await confirm({ title: `Allow these ${safe.length}, once each?`, lead: 'Each is allowed this once, as its card says; nothing is allowed for longer.', ok: `Allow ${safe.length}`, danger: false, groups: [
      { heading: 'Allowed', items: safe.map(a => item(a)) },
      { heading: `Not included: answer ${skipped.length === 1 ? 'it' : 'each'} on ${skipped.length === 1 ? 'its' : 'their'} own card`, items: skipped.map(a => item(a, needsOwnLook(a)!)) },
    ] })) return
    for (const a of safe) decide(a.id, true)
  }
  const deny = async () => {
    if (!await confirm({ title: `Deny all ${list.length}?`, lead: 'Nothing on them is done, and each bot is told you said no.', ok: `Deny ${list.length}`, danger: true, groups: [
      { heading: 'Denied', items: list.map(a => item(a)) },
    ] })) return
    for (const a of list) decide(a.id, false)
  }
  return (
    <div className="decide-all">
      {skipped.length > 0 && safe.length >= 2 && <span className="decide-note">{skipped.length} to answer one by one</span>}
      <button type="button" className="btn btn-sm btn-ghost" onClick={() => void deny()}>Deny all</button>
      {safe.length >= 2 && <button type="button" className="btn btn-sm" onClick={() => void allow()}>{skipped.length ? `Allow ${safe.length}…` : 'Allow all…'}</button>}
      {confirming}
    </div>
  )
}

/** Each request said once to a screen reader, politely, whatever page is open, never again on a later poll. */
const announced = new Set<number>()
export function AnnounceApprovals({ list }: { list: Approval[] }) {
  const botOf = useContext(Bots)
  const ref = useRef<HTMLParagraphElement>(null)
  const ids = list.map(a => a.id).join(',')
  useEffect(() => {
    const fresh = list.filter(a => !announced.has(a.id))
    fresh.forEach(a => announced.add(a.id))
    if (fresh.length && ref.current) ref.current.textContent = fresh.length === 1 ? `${botOf(fresh[0].bot_id).name} is waiting for your OK: ${fresh[0].summary}` : `${fresh.length} requests are waiting for your OK.`
  }, [ids]) // eslint-disable-line react-hooks/exhaustive-deps
  return <p ref={ref} className="sr-only" aria-live="polite" />
}

/** A chat's own live requests, at the end of its thread: part of the conversation, answered where they were asked. */
export function InlineApprovals({ list, onDecided }: { list: Approval[]; onDecided: () => void }) {
  const { err, leaving, decide } = useDecide(onDecided)
  return (
    <div className="chat-asks">
      {list.map(a => <ApprovalCard key={a.id} a={a} leaving={leaving.has(a.id)} decide={decide} />)}
      {err && <p className="error" role="alert">{err}</p>}
    </div>
  )
}

/** Requests not on screen (another bot's, another chat's, a routine's parked ask) as one line at the top of the page,
 *  in the flow: it covers nothing. It says who asks, or how many, and when a live one runs out soon, and opens Inbox at
 *  the most urgent. `here`: how many the open chat shows itself. */
export function ApprovalBar({ list, here, onOpen }: { list: Approval[]; here: number; onOpen: (focus: string) => void }) {
  const botOf = useContext(Bots)
  const [now, setNow] = useState(() => Date.now() / 1000)
  useEffect(() => { const t = setInterval(() => setNow(Date.now() / 1000), 15000); return () => clearInterval(t) }, [])
  // The most urgent: the live one that runs out first, else the oldest routine ask.
  const first = [...list].sort((a, b) => Number(!!a.parked) - Number(!!b.parked) || a.expires_at - b.expires_at)[0]
  const left = first && !first.parked ? first.expires_at - now : Infinity
  const b = first && botOf(first.bot_id)
  const asks = first?.kind === 'takeover' ? 'needs you on the computer' : first?.kind === 'signin' ? 'needs you to sign in' : 'is waiting for your OK'
  if (!first) return null
  return (
    <div className="approval-bar" data-tauri-drag-region>
      <button type="button" className="approval-bar-btn" onClick={() => onOpen('approval-' + first.id)}>
        <Icon name={left < 600 ? 'clock' : 'shield'} size={14} />
        <span className="ab-text">
          {list.length === 1 ? `${b!.name} ${asks}` : here ? `${list.length} more waiting` : `${list.length} requests waiting for your OK`}
          {left < 900 && <span className="ab-soon"> · answer within {left < 60 ? 'a minute' : `${Math.ceil(left / 60)} min`}</span>}
        </span>
        <span className="ab-sep" aria-hidden="true">·</span><b>Review</b>
      </button>
    </div>
  )
}

type SignInCard = { id: number; bot_id: number; site: string; host?: string; steered?: boolean; lookalike?: string | null; foreign?: boolean }

/** The masked form a sign-in card links to (#signin): for the newest card waiting. Only that card's id goes back with
 *  what you type; the link itself carries nothing (no server, token or site), so a link someone sends you can't
 *  point it elsewhere. The page's full address shows above the fields, with a warning when the bot came there after
 *  outside content or the site looks like one you've signed in to before. */
export function SignInForm({ onClose }: { onClose: () => void }) {
  const botOf = useContext(Bots)
  const [a, setA] = useState<SignInCard | null | undefined>()
  useEffect(() => { invoke<SignInCard | null>('signin_card').then(setA, () => setA(null)) }, [])
  const [f, setF] = useState({ user: '', password: '', code: '', totp: '' })
  const [busy, setBusy] = useState(false)
  const [err, setErr] = useState<string | null>(null)
  const [done, setDone] = useState<boolean | null>(null)
  if (a === undefined) return null
  const field = (k: keyof typeof f) => ({ value: f[k], onChange: (e: { target: { value: string } }) => setF({ ...f, [k]: e.target.value }) })
  const host = a?.host || a?.site
  const send = () => {
    if (!a) return
    setBusy(true); setErr(null)
    invoke<{ signed_in: boolean }>('signin_submit', { id: a.id, ...f })
      .then(r => { setF({ user: '', password: '', code: '', totp: '' }); setDone(r.signed_in) }, e => setErr(String(e))).finally(() => setBusy(false))
  }
  return (
    <div className="ask-backdrop" onMouseDown={e => e.target === e.currentTarget && !busy && onClose()}>
      <form className="ask-box" role="dialog" aria-modal="true" aria-label="Sign in" onSubmit={e => { e.preventDefault(); send() }} onKeyDown={e => e.key === 'Escape' && !busy && onClose()}>
        {done !== null ? <>
          <p>{done ? `Signed in to ${a?.site ?? 'the site'}. ${botOf(a?.bot_id ?? 0).name} carries on.` : 'That didn’t sign in. The bot will tell you; it can ask again, or you can take over on the computer.'}</p>
          <div className="ask-actions"><button type="button" className="btn btn-primary" onClick={onClose}>OK</button></div>
        </> : !a ? <>
          <p>No sign-in is waiting: it was used, or ran out after 10 minutes. Ask the bot again.</p>
          <div className="ask-actions"><button type="button" className="btn btn-primary" onClick={onClose}>OK</button></div>
        </> : <>
          <p><b>Sign in to {a.site}</b> for {botOf(a.bot_id).name}. Mimir types this into the page on the computer and keeps it for this bot on {a.site} only. The bot never sees it.</p>
          {a.foreign
            ? <p className="error" role="alert">This address uses letters from another alphabet{a.lookalike ? `, made to look like ${a.lookalike}` : ''}: <b className="mono">{host}</b></p>
            : a.lookalike
            ? <p className="error" role="alert">This isn’t {a.lookalike}, where you’ve signed in before. Check the address before you type a password: <b className="mono">{host}</b></p>
            : a.steered && <p className="error" role="alert">{botOf(a.bot_id).name} came to this site after reading a web page or a message. Check the address before you type a password: <b className="mono">{host}</b></p>}
          <p className="hint">Page: <span className="mono selectable">{host}</span></p>
          <input className="input" aria-label="User name or email" placeholder="User name or email" autoComplete="username" autoFocus {...field('user')} />
          <input className="input" aria-label="Password" placeholder="Password" type="password" autoComplete="current-password" {...field('password')} />
          <input className="input" aria-label="Code (if the site asks for one)" placeholder="Code, if the site asks for one" inputMode="numeric" autoComplete="one-time-code" {...field('code')} />
          <input className="input" aria-label="Authenticator setup key (optional)" placeholder="Authenticator setup key or otpauth:// link (optional)" type="password" autoComplete="off" {...field('totp')} />
          {err && <p className="error">{err}</p>}
          <div className="ask-actions">
            <button type="button" className="btn btn-ghost" disabled={busy} onClick={onClose}>Cancel</button>
            <button className="btn btn-primary" disabled={busy || !(f.user || f.password || f.code || f.totp)}>{busy ? 'Signing in…' : 'Sign in'}</button>
          </div>
        </>}
      </form>
    </div>
  )
}

/** One item per usage limit: every bot on that AI login waits for the same reset. */
const holdGroups = (hs: Hold[]) => Object.values(hs.reduce<Record<string, Hold[]>>((g, h) => { const k = h.cap || h.routine_id ? h.key : `limit:${h.until}`; (g[k] ??= []).push(h); return g }, {}))

export function inboxCounts(i: Inbox | null, troubled: number): Record<TierId, number> {
  if (!i) return { decide: 0, problems: troubled, later: 0 }
  return {
    decide: i.approvals.length + (i.goals ?? []).length + (i.mail ?? []).length,
    problems: Number(!!i.damage) + troubled + i.failed.length + holdGroups(i.holds ?? []).length + Number(!!i.away) + i.missed.length,
    later: (i.budgets ?? []).length + (i.rule_hints ?? []).length + (i.unread ?? []).length + i.suggestions.reduce((n, s) => n + s.count, 0)
      + (i.unconfirmed ?? []).reduce((n, s) => n + s.count, 0) + Number(!!i.server_update),
  }
}

/** A routine's failures in a row: at FAILS_FIX Needs you suggests a fix, at FAILS_PAUSE Mimir pauses it (db::FAILS_FIX, db::FAILS_PAUSE). */
const FAILS_FIX = 3, FAILS_PAUSE = 10

/** A failed run in plain words, with the fix that most likely helps. */
export function failure(error: string | null, status?: Run['status'], delivered?: string | null): { title: string; fix: 'bot' | 'chat' | 'routines' | null; fixLabel?: string } {
  if (status !== 'error' && delivered?.startsWith('not sent')) return { title: `A routine ran, but its result couldn't be sent ${delivered.replace(/^not sent to (\w+).*/, (_, k: string) => `to ${k[0].toUpperCase()}${k.slice(1)}`)}`, fix: 'chat', fixLabel: 'Read it in the chat' }
  if (status === 'missed') return { title: error ?? 'A routine didn’t run on time', fix: 'routines', fixLabel: 'See routines' }
  const e = (error ?? '').toLowerCase()
  if (/usage limit|rate limit|quota|429/.test(e)) return { title: 'Hit the AI plan\'s usage limit', fix: 'bot', fixLabel: 'Use another account or model' }
  if (/rejected|unauthor|401|logged in|log in|sign in|signed in|api key/.test(e)) return { title: 'The AI account isn\'t signed in or its key was rejected', fix: 'bot', fixLabel: 'Check the AI account' }
  if (/failed to start|not installed|no such file|not found/.test(e)) return { title: 'Couldn\'t start the AI', fix: 'bot', fixLabel: 'Check the AI account' }
  if (/error sending request|connect|connection refused|dns|unreachable/.test(e)) return { title: 'Couldn\'t reach the AI. Is it running?', fix: 'bot', fixLabel: 'Check the AI account' }
  if (/pick a model/.test(e)) return { title: 'No model chosen', fix: 'bot', fixLabel: 'Choose a model' }
  // A reply Mimir stopped at its time limit, or when nothing happened: said as the run log says it.
  if (/^stopped(: nothing happened| at the time limit)/.test(e)) return { title: error!.trim(), fix: 'chat', fixLabel: 'Open the chat' }
  if (/timed out|timeout/.test(e)) return { title: 'Took too long and was stopped', fix: 'chat', fixLabel: 'Open the chat' }
  return { title: 'Something went wrong', fix: 'chat', fixLabel: 'Open the chat' }
}

type TierId = 'decide' | 'problems' | 'later'

/** A count with what it counts said to a screen reader, not only the number. */
function Count({ n, of }: { n: number; of: [string, string] }) {
  return <span className="count">{n}<span className="inbox-sr"> {n === 1 ? of[0] : of[1]}</span></span>
}

/** One group of rows inside a tier: its heading, a count and anything acting on the whole group. */
function Sub({ title, count, of, children }: { title: ReactNode; count?: number; of?: [string, string]; children?: ReactNode }) {
  return <div className="section-title"><h3>{title}</h3>{count != null && of && <Count n={count} of={of} />}{children}</div>
}

/** How urgent a part of Needs you is: decisions first, then what stopped working, then what can wait. Each says how
 *  many and is reachable from the summary at the top. */
function Tier({ id, tone, title, state, lead, children }: { id: TierId; tone: Tone; title: string; state: string; lead?: ReactNode; children: ReactNode }) {
  return (
    <section className={'inbox-tier inbox-tier-' + id} id={'inbox-tier-' + id} aria-labelledby={'inbox-tier-' + id + '-title'}>
      <div className="inbox-tier-head">
        <h2 id={'inbox-tier-' + id + '-title'} tabIndex={-1}>{title}</h2>
        <StateLabel tone={tone}>{state}</StateLabel>
      </div>
      {lead && <p className="inbox-tier-lead">{lead}</p>}
      {children}
    </section>
  )
}

/** What a monthly budget's hold stops, as its row's title (Needs you and Today). */
export function budgetHoldTitle(h: Hold, botName: (id: number) => string) {
  const scope = h.key.slice('hold:budget:'.length), who = budgetWho(scope, botName, h.routine)
  return `${who === null ? 'What your bots run on their own' : scope.startsWith('bot:') ? `What ${who} runs on its own` : who} waits until the 1st`
}

/** Whose monthly budget, from its scope (all, bot:<id>, routine:<id>). */
function budgetWho(scope: string, botName: (id: number) => string, routine?: string | null) {
  const [kind, id] = scope.split(':')
  return kind === 'all' ? null : kind === 'bot' ? botName(Number(id)) : `“${routine || 'A routine'}”`
}

/** A monthly budget past 50, 75 or 90% (news, not a problem: nothing waits yet), or one in money that no longer counts
 *  anything because its bots moved to accounts without prices. */
function BudgetNews({ b, routine, reload, openSettings }: { b: BudgetUse; routine: string | null; reload: () => unknown; openSettings: (find?: string) => void }) {
  const botOf = useContext(Bots)
  const who = budgetWho(b.scope, id => botOf(id).name, routine)
  const near = b.pct >= 90
  const title = b.stale ? `${who ?? 'Your bots together'}’s monthly budget no longer counts anything`
    : near ? `${who ?? 'Your bots together'} ${who === null ? 'are' : 'is'} nearly at ${who === null ? 'this month’s' : 'its monthly'} budget: ${Math.floor(b.pct)}%`
    : `${who ?? 'Your bots together'} ${who === null ? 'have' : 'has'} used ${Math.floor(b.pct)}% of ${who === null ? 'this month’s' : 'its monthly'} budget`
  return (
    <div className="inbox-row" data-testid={`budget-alert-${b.scope}`} data-level={b.stale ? 'stale' : near ? 'near' : 'news'}>
      <span className="row-icon"><Icon name={b.stale || near ? 'alert' : 'activity'} size={15} /></span>
      <div className="inbox-main">
        <div className="inbox-title">{title}</div>
        <div className="inbox-desc">{b.stale
          ? 'It’s in dollars, but its AI account now reports no prices, so nothing is counted against it and it stops nothing. Set it in tokens instead.'
          : <>{amountOf(b.unit, b.spent)} of {amountOf(b.unit, b.amount)} so far.{b.unpriced > 0 ? ` ${plural(b.unpriced, 'run', 'runs')} without a price aren’t in it.` : ''}{b.list_price ? ' Claude’s figures are at list price: a Claude plan isn’t billed per message.' : ''} At the budget, what runs on its own waits until the 1st, and you’re asked here.</>}</div>
      </div>
      <div className="row-ctl">
        <button className="btn btn-sm btn-ghost" onClick={() => openSettings('Usage forecast')}>Change it</button>
        {!b.stale && <button className="btn btn-sm btn-ghost" aria-label={`Dismiss: ${who ?? 'your bots together'} at ${Math.floor(b.pct)}%`} onClick={() => invoke('budget_alert_dismiss', { scope: b.scope }).then(reload, e => tell(`Couldn't dismiss it: ${e}`))}>Dismiss</button>}
      </div>
    </div>
  )
}

/** Focus after an answer whose row goes, when it was on that row: on its part's heading, else the page's. */
const focusAfter = (...parts: string[]) => requestAnimationFrame(() => {
  if (document.activeElement && document.activeElement !== document.body) return
  const next = parts.map(p => document.getElementById(`inbox-tier-${p}-title`)).find(Boolean) ?? document.querySelector<HTMLElement>('.inbox h1')
  next?.focus({ preventScroll: true })
})

/** A monthly budget reached (its hold): go on this month without a limit, raise it, or wait for the 1st. Each acts on
 *  this budget's hold only; the daily caps, usage limits and pauses keep theirs. */
function BudgetHold({ h, reload }: { h: Hold; reload: () => unknown }) {
  const botOf = useContext(Bots)
  const [raising, setRaising] = useState(false)
  const [busy, setBusy] = useState(false)
  const scope = h.key.slice('hold:budget:'.length), b = h.budget
  const who = budgetWho(scope, id => botOf(id).name, h.routine)
  // Its buttons keep focus while it's done (only marked busy); the row goes with the answer.
  const answered = useRef(false), raiseBtn = useRef<HTMLButtonElement>(null)
  useEffect(() => () => { if (answered.current) focusAfter('problems') }, [])
  const act = (go: () => Promise<unknown>, fail: string) => {
    if (busy) return
    setBusy(true); answered.current = true
    go().then(reload, e => { answered.current = false; return tell(`${fail}: ${e}`) }).finally(() => setBusy(false))
  }
  const cancel = () => { setRaising(false); requestAnimationFrame(() => raiseBtn.current?.focus()) }
  const unitWord = b?.unit === 'usd' ? 'dollars' : 'thousand tokens'
  const suggest = b ? (b.unit === 'usd' ? Math.ceil(Math.max(b.amount, b.spent) * 1.5) : Math.ceil(Math.max(b.amount, b.spent) * 1.5 / 1000)) : 0
  const raise = (raw: string) => {
    const n = Number(raw)
    if (!b || !Number.isFinite(n) || n <= 0) return tell('Enter an amount above 0.')
    const amount = b.unit === 'usd' ? Math.round(n * 100) / 100 : Math.round(n * 1000)
    act(() => invoke('forecast', { budget: { scope, unit: b.unit, amount } }), 'Couldn’t raise it')
  }
  const b2 = h.bot_id ? botOf(h.bot_id) : null
  return (
    <div className="inbox-row" data-testid={`budget-hold-${scope}`}>
      {b2 ? <Avatar id={b2.id} name={b2.name} size={28} still /> : <span className="row-icon"><Icon name="pause" size={15} /></span>}
      <div className="inbox-main">
        <div className="inbox-title">{budgetHoldTitle(h, id => botOf(id).name)}</div>
        <div className="inbox-desc">{b ? `${who === null ? 'Together they reached this month’s' : 'It reached its monthly'} budget: ${amountOf(b.unit, b.spent)} of ${amountOf(b.unit, b.amount)}.` : `${capital(h.why)}.`}{scope.startsWith('routine:') ? '' : ' Your own messages are still answered; people you share a bot with wait.'}{b?.list_price ? ' Claude’s figures are at list price: a Claude plan isn’t billed per message.' : ''}</div>
        {raising && b && (
          <form className="inbox-raise" onSubmit={e => { e.preventDefault(); raise(new FormData(e.currentTarget).get('amount') as string) }}>
            <label><span className="inbox-sr">New monthly budget, in {unitWord}</span>
              {b.unit === 'usd' && <span aria-hidden="true">$</span>}
              <input name="amount" className="input mono" type="number" min={0} step={b.unit === 'usd' ? 0.01 : 1} defaultValue={suggest} autoFocus style={{ width: 96 }} />
              {b.unit === 'tokens' && <span className="hint" aria-hidden="true">k tokens</span>}
            </label>
            <button className="btn btn-sm btn-primary" aria-disabled={busy}>Save</button>
            <button type="button" className="btn btn-sm btn-ghost" onClick={cancel}>Cancel</button>
          </form>
        )}
      </div>
      {!raising && <div className="row-ctl">
        <button className="btn btn-sm" aria-disabled={busy} title="No limit until the 1st" onClick={() => act(() => invoke('hold_clear', { key: h.key }), 'Couldn’t let it go on')}>Go on this month</button>
        {b && <button ref={raiseBtn} className="btn btn-sm" aria-disabled={busy} onClick={() => { if (!busy) setRaising(true) }}>Raise it</button>}
        <button className="btn btn-sm btn-ghost" aria-disabled={busy} onClick={() => act(() => invoke('budget_wait', { key: h.key }), 'Couldn’t do that')}>Wait until the 1st</button>
      </div>}
    </div>
  )
}

const plural = (n: number, one: string, many: string) => `${n} ${n === 1 ? one : many}`
const capital = (s: string) => s ? s[0].toUpperCase() + s.slice(1) : s
const reduceMotion = () => typeof matchMedia === 'function' && matchMedia('(prefers-reduced-motion: reduce)').matches

/** The item in Needs you a deep link points at (approval-<id>, run-<id>, mail-<id>), if any. */
const itemOf = (f?: string) => f && /^(approval|run|mail)-\d+$/.test(f) ? f : null

/** How long a deep-linked item may take to arrive (the inbox polls) before it's said to be gone. */
const FIND_FOR_MS = 5000

/** What a deep link that found nothing (or found it expired) says. */
function staleWords(item: string, expired: boolean): string {
  if (item.startsWith('mail-')) return 'This email is no longer waiting in your Inbox.'
  if (item.startsWith('approval-')) return expired
    ? 'That request ran out before anyone answered, so it wasn’t done. The bot can ask again.'
    : 'That request isn’t waiting any more: it was answered, here or in a chat app, or it ran out.'
  return 'That run isn’t listed any more: it was dismissed, or it worked when it was tried again. Activity has every run.'
}

/** Needs you, ordered by what's most urgent: decisions (approvals, goals, replies), then what stopped working, then
 *  suggestions that can wait. `focus` scrolls to and focuses one item: approval-<id> or run-<id> (a failed run). A new
 *  value opens it again. What bots are working on is in Tasks → Following. */
export function InboxView({ data, troubled, reload, chats, chatName, openBot, openChat, openSettings, focus, loadError }: {
  data: Inbox | null; troubled: { id: number; text: string }[]; reload: () => unknown; chats: Chat[]; chatName: (c: Chat) => string; openBot: (id: number) => void; openChat: (chat: number, view: Tab) => void; openSettings: (find?: string) => void
  focus?: string; loadError: string | null
}) {
  const botOf = useContext(Bots)
  const { err, leaving, decide } = useDecide(reload)
  const gone = useLeave()
  const where = (id: number) => { const c = chats.find(x => x.chat_id === id); return id === INCOGNITO ? 'Incognito chat' : c ? chatName(c) : `chat ${id}` }
  const dismiss = (kind: 'run' | 'approval' | 'mail', id: number) => gone.leave(id, () => invoke('inbox_dismiss', { kind, id }).then(reload, e => { reload(); return tell(`Couldn't dismiss it: ${e}`) }))
  const item = itemOf(focus)
  const [target, setTarget] = useState<string | null>(null)
  const [stale, setStale] = useState<string | null>(null)
  // What an answer to "Routines nobody reads" did: stays (announced, with focus on it) after its last card goes.
  const [said, setSaid] = useState<{ id: number; text: string } | null>(null)
  const saidOk = useRef<HTMLButtonElement>(null)
  useEffect(() => {
    if (!said) return
    // On to the next routine asked about, if any; otherwise on what was done.
    const next = document.querySelector<HTMLButtonElement>(`[data-testid^="unread-"]:not([data-testid="unread-${said.id}"]):not([data-testid="unread-said"]) button`)
    ;(next ?? saidOk.current)?.focus()
  }, [said])
  // Recheck the DOM on each inbox refresh, but never move focus back after the item was found.
  const resolved = useRef<string | null>(null)
  useEffect(() => {
    if (!item || !data || resolved.current === item) return
    const frame = requestAnimationFrame(() => {
      const el = document.getElementById('inbox-' + item)
      if (!el) return
      resolved.current = item
      setTarget(item)
      if (el.dataset.expired) setStale(staleWords(item, true))
      el.scrollIntoView({ block: 'center', behavior: reduceMotion() ? 'auto' : 'smooth' })
      el.focus({ preventScroll: true })
    })
    return () => cancelAnimationFrame(frame)
  }, [item, data])
  useEffect(() => {
    if (!item) return
    const timer = setTimeout(() => {
      if (resolved.current !== item) { resolved.current = item; setStale(staleWords(item, false)) }
    }, FIND_FOR_MS)
    return () => clearTimeout(timer)
  }, [item])
  const jump = (id: TierId) => {
    // Only the damage notice is a problem when its tier has nothing else to show.
    const box = document.getElementById('inbox-tier-' + id) ?? document.getElementById('inbox-damage')
    box?.scrollIntoView({ block: 'start', behavior: reduceMotion() ? 'auto' : 'smooth' })
    document.getElementById('inbox-tier-' + id + '-title')?.focus({ preventScroll: true })
  }
  // The highlight stays while focus is on the item or inside it, and goes when you move on.
  const anchor = (item: string) => ({ id: 'inbox-' + item, tabIndex: -1, onBlur: (e: FocusEvent<HTMLElement>) => {
    if (target === item && !e.currentTarget.contains(e.relatedTarget as Node | null)) setTarget(null)
  } })
  const marked = (item: string) => target === item ? ' inbox-target' : ''

  const counts = inboxCounts(data, troubled.length)
  const total = counts.decide + counts.problems + counts.later
  const head = (
    <div className="page-head"><div><h1 className="display" tabIndex={-1}>Needs you</h1>
      <p className="lead">Decisions first, then anything that stopped working, then suggestions that can wait.</p></div>
    </div>
  )
  if (!data && loadError) return <div className="inbox">{head}<p role="alert" className="error">{loadError} <button className="btn btn-sm" onClick={reload}>Retry</button></p></div>
  if (!data) return <div className="inbox">{head}<LoadingRows label="Loading what needs you" /></div>
  const notice = <>
    {stale && (
      <div className="inbox-stale" role="status">
        <Icon name="clock" size={14} />
        <span>{stale}</span>
        <button type="button" className="btn btn-sm btn-ghost" onClick={() => setStale(null)}>OK</button>
      </div>
    )}
    <p className="sr-only" role="status">{said?.text}</p>
    {said && (
      <div className="inbox-stale" data-testid="unread-said">
        <Icon name="check" size={14} />
        <span id="unread-said">{said.text}</span>
        <button type="button" ref={saidOk} className="btn btn-sm btn-ghost" aria-describedby="unread-said" onClick={() => { setSaid(null); focusAfter() }}>OK</button>
      </div>
    )}
  </>
  if (!total) return (
    <div className="inbox">{head}{notice}
      <Empty icon="check" title="All clear">Nothing needs you right now. Approvals, runs that didn't work, bots that can't connect, memory suggestions and memories to confirm show up here.</Empty>
    </div>
  )

  // Live requests run out (and count as denied): the soonest first, then routine asks, which wait longer.
  const approvals = [...data.approvals].sort((a, b) => Number(!!a.parked) - Number(!!b.parked) || a.expires_at - b.expires_at)
  const live = approvals.filter(a => !a.parked).length
  const goals = data.goals ?? [], mail = data.mail ?? []
  const budgetHolds = (data.holds ?? []).filter(h => h.key.startsWith('hold:budget:')), budgetAlerts = data.budgets ?? []
  const holds = holdGroups((data.holds ?? []).filter(h => !h.key.startsWith('hold:budget:')))
  const hints = data.rule_hints ?? [], unconfirmed = data.unconfirmed ?? [], unread = data.unread ?? []
  const SUMMARY: { id: TierId; tone: Tone; words: (n: number) => string }[] = [
    { id: 'decide', tone: 'waiting', words: n => plural(n, 'decision', 'decisions') },
    { id: 'problems', tone: 'blocked', words: n => plural(n, 'problem', 'problems') },
    { id: 'later', tone: 'neutral', words: n => `${n} for later` },
  ]

  return (
    <div className="inbox">
      {head}
      {notice}
      <nav className="inbox-summary" aria-label="What needs you, by urgency">
        {SUMMARY.filter(s => counts[s.id] > 0).map(s => (
          <button key={s.id} type="button" className={'inbox-sum inbox-sum-' + s.id} onClick={() => jump(s.id)} aria-label={`${s.words(counts[s.id])}: go to them`}>
            <StateLabel tone={s.tone}>{s.words(counts[s.id])}</StateLabel>
          </button>
        ))}
      </nav>
      {data.damage && <div className="group inbox-urgent" id="inbox-damage" role="alert">
        <div className="inbox-row">
          <span className="row-icon"><Icon name="alert" size={15} /></span>
          <div className="inbox-main">
            <div className="inbox-title">The database reports damage</div>
            <div className="inbox-desc selectable">Today's check found: {data.damage}. No backup was taken over the good ones; restore the latest from Settings.</div>
          </div>
          <div className="row-ctl"><button className="btn btn-sm" onClick={() => openSettings()}>Restore a backup…</button></div>
        </div>
      </div>}

      {counts.decide > 0 && <Tier id="decide" tone="waiting" title="Decide" state={`${counts.decide} waiting on you`}
        lead={live > 0 ? `A live request counts as denied when its bar runs out, so the soonest is first.${approvals.length > live ? ' Routine asks wait longer, after them.' : ''}` : undefined}>
        {approvals.length > 0 && <>
          <Sub title="Waiting for your OK" count={approvals.length} of={['request', 'requests']}><DecideAll list={approvals} decide={decide} /></Sub>
          <div className="inbox-list">{approvals.map(a => (
            <div key={a.id} {...anchor('approval-' + a.id)} className={'inbox-anchor' + marked('approval-' + a.id)} role="group" aria-label={`${botOf(a.bot_id).name} asks: ${a.summary}`}>
              <ApprovalCard a={a} where={where(a.chat_id)} leaving={leaving.has(a.id)} decide={decide} />
            </div>
          ))}</div>
          {err && <p className="error" role="alert">{err}</p>}
        </>}
        {goals.length > 0 && <>
          <Sub title="Goals" count={goals.length} of={['goal', 'goals']} />
          <div className="group">{goals.map(g => {
            const b = botOf(g.bot_id)
            const [tone, state]: [Tone, string] = g.status === 'blocked' ? ['blocked', 'Stuck on you'] : g.status === 'review' ? ['waiting', 'Ready to review'] : ['neutral', 'Paused']
            return (
              <div key={g.id} className="inbox-row">
                <Avatar id={b.id} name={b.name} size={28} still />
                <div className="inbox-main">
                  <div className="inbox-title"><StateLabel tone={tone}>{state}</StateLabel> “{g.text}” {g.status === 'blocked' ? 'needs you' : g.status === 'review' ? 'is ready for your review' : 'is paused'}</div>
                  <div className="inbox-desc">{g.why ? `${g.status === 'review' ? `${b.name} says it’s done, but ` : ''}${g.status === 'review' ? g.why : capital(g.why)}.` : ''} In {where(g.chat_id)}.{g.status === 'paused' ? ' Go on, and it gets the same budget again.' : ''}{g.status === 'review' ? ' Its follow-ups keep checking until you close it.' : ''}</div>
                  {g.status === 'review' && g.evidence && <ul className="inbox-desc evidence">{g.evidence.split('\n').map(l => <li key={l}>{l}</li>)}</ul>}
                </div>
                <div className="row-ctl">
                  {g.status === 'review' && <>
                    <button className="btn btn-sm" onClick={() => invoke('goal_status', { chatId: g.chat_id, status: 'active' }).then(reload, e => tell(`Couldn't send it back: ${e}`))}>Not yet</button>
                    <button className="btn btn-sm btn-primary" onClick={() => closeGoal(g.chat_id, g).then(reload, e => tell(`Couldn't mark it done: ${e}`))}>It’s done</button>
                  </>}
                  {g.status === 'paused' && <button className="btn btn-sm" onClick={() => invoke('goal_status', { chatId: g.chat_id, status: 'active' }).then(reload, e => tell(`Couldn't let it go on: ${e}`))}>Go on</button>}
                  {g.status !== 'paused' && ownChat(chats.find(c => c.chat_id === g.chat_id)) && <SaveTask task={goalTask(g)} />}
                  <button className="btn btn-sm btn-ghost" aria-label={`Open the chat for “${g.text}”`} onClick={() => openChat(g.chat_id, 'chat')}>Open the chat</button>
                </div>
              </div>
            )
          })}</div>
        </>}
        {mail.length > 0 && <>
          <Sub title="Replies for you" count={mail.length} of={['reply', 'replies']} />
          <div className="group">{mail.map(m => {
            const b = botOf(m.bot_id)
            return (
              <div key={m.id} {...anchor('mail-' + m.id)} className={'inbox-row' + (gone.leaving.has(m.id) ? ' leaving' : '') + marked('mail-' + m.id)}>
                <Avatar id={b.id} name={b.name} size={28} still />
                <div className="inbox-main">
                  <div className="inbox-title selectable">{m.from}: “{m.subject}”</div>
                  <div className="inbox-desc selectable">{m.summary}</div>
                  <div className="inbox-desc">{b.name} didn’t answer it: it’s yours. In {m.account} · {ago(m.at)}</div>
                </div>
                <div className="row-ctl">
                  {ownChat(chats.find(c => c.chat_id === m.chat_id)) && <SaveTask task={{
                    title: titleOf(`Reply to ${m.from}: ${m.subject}`), notes: m.summary,
                    source: { kind: 'email', key: String(m.id), label: `${m.from} · ${m.account}`, chat_id: m.chat_id, bot_id: m.bot_id },
                  }} />}
                  <button className="btn btn-sm btn-ghost" onClick={() => openChat(m.chat_id, 'chat')}>Open the chat</button>
                  <button className="btn btn-sm btn-ghost" aria-label={`Done with ${m.from}’s reply`} onClick={() => dismiss('mail', m.id)}>Done</button>
                </div>
              </div>
            )
          })}</div>
        </>}
      </Tier>}

      {counts.problems - (data.damage ? 1 : 0) > 0 && <Tier id="problems" tone="blocked" title="Stopped working" state={plural(counts.problems - (data.damage ? 1 : 0), 'problem', 'problems')}
        lead="Nothing here is done until it’s fixed, run again or dismissed.">
        {troubled.length > 0 && <>
          <Sub title="Can’t connect" count={troubled.length} of={['bot', 'bots']} />
          <div className="group">{troubled.map(t => {
            const b = botOf(t.id)
            return (
              <div key={t.id} className="inbox-row">
                <Avatar id={b.id} name={b.name} size={28} mood="sad" />
                <div className="inbox-main"><div className="inbox-title">{b.name} can't connect</div><div className="inbox-desc">{t.text}</div></div>
                <div className="row-ctl"><button className="btn btn-sm" aria-label={`${b.name}’s settings`} onClick={() => openBot(t.id)}>Settings</button></div>
              </div>
            )
          })}</div>
        </>}
        {data.failed.length > 0 && <>
          <Sub title="Didn’t work" count={data.failed.length} of={['run', 'runs']} />
          <div className="group">{data.failed.map(r => {
            const f = failure(r.error, r.status, r.delivered)
            const b = botOf(r.bot_id)
            const retry = r.status === 'error' ? r.error?.match(/(Trying again at [^.]+\.|This bot's routines wait until [^;]+)/)?.[1] : undefined
            return (
              <div key={r.id} {...anchor('run-' + r.id)} className={'inbox-row' + (gone.leaving.has(r.id) ? ' leaving' : '') + marked('run-' + r.id)}>
                <Avatar id={b.id} name={b.name} size={28} mood="sad" />
                <div className="inbox-main">
                  <div className="inbox-title">{f.title}</div>
                  <div className="inbox-desc">{b.name} · {runTitle(r)} · {where(r.chat_id)} · {ago(r.started_at)}{(r.repeats ?? 1) > 1 ? ` · ${r.repeats} times` : ''}</div>
                  {retry && <div className="inbox-desc">{retry}</div>}
                  {(r.streak ?? 0) >= FAILS_FIX && <div className="inbox-desc">Failed {r.streak} times in a row.{f.fixLabel ? ` Suggested fix: ${f.fixLabel.toLowerCase()}.` : ''}{r.pauses ? ` After ${FAILS_PAUSE} in a row it pauses until you resume it.` : ''}</div>}
                  {r.delivered?.startsWith('not sent') && <details className="inbox-raw"><summary>Details</summary><code className="selectable">{r.delivered}</code></details>}
                  {r.error && r.status !== 'missed' && <details className="inbox-raw"><summary>Details</summary><code className="selectable">{r.error}</code></details>}
                </div>
                <div className="row-ctl">
                  {f.fix && <button className="btn btn-sm" onClick={() => f.fix === 'bot' ? openBot(r.bot_id) : openChat(r.chat_id, f.fix === 'routines' ? 'routines' : 'chat')}>{f.fixLabel}</button>}
                  <button className="btn btn-sm btn-ghost" aria-label={`Dismiss: ${f.title}`} onClick={() => dismiss('run', r.id)}>Dismiss</button>
                </div>
              </div>
            )
          })}</div>
        </>}
        {budgetHolds.length > 0 && <>
          <Sub title="Budgets reached" count={budgetHolds.length} of={['budget', 'budgets']} />
          <div className="group">{budgetHolds.map(h => <BudgetHold key={h.key} h={h} reload={reload} />)}</div>
        </>}
        {(holds.length > 0 || data.away) && <>
          <Sub title="Paused" count={holds.length + (data.away ? 1 : 0)} of={['hold', 'holds']} />
          <div className="group">
            {data.away && <div className="inbox-row">
              <span className="row-icon"><Icon name="pause" size={15} /></span>
              <div className="inbox-main">
                <div className="inbox-title">Your routines are paused while you were away</div>
                <div className="inbox-desc">Since {new Date(data.away * 1000).toLocaleDateString(undefined, { weekday: 'short', day: 'numeric', month: 'short' })}, so they don't use up your AI plan on results nobody reads. Your next message to any bot starts them again too. Change after how many days in Settings → Daily digest.</div>
              </div>
              <div className="row-ctl"><button className="btn btn-sm" aria-label="Resume your routines" onClick={() => invoke('away_resume').then(reload, e => tell(String(e)))}>Resume</button></div>
            </div>}
            {holds.map(hs => {
              const h = hs[0], b = botOf(h.bot_id)
              const names = hs.map(x => botOf(x.bot_id).name)
              const who = names.length > 1 ? `${names.slice(0, -1).join(', ')} and ${names[names.length - 1]}` : names[0]
              const what = h.routine ? `“${h.routine}”` : h.routine_id ? 'A routine' : `${who}’s routines`
              // Someone over their daily allowance (#171): their messages get a short note until midnight.
              if (h.person != null) return (
                <div key={h.key} className="inbox-row">
                  <Avatar id={b.id} name={b.name} size={28} still />
                  <div className="inbox-main">
                    <div className="inbox-title">{h.person || 'Someone'} has used today’s share</div>
                    <div className="inbox-desc">{capital(h.why)}. Until {fullTime(h.until)} their messages get a short note instead of an answer.</div>
                  </div>
                  <div className="row-ctl">
                    <button className="btn btn-sm" title="Let them go over their allowance for the rest of today" onClick={() => invoke('hold_clear', { key: h.key }).then(reload, e => tell(`Couldn't allow more: ${e}`))}>Allow more today</button>
                  </div>
                </div>
              )
              // Paused by Mimir after failing FAILS_PAUSE times in a row (not by you): Resume starts the count over.
              if (h.key.startsWith('hold:failing:')) {
                const f = failure(h.why)
                return (
                  <div key={h.key} className="inbox-row">
                    <Avatar id={b.id} name={b.name} size={28} mood="sad" />
                    <div className="inbox-main">
                      <div className="inbox-title">{what} is paused because it kept failing</div>
                      <div className="inbox-desc selectable">Mimir paused it: {h.why}.</div>
                      <div className="inbox-desc">{f.fixLabel ? `Suggested fix: ${f.fixLabel.toLowerCase()}. ` : ''}Then resume it: it runs again from its next time, and the count starts over.</div>
                    </div>
                    <div className="row-ctl">
                      <button className="btn btn-sm" aria-label={`Resume ${what}`} onClick={() => invoke('hold_clear', { key: h.key }).then(reload, e => tell(`Couldn't resume it: ${e}`))}>Resume</button>
                      {f.fix === 'bot' && <button className="btn btn-sm btn-ghost" onClick={() => openBot(h.bot_id)}>{f.fixLabel}</button>}
                    </div>
                  </div>
                )
              }
              // A one-off cut off mid-run, or failed: it waits for you (db::IDLE), not for a time.
              if (h.until >= IDLE) return (
                <div key={h.key} className="inbox-row">
                  <Avatar id={b.id} name={b.name} size={28} still />
                  <div className="inbox-main">
                    <div className="inbox-title">{what} waits for you</div>
                    <div className="inbox-desc">{capital(h.why)}. Run it again?</div>
                  </div>
                  <div className="row-ctl">
                    <button className="btn btn-sm" onClick={() => invoke('hold_clear', { key: h.key }).then(reload, e => tell(`Couldn't run it again: ${e}`))}>Run again</button>
                  </div>
                </div>
              )
              return (
                <div key={h.key} className="inbox-row">
                  <Avatar id={b.id} name={b.name} size={28} still />
                  <div className="inbox-main">
                    <div className="inbox-title">{what} {h.routine_id ? 'waits' : 'wait'} until {fullTime(h.until)}</div>
                    <div className="inbox-desc">{h.cap ? `${capital(h.why)}.` : 'The AI plan reached its usage limit.'} {h.routine_id ? 'It runs' : 'They run'} then, once, and the run log says which times {h.routine_id ? 'it' : 'they'} skipped.</div>
                  </div>
                  <div className="row-ctl">
                    <button className="btn btn-sm" title={h.cap ? 'Let it go over the cap for the rest of today' : 'If you raised the limit or switched account'} onClick={() => Promise.all(hs.map(x => invoke('hold_clear', { key: x.key }))).then(reload, e => tell(`Couldn't let it go on: ${e}`))}>{h.cap ? 'Let it go on today' : 'Run now'}</button>
                    {!h.cap && <button className="btn btn-sm btn-ghost" onClick={() => openBot(h.bot_id)}>Use another account</button>}
                  </div>
                </div>
              )
            })}
          </div>
        </>}
        {data.missed.length > 0 && <>
          <Sub title="Missed" count={data.missed.length} of={['request', 'requests']} />
          <div className="group">{data.missed.map(a => {
            const b = botOf(a.bot_id)
            return (
              <div key={a.id} {...anchor('approval-' + a.id)} data-expired="1" className={'inbox-row' + (gone.leaving.has(a.id) ? ' leaving' : '') + marked('approval-' + a.id)}>
                <Avatar id={b.id} name={b.name} size={28} mood="sad" still />
                <div className="inbox-main">
                  <div className="inbox-title">{a.summary}</div>
                  <div className="inbox-desc">{b.name} asked in {where(a.chat_id)} {ago(a.created_at)}. Nobody answered in time, so it wasn’t done.</div>
                </div>
                <div className="row-ctl"><button className="btn btn-sm btn-ghost" aria-label={`Dismiss the missed request: ${a.summary.slice(0, 80)}`} onClick={() => dismiss('approval', a.id)}>Dismiss</button></div>
              </div>
            )
          })}</div>
        </>}
      </Tier>}

      {counts.later > 0 && <Tier id="later" tone="neutral" title="When you have a moment" state={plural(counts.later, 'item', 'items')}
        lead="Nothing is waiting on these: no bot is stuck, and nothing changes until you say so.">
        {budgetAlerts.length > 0 && <>
          <Sub title="Budgets this month" count={budgetAlerts.length} of={['budget', 'budgets']} />
          <div className="group">{budgetAlerts.map(({ budget: b, routine }) => <BudgetNews key={b.scope} b={b} routine={routine} reload={reload} openSettings={openSettings} />)}</div>
        </>}
        {unconfirmed.length > 0 && <>
          <Sub title="Memories to confirm" />
          <div className="group">{unconfirmed.map(s => (
            <Row key={s.chat_id} icon={<Icon name="shield" size={15} />} title={`${s.count} ${s.count === 1 ? 'memory' : 'memories'} to check`}
              desc={`For ${where(s.chat_id)}. Saved after a bot read outside content, so your bots don't use ${s.count === 1 ? 'it' : 'them'} until you say ${s.count === 1 ? 'it’s' : 'they’re'} right.`}>
              <button className="btn btn-sm" aria-label={`Review memories to confirm for ${where(s.chat_id)}`} onClick={() => openChat(s.chat_id, 'memory')}>Review</button>
            </Row>
          ))}</div>
        </>}
        {data.suggestions.length > 0 && <>
          <Sub title="Memory suggestions" />
          <div className="group">{data.suggestions.map(s => (
            <Row key={s.chat_id} icon={<Icon name="wand" size={15} />} title={`${s.count} suggested ${s.count === 1 ? 'change' : 'changes'}`} desc={`For ${where(s.chat_id)}. Nothing changes until you accept.`}>
              <button className="btn btn-sm" aria-label={`Review suggested memory changes for ${where(s.chat_id)}`} onClick={() => openChat(s.chat_id, 'memory')}>Review</button>
            </Row>
          ))}</div>
        </>}
        {unread.length > 0 && <>
          <Sub title="Routines nobody reads" count={unread.length} of={['routine', 'routines']} />
          <UnreadRoutines list={unread} where={where} reload={reload} said={(id, text) => setSaid({ id, text })} />
        </>}
        {hints.length > 0 && <>
          <Sub title="Ask less?" />
          <div className="group">{hints.map(h => {
            const b = botOf(h.bot_id), key = `${h.tool}:${h.site ?? ''}`
            const what = `“${toolLabel(h.tool)}”${h.site ? ` on ${h.site}` : ''}`
            // A plain Allow, not Always: it stops the everyday ask, and still asks after a bot reads outside content.
            // It's a rule for every bot, so that's said first.
            const accept = async () => {
              if (!await ask(`Allow ${what} without asking?\n\nThis is a rule for every bot in every chat, not only ${b.name}. After a bot reads a web page, a file or a message, it still asks, and your Never or ask first rules still apply. Undo it in Settings → Permissions.`, 'Allow without asking')) return
              await (h.site ? invoke('set_site_rule', { tool: h.tool, host: h.site, action: 'allow' }) : invoke('set_rule', { tool: h.tool, action: 'allow' }))
              reload()
            }
            const dismissHint = () => invoke('rule_hint_dismiss', { tool: h.tool, site: h.site })
            return (
              <div key={key} className="inbox-row">
                <Avatar id={b.id} name={b.name} size={28} still />
                <div className="inbox-main">
                  <div className="inbox-title">You allowed {what} {h.times} times in 30 days</div>
                  <div className="inbox-desc">Last asked by {b.name}, never denied. Allowing it would apply to every bot; after outside content it would still ask. For one bot or one task, use Allow for… on its next card instead.</div>
                </div>
                <div className="row-ctl">
                  <button className="btn btn-sm" onClick={() => accept().catch(e => tell(`Couldn't change the rule: ${e}`))}>Allow…</button>
                  <button className="btn btn-sm btn-ghost" onClick={() => dismissHint().then(reload, e => tell(`Couldn't dismiss it: ${e}`))}>Keep asking</button>
                </div>
              </div>
            )
          })}</div>
        </>}
        {data.server_update && <>
          <Sub title="Update your server" />
          <div className="group">
            <div className="inbox-row">
              <span className="row-icon"><Icon name="server" size={16} /></span>
              <div className="inbox-main">
                <div className="inbox-title">Mimir {data.server_update.latest} is out (your server runs {data.server_update.current})</div>
                <div className="inbox-desc selectable"><Markdown text={data.server_update.how} /></div>
              </div>
              <div className="row-ctl"><a className="btn btn-sm" href={`https://github.com/currentbits/mimir/releases/tag/v${data.server_update.latest}`} onClick={openLink}>What’s new</a></div>
            </div>
          </div>
        </>}
      </Tier>}
    </div>
  )
}

/** A draining bar: when it runs out, the request counts as denied. */
function Countdown({ until }: { until: number }) {
  const [now, setNow] = useState(() => Date.now() / 1000)
  useEffect(() => { const t = setInterval(() => setNow(Date.now() / 1000), 1000); return () => clearInterval(t) }, [])
  const left = Math.max(0, until - now)
  return <span className="timer" style={{ width: `${Math.min(100, (left / 300) * 100)}%` }} title={`Denied automatically in ${Math.floor(left / 60)}:${String(Math.round(left % 60)).padStart(2, '0')}`} />
}
