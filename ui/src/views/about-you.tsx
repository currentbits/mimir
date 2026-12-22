// "About you" on Memory: a compact read of what your bots currently keep about you in this chat — preferences,
// people, recent facts and commitments. It is built only from the entries Memory already loaded for this chat (no
// extra command, no other chat's data), keeps nothing in storage, and says where each item came from. Opening an item
// shows its usual memory card, so correcting, pinning or forgetting works exactly as it does below.
import { useContext, useId, useMemo, useState } from 'react'
import { ago, untilText } from '../format'
import { Bots } from '../shared'
import { Icon } from '../ui'
import type { EntryRow } from './memory'
import './about-you.css'

type Props = { entries: EntryRow[]; card: (r: EntryRow, showKind?: boolean) => React.ReactNode; chatId: number }
type GroupId = 'prefs' | 'people' | 'facts' | 'commitments'
type Person = { key: string; label: string; items: EntryRow[] }

/** How many rows a group shows before "Show all". */
const PEEK = 3

/** Words that, leading a fact's title, name a person by their role ("Dentist", "My sister", "Boss: Thandi"). */
const ROLES = new Set([
  'partner', 'wife', 'husband', 'spouse', 'girlfriend', 'boyfriend', 'fiance', 'fiancé', 'fiancée',
  'mom', 'mum', 'mother', 'dad', 'father', 'parents', 'son', 'daughter', 'kids', 'children',
  'brother', 'sister', 'sibling', 'grandmother', 'grandfather', 'grandma', 'grandpa', 'granny', 'aunt', 'uncle',
  'cousin', 'niece', 'nephew', 'friend', 'best friend', 'neighbour', 'neighbor', 'roommate', 'flatmate',
  'boss', 'manager', 'colleague', 'coworker', 'co-worker', 'cofounder', 'co-founder', 'mentor',
  'doctor', 'gp', 'dentist', 'therapist', 'physio', 'accountant', 'lawyer', 'attorney', 'coach', 'trainer',
  'teacher', 'tutor', 'nanny', 'babysitter', 'vet', 'pharmacist', 'optometrist', 'landlord', 'barber', 'hairdresser',
])
/** Capitalised words that look like a name before "'s" but aren't one ("Today's plan", "Mimir's settings"). */
const NOT_NAMES = new Set(['today', 'tomorrow', 'yesterday', 'tonight', 'week', 'this', 'next', 'last', 'year', 'month', 'mimir', 'everyone', 'nobody', 'someone', 'company', 'team', 'family'])

const now = () => Date.now() / 1000
const ended = (r: EntryRow) => !!r.valid_until && r.valid_until <= now()

/** The person a fact is about, read only from how its title is written: "Sam's birthday" → Sam, "My dentist" or
 *  "Dentist: Dr Lee" → Dentist. Nothing is guessed from the body, and differently written titles aren't merged
 *  beyond letter case, so two people are never folded into one. */
