import { useContext, useEffect, useMemo, useState, type RefObject } from 'react'
import { invoke } from '../api'
import { fullTime, schedule, tok } from '../format'
import { Avatar, Icon, tell } from '../ui'
import { Bots } from '../shared'
import type { Delivery, Routine, Run, UnreadRoutine } from '../types'
import './routine-advice.css'

/** A routine's last 30 days and its last runs, newest first (as `routine_stats` gives it). `read`: of its last results
 *  whose reading Mimir can tell, how many were opened or answered, and where they went ([read, of, seen]; null when
 *  unknown). `asked`: Needs you is asking whether to keep it, because nobody reads it, or it was kept. */
export type RoutineStats = { id: number; runs: number; tokens: number; cost_usd: number | null; failed: number; missed: number; unchanged?: number; ignored?: string[]; last: { status: Run['status']; at: number; tokens: number }[]; read?: [number, number, UnreadRoutine['seen']] | null; asked?: boolean }

/** What Mimir can know, by where a routine's results went: the app sees one opened; a chat app shows only a reply,
 *  reaction or tap (whether you read it there, Mimir can't see). */
const UNSEEN: Record<UnreadRoutine['seen'], (n: number) => string> = {
  app: n => `None of its last ${n} results were opened.`,
  chat: n => `No reply, reaction or tap on its last ${n} results. Mimir can’t see whether you read them there.`,
  mixed: n => `None of its last ${n} results were opened or answered. In a chat app, Mimir can’t see whether you read them.`,
}
/** "Read 2 of the last 10", in the same terms. */
export const READ_WORD: Record<UnreadRoutine['seen'], string> = { app: 'Read', chat: 'Answered', mixed: 'Opened or answered' }
export const READ_TITLE: Record<UnreadRoutine['seen'], string> = {
  app: 'Opened in Mimir. Only results Mimir can tell about count.',
  chat: 'Replied to, reacted to or tapped in the chat app (and on WhatsApp, read receipts). Whether you read the rest there, Mimir can’t see.',
  mixed: 'Opened in Mimir, or replied to, reacted to or tapped in the chat app. Only results Mimir can tell about count.',
}

/** You opened a routine's result (it was on screen, or you opened its Activity entry). It stays on this computer, for
 *  "Read 2 of the last 10" and for asking about routines nobody reads; nothing goes to the bot. Marking one twice
 *  changes nothing. */
export function markRead(chatId: number, runId: number) {
  return invoke('run_read', { chatId, runId })
}

/** The last sign of someone at this window: a pointer, a key, a touch, the wheel, or the window coming to the front.
 *  (Not a scroll event: the chat scrolls itself when a message comes.) Nothing at load: a page left open overnight, or
 *  reloaded by itself, isn't someone there. */
let sign = 0
/** Someone is here and looking: the window is in front and focused, and they gave a sign in the last 2 minutes. */
const present = () => document.visibilityState === 'visible' && document.hasFocus() && Date.now() - sign < 120_000
const SIGNS = ['pointerdown', 'pointermove', 'keydown', 'touchstart', 'wheel', 'focus'] as const
/** Thresholds fine enough to see a result taller than the chat fill most of it. */
const STEPS = Array.from({ length: 101 }, (_, i) => i / 100)

/**
 * Routine results ([data-read-run] under `root`) count as opened once most of one is in view, or one taller than the
 * chat fills most of it, while someone is here (`present`): loaded in a background tab, scrolled past while you're
 * elsewhere, left on screen overnight, or under another page (inert or hidden) isn't reading. Ones on screen when a
 * sign comes, or when the chat is uncovered, count then. `again` changes when new messages may have appeared.
 */
