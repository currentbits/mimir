import { useState } from 'react'
import { invoke, remoteServer } from '../api'
import { openLink } from '../markdown'
import { ask, Group, Icon, Row, Segmented } from '../ui'
import { SignInBrowser } from './accounts'
import { useLoad, SECRETS_AT } from '../shared'

type Provider = 'microsoft' | 'google'
type Status = {
  /** `write`: bots may add events with this sign-in (Google only); `adds`: and they do (no CalDAV calendar comes first). */
  connected: { provider: Provider; name: string; user: string; ended: boolean; failed: boolean; write: boolean; adds: boolean } | null
  /** Where bots add events (CalDAV below comes first), named as the approval card names it. */
  adds_to: string | null
  microsoft_client_id: string; microsoft_tenant: string; google_client_id: string
  /** The iCal link (Meetings) is there too: it's the fallback when the account can't be read. */
  ical: boolean
}
type Done = { provider: Provider; name: string; user: string; events: number; write: boolean; write_refused: boolean }

/** Reading your calendar through Outlook's or Google's own sign-in, with an app you register once. Meetings, “about to
 *  start” offers, calendar routines and the bots' calendar_list read it (in a chat with you alone). With Google, bots can
 *  also add events (calendar_create, each asking first) if the person ticks it at sign-in and Google grants it. */