function personOf(title: string): { key: string; label: string } | null {
  const t = title.trim().replace(/^my\s+/i, '')
  const low = t.toLowerCase()
  // Holidays, not people.
  if (/^(mother|father|mom|mum|dad|grandparents|valentine)['’]?s\s+day\b/.test(low)) return null
  // A role first: "Dentist", "Best friend: Ayanda", "Sister's school".
  const two = /^([\p{L}-]+\s+[\p{L}-]+)(?=$|['’\s:,–—-])/u.exec(low)?.[1]
  const one = /^([\p{L}-]+)(?=$|['’\s:,–—-])/u.exec(low)?.[1]
  const role = two && ROLES.has(two) ? two : one && ROLES.has(one) ? one : null
  if (role) return { key: role, label: cap(role) }
  // Then a name, only when written as an owner: "Sam's birthday", "Naledi Lee's number".
  const own = /^([A-Z][\p{L}.-]*(?:\s+[A-Z][\p{L}.-]*)?)['’]s\b/u.exec(t)
  if (own && !NOT_NAMES.has(own[1].split(/\s/)[0].toLowerCase())) return { key: own[1].toLowerCase(), label: own[1] }
  return null
}
const cap = (s: string) => s.charAt(0).toUpperCase() + s.slice(1)

/** Where an entry came from, in a few words. The server records who wrote it; `source` is the bot's own note. */
function provenance(r: EntryRow, bot: (id: number) => { name: string }): { text: string; icon: string; tone?: 'warn' } {
  if (r.tainted) return { text: 'Not confirmed yet · saved after reading outside content', icon: 'alert', tone: 'warn' }
  switch (r.origin) {
    case 'you': return { text: 'Added by you', icon: 'user' }
    case 'import': return { text: 'Imported, approved by you', icon: 'archive' }
    case 'tidy': return { text: 'From a tidy-up, approved by you', icon: 'wand' }
    case 'know_me': return { text: 'Found in your email or calendar, approved by you', icon: 'check' }
    case 'bot': return r.bot_id ? { text: `Learned by ${bot(r.bot_id).name}`, icon: 'bolt' } : { text: 'Suggested by a bot, approved by you', icon: 'check' }
    default: return { text: r.source ? `Source: ${r.source}` : 'No source recorded', icon: 'memory' }
  }
}

export function AboutYou({ entries, card, chatId }: Props) {
  const bot = useContext(Bots)
  const headId = useId()
  const [open, setOpen] = useState(true)
  const [all, setAll] = useState<Partial<Record<GroupId, boolean>>>({})
  const [person, setPerson] = useState<string | null>(null)
  const [picked, setPicked] = useState<number | null>(null)

  // Another chat (or the household) is another scope: nothing opened here carries over.
  const [scope, setScope] = useState(chatId)
  if (scope !== chatId) { setScope(chatId); setAll({}); setPerson(null); setPicked(null); setOpen(true) }

  const view = useMemo(() => {
    // Only what bots currently keep: active, not ended. Forgotten and replaced versions never show here.
    const live = entries.filter(r => r.status === 'active' && !ended(r))
    const byRecent = (a: EntryRow, b: EntryRow) => Number(!!b.pinned) - Number(!!a.pinned) || b.created_at - a.created_at
    const people = new Map<string, Person>()
    const facts: EntryRow[] = []
    for (const r of live.filter(r => r.kind === 'knowledge')) {
      const p = personOf(r.title)
      if (!p) { facts.push(r); continue }
      const g = people.get(p.key) ?? { key: p.key, label: p.label, items: [] }
      g.items.push(r); people.set(p.key, g)
    }
    const peopleList = [...people.values()]
      .map(g => ({ ...g, items: g.items.sort(byRecent) }))
      .sort((a, b) => b.items.length - a.items.length || b.items[0].created_at - a.items[0].created_at)
    const commitments = live.filter(r => r.kind === 'task')
      // Soonest end date first, then newest.
      .sort((a, b) => (a.valid_until ?? Infinity) - (b.valid_until ?? Infinity) || b.created_at - a.created_at)
    return {
      prefs: live.filter(r => r.kind === 'convention').sort(byRecent),
      people: peopleList, facts: facts.sort(byRecent), commitments,
      unconfirmed: live.filter(r => r.tainted).length,
      endedCount: entries.filter(r => r.status === 'active' && ended(r)).length,
      total: live.length,
    }
  }, [entries])

  const byId = useMemo(() => new Map(entries.map(r => [r.id, r])), [entries])
  // An opened memory that was forgotten, replaced or ended closes by itself; a correction opens its new version.
  const current = (id: number | null): EntryRow | null => {
    let r = id == null ? undefined : byId.get(id)
    if (r?.status === 'superseded' && r.superseded_by) r = byId.get(r.superseded_by)
    return r && r.status === 'active' && !ended(r) ? r : null
  }
  const pickedRow = current(picked)
  const openId = pickedRow?.id ?? null
  const chosen = view.people.find(p => p.key === person)

  if (view.total === 0 && view.endedCount === 0) return null

  const counts = [
    [view.prefs.length, 'preference', 'preferences'], [view.people.length, 'person', 'people'],
    [view.facts.length, 'fact', 'facts'], [view.commitments.length, 'commitment', 'commitments'],
  ].filter(([n]) => n).map(([n, one, many]) => `${n} ${n === 1 ? one : many}`)

  const toggle = (id: number) => setPicked(openId === id ? null : id)
  const row = (r: EntryRow, extra?: React.ReactNode) => {
    const p = provenance(r, bot)
    const on = openId === r.id
    return (
      <li key={r.id} className={'ay-item' + (on ? ' on' : '')}>
        <button type="button" className="ay-row" aria-expanded={on} onClick={() => toggle(r.id)}
          title={on ? 'Close' : 'Open to correct, pin or forget'}>
          <span className={'ay-prov' + (p.tone ? ` ${p.tone}` : '')} title={p.text}><Icon name={p.icon} size={12} /><span className="ay-sr">{p.text}</span></span>
          <span className="ay-text">
            <span className="ay-title">{r.pinned && <Icon name="pin" size={11} className="ay-pin" />}{r.title}</span>
            <span className="ay-body">{r.body}</span>
          </span>
          {extra}
          {r.tainted && <span className="ay-chip warn">check</span>}
          {r.for_bot ? <span className="ay-chip" title="Only this bot keeps it in mind">{bot(r.for_bot).name} only</span> : null}
        </button>
        {on && pickedRow && <div className="ay-card">{card(pickedRow, true)}</div>}
      </li>
    )
  }

  const group = (id: Exclude<GroupId, 'people'>, title: string, icon: string, items: EntryRow[], empty: string, extra?: (r: EntryRow) => React.ReactNode) => {
    // Keep an opened item visible even if it's past the peek.
    const shown = all[id] ? items : items.slice(0, PEEK).concat(items.slice(PEEK).filter(r => r.id === openId))
    return (
      <section className="ay-group" aria-labelledby={`${headId}-${id}`}>
        <div className="ay-group-head"><Icon name={icon} size={13} /><h3 id={`${headId}-${id}`}>{title}</h3>{items.length > 0 && <span className="ay-count">{items.length}</span>}</div>
        {items.length ? <ul className="ay-list">{shown.map(r => row(r, extra?.(r)))}</ul> : <p className="ay-empty">{empty}</p>}
        {items.length > PEEK && <button type="button" className="linkish ay-more" aria-expanded={!!all[id]}
          onClick={() => setAll(a => ({ ...a, [id]: !a[id] }))}>{all[id] ? 'Show fewer' : `Show all ${items.length}`}</button>}
      </section>
    )
  }

  const peopleShown = all.people ? view.people : view.people.slice(0, 6)

  return (
    <section className={'ay' + (open ? '' : ' collapsed')} aria-labelledby={headId}>
      <div className="ay-head">
        <span className="ay-mark"><Icon name="user" size={16} /></span>
        <div className="ay-titles">
          <h2 className="ay-heading" id={headId}>About you</h2>
          <p className="ay-headline">{counts.length ? counts.join(' · ') : 'Nothing current'}
            {view.unconfirmed > 0 && <span className="ay-warn"> · {view.unconfirmed} to confirm</span>}</p>
        </div>
        <button type="button" className="ay-icon-btn" aria-expanded={open} aria-controls={`${headId}-body`}
          aria-label={open ? 'Collapse About you' : 'Expand About you'} onClick={() => setOpen(o => !o)}>
          <Icon name="down" size={15} className={open ? 'up' : undefined} />
        </button>
      </div>
      {open && (
        <div className="ay-body-wrap" id={`${headId}-body`}>
          <p className="ay-note">What your bots keep in mind in this chat, from the memories below. Open one to correct or forget it.</p>
          <div className="ay-grid">
            {group('prefs', 'Preferences', 'settings', view.prefs, 'None yet. Say how you like things done, e.g. “keep replies short”.')}
            <section className="ay-group ay-people" aria-labelledby={`${headId}-people`}>
              <div className="ay-group-head"><Icon name="user" size={13} /><h3 id={`${headId}-people`}>People</h3>{view.people.length > 0 && <span className="ay-count">{view.people.length}</span>}</div>
              {view.people.length ? <>
                <div className="ay-people-list" role="group" aria-label="People">
                  {peopleShown.map(p => (
                    <button key={p.key} type="button" className={'ay-person' + (chosen?.key === p.key ? ' on' : '')} aria-pressed={chosen?.key === p.key}
                      onClick={() => { setPerson(chosen?.key === p.key ? null : p.key); setPicked(null) }}>
                      <span className="ay-initial" aria-hidden="true">{p.label.charAt(0).toUpperCase()}</span>
                      <span className="ay-person-name">{p.label}</span>
                      <span className="ay-person-n">{p.items.length}</span>
                    </button>
                  ))}
                  {view.people.length > 6 && <button type="button" className="linkish ay-more" aria-expanded={!!all.people}
                    onClick={() => setAll(a => ({ ...a, people: !a.people }))}>{all.people ? 'Fewer' : `All ${view.people.length}`}</button>}
                </div>
                {chosen ? <ul className="ay-list">{chosen.items.map(r => row(r))}</ul>
                  : <p className="ay-empty">Grouped by the name or role in each memory’s title. Pick one to see what’s kept.</p>}
              </> : <p className="ay-empty">No one yet. Facts titled with a name or role, like “Sam’s birthday” or “Dentist”, gather here.</p>}
            </section>
            {group('facts', 'Recent facts', 'memory', view.facts, 'No other facts yet.', r => <span className="ay-when">{ago(r.created_at)}</span>)}
            {group('commitments', 'Commitments', 'clock', view.commitments, 'Nothing you asked to keep track of.',
              r => r.valid_until ? <span className="ay-when">until {untilText(r.valid_until)}</span> : null)}
          </div>
          {view.endedCount > 0 && <p className="ay-foot">{view.endedCount} {view.endedCount === 1 ? 'memory has' : 'memories have'} passed {view.endedCount === 1 ? 'its' : 'their'} end date and {view.endedCount === 1 ? 'is' : 'are'} left out; they’re still listed below.</p>}
        </div>
      )}
    </section>
  )
}