export function useReadMarks(chatId: number, root: RefObject<HTMLElement | null>, again: unknown) {
  const [seen] = useState(() => new Set<HTMLElement>())
  // Each result on screen is said once (its run, as that message showed it: ids of deleted runs come back).
  const [said] = useState(() => new WeakMap<HTMLElement, number>())
  useEffect(() => {
    const box = root.current
    if (!box || typeof IntersectionObserver === 'undefined') return
    const shown = (el: HTMLElement) => el.isConnected && !el.closest('[inert]') && (el.checkVisibility?.({ visibilityProperty: true, opacityProperty: true }) ?? el.offsetParent !== null)
    const mark = (el: HTMLElement) => {
      const run = Number(el.dataset.readRun)
      if (!run || said.get(el) === run || !shown(el)) return
      said.set(el, run)
      markRead(chatId, run).catch(() => said.delete(el))
    }
    const io = new IntersectionObserver(entries => {
      for (const e of entries) {
        const el = e.target as HTMLElement
        const most = e.intersectionRatio >= 0.6 || !!e.rootBounds && e.intersectionRect.height >= 0.6 * e.rootBounds.height
        if (e.isIntersecting && most) { seen.add(el); if (present()) mark(el) } else seen.delete(el)
      }
    }, { root: box, threshold: STEPS })
    for (const el of box.querySelectorAll<HTMLElement>('[data-read-run]')) io.observe(el)
    // A reply can fill the chat while its entrance animation is still transparent. Opacity alone
    // won't trigger another intersection. Measure again once it settles, even if the user hasn't moved.
    const arrived = (e: AnimationEvent) => {
      const el = e.target
      if (!(el instanceof HTMLElement) || !seen.has(el) || said.get(el) === Number(el.dataset.readRun)) return
      seen.delete(el)
      io.unobserve(el)
      io.observe(el)
    }
    box.addEventListener('animationend', arrived)
    const back = () => { if (present()) for (const el of seen) mark(el) }
    // A sign while results are on screen; at most once a second for a moving pointer.
    const onSign = (e: Event) => {
      if (e.type === 'focus' && e.target !== window) return // the window coming to the front, not Mimir moving focus
      const was = sign; sign = Date.now(); if (sign - was > 1000) back()
    }
    for (const e of SIGNS) window.addEventListener(e, onSign, { passive: true, capture: true })
    document.addEventListener('visibilitychange', back)
    // Uncovered (another page closed over the chat): what's on screen counts then.
    const up = new MutationObserver(back)
    for (let el = box.parentElement; el; el = el.parentElement) up.observe(el, { attributes: true, attributeFilter: ['inert', 'class', 'hidden', 'style'] })
    return () => {
      io.disconnect(); up.disconnect(); seen.clear()
      box.removeEventListener('animationend', arrived)
      for (const e of SIGNS) window.removeEventListener(e, onSign, { capture: true })
      document.removeEventListener('visibilitychange', back)
    }
  }, [chatId, root, again, seen, said])
}

/** The fields a suggestion would change, in a routine's own names. Nothing here is applied until it is reviewed and saved. */
export type RoutinePatch = { cron?: string; delivery?: Delivery; quiet?: boolean; watch?: string; only_when?: string }

export type AdviceKind = 'failing' | 'missed' | 'noisy' | 'repeats' | 'watch' | 'silent' | 'unchanged' | 'overlap'

/** One suggestion: what was seen (from the routine's own record), what would change, and how to accept it. */
export type Advice = {
  /** Stable for this routine and kind; `sig` changes when the evidence does, so a dismissed one comes back only with new evidence. */
  key: string; sig: string
  kind: AdviceKind; routineId: number; tone: 'warn' | 'tip'
  title: string
  /** The evidence, in plain sentences. */
  why: string[]
  /** What saving would change: field, before, after. */
  change: { field: string; from: string; to: string }[]
  /** pause: confirmed, then the routine is paused (it stays, and can be turned back on). edit: opens the editor with the change filled in; nothing is saved until Save. */
  accept: { kind: 'pause'; label: string } | { kind: 'edit'; label: string; patch: RoutinePatch }
  /** Offer a rehearsal (nothing sent or changed) to see what goes wrong or what it would say. */
  rehearse?: boolean
}

const DELIVERY_WORD: Record<Delivery, string> = { now: 'Right away', digest: 'In the daily digest', card: 'Updates a card', log: 'Just logged' }
const HOURS = [1, 2, 3, 4, 6, 8, 12]

