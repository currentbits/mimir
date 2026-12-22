import type { MouseEvent } from 'react'
import { tok, usd } from '../format'
import { when } from '../shared'
import { Icon } from '../ui'
import { failure } from './inbox'
import type { Routine, Run } from '../types'
import './run-explanation.css'

/** One tool call as the run log keeps it (`tool_calls`). */
export type ToolCall = { id: number; tool: string; summary: string; decision: string; ok: boolean; result: string }

/** What kind of outcome a run had, as the run log records it: nothing here is guessed or asked of an AI. */
export type RunKind = 'running' | 'success' | 'undelivered' | 'silent' | 'unchanged' | 'missed' | 'stopped' | 'failed'

type Tone = 'ok' | 'quiet' | 'warn' | 'bad' | 'wait'
type Step = { text: string; href?: string; label?: string }

export type Explanation = {
  kind: RunKind; tone: Tone; icon: string
  /** One sentence: what happened, in plain words. */
  headline: string
  /** Rows of plain facts from the log, each with its label. */
  facts: { key: 'why' | 'did' | 'result' | 'notice' | 'usage'; label: string; text: string }[]
  /** What you could do now; empty when nothing is needed. */
  next: Step[]
  /** The run log's own words, for anyone who wants them. */
  detail?: string
}

const STOPPED = new Set(['Stopped by you', 'Paused'])
const ASKED = new Set(['ask', 'loop'])
const ALLOWED = new Set(['allow', 'plan', 'grant', 'rehearsal', 'approved later', ...ASKED])

const capital = (s: string) => s ? s[0].toUpperCase() + s.slice(1) : s
const plural = (n: number, one: string, many = one + 's') => `${n} ${n === 1 ? one : many}`
const seconds = (s: number) => s < 60 ? `${s}s` : `${Math.floor(s / 60)}m${s % 60 ? ` ${s % 60}s` : ''}`

/** A reset time a usage-limit error carries ("…limit reached|1791650400"), as the server reads it. */
function resetAt(error: string): number | null {
  for (const p of error.split('|').slice(1)) {
    const t = Number(p.trim().slice(0, 10))
    if (Number.isFinite(t) && t > 1_600_000_000) return t
  }
  return null
}

const clock = (t: number) => new Date(t * 1000).toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' })

/** `runs.delivered`, split: where the result went, then any note the server keeps after " · " (the fallback account). */
function delivery(d: string | null | undefined): { how: string | null; note: string | null } {
  if (!d) return { how: null, note: null }
  if (d.startsWith('on the fallback account')) return { how: null, note: d }
  const i = d.indexOf(' · ')
  return i < 0 ? { how: d, note: null } : { how: d.slice(0, i), note: d.slice(i + 3) }
}

/** Where a result went, in a sentence, and whether that's done, on its way or a problem. */
function whereItWent(how: string): { text: string; state: 'done' | 'wait' | 'held' | 'failed' } {
  const kind = (s: string) => capital(s.trim())
  let m: RegExpExecArray | null
  if ((m = /^sent to (\w+)/.exec(how))) return { text: `Sent to ${kind(m[1])}.`, state: 'done' }
  if ((m = /^waiting to send to (\w+)/.exec(how))) return { text: `Waiting to be sent to ${kind(m[1])}: Mimir sends it as soon as it can.`, state: 'wait' }
  if ((m = /^not sent to (\w+) yet, trying again/.exec(how))) return { text: `Not sent to ${kind(m[1])} yet. Mimir is trying again.`, state: 'wait' }
  if ((m = /^not sent to (\w+)/.exec(how))) return { text: `Couldn’t be sent to ${kind(m[1])}, and Mimir has stopped trying.`, state: 'failed' }
  if (how === 'in the digest') return { text: 'Saved for your next digest, not sent on its own.', state: 'held' }
  if (how === 'only in the log') return { text: 'Kept only here in Activity: this routine doesn’t send its results.', state: 'held' }
  if (how === 'on its card') return { text: 'Shown on its card.', state: 'done' }
  if (how === 'in the app') return { text: 'Shown in this chat in the app.', state: 'done' }
  return { text: capital(how) + '.', state: 'done' }
}

