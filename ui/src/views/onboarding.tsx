import { useEffect, useRef, useState } from 'react'
import { inDesktop, invoke, remoteServer } from '../api'
import { schedule, type Look } from '../format'
import { Markdown, openLink } from '../markdown'
import { Avatar, Icon, tell } from '../ui'
import { ACCOUNT_ORDER, KEYED, ACCOUNTS, SignInGrok, SignInChatGPT, ConnectOpenRouter, ModelInput } from './accounts'
import { TEMPLATES, BLANK, addStarterRoutines } from './bot'
import { LOCAL, randomLook, LookPicker } from '../shared'
import type { Account, LibrarySkill, Bot } from '../types'
import './onboarding.css'

/** "What do you want off your plate?": each answer is a template bot (with its routines) and library skills; one
 *  without a template teaches the first bot its skills. */
const PLATE: { id: string; label: string; template?: string; skills: string[] }[] = [
  { id: 'brief', label: 'A morning briefing', template: 'brief', skills: ['morning-briefing'] },
  { id: 'tasks', label: 'Remembering my to-dos', template: 'tasks', skills: ['follow-up-tracker'] },
  { id: 'inbox', label: 'Keeping up with email', skills: ['inbox-triage'] },
  { id: 'meetings', label: 'Meeting prep and notes', skills: ['meeting-prep', 'meeting-follow-up'] },
  { id: 'research', label: 'Looking things up', template: 'research', skills: ['research-brief', 'summarize-link'] },
  { id: 'watch', label: 'Watching pages and prices', template: 'watch', skills: ['topic-watch', 'price-watch'] },
  { id: 'review', label: 'A weekly look back', template: 'review', skills: ['weekly-review'] },
]

/** What a library skill needs that isn't connected yet, in words. */
const NEEDS: Record<string, string> = { email_search: 'your email (Settings → Email)', calendar_list: 'your calendar (Settings or Meetings)', meeting_read: 'a transcribed meeting (Meetings)' }

/** Each outcome in plain words: what you get, an example from the made-up day the live sample uses (Sam's), what it
 *  reads and may do, and a first task that's useful before anything is connected. Static: shown before any AI runs. */
