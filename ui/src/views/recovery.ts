import type { Run } from '../types'

const capital = (s: string) => s ? s[0].toUpperCase() + s.slice(1) : s

/** `runs.delivered`, split: where the result went, then any note the server keeps after " · " (the fallback account). */
export function delivery(d: string | null | undefined): { how: string | null; note: string | null } {
  if (!d) return { how: null, note: null }
  if (d.startsWith('on the fallback account')) return { how: null, note: d }
  const i = d.indexOf(' · ')
  return i < 0 ? { how: d, note: null } : { how: d.slice(0, i), note: d.slice(i + 3) }
}

/** Where a result went, in a sentence, and whether that's done, on its way or a problem. */
export function whereItWent(how: string): { text: string; state: 'done' | 'wait' | 'held' | 'failed' } {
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

/** A failed run in plain words, with the fix that most likely helps. */
export function failure(error: string | null, status?: Run['status'], delivered?: string | null): { title: string; fix: 'bot' | 'chat' | 'routines' | null; fixLabel?: string } {
  if (status === 'ok' && delivered?.startsWith('not sent')) return { title: whereItWent(delivery(delivered).how!).text, fix: null }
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
  return { title: 'The run didn’t finish', fix: 'chat', fixLabel: 'Open the chat' }
}

// Recovery never dispatches work. Even the unknown case opens the exact run.
export function recovery(r: Run, name: string) {
  const cause = failure(r.error, r.status, r.delivered)
  if (r.status === 'ok' && r.delivered?.startsWith('not sent')) {
    const saved = !!r.reply?.trim()
    return { title: saved ? `${name} · Result saved` : name, detail: cause.title, fix: 'activity', fixLabel: saved ? 'See result' : 'Inspect run' }
  }
  if (r.last_change) return { title: name, detail: `${r.last_change} · ${cause.title}`, fix: 'activity', fixLabel: 'Review completed steps' }
  if (cause.fix === 'bot' || cause.fix === 'routines') return { title: name, detail: cause.title, fix: cause.fix, fixLabel: cause.fixLabel! }
  return { title: name, detail: cause.title, fix: 'activity', fixLabel: r.tool_calls ? 'Review steps' : 'Inspect run' }
}