/** Why the run happened, from its trigger. */
function why(run: Run, title: string, routine: Routine | undefined, routinesKnown: boolean, asker: string | null): string {
  const schedule = routine ? ` Its current schedule is ${when(routine)}.` : ''
  if (run.status === 'missed') return `A scheduled run was due.${schedule}`
  switch (run.trigger) {
    case 'message': return 'A message in this chat started it.'
    case 'project': return 'A project request started it.'
    case 'routine': return routine
      ? `This was a run of routine #${routine.id}.${schedule}`
      : routinesKnown ? `Routine #${run.routine_id} is no longer in this chat.` : `${title} started it.`
    case 'rehearsal': return 'You started a rehearsal. Mimir simulated changes and sends.'
    case 'tidy': return 'Mimir’s regular memory tidy-up.'
    case 'delegated': return asker ? `${asker} handed it this task.` : 'Another bot handed it this task.'
    case 'reported': return 'It reported back on a task it had handed to another bot.'
    case 'import': return 'A memory import you started.'
    case 'know_me': return 'Getting to know you, which you started.'
    case 'check': return 'Checking a suggestion before showing it to you.'
    case 'catch_up': return 'Naming this chat from what was said in it.'
  }
}

/** What its tools did, counted from the log. */
function did(calls: ToolCall[] | undefined, run: Run): string | null {
  if (!calls) return run.tool_calls ? `Used ${plural(run.tool_calls, 'tool')}.` : null
  if (!calls.length) return run.status === 'ok' ? 'Didn’t use any tools.' : null
  const failed = calls.filter(c => !c.ok).length
  const asked = calls.filter(c => ASKED.has(c.decision)).length
  const later = calls.filter(c => c.decision === 'approved later').length
  const blocked = calls.filter(c => !ALLOWED.has(c.decision)).length
  const parts = [
    `Used ${plural(calls.length, 'tool')}${failed ? `: ${calls.length - failed} worked, ${failed} didn’t` : ''}.`,
    asked && `${plural(asked, 'step')} asked you first.`,
    later && `${plural(later, 'step')} ran after you approved ${later === 1 ? 'it' : 'them'} later.`,
    blocked && `${plural(blocked, 'step was', 'steps were')} blocked by your permissions.`,
  ]
  return parts.filter(Boolean).join(' ')
}

/** Model, time, tokens and cost: only what the run recorded. */
function usage(run: Run, note: string | null): string | null {
  if (run.status === 'missed' || run.status === 'unchanged') return 'No AI ran, so nothing was spent.'
  const bits: string[] = []
  if (run.model) bits.push(run.model)
  else if (run.provider) bits.push(run.provider)
  if (run.ended_at) bits.push(seconds(Math.max(0, run.ended_at - run.started_at)))
  if (run.tokens_in || run.tokens_out) {
    bits.push(`${run.estimated ? 'about ' : ''}${tok(run.tokens_in)} tokens in, ${tok(run.tokens_out)} out`)
    if (run.cache_read) bits.push(`${tok(run.cache_read)} of the input from the AI’s cache`)
  }
  if (run.cost_usd != null) bits.push(`${usd(run.cost_usd)} API-equivalent`)
  if (note) bits.push(note)
  return bits.length ? bits.join(' · ') + '.' : null
}