const OUTCOME: Record<string, { gets: string; example: string; reads: string[]; does: string[]; first: { label: string; prompt: string; uses: string } }> = {
  brief: {
    gets: 'One short message each weekday: what needs you today and what’s coming.',
    example: '**Tuesday** · rain after 15:00\n- 13:00 lunch with Priya: she can only do **13:15** now\n- Lars wants the Q3 numbers before Thursday\n- Acme invoice €84.20 due Friday',
    reads: ['What it remembers about you', 'Public news on the web'],
    does: ['Messages you once each weekday morning'],
    first: { label: 'Shape your first briefing', prompt: 'Ask me three quick questions about my mornings (when I start, what I check first, what I’d regret missing), one at a time. Remember my answers, then show me what tomorrow’s briefing will look like.', uses: 'Nothing connected. Saves your answers to Memory.' },
  },
  tasks: {
    gets: 'Say a to-do once; it remembers the date and nudges you before it slips.',
    example: '**Due tomorrow**\n- Send the Q3 numbers to Lars\n\n**Slipping**\n- Renew passport: expires in 5 weeks',
    reads: ['What you tell it in chat', 'What it remembers about you'],
    does: ['Saves to-dos to Memory', 'Nudges you on weekday evenings, only when something’s due'],
    first: { label: 'Empty your head', prompt: 'Ask me what’s on my plate this week, one question at a time. Remember each to-do with its due date, and finish with the list, most urgent first.', uses: 'Nothing connected. Saves to-dos to Memory.' },
  },
  inbox: {
    gets: 'What needs a reply today, what can wait, and a draft for the one that matters.',
    example: '**Reply today**\n- Priya: lunch moved to 13:15. Draft: “13:15 works, see you there.”\n\n**Can wait** · airline check-in opens Thursday',
    reads: ['Your email, once you connect it'],
    does: ['Drafts replies. Asks before sending anything'],
    first: { label: 'Plan your triage', prompt: 'Ask me which kinds of email matter most to me and which I always ignore. Remember that, then tell me in a few steps how to connect my email in Settings → Email. Don’t try to read any mail yet.', uses: 'Reads no mail. Saves your preferences to Memory.' },
  },
  meetings: {
    gets: 'Who, what it’s about and one thing to raise, before each meeting; notes after.',
    example: '**09:30 Weekly standup**\nRaise: Q3 numbers are due to Lars Thursday.\n\n**16:00 Dentist** · leave by 15:40, rain expected',
    reads: ['Your calendar, once connected', 'Meeting transcripts you choose'],
    does: ['Writes prep notes and follow-ups for you to send'],
    first: { label: 'Prep one meeting', prompt: 'Ask me about my next important meeting (who, when, what it’s for), one question at a time, then write a short prep brief for it.', uses: 'Nothing connected. Uses only what you tell it.' },
  },
  research: {
    gets: 'A question in, a short answer out, with every source linked.',
    example: '**Before Thursday’s review**\n1. Check Q3 spend against budget by team\n2. Expect: “Why is travel up?”\n\nSources linked under each point.',
    reads: ['Public web pages'],
    does: ['Opens and reads pages to answer you'],
    first: { label: 'Look one thing up', prompt: 'Ask me for one question I’ve been meaning to look into, then research it and answer briefly, linking every source you used.', uses: 'Reads public web pages. Nothing of yours.' },
  },
  watch: {
    gets: 'It checks a page or price for you and speaks up only when something changed.',
    example: '**Changed since yesterday**\n- Flight AMS→LIS: check-in now open\n\nNothing else moved. Next check tomorrow at 09:00.',
    reads: ['The public pages you give it'],
    does: ['Checks them daily and remembers what it saw', 'Tells you only about real changes'],
    first: { label: 'Watch your first page', prompt: 'Ask me for one page or price I want watched. Check it now, remember what you see, and tell me how and when you’ll report changes.', uses: 'Opens the page you give it. Saves what it saw to Memory.' },
  },
  review: {
    gets: 'Every Friday: what got done, what’s still open, one thing to change.',
    example: '**Your week**\n- Done: booked padel, replied to Priya\n- Open: passport renewal\n- Next week: send numbers a day early',
    reads: ['Your chats and what it remembers'],
    does: ['Messages you on Friday afternoons'],
    first: { label: 'Look back on this week', prompt: 'Ask me three quick questions about my week so far, one at a time, then write a short look back from my answers.', uses: 'Nothing connected. Saves the highlights to Memory.' },
  },
}

/** No outcome picked: a first task that teaches it who you are. */
const GET_TO_KNOW = { label: 'Get to know you', prompt: 'Ask me five quick questions, one at a time, to learn how I like to work and what I want help with. Remember my answers and summarize what you learned.', uses: 'Nothing connected. Saves your answers to Memory.' }

const ROLE_IDEAS = ["You're my personal assistant. Keep answers short.", 'Help me stay on top of tasks and follow-ups.', 'Research things for me and always link your sources.']