const clip = (t: string, n = 70) => { const s = t.trim().replace(/\s+/g, ' '); return s.length > n ? s.slice(0, n - 1) + '…' : s }
const hostOf = (u: string) => { try { return new URL(u).host } catch { return u } }
/** Did this run's result reach you as a message (not the digest, the log or a card)? */
const spoke = (r: Run) => !!r.reply?.trim() && !!r.delivered && !/^(in the digest|only in the log|on its card)/.test(r.delivered)
/** A reply reduced to its words, numbers and links left out, to compare two replies' substance. */
const words = (t: string) => new Set(t.toLowerCase().replace(/https?:\/\/\S+/g, ' ').replace(/[\d.,:/-]+/g, ' ').split(/[^\p{L}]+/u).filter(w => w.length > 3))
function alike(a: Set<string>, b: Set<string>) {
  if (!a.size || !b.size) return 0
  let n = 0
  for (const w of a) if (b.has(w)) n++
  return n / (a.size + b.size - n)
}
const STOP = new Set(['about', 'after', 'again', 'also', 'anything', 'because', 'before', 'check', 'could', 'each', 'every', 'from', 'have', 'into', 'just', 'like', 'look', 'more', 'only', 'other', 'otherwise', 'over', 'please', 'should', 'some', 'tell', 'than', 'that', 'them', 'then', 'there', 'they', 'this', 'what', 'when', 'which', 'with', 'would', 'your', 'nothing', 'something', 'say', 'send', 'give', 'line', 'short'])
const topic = (t: string) => new Set([...words(t)].filter(w => !STOP.has(w)))
const hourOf = (cron: string) => { const f = cron.trim().split(/\s+/); return f.length === 5 && /^\d+$/.test(f[0]) && /^\d+$/.test(f[1]) ? { m: +f[0], h: +f[1], rest: f.slice(2) } : null }
const everyHours = (cron: string) => { const m = cron.trim().match(/^0 \*\/(\d+) \* \* \*$/); return m ? +m[1] : null }
const pad = (n: number) => String(n).padStart(2, '0')
const commonest = (xs: string[]) => { const n = new Map<string, number>(); for (const x of xs) n.set(x, (n.get(x) ?? 0) + 1); return [...n].sort((a, b) => b[1] - a[1])[0] }

/**
 * Suggestions for this chat's routines, from what they actually did: their 30-day stats and their recent runs in
 * Activity. Each one is explainable (the evidence is listed) and actionable (a concrete change, reviewed before it's
 * saved). Paused routines, one-offs and follow-ups get none: they're already settled or about to go.
 */