export function CloudCalendar() {
  const st = useLoad(() => invoke<Status>('calendar_cloud'), [])
  const [pick, setPick] = useState<Provider | null>(null)
  const [app, setApp] = useState<{ clientId: string; tenant: string; secret: string } | null>(null)
  const [msg, setMsg] = useState<string | null>(null)
  const [err, setErr] = useState<string | null>(null)
  /** Ask Google to let bots add events, at this sign-in. Off unless ticked; it starts ticked from the sign-in it replaces. */
  const [write, setWrite] = useState(false)
  const s = st.data
  const provider: Provider = pick ?? 'microsoft'
  const kept = { clientId: provider === 'google' ? s?.google_client_id ?? '' : s?.microsoft_client_id ?? '', tenant: s?.microsoft_tenant ?? '', secret: '' }
  const form = app ?? kept
  const choose = (p: Provider, adding = false) => { setPick(p); setApp(null); setErr(null); setWrite(adding) }
  const done = (r: Done) => {
    setApp(null); setPick(null); setErr(null)
    setMsg(`Reading ${r.name} as ${r.user}: ${r.events} event${r.events === 1 ? '' : 's'} this week.${r.write ? ' Bots can add events, each after you say yes.' : r.write_refused ? ' Google didn’t allow adding events, so bots give you links instead.' : ''}`)
    void st.reload()
  }
  const addingOff = () => invoke('calendar_cloud_adding_off').then(() => { setMsg(null); return st.reload() }, e => setErr(String(e)))
  const disconnect = () => ask(`Disconnect ${s?.connected?.name}? Mimir forgets its sign-in here${s?.ical ? ' and goes back to your calendar link' : ''}. To revoke the app’s access too, remove it from your ${s?.connected?.provider === 'google' ? 'Google' : 'Microsoft'} account’s app permissions.`, 'Disconnect', true)
    .then(yes => { if (yes) void invoke('calendar_cloud_disconnect').then(() => { setMsg(null); return st.reload() }, e => setErr(String(e))) })
  const note = err || st.error ? <span className="error">{err || st.error}</span>
    : `Lets your bots read your calendar (what’s on, who’s invited) in a chat with you, never in a group, and time routines off it. With Google you can also let them add events: each one asks you first, and Mimir never changes, deletes or answers invites. The sign-in is stored in ${SECRETS_AT}.${remoteServer() ? " This connects your server’s bots and routines. Meeting reminders on this computer use its local calendar." : ""}${s?.ical ? ' While signed in, this is read instead of the calendar link in Meetings, which stays as the fallback.' : ''}`
  if (!s) return <Group title="Read your calendar" note={note}><Row title="Loading…" /></Group>
  const c = s.connected
  const google = c?.provider === 'google'
  // What the row says about adding: on, on but going to the CalDAV calendar below, or off.
  const adding = !c?.write ? 'read-only' : c.adds ? 'reads and adds events' : `reads; new events go to ${s.adds_to ?? 'your calendar below'} while that’s connected`
  return (
    <Group title="Read your calendar" note={note}>
      {s.connected && !pick && (
        <Row icon={<Icon name="clock" size={15} />} title={s.connected.name}
          desc={s.connected.ended || s.connected.failed
            ? `${s.connected.user} · ${s.connected.ended ? 'Sign-in expired. Sign in again.' : 'The last calendar check failed.'}${s.ical ? ' Using the iCal link as a fallback.' : ''}`
            : msg ?? `${s.connected.user} · ${adding}`}>
          {google && !s.connected.ended && (s.connected.write
            ? <button className="btn btn-sm btn-ghost" onClick={() => void addingOff()}>Stop adding</button>
            : <button className="btn btn-sm btn-ghost" onClick={() => choose('google', true)}>Let bots add events</button>)}
          <button className="btn btn-sm btn-ghost" onClick={() => choose(s.connected!.provider, google && s.connected!.write)}>Sign in again</button>
          <button className="btn btn-sm btn-ghost btn-danger" onClick={disconnect}>Disconnect</button>
        </Row>
      )}
      {(!s.connected || pick) && <>
        <div className="row-block">
          <Segmented<Provider> label="Calendar service" size="sm" value={provider} onChange={choose}
            options={[{ id: 'microsoft', label: 'Outlook / Microsoft 365' }, { id: 'google', label: 'Google Calendar' }]} />
        </div>
        <div className="row-block">
          {provider === 'google' && <>
            <label className="check-row"><input type="checkbox" checked={write} onChange={e => setWrite(e.target.checked)} data-testid="calendar-write" aria-describedby={write ? 'calendar-write-why' : undefined} /> Let bots add events (each one asks you first)</label>
            {write && <span className="hint" id="calendar-write-why">Google’s screen will say Mimir may <b>see, create, change and delete</b> your events: Google has no narrower permission for adding. Mimir only ever adds, and invites no one. Untick it there and reading still works.</span>}
          </>}
          <div className="editor" style={{ margin: 0 }}>
            <div className="er">
              <input className="input mono" placeholder={provider === 'google' ? 'Client ID (….apps.googleusercontent.com)' : 'Application (client) ID'} aria-label="Client ID" autoComplete="off"
                value={form.clientId} onChange={e => setApp({ ...form, clientId: e.target.value })} />
              {provider === 'microsoft'
                ? <input className="input mono" style={{ width: 200 }} placeholder="Tenant (optional)" aria-label="Directory (tenant) ID" title="Only for a work app that accepts just your organisation: its Directory (tenant) ID" autoComplete="off"
                    value={form.tenant} onChange={e => setApp({ ...form, tenant: e.target.value })} />
                : <input className="input mono" style={{ width: 220 }} type="password" placeholder={s.connected?.provider === 'google' ? 'Client secret (kept)' : 'Client secret'} aria-label="Client secret" autoComplete="off"
                    value={form.secret} onChange={e => setApp({ ...form, secret: e.target.value })} />}
              <SignInBrowser<Done> label={provider === 'google' ? 'Sign in with Google' : 'Sign in with Microsoft'} what={provider === 'google' ? 'Google Calendar' : 'Outlook'}
                disabled={!form.clientId.trim() || (provider === 'google' && !form.secret.trim() && s.connected?.provider !== 'google')}
                start={() => invoke('calendar_cloud_sign_in', { provider, clientId: form.clientId.trim(), tenant: form.tenant.trim(), clientSecret: form.secret.trim(), write: provider === 'google' && write })}
                wait="calendar_cloud_sign_in_wait" paste="calendar_cloud_sign_in_paste" onDone={done} />
              {s.connected && <button type="button" className="btn btn-ghost" onClick={() => { setPick(null); setApp(null) }}>Cancel</button>}
            </div>
          </div>
          {provider === 'microsoft'
            ? <span className="hint">Uses an app you register once (free), the same kind as for Outlook mail: in the <a href="https://entra.microsoft.com/#view/Microsoft_AAD_RegisteredApps/ApplicationsListBlade" onClick={openLink}>Azure portal</a>, App registrations → New registration, any account type, redirect <b>Public client/native</b> <code>http://localhost</code>. Microsoft asks you to allow <b>Read your calendars</b> when you sign in. <a href="https://github.com/currentbits/mimir/blob/master/docs/connect.md#calendar" onClick={openLink}>Step by step</a></span>
            : <span className="hint">Uses an app you register once (free): in the <a href="https://console.cloud.google.com/apis/library/calendar-json.googleapis.com" onClick={openLink}>Google Cloud console</a>, turn on the Google Calendar API, set up the consent screen (external apps in Testing need a new sign-in after seven days), then Credentials → Create OAuth client ID → <b>Desktop app</b>. Paste its client ID and secret here. Google asks you to allow <b>See your calendars</b>; for adding events, first add the <code>calendar.events.owned</code> scope under Data access. <a href="https://github.com/currentbits/mimir/blob/master/docs/connect.md#calendar" onClick={openLink}>Step by step</a></span>}
        </div>
      </>}
    </Group>
  )
}