/** A run's outcome in plain words, with what (if anything) to do next. Everything comes from the run log. */
export function explainRun(run: Run, o: { title: string; routine?: Routine; routinesKnown?: boolean; calls?: ToolCall[]; asker?: string | null }): Explanation {
  const { how, note } = delivery(run.delivered)
  const facts: Explanation['facts'] = [{ key: 'why', label: run.status === 'missed' ? 'What was due' : run.status === 'running' ? 'Why it’s running' : 'Why it ran', text: why(run, o.title, o.routine, !!o.routinesKnown, o.asker ?? null) }]
  const doing = did(o.calls, run)
  if (doing) facts.push({ key: 'did', label: run.status === 'running' ? 'So far' : 'What it did', text: doing })
  const next: Step[] = []
  const routineRun = run.trigger === 'routine'
  const needsYou = run.trigger !== 'rehearsal' && run.trigger !== 'project'
  const asking = o.calls?.some(c => ASKED.has(c.decision) && !c.ok)
  const blocked = o.calls?.some(c => !ALLOWED.has(c.decision))
  const failedTool = o.calls?.find(c => !c.ok && ALLOWED.has(c.decision) && !ASKED.has(c.decision))
  const err = run.error ?? ''
  let kind: RunKind, tone: Tone, icon: string, headline: string
  let detail: string | undefined

  if (run.status === 'running') {
    ;[kind, tone, icon] = ['running', 'wait', 'clock']
    headline = run.trigger === 'message' ? 'Still working on its reply.' : 'Still running.'
    if (asking) next.push({ text: 'It may be waiting for your answer.', href: '#inbox', label: 'Open Needs you' })
  } else if (run.status === 'unchanged') {
    ;[kind, tone, icon] = ['unchanged', 'quiet', 'eye']
    headline = 'Nothing had changed since the last check, so it didn’t run the AI.'
    facts.push({ key: 'result', label: 'Result', text: 'There was no update to deliver.' })
  } else if (run.status === 'missed') {
    ;[kind, tone, icon] = ['missed', 'warn', 'clock']
    headline = err ? capital(err.replace(/\.?$/, '.')) : 'It didn’t run at its time.'
    if (/wasn.t running|asleep/i.test(err)) next.push({ text: 'Routines run only while Mimir is open and the computer is awake.' })
    else if (routineRun) next.push({ text: 'Check this routine’s schedule in Routines (the tab above).' })
    if (needsYou) next.push({ text: 'Check the Inbox for missed runs.', href: '#inbox', label: 'Open Needs you' })
  } else if (run.status === 'error' && STOPPED.has(err.trim())) {
    ;[kind, tone, icon] = ['stopped', 'quiet', 'pause']
    headline = err.trim() === 'Paused'
      ? 'Its bot was paused while it worked, so its answer was dropped.'
      : run.trigger === 'delegated' ? 'It was stopped before it finished: you stopped it, or the work it was part of.' : 'You stopped it before it finished.'
    facts.push({ key: 'result', label: 'Result', text: 'It ended before finishing, so it has no result.' })
    if (run.trigger === 'message') next.push({ text: 'If you still want an answer, ask again in the chat.' })
  } else if (run.status === 'error') {
    ;[kind, tone, icon] = ['failed', 'bad', 'alert']
    const f = failure(run.error, run.status, run.delivered)
    headline = f.title.replace(/\.?$/, '.')
    detail = err || undefined
    const again = /Trying again at ([^.]+)\./.exec(err)
    const reset = resetAt(err)
    if (again) facts.push({ key: 'result', label: 'Result', text: `Mimir set it to try again at ${again[1]} on its own.` })
    else if (routineRun && o.routine?.once) facts.push({ key: 'result', label: 'Result', text: 'This one-off waits in Needs you until you run it again.' })
    if (how) facts.push({ key: 'notice', label: 'Failure note', text: whereItWent(how).text })
    if (reset) next.push({ text: `The usage limit resets at ${clock(reset)}.` })
    if (f.fix === 'bot') next.push({ text: 'Check the bot’s AI account or model.', href: `#bot-${run.bot_id}`, label: f.fixLabel ?? 'Open the bot' })
    else if (/took too long/i.test(f.title)) next.push({ text: 'Try again, maybe with a smaller ask.' })
    else if (failedTool) next.push({ text: `A step failed (${failedTool.summary}): its result is in the steps below.` })
    else if (!again) next.push({ text: run.trigger === 'message' ? 'Try again in the chat. If it keeps failing, the details below say what the AI reported.' : 'If it keeps failing, the details below say what the AI reported.' })
    if (needsYou && !again) next.push({ text: 'Check the Inbox for any remaining issues.', href: '#inbox', label: 'Open Needs you' })
  } else {
    const replied = run.reply != null ? !!run.reply.trim() : null
    const where = how ? whereItWent(how) : null
    if (where?.state === 'failed') {
      ;[kind, tone, icon] = ['undelivered', 'bad', 'alert']
      headline = 'It worked, but its result couldn’t be delivered.'
      detail = how ?? undefined
      next.push({ text: 'Read the result below or in the chat.' })
      if (needsYou) next.push({ text: 'Check that chat app’s connection.', href: '#inbox', label: 'Open Needs you' })
    } else if (replied === false) {
      kind = 'silent'; tone = 'quiet'; icon = 'moon'
      headline = routineRun && o.routine?.quiet
        ? 'It checked and found nothing worth telling you, so it stayed quiet.'
        : routineRun ? 'It finished with nothing to say, so nothing was sent.' : 'It finished without a written reply.'
      if (routineRun && o.routine && !o.routine.quiet) next.push({ text: 'If you expected a message, make the routine say what to report, in Routines (the tab above).' })
    } else {
      kind = 'success'; tone = 'ok'; icon = 'check'
      headline = run.trigger === 'rehearsal' ? 'The rehearsal finished.'
        : run.trigger === 'message' || run.trigger === 'project' ? 'It replied.'
        : routineRun ? 'It ran and had something to tell you.' : 'It finished.'
      if (where?.state === 'held' && how === 'only in the log') next.push({ text: 'To get results like this sent to you, change where it delivers in Routines (the tab above).' })
      if (failedTool) next.push({ text: `One step didn’t work (${failedTool.summary}): see the steps below.` })
    }
    if (where) facts.push({ key: 'result', label: 'Where it went', text: where.text })
    else if (!where && kind === 'success' && (run.trigger === 'message' || run.trigger === 'project')) facts.push({ key: 'result', label: 'Where it went', text: run.trigger === 'project' ? 'Saved in the project’s Team history.' : 'Replied in the chat.' })
    if (asking) next.push({ text: 'A step that asked you first didn’t go ahead (see its steps below).', href: '#inbox', label: 'Open Needs you' })
  }
  if (blocked && kind !== 'running') next.push({ text: 'A step was blocked by your permission rules. Change them in Settings → Permissions if it should be allowed.' })
  const used = usage(run, note)
  if (used) facts.push({ key: 'usage', label: 'Usage', text: used })
  return { kind, tone, icon, headline, facts, next, detail }
}