export function adviseRoutines(routines: Routine[], stats: RoutineStats[], runs: Run[]): Advice[] {
  const out: Advice[] = []
  const active = routines.filter(r => !r.paused && !r.goal_held && !r.once && !r.followup)
  const byRoutine = new Map<number, Run[]>()
  for (const run of runs) {
    if (run.trigger !== 'routine' || run.routine_id == null) continue
    const l = byRoutine.get(run.routine_id) ?? []
    l.push(run)
    byRoutine.set(run.routine_id, l)
  }
  for (const l of byRoutine.values()) l.sort((a, b) => b.started_at - a.started_at)

  for (const r of active) {
    const s = stats.find(x => x.id === r.id)
    const rr = byRoutine.get(r.id) ?? []
    const done = rr.filter(x => x.status === 'ok')
    const name = clip(r.prompt, 50)

    // 1. It keeps failing.
    if (s) {
      let streak = 0
      for (const m of s.last) { if (m.status === 'error') streak++; else if (m.status !== 'running') break }
      const rate = s.runs ? s.failed / s.runs : 0
      if (streak >= 2 || (s.failed >= 3 && rate >= 0.4)) {
        const errors = rr.filter(x => x.status === 'error' && x.error).map(x => clip(x.error!, 140))
        const top = commonest(errors)
        const lastOk = s.last.find(m => m.status === 'ok') ?? (done[0] && { at: done[0].started_at })
        const why = [
          streak >= 2 ? `Its last ${streak} runs failed in a row.` : `${s.failed} of its ${s.runs} runs in the last 30 days failed.`,
          top ? `${top[1] > 1 ? `The same error ${top[1]} times` : 'The latest error'}: “${top[0]}”` : 'Activity has the details of each failed run.',
          lastOk ? `It last ran fine ${fullTime(lastOk.at)}.` : 'It hasn’t run fine in the runs Mimir still has.',
        ]
        out.push({ key: `failing:${r.id}`, sig: String(s.last.find(m => m.status === 'error')?.at ?? s.failed), kind: 'failing', routineId: r.id, tone: 'warn',
          title: `“${name}” keeps failing`, why,
          change: [{ field: 'Runs', from: 'On its schedule', to: 'Paused until you turn it back on' }],
          accept: { kind: 'pause', label: 'Pause it…' }, rehearse: true })
        continue // a failing routine's other numbers say little
      }
    }

    // 2. Its time keeps coming while Mimir isn't running.
    const at = hourOf(r.cron)
    if (s && at && s.missed >= 3 && s.missed >= 0.3 * (s.runs + s.missed)) {
      // When Mimir was running: the hours of this chat's runs in Activity.
      const hours = new Map<number, number>()
      for (const { status, server_hour: h } of runs) {
        if (h == null || status === 'missed' || status === 'running') continue
        hours.set(h, (hours.get(h) ?? 0) + 1)
      }
      const best = [...hours].filter(([, n]) => n >= 5).sort((a, b) => b[1] - a[1])[0]
      if (best && Math.abs(best[0] - at.h) >= 2) {
        const cron = `0 ${best[0]} ${at.rest.join(' ')}`
        out.push({ key: `missed:${r.id}`, sig: String(s.missed), kind: 'missed', routineId: r.id, tone: 'tip',
          title: `Move “${name}” to a time Mimir is usually on`,
          why: [`It missed ${s.missed} of ${s.runs + s.missed} runs in 30 days: scheduled for ${pad(at.h)}:${pad(at.m)} on the server.`,
            `Mimir was most active around ${pad(best[0])}:00 server time (${best[1]} runs in this chat’s Activity).`],
          change: [{ field: 'When', from: schedule(r.cron), to: schedule(cron) }],
          accept: { kind: 'edit', label: 'Review the new time', patch: { cron } } })
        continue
      }
    }

    // 3. It messages you every time, and says much the same thing.
    const recent = done.slice(0, 8)
    if (r.delivery === 'now' && recent.length >= 5 && recent.every(spoke)) {
      const sets = recent.map(x => words(x.reply ?? ''))
      let same = 0
      for (let i = 1; i < sets.length; i++) if (alike(sets[i - 1], sets[i]) >= 0.75) same++
      const perWeek = s ? Math.round((s.runs / 30) * 7) : 0
      if (same >= Math.min(4, sets.length - 1)) {
        out.push({ key: `repeats:${r.id}`, sig: String(recent[0].id), kind: 'repeats', routineId: r.id, tone: 'tip',
          title: `“${name}” sends nearly the same message each time`,
          why: [`Its last ${recent.length} results all came to you as messages, and ${same} of them were almost the same as the one before.`,
            'A card pinned at the top of the chat is rewritten in place instead, so there’s one current version, not a pile of messages.'],
          change: [{ field: 'Delivery', from: DELIVERY_WORD.now, to: DELIVERY_WORD.card }],
          accept: { kind: 'edit', label: 'Review as a card', patch: { delivery: 'card' } }, rehearse: true })
        continue
      }
      // Not while Needs you asks whether to keep it (nobody reads it): that card offers the digest already.
      if (perWeek >= 7 && !r.quiet && !s?.asked) {
        out.push({ key: `noisy:${r.id}`, sig: String(recent[0].id), kind: 'noisy', routineId: r.id, tone: 'tip',
          title: `“${name}” messages you about ${perWeek} times a week`,
          why: [`All of its last ${recent.length} results came to you right away (${s!.runs} runs in 30 days).`,
            'In the daily digest they come together once a day. You can still have it come through right away for what’s urgent.'],
          change: [{ field: 'Delivery', from: DELIVERY_WORD.now, to: DELIVERY_WORD.digest }],
          accept: { kind: 'edit', label: 'Review digest delivery', patch: { delivery: 'digest' } } })
        continue
      }
    }

    // 4. A quiet check reads the same page each time with the AI, where a watch would look first for free.
    const url = r.prompt.match(/https?:\/\/[^\s)>\]"']+/)?.[0]
    if (r.quiet && !r.watch && url && s && s.runs >= 3 && !r.cron.includes(':')) {
      const each = s.runs ? Math.round(s.tokens / s.runs) : 0
      out.push({ key: `watch:${r.id}`, sig: String(s.runs >= 10 ? 10 : s.runs), kind: 'watch', routineId: r.id, tone: 'tip',
        title: `Let Mimir look at ${hostOf(url)} first`,
        why: [`The AI ran all ${s.runs} times in 30 days${each ? `, about ${tok(each)} tokens each` : ''}, to read a page it names.`,
          'With a watch, Mimir loads the page itself and the AI runs only when it changed. Unchanged looks cost nothing.'],
        change: [{ field: 'Watch', from: 'Nothing', to: url }],
        accept: { kind: 'edit', label: 'Review the watch', patch: { watch: url } } })
      continue
    }

    // 5. A quiet check that never has anything to say, often.
    const n = everyHours(r.cron)
    if (n && n < 12 && s) {
      const slower = HOURS.find(h => h >= n * 2) ?? 12
      const silentRuns = done.filter(x => !x.reply?.trim()).length
      if ((r.quiet || r.only_when) && done.length >= 8 && silentRuns === done.length) {
        out.push({ key: `silent:${r.id}`, sig: String(done.length >= 20 ? 20 : done.length), kind: 'silent', routineId: r.id, tone: 'tip',
          title: `“${name}” hasn’t needed to speak up`,
          why: [`Its last ${done.length} AI runs found nothing to tell you${s.tokens ? `, using ${tok(s.tokens)} tokens in 30 days` : ''}.`,
            `Checking every ${slower} hours would halve that; it still speaks up when something comes up.`],
          change: [{ field: 'When', from: schedule(r.cron), to: schedule(`0 */${slower} * * *`) }],
          accept: { kind: 'edit', label: 'Review the schedule', patch: { cron: `0 */${slower} * * *` } } })
        continue
      }
      // 6. A watch that never changes.
      if (r.watch && (s.unchanged ?? 0) >= 30 && s.runs === 0 && n <= 3) {
        out.push({ key: `unchanged:${r.id}`, sig: String(Math.floor((s.unchanged ?? 0) / 30)), kind: 'unchanged', routineId: r.id, tone: 'tip',
          title: `${r.watch === 'mail' ? 'Your inbox watch' : hostOf(r.watch)} hasn’t changed in ${s.unchanged} looks`,
          why: [`In 30 days, Mimir looked ${s.unchanged} times and nothing changed, so the AI never ran.`,
            'Unchanged looks are free, but if it rarely changes, looking less often keeps Activity readable. Or check the watch still points at the right page.'],
          change: [{ field: 'When', from: schedule(r.cron), to: schedule(`0 */${slower} * * *`) }],
          accept: { kind: 'edit', label: 'Review the schedule', patch: { cron: `0 */${slower} * * *` } } })
        continue
      }
    }
  }

  // 7. Two routines doing the same job: the newer one is offered for pausing; the older keeps its record.
  for (let i = 0; i < active.length; i++) for (let j = i + 1; j < active.length; j++) {
    const [a, b] = active[i].id < active[j].id ? [active[i], active[j]] : [active[j], active[i]]
    if (out.some(x => x.routineId === b.id && x.kind === 'overlap')) continue
    const sameWatch = !!a.watch && a.watch === b.watch
    const sameEvent = a.cron === b.cron && a.cron.includes(':')
    const t = alike(topic(a.prompt), topic(b.prompt))
    if (!(sameWatch || (sameEvent && t >= 0.35) || t >= 0.6)) continue
    const why = [
      sameWatch ? `Both watch ${a.watch === 'mail' ? 'your inbox' : hostOf(a.watch!)}.` : sameEvent ? `Both run on the same trigger: ${schedule(a.cron)}.` : `They ask for much the same thing (${Math.round(t * 100)}% of their key words match).`,
      `Older: “${clip(a.prompt, 80)}”, ${schedule(a.cron)}.`,
      `Newer: “${clip(b.prompt, 80)}”, ${schedule(b.cron)}.`,
    ]
    out.push({ key: `overlap:${a.id}:${b.id}`, sig: `${a.prompt.length}:${b.prompt.length}:${a.cron}:${b.cron}`, kind: 'overlap', routineId: b.id, tone: 'tip',
      title: 'Two routines seem to do the same job', why,
      change: [{ field: 'Newer one', from: 'Runs as well', to: 'Paused; the older one carries on' }],
      accept: { kind: 'pause', label: 'Pause the newer one…' } })
  }
  // Problems first.
  return out.sort((x, y) => (x.tone === y.tone ? 0 : x.tone === 'warn' ? -1 : 1))
}