/** First run: pick an AI account that actually works, name the first bot, start talking. */
export function Onboarding({ onDone }: { onDone: () => void }) {
  const [step, setStep] = useState(1)
  const [accounts, setAccounts] = useState<Record<string, Account> | null>(null)
  const [provider, setProvider] = useState('claude')
  const [model, setModel] = useState('')
  const [key, setKey] = useState('')
  const [test, setTest] = useState<{ state: 'idle' | 'running' | 'ok' | 'fail'; text?: string }>({ state: 'idle' })
  const [name, setName] = useState('Mimir')
  const [role, setRole] = useState('')
  // Your first bot's creature: the one bot #1 has, until you change it.
  const [look, setLook] = useState<Look | null>(null)
  const [styling, setStyling] = useState(false)
  const [err, setErr] = useState<string | null>(null)
  // What they want off their plate (up to three), and which of the suggestions that makes they turned off.
  const [plate, setPlate] = useState<string[]>([])
  const [skip, setSkip] = useState<string[]>([])
  const [library, setLibrary] = useState<LibrarySkill[]>([])
  // The outcome whose example and permissions are open (one at a time, so a phone screen stays short).
  const [peek, setPeek] = useState<string | null>(null)
  // A first real task, run only when they tick to start it (rehearsing it is the sample, which reads nothing of theirs).
  const [firstId, setFirstId] = useState<string | null>(null)
  const [startFirst, setStartFirst] = useState(false)
  const [busy, setBusy] = useState(false)
  // Start with a result: a sample from a made-up day, written by the account they just picked (nothing of theirs is read).
  const [sample, setSample] = useState<{ kind: string; text: string | null; err?: string } | null>(null)
  const sampleRef = useRef<HTMLDivElement>(null)
  const trySample = (kind: string, show = false) => {
    setSample({ kind, text: null })
    // From the first-task card, bring the sample into view (on a phone it's a screen up).
    if (show) requestAnimationFrame(() => sampleRef.current?.scrollIntoView({ behavior: 'smooth', block: 'nearest' }))
    invoke<string>('sample_result', { provider, model: model.trim() || null, baseUrl: provider === 'local' ? acc?.base : null, kind })
      .then(text => setSample({ kind, text }), e => setSample({ kind, text: null, err: String(e) }))
  }
  // Suggestions already set up: trying again after an error doesn't make a second copy.
  const made = useRef(new Set<string>())
  useEffect(() => { invoke<LibrarySkill[]>('skill_library', { chatId: LOCAL }).then(setLibrary, () => {}) }, [])
  const lib = (slug: string) => library.find(k => k.slug === slug)
  const picked = PLATE.filter(p => plate.includes(p.id) && !skip.includes(p.id))
  // Connections an outcome still needs, in words (for the first bot, which gets the skills when there's no template).
  const needsOf = (p: (typeof PLATE)[number]) => [...new Set(p.skills.flatMap(slug => lib(slug)?.missing['1'] ?? []))].map(n => NEEDS[n]).filter(Boolean)
  const first = (() => {
    const id = picked.find(p => p.id === firstId)?.id ?? picked[0]?.id
    return id ? { id, ...OUTCOME[id].first } : { id: '', ...GET_TO_KNOW }
  })()

  const pick = (k: string, a = accounts) => {
    setProvider(k); setTest({ state: 'idle' }); setKey('')
    setModel(k === 'local' ? (a?.local?.models?.find(m => m.tools !== false) ?? a?.local?.models?.[0])?.id ?? '' : '')
  }

  const load = () =>
    invoke<Record<string, Account>>('accounts').then(a => {
      setAccounts(a)
      // Preselect the first account that's ready.
      const ready = ACCOUNT_ORDER.find(k => a[k]?.installed && a[k]?.signed_in)
      if (ready) pick(ready, a)
    }, e => setErr(String(e)))
  useEffect(() => { load() }, [])
  const check = () => { setAccounts(null); load() }
  // A local model server's first model that can use tools is the obvious pick.
  const runTest = async () => {
    setTest({ state: 'running' }); setErr(null)
    try {
      if (KEYED[provider] && key.trim()) await invoke('set_api_key', { kind: provider, key: key.trim() })
      const r = await invoke<{ reply: string; seconds: number }>('test_account', { provider, model: model.trim() || null, baseUrl: provider === 'local' ? acc?.base : null })
      setTest({ state: 'ok', text: `Works — replied in ${r.seconds}s` })
    } catch (e) { setTest({ state: 'fail', text: String(e) }) }
  }

  const finish = async () => {
    setBusy(true); setErr(null)
    try {
      const bots = await invoke<Bot[]>('bots')
      const account = { provider, model: model.trim(), base_url: provider === 'local' ? acc?.base ?? '' : '' }
      await invoke('save_bot', { bot: { ...bots[0], ...account, name: name.trim() || 'Mimir', persona: role, look: look ? JSON.stringify(look) : bots[0].look ?? '' }, secrets: {} })
      // The starter team: each template a bot on the same account with its routines; skills go to that bot, or the first.
      for (const p of picked.filter(p => !made.current.has(p.id))) {
        const t = TEMPLATES.find(t => t.id === p.template)
        const id = t ? await invoke<number>('save_bot', { bot: { ...BLANK, ...account, name: t.name, persona: t.persona, look: JSON.stringify(randomLook()) }, secrets: {} }) : bots[0].id
        if (t) await addStarterRoutines(id, t.routines)
        for (const slug of p.skills) await invoke('skill_add', { chatId: LOCAL, botId: id, slug })
        made.current.add(p.id)
      }
      await invoke('onboarding_done')
      if (startFirst) {
        // Open the conversation immediately. The reply can take time or need an approval.
        history.replaceState(history.state, '', '#bot-' + bots[0].id)
        void invoke('send_local', { botId: bots[0].id, text: first.prompt })
          .catch(e => tell(`Your first task couldn’t finish. Check the chat before retrying. ${String(e)}`))
      }
      onDone()
    } catch (e) { setErr(String(e)); setBusy(false) }
  }

  const acc = accounts?.[provider]
  const ready = KEYED[provider] ? !!key.trim() || !!acc?.signed_in : !!(acc?.installed && acc.signed_in) && (provider !== 'local' || !!model.trim())
  return (
    <div className="center-screen">
      <div className="onboard fade-in" key={step}>
        <img className="mark" src="/logo.png" alt="" />
        <div className="progress" aria-label={`Step ${step} of 4`}>{[1, 2, 3, 4].map(i => <i key={i} className={i <= step ? 'on' : ''} />)}</div>

        {step === 1 && (
          <>
            <div>
              <h1>Which AI should your bots use?</h1>
              <p className="lead">Mimir runs on the AI subscription you already have. We never bill you for it.</p>
            </div>
            <div className="accounts" role="radiogroup" aria-label="AI account">
              {ACCOUNT_ORDER.map(k => {
                const a = accounts?.[k]
                const [label, tone] = !accounts ? ['Checking…', '']
                  : KEYED[k] ? (a?.key === false && a.account ? ['Signed in', 'live'] : a?.signed_in ? ['Key saved', 'live'] : ['Bring your own', ''])
                  : k === 'local' ? (!a?.installed ? ['Not running', 'pending'] : !a.signed_in ? ['No models yet', 'pending'] : [`${a.server} · ${a.models?.length} model${a.models?.length === 1 ? '' : 's'}`, 'live'])
                  : !a?.installed ? ['Not installed', 'pending'] : !a.signed_in ? ['Not signed in', 'pending']
                  : [a.plan ? `${a.plan[0].toUpperCase()}${a.plan.slice(1)} plan` : 'Signed in', 'live']
                return (
                  <button key={k} role="radio" aria-checked={provider === k} className={'account' + (provider === k ? ' on' : '')} onClick={() => provider !== k && pick(k)}>
                    <span className="ac-mark">{ACCOUNTS[k].mark}</span>
                    <span className="ac-text"><b>{ACCOUNTS[k].name}</b><span>{ACCOUNTS[k].desc}</span></span>
                    <span className={'badge ' + tone}>{tone === 'live' && <Icon name="check" size={11} />}{label}</span>
                  </button>
                )
              })}
            </div>
            {accounts && acc && !KEYED[provider] && (!acc.installed || !acc.signed_in) && (
              <div className="howto"><Icon name="alert" /><span>{!acc.installed ? ACCOUNTS[provider].install : ACCOUNTS[provider].signin}</span>
                <button className="btn btn-sm" onClick={check}>Check again</button></div>
            )}
            {provider === 'grok' && acc?.installed && !acc.signed_in && <div className="connect-row"><SignInGrok onDone={check} /></div>}
            {provider === 'xai' && accounts && !acc?.signed_in && <div className="connect-row"><SignInGrok plan onDone={check} /><span className="hint">or paste a key below</span></div>}
            {provider === 'xai' && acc?.account && !acc.key && <p className="hint" style={{ margin: 0 }}>You’re using your Grok plan ({acc.account}), on xAI’s API.</p>}
            {provider === 'chatgpt' && accounts && !acc?.signed_in && <SignInChatGPT onDone={check} place={(control, below) => <><div className="connect-row">{control}</div>{below}</>} />}
            {provider === 'chatgpt' && acc?.signed_in && <p className="hint" style={{ margin: 0 }}>You’re using your ChatGPT plan ({acc.account}). Set how much Mimir may use each week in <a href="https://chatgpt.com/#settings" onClick={openLink}>ChatGPT’s settings</a>.</p>}
            {provider === 'openrouter' && !acc?.signed_in && inDesktop && !remoteServer() && (
              <div className="connect-row"><ConnectOpenRouter onDone={check} /><span className="hint">or paste a key below</span></div>
            )}
            {KEYED[provider] && <input className="input" type="password" placeholder={acc?.signed_in ? 'Key saved — paste a new one to replace it' : KEYED[provider]} value={key} onChange={e => setKey(e.target.value)} autoComplete="off" aria-label="API key" />}
            <ModelInput provider={provider} baseUrl={provider === 'local' ? acc?.base : undefined} value={model} onChange={setModel} signedIn={!!acc?.signed_in} />
            {provider === 'claude' && <p className="hint" style={{ margin: 0 }}>Runs <code>claude -p</code> with your own login. Anthropic may count use by other apps as extra usage.</p>}
            {provider === 'grok' && acc?.signed_in && <p className="hint" style={{ margin: 0 }}>Runs <code>grok -p</code> on your subscription, with only Mimir's tools.</p>}
            {provider === 'openrouter' && <p className="hint" style={{ margin: 0 }}>{acc?.signed_in ? 'Connected.' : <>Keys are at <a href="https://openrouter.ai/keys" onClick={openLink}>openrouter.ai/keys</a>.</>} OpenRouter bills you per message; the run log shows what each one cost.</p>}
            {provider === 'local' && acc?.signed_in && <p className="hint" style={{ margin: 0 }}>Runs on this computer through {acc.server}. Your chats and memories don't leave it.</p>}
            <div className="actions">
              <button className="btn" disabled={!ready || test.state === 'running'} onClick={runTest}><Icon name="bolt" size={14} />{test.state === 'running' ? 'Testing…' : 'Test connection'}</button>
              {test.text && <span className={test.state === 'ok' ? 'ok-note' : 'error'} style={{ margin: 0 }}>{test.text}</span>}
              <span className="grow" />
              <button className="btn btn-primary btn-lg" disabled={test.state !== 'ok'} onClick={() => setStep(2)}>Continue</button>
            </div>
          </>
        )}

        {step === 2 && (
          <>
            <div>
              <h1>What do you want off your plate?</h1>
              <p className="lead">Pick up to three. Open <b>Example</b> to see what you’d get and what it needs. Your first bot suggests a starter team for them, and you choose what to keep.</p>
            </div>
            <ul className="ob-goals" role="group" aria-label="What you want help with">
              {PLATE.map(p => {
                const on = plate.includes(p.id), open = peek === p.id, o = OUTCOME[p.id]
                const t = TEMPLATES.find(t => t.id === p.template)
                const needs = needsOf(p)
                return (
                  <li key={p.id} className={'ob-goal' + (on ? ' on' : '') + (open ? ' open' : '')}>
                    <div className="ob-goal-row">
                      <button type="button" className="ob-goal-pick" aria-pressed={on} disabled={!on && plate.length >= 3}
                        onClick={() => { setPlate(on ? plate.filter(x => x !== p.id) : [...plate, p.id]); setPeek(on ? (open ? null : peek) : p.id) }}>
                        <span className="ob-tick" aria-hidden="true">{on && <Icon name="check" size={12} />}</span>
                        <span className="ob-goal-text"><b>{p.label}</b><span>{o.gets}</span></span>
                      </button>
                      <button type="button" className="ob-peek" aria-expanded={open} aria-controls={`ob-peek-${p.id}`} aria-label={`Example and permissions: ${p.label}`}
                        onClick={() => setPeek(open ? null : p.id)}><Icon name="eye" size={14} /><span>Example</span></button>
                    </div>
                    {open && (
                      <div className="ob-preview fade-in" id={`ob-peek-${p.id}`}>
                        <div className="ob-example"><span className="ob-kicker">Example · a made-up day</span><Markdown text={o.example} /></div>
                        <dl className="ob-facts">
                          <div><dt><Icon name="plug" size={13} />Needs</dt>
                            <dd>{needs.length ? <span className="ob-need">Connect later: {needs.join(' and ')}</span> : <span className="ob-ready"><Icon name="check" size={11} />Works right away</span>}</dd></div>
                          <div><dt><Icon name="eye" size={13} />Reads</dt><dd>{o.reads.join(' · ')}</dd></div>
                          <div><dt><Icon name="shield" size={13} />May</dt><dd>{o.does.join(' · ')}</dd></div>
                          {t && t.routines.length > 0 && <div><dt><Icon name="clock" size={13} />When</dt><dd>{t.routines.map(r => schedule(r.cron)).join(' · ')}</dd></div>}
                        </dl>
                        <p className="hint ob-fine">Nothing is set up or read until you finish, and you choose what to keep on the last step.</p>
                      </div>
                    )}
                  </li>
                )
              })}
            </ul>
            {plate.length >= 3 && <p className="hint ob-fine">That’s three. Untick one to swap it.</p>}
            <div className="actions">
              <button className="btn btn-ghost" onClick={() => setStep(1)}>Back</button>
              <span className="grow" />
              <button className="btn btn-primary btn-lg" onClick={() => setStep(3)}>{plate.length ? 'Continue' : 'Skip'}</button>
            </div>
          </>
        )}

        {step === 3 && (
          <>
            <div className="page-head" style={{ margin: 0 }}>
              <button type="button" className="look-avatar" onClick={() => setStyling(s => !s)} aria-expanded={styling} title="Change how it looks">
                <Avatar id={1} name={name || '?'} size={52} alive look={look ?? undefined} mood={name.trim() ? 'listening' : 'idle'} beat={name.length} />
                <span className="look-edit"><Icon name="pencil" size={11} /></span>
              </button>
              <div><h1 style={{ margin: 0 }}>Name your first bot</h1><p className="lead">You can add more later, each with its own job. Tap it to change how it looks.</p></div>
            </div>
            {styling && <LookPicker id={1} look={look ?? {}} onChange={setLook} />}
            <label className="field-label"><span>Name</span><input className="input" value={name} onChange={e => setName(e.target.value)} autoFocus /></label>
            <label className="field-label"><span>What should it focus on? <span style={{ fontWeight: 400, color: 'var(--text-3)' }}>Optional</span></span>
              <textarea className="textarea" placeholder="Describe its job in a sentence or two." value={role} onChange={e => setRole(e.target.value)} /></label>
            <div className="chips">{ROLE_IDEAS.map(r => <button key={r} className={'chip' + (role === r ? ' on' : '')} onClick={() => setRole(r)}>{r}</button>)}</div>
            <div className="actions">
              <button className="btn btn-ghost" onClick={() => setStep(2)}>Back</button>
              <span className="grow" />
              <button className="btn btn-primary btn-lg" disabled={!name.trim()} onClick={() => setStep(4)}>Continue</button>
            </div>
          </>
        )}

        {step === 4 && (
          <>
            <div>
              <h1>{name.trim() || 'Your bot'} is ready</h1>
              <p className="lead">{plate.length ? `${name.trim() || 'It'} suggests a starter team. Untick what you don’t want; change any of it later.` : 'Tell it about yourself. Everything it remembers shows up in Memory, where you can correct or forget it.'}</p>
            </div>
            <div className="sample" ref={sampleRef}>
              {!sample ? <button className="btn btn-sm" onClick={() => trySample(plate[0] ?? 'brief')}><Icon name="bolt" size={13} />See a sample first</button>
                : <>
                  <div className="sample-head"><b>{PLATE.find(p => p.id === sample.kind)?.label ?? 'A morning briefing'}</b>
                    <span className="hint">A sample from a made-up day. Nothing of yours was read; once your email or calendar is connected, it’s built from yours.</span></div>
                  {plate.length > 1 && <div className="chips">{plate.map(id => <button key={id} className={'chip' + (sample.kind === id ? ' on' : '')} disabled={sample.kind === id && !sample.text && !sample.err} onClick={() => trySample(id)}>{PLATE.find(p => p.id === id)?.label}</button>)}</div>}
                  {sample.text ? <div className="sample-body selectable"><Markdown text={sample.text} /></div>
                    : sample.err ? <p className="hint">Couldn’t make a sample: {sample.err}</p>
                    : <p className="hint">Writing it…</p>}
                </>}
            </div>
            {plate.length > 0 ? (
              <ul className="tips plan" aria-label="Starter team">
                {PLATE.filter(p => plate.includes(p.id)).map(p => {
                  const on = !skip.includes(p.id)
                  const t = TEMPLATES.find(t => t.id === p.template)
                  const needs = needsOf(p)
                  return (
                    <li key={p.id} className={on ? '' : 'off'}>
                      <input type="checkbox" checked={on} aria-label={p.label} onChange={() => { setStartFirst(false); setSkip(on ? [...skip, p.id] : skip.filter(x => x !== p.id)) }} />
                      <span><b>{t ? `New bot: ${t.name}` : `${name.trim() || 'Your bot'} takes on ${p.label.toLowerCase()}`}</b>
                        <small>{[...(t?.routines.map(r => `${schedule(r.cron)}: ${r.prompt}`) ?? []), `Skills: ${p.skills.map(slug => lib(slug)?.name ?? slug).join(', ')}`].join(' · ')}</small>
                        {needs.length > 0 && <small className="warn">Works once it has {needs.join(' and ')}.</small>}</span>
                    </li>
                  )
                })}
              </ul>
            ) : <ul className="tips">
              <li><Icon name="chat" />“Remember that I prefer short answers.”</li>
              <li><Icon name="clock" />“Every weekday at 8:30, remind me of my open tasks.”</li>
              <li><Icon name="telegram" />Connect Telegram, Slack or Discord later from the bot’s page.</li>
            </ul>}
            <section className={'ob-first' + (startFirst ? ' on' : '')} aria-labelledby="ob-first-title">
              <div className="ob-first-head"><span className="ob-kicker">Your first task</span><b id="ob-first-title">{first.label}</b></div>
              {picked.length > 1 && <div className="chips" role="radiogroup" aria-label="First task">{picked.map(({ id }) => (
                <button key={id} type="button" role="radio" aria-checked={first.id === id} className={'chip' + (first.id === id ? ' on' : '')} onClick={() => { if (first.id !== id) setStartFirst(false); setFirstId(id) }}>{OUTCOME[id].first.label}</button>
              ))}</div>}
              <p className="ob-first-prompt selectable">“{first.prompt}”</p>
              <p className="hint ob-fine"><Icon name="shield" size={12} />{first.uses} Your usual permissions apply.</p>
              <div className="ob-first-choices">
                {first.id && <button type="button" className="btn btn-sm" disabled={!!sample && !sample.text && !sample.err && sample.kind === first.id} onClick={() => trySample(first.id, true)}>
                  <Icon name="play" size={12} />Rehearse on a made-up day</button>}
                <label className="ob-consent"><input type="checkbox" checked={startFirst} onChange={e => setStartFirst(e.target.checked)} />
                  <span>Start this with {name.trim() || 'my bot'} when I finish</span></label>
              </div>
            </section>
            <div className="actions">
              <button className="btn btn-ghost" onClick={() => { setStartFirst(false); setStep(3) }}>Back</button>
              <span className="grow" />
              <button className="btn btn-primary btn-lg" disabled={busy} onClick={finish}>{busy ? 'Setting up…' : picked.length ? 'Set them up and start' : 'Start chatting'}</button>
            </div>
          </>
        )}
        {err && <p className="error">{err}</p>}
      </div>
    </div>
  )
}