/** Go to a link even when the address already shows it (the app only follows a change). */
const follow = (href: string) => (e: MouseEvent) => {
  if (location.hash !== href) return
  e.preventDefault()
  window.dispatchEvent(new HashChangeEvent('hashchange'))
}

/** A run's outcome, why it ran, what it did, where its result went, what it used, and what to do next. */
export function RunExplanation({ run, explanation: x }: { run: Run; explanation: Explanation }) {
  const id = `run-explain-${run.id}`
  return (
    <section className={'run-explain tone-' + x.tone} aria-labelledby={id} data-testid="run-explanation" data-kind={x.kind} data-run={run.id}>
      <p className="run-explain-head" id={id} data-testid="run-explanation-headline" role={x.kind === 'running' ? 'status' : undefined}>
        <Icon name={x.icon} size={15} /><span>{x.headline}</span>
      </p>
      <dl className="run-explain-facts">
        {x.facts.map(f => (
          <div key={f.key} data-testid={`run-explanation-${f.key}`}><dt>{f.label}</dt><dd>{f.text}</dd></div>
        ))}
      </dl>
      {x.next.length > 0 && (
        <div className="run-explain-next" data-testid="run-explanation-next">
          <h4>What you can do</h4>
          <ul>
            {x.next.map((s, i) => (
              <li key={i}>{s.text}{s.href && <> <a className="btn btn-sm" href={s.href} onClick={follow(s.href)} data-testid="run-explanation-action">{s.label}</a></>}</li>
            ))}
          </ul>
        </div>
      )}
      {x.detail && (
        <details className="run-explain-detail" data-testid="run-explanation-detail">
          <summary>Details from the run log</summary>
          <code className="selectable">{x.detail}</code>
        </details>
      )}
    </section>
  )
}