const KIND_ICON: Record<AdviceKind, string> = { failing: 'alert', missed: 'clock', noisy: 'inbox', repeats: 'copy', watch: 'eye', silent: 'moon', unchanged: 'eye', overlap: 'branch' }
const SHOWN = 3

/** Dismissed suggestions, per chat: key → the evidence it was dismissed on. */
const store = (chatId: number) => `mimir.routine-advice.${chatId}`
function readDismissed(chatId: number): Record<string, string> {
  try { return JSON.parse(localStorage.getItem(store(chatId)) ?? '{}') ?? {} } catch { return {} }
}

/**
 * The suggestions above the routine list. Nothing changes from here by itself: Review opens the routine's editor with
 * the change filled in (saved only with Save); Pause asks first; Not now hides it until the evidence changes.
 */
export function RoutineAdvice({ chatId, items, routines, busy, onReview, onPause, onRehearse }: {
  chatId: number; items: Advice[]; routines: Routine[]; busy?: number | null
  onReview: (a: Advice) => void; onPause: (a: Advice) => void; onRehearse: (routineId: number) => void
}) {
  const [dismissed, setDismissed] = useState(() => readDismissed(chatId))
  const [all, setAll] = useState(false)
  const [open, setOpen] = useState(true)
  const live = useMemo(() => items.filter(a => dismissed[a.key] !== a.sig), [items, dismissed])
  if (!live.length) return null
  const dismiss = (a: Advice) => {
    const next = { ...dismissed, [a.key]: a.sig }
    // Only keep entries for suggestions that still exist, so the list doesn't grow forever.
    for (const k of Object.keys(next)) if (!items.some(i => i.key === k)) delete next[k]
    setDismissed(next)
    try { localStorage.setItem(store(chatId), JSON.stringify(next)) } catch { /* private mode: dismissed for this visit */ }
  }
  const shown = all ? live : live.slice(0, SHOWN)
  const warn = live.filter(a => a.tone === 'warn').length
  return (
    <section className="ra" aria-labelledby={`ra-h-${chatId}`} data-testid="routine-advice">
      <div className="ra-head">
        <button type="button" className="ra-toggle" aria-expanded={open} aria-controls={`ra-list-${chatId}`} onClick={() => setOpen(!open)}>
          <Icon name="wand" size={15} />
          <h2 id={`ra-h-${chatId}`}>Suggestions</h2>
          <span className={'badge' + (warn ? ' danger' : '')} data-testid="routine-advice-count">{live.length}</span>
          <Icon name="chevron" size={14} className={'ra-chev' + (open ? ' open' : '')} />
        </button>
        <p className="ra-sub">From how your routines actually ran. Nothing changes until you review it and save.</p>
      </div>
      {open && <ul className="ra-list" id={`ra-list-${chatId}`}>
        {shown.map(a => {
          const r = routines.find(x => x.id === a.routineId)
          return (
            <li key={a.key} className={'ra-item ' + a.tone} data-testid={`advice-${a.kind}-${a.routineId}`} data-advice={a.kind}>
              <span className="ra-icon" aria-hidden="true"><Icon name={KIND_ICON[a.kind]} size={16} /></span>
              <div className="ra-body">
                <h3 className="ra-title">{a.title}</h3>
                <ul className="ra-why" aria-label="What Mimir saw">{a.why.map((w, i) => <li key={i} className="selectable">{w}</li>)}</ul>
                <dl className="ra-change" aria-label="What would change">
                  {a.change.map(c => <div key={c.field}><dt>{c.field}</dt><dd><s aria-label={`from ${c.from}`}>{c.from}</s><Icon name="chevron" size={12} className="ra-arrow" /><b aria-label={`to ${c.to}`}>{c.to}</b></dd></div>)}
                </dl>
                <div className="ra-actions">
                  {a.accept.kind === 'edit'
                    ? <button type="button" className="btn btn-sm btn-primary" disabled={!r} onClick={() => onReview(a)} data-testid="advice-review">{a.accept.label}</button>
                    : <button type="button" className="btn btn-sm" disabled={!r || busy === a.routineId} onClick={() => onPause(a)} data-testid="advice-pause"><Icon name="pause" size={13} />{a.accept.label}</button>}
                  {a.rehearse && <button type="button" className="btn btn-sm btn-ghost" disabled={!r} title="Review access before rehearsing with real inputs" onClick={() => onRehearse(a.routineId)} data-testid="advice-rehearse"><Icon name="play" size={13} />Rehearse…</button>}
                  <button type="button" className="btn btn-sm btn-ghost" onClick={() => dismiss(a)} data-testid="advice-dismiss">Not now</button>
                </div>
              </div>
            </li>
          )
        })}
      </ul>}
      {open && live.length > SHOWN && <button type="button" className="linkish ra-more" aria-expanded={all} onClick={() => setAll(!all)} data-testid="routine-advice-more">
        {all ? 'Show fewer' : `Show ${live.length - SHOWN} more`}</button>}
    </section>
  )
}

/**
 * Needs you's question about routines nobody reads: Keep (asked again no sooner than in 60 days), Pause, or Move to
 * digest. Each button acts on that routine once, and only while the question still stands: if one of its results was
 * opened meanwhile, or it was changed, nothing changes and it says so.
 */
export function UnreadRoutines({ list, where, reload, said }: { list: UnreadRoutine[]; where: (chat: number) => string; reload: () => unknown; said: (routine: number, text: string) => void }) {
  const botOf = useContext(Bots)
  const [busy, setBusy] = useState<number | null>(null)
  const answer = (u: UnreadRoutine, a: 'keep' | 'pause' | 'digest') => {
    setBusy(u.routine_id)
    invoke<string>('unread_answer', { routineId: u.routine_id, answer: a })
      .then(t => said(u.routine_id, `“${clip(u.prompt, 50)}”: ${t}`), e => tell(String(e)))
      .finally(() => { setBusy(null); reload() })
  }
  return (
    <div className="group">
      {list.map(u => {
        const b = botOf(u.bot_id), name = `“${clip(u.prompt, 50)}”`
        return (
          <div key={u.routine_id} className="inbox-row" data-testid={`unread-${u.routine_id}`}>
            <Avatar id={b.id} name={b.name} size={28} still />
            <div className="inbox-main">
              <div className="inbox-title selectable">{name}</div>
              <div className="inbox-desc">{UNSEEN[u.seen](u.unread)} {b.name} in {where(u.chat_id)}.</div>
            </div>
            <div className="row-ctl">
              <button className="btn btn-sm" disabled={busy === u.routine_id} title="Mimir asks again no sooner than in 60 days" aria-label={`Keep ${name}`} onClick={() => answer(u, 'keep')}>Keep</button>
              <button className="btn btn-sm" disabled={busy === u.routine_id} aria-label={`Pause ${name}`} onClick={() => answer(u, 'pause')}><Icon name="pause" size={13} />Pause</button>
              {u.digest && <button className="btn btn-sm" disabled={busy === u.routine_id} title="Its results come together with others once a day" aria-label={`Move ${name} to the daily digest`} onClick={() => answer(u, 'digest')}>Move to digest</button>}
            </div>
          </div>
        )
      })}
    </div>
  )
}
