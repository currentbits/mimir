//! Reading your calendar through the calendar service's own sign-in, in place of (or next to) the iCal link:
//! Outlook / Microsoft 365 over Microsoft Graph (`/me/calendarView`), and Google Calendar (`calendars/primary/events`).
//! Reading asks only for Calendars.Read and calendar.readonly (plus who signed in), each in its own sign-in that the
//! person starts in Settings; a mail sign-in is never widened to cover the calendar. Google can also add events: only
//! when the person ticks that at sign-in (calendar.events.owned, next to calendar.readonly) and Google's answer says it
//! was granted. Mimir only ever adds (`insert`), each event after the person's OK (tools/gate.rs); it never changes or
//! deletes one, though Google's wording for that scope says it could.
//! Signed in with the person's own registered app (a public client with PKCE, see oauth.rs), like Outlook mail.
//! The tokens, and a Google app's client secret, live in the secret store (oauth.rs). Which account is connected is
//! kept there too, under `META`, so the calendar can be read without a database (calendar.rs).
//! Requests carrying the token go only to the service's fixed address: paging links are checked to stay on it and
//! redirects aren't followed.

use crate::calendar::Event;
use anyhow::{Context, Result, bail};
use chrono::{DateTime, NaiveDateTime, TimeZone};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// The secret-store key saying which account is connected (`Connected`, as JSON).
pub const META: &str = "calendar_cloud";

const MS_LOGIN: &str = "https://login.microsoftonline.com";
const MS_SCOPES: &str = "openid email offline_access https://graph.microsoft.com/Calendars.Read";
const GRAPH: &str = "https://graph.microsoft.com/v1.0";

const GOOGLE_AUTHORIZE: &str = "https://accounts.google.com/o/oauth2/v2/auth";
const GOOGLE_TOKEN: &str = "https://oauth2.googleapis.com/token";
const GOOGLE_ISSUER: &str = "https://accounts.google.com";
const GOOGLE_SCOPES: &str = "openid email https://www.googleapis.com/auth/calendar.readonly";
/// Adding events to calendars the person owns (their primary one): asked for only when they tick it.
const GOOGLE_WRITE: &str = "https://www.googleapis.com/auth/calendar.events.owned";
const GOOGLE_API: &str = "https://www.googleapis.com/calendar/v3";

/// Pages read at most per look (a page is 100 events at Microsoft, 250 at Google).
const MAX_PAGES: usize = 20;
/// Bytes one page may be.
const MAX_PAGE_BYTES: usize = 5_000_000;
/// How long a look is kept.
const FRESH: Duration = Duration::from_secs(600);

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    Microsoft,
    Google,
}

impl Provider {
    pub fn parse(s: &str) -> Result<Self> {
        match s.trim() {
            "microsoft" | "outlook" => Ok(Provider::Microsoft),
            "google" => Ok(Provider::Google),
            o => bail!("'{o}' isn't a calendar service: microsoft or google"),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Provider::Microsoft => "Outlook",
            Provider::Google => "Google Calendar",
        }
    }

    /// Where the calendar is read (fixed: the token goes nowhere else).
    fn api(self) -> &'static str {
        match self {
            Provider::Microsoft => GRAPH,
            Provider::Google => GOOGLE_API,
        }
    }
}

/// The account the calendar is read from.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Connected {
    pub provider: Provider,
    /// The address that signed in.
    pub user: String,
    /// Where its sign-in is kept (oauth.rs).
    pub key: String,
    /// Bots may add events with it (Google only): the person ticked it, Google granted it, and they haven't turned it
    /// off since.
    #[serde(default)]
    pub write: bool,
    /// The calendar's own time zone (IANA), as Google last said; empty when not known.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub zone: String,
}

/// The connected account, if any.
pub fn connected() -> Option<Connected> {
    account_at(&meta())
}

/// Where the account record is kept: `META`, or in a test its own name (the secret store is one per process).
fn meta() -> String {
    #[cfg(test)]
    if let Some(m) = TEST_META.with(|m| m.borrow().clone()) {
        return m;
    }
    META.into()
}

#[cfg(test)]
thread_local! {
    static TEST_META: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
    static TEST_API: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

/// Google Calendar's address (a test's mock service in a test).
fn google_api() -> String {
    #[cfg(test)]
    if let Some(a) = TEST_API.with(|a| a.borrow().clone()) {
        return a;
    }
    GOOGLE_API.into()
}

fn api_of(p: Provider) -> String {
    match p {
        Provider::Google => google_api(),
        Provider::Microsoft => p.api().into(),
    }
}

/// This sign-in may add events now: Google, adding granted and on, and the sign-in hasn't ended.
pub fn can_add(c: &Connected) -> bool {
    c.provider == Provider::Google && c.write && crate::oauth::load(&c.key).is_some_and(|s| !s.refresh.is_empty())
}

fn save(c: &Connected) -> Result<()> {
    crate::host::secret_set(&meta(), &serde_json::to_string(c)?)
}

/// Stop adding events with this sign-in (reading carries on). Turning it on again is a new sign-in, so what Google
/// granted is checked again.
pub fn adding_off() -> Result<()> {
    if let Some(mut c) = connected().filter(|c| c.write) {
        c.write = false;
        save(&c)?;
    }
    Ok(())
}

fn account_at(name: &str) -> Option<Connected> {
    serde_json::from_str(&crate::host::secret_get(name)?).ok()
}

// ---------------- signing in ----------------

/// The sign-in in progress: (service, where its tokens go, the app's client id to check the ID token, adding asked for).
static PENDING: Mutex<Option<(Provider, String, String, bool)>> = Mutex::new(None);

fn plain(s: &str, extra: &str) -> bool {
    !s.is_empty() && s.len() < 200 && s.chars().all(|c| c.is_ascii_alphanumeric() || extra.contains(c))
}

/// Begin signing in to read the calendar, with the person's own app. Microsoft: the client ID and, for a work app that
/// only takes its own organisation, the tenant. Google: the client ID and secret of a "Desktop app" client (Google
/// wants the secret, though it isn't one in a desktop app); no secret given reuses the one kept for that client.
/// `listen`: this computer's browser comes back to Mimir (desktop); else the address is pasted (a server).
/// `write`: also ask to add events (Google only).
pub async fn sign_in(provider: Provider, client_id: &str, tenant: &str, client_secret: &str, listen: bool, write: bool) -> Result<String> {
    let client_id = client_id.trim();
    if write && provider != Provider::Google {
        bail!("adding events this way works with Google Calendar; for others, connect it in Settings → Calendar");
    }
    let key = format!("oauth:calendar:{}", crate::random_hex(8)?);
    let url = match provider {
        Provider::Microsoft => {
            if !plain(client_id, "-") {
                bail!("the client ID is the Application (client) ID from your app's page in Azure, like 3f2c…-…");
            }
            let tenant = Some(tenant.trim()).filter(|t| !t.is_empty()).unwrap_or("common");
            if !plain(tenant, "-.") {
                bail!("the tenant is the Directory (tenant) ID, your domain, or empty");
            }
            // `localhost`: Microsoft lets a desktop app register http://localhost, and ignores the port.
            let redirect = crate::oauth::redirect(listen, false, "localhost", "").await?;
            let base = format!("{MS_LOGIN}/{tenant}/oauth2/v2.0");
            let saved = crate::oauth::Saved { token_url: format!("{base}/token"), client_id: client_id.into(), scope: Some(MS_SCOPES.into()), ..Default::default() };
            crate::oauth::begin(&key, provider.name(), &format!("{base}/authorize"), saved, redirect, &[("prompt", "select_account")], None)?
        }
        Provider::Google => {
            if !plain(client_id, "-._") || !client_id.ends_with(".apps.googleusercontent.com") {
                bail!("the client ID is the one Google shows for your Desktop app client, ending in .apps.googleusercontent.com");
            }
            let secret = Some(client_secret.trim().to_string())
                .filter(|s| !s.is_empty())
                .or_else(|| connected().filter(|c| c.provider == Provider::Google).and_then(|c| crate::oauth::load(&c.key)).filter(|s| s.client_id == client_id).and_then(|s| s.client_secret))
                .context("paste the client secret Google shows next to the client ID")?;
            if !plain(&secret, "-_") {
                bail!("that doesn't look like a Google client secret");
            }
            // Google takes any port on 127.0.0.1 for a Desktop app client.
            let redirect = crate::oauth::redirect(listen, false, "127.0.0.1", "").await?;
            // The scope goes on the sign-in only: Google keeps a refresh to what was granted, and doesn't want it again.
            let saved = crate::oauth::Saved { token_url: GOOGLE_TOKEN.into(), client_id: client_id.into(), client_secret: Some(secret), ..Default::default() };
            // offline + consent: Google only hands out a refresh token when it asks.
            // Not include_granted_scopes: the answer's scope is then exactly what this sign-in granted.
            let scopes = if write { format!("{GOOGLE_SCOPES} {GOOGLE_WRITE}") } else { GOOGLE_SCOPES.into() };
            let extra = [("scope", scopes.as_str()), ("access_type", "offline"), ("prompt", "consent select_account"), ("include_granted_scopes", "false")];
            crate::oauth::begin(&key, provider.name(), GOOGLE_AUTHORIZE, saved, redirect, &extra, Some((GOOGLE_ISSUER.into(), false)))?
        }
    };
    *PENDING.lock().unwrap() = Some((provider, key, client_id.into(), write));
    Ok(url)
}

/// The sign-in in progress is the calendar's (not Outlook mail's or a tool server's).
pub fn signing_in() -> bool {
    PENDING.lock().unwrap().as_ref().is_some_and(|(_, k, ..)| crate::oauth::pending_key().as_deref() == Some(k))
}

/// What a finished sign-in found.
pub struct SignedIn {
    pub provider: Provider,
    pub user: String,
    /// Events this week.
    pub events: usize,
    /// Adding was asked for, and whether Google granted it (the person can untick it on Google's screen).
    pub asked: bool,
    pub write: bool,
}

/// The scopes a token answer says were granted include `scope`.
fn granted(answer: &Value, scope: &str) -> bool {
    answer["scope"].as_str().unwrap_or("").split_whitespace().any(|s| s == scope)
}

/// After the service's sign-in (the token endpoint's answer): who signed in, a first look at this week, and the account
/// is saved, replacing the one before.
pub async fn signed_in(answer: &Value) -> Result<SignedIn> {
    let (provider, key, client_id, asked) = PENDING.lock().unwrap().take().context("no calendar sign-in in progress")?;
    // Adding counts only if Google's answer says it was granted, never because it was asked for.
    let write = asked && granted(answer, GOOGLE_WRITE);
    let out = async {
        if provider == Provider::Google && answer["scope"].is_string() && !granted(answer, "https://www.googleapis.com/auth/calendar.readonly") {
            bail!("Google didn't allow reading your calendar; sign in again and leave “See your calendars” ticked");
        }
        let user = match provider {
            Provider::Google => crate::oauth::google_address(answer, &client_id)?,
            Provider::Microsoft => {
                let claims = crate::oauth::id_claims(answer["id_token"].as_str().unwrap_or(""), &client_id)?;
                claims["email"].as_str().or(claims["preferred_username"].as_str()).filter(|u| u.contains('@')).context("the sign-in didn't say which address signed in")?.to_string()
            }
        };
        if crate::oauth::load(&key).is_none_or(|s| s.refresh.is_empty()) {
            bail!("{} gave no lasting sign-in (refresh token); sign in again", provider.name());
        }
        let t = crate::db::now();
        let (events, zone) = read(provider, &api_of(provider), &key, t - 86_400, t + 6 * 86_400).await?;
        Ok((user, events.len(), zone))
    }
    .await;
    match out {
        Ok((user, n, zone)) => {
            let before = connected();
            save(&Connected { provider, user: user.clone(), key: key.clone(), write, zone })?;
            if let Some(old) = before.filter(|o| o.key != key) {
                let _ = crate::oauth::sign_out(&old.key);
            }
            forget();
            Ok(SignedIn { provider, user, events: n, asked, write })
        }
        Err(e) => {
            let _ = crate::oauth::sign_out(&key);
            Err(e)
        }
    }
}

/// Disconnect: the sign-in and its tokens are forgotten here. (Access stays granted at the service until the person
/// removes it there: Microsoft's and Google's account pages list the app.)
pub fn disconnect() -> Result<()> {
    disconnect_at(&meta())
}

fn disconnect_at(name: &str) -> Result<()> {
    if let Some(c) = account_at(name) {
        crate::oauth::sign_out(&c.key)?;
    }
    crate::host::secret_set(name, "")?;
    forget();
    Ok(())
}

// ---------------- reading ----------------

struct Look {
    key: String,
    /// The mark of the last event added when this look was taken (`added`).
    added: Option<String>,
    from: i64,
    to: i64,
    at: Instant,
    events: Vec<Event>,
}

/// The last look at the calendar: callers ask every minute or so for small windows, so a wider one is read and kept.
static CACHE: Mutex<Option<Look>> = Mutex::new(None);
// Only retain the account key, never event details or an error containing the request URL.
static FAILED: Mutex<Option<String>> = Mutex::new(None);

fn forget() {
    *CACHE.lock().unwrap() = None;
    *FAILED.lock().unwrap() = None;
}

/// The secret-store key marking the last event added: Claude's tools run in a process of their own, and a look kept by
/// another (the server's, for routines and "about to start") is stale once this changes.
fn added_key() -> String {
    format!("{}_added", meta())
}

/// An event was just added: the next look reads the calendar again, in this process and every other.
fn changed() {
    forget();
    if let Ok(mark) = crate::random_hex(8) {
        let _ = crate::host::secret_set(&added_key(), &mark);
    }
}

/// Events overlapping [from, to) on the connected account, in order; cancelled, declined and all-day ones left out.
pub async fn events(c: &Connected, from: i64, to: i64) -> Result<Vec<Event>> {
    let pick = |l: &Look| l.events.iter().filter(|e| e.end > from && e.start < to).cloned().collect::<Vec<_>>();
    // Read before the calendar is, so an event added meanwhile still makes the next look read again.
    let added = crate::host::secret_get(&added_key());
    if let Some(l) = CACHE.lock().unwrap().as_ref()
        && l.key == c.key
        && l.added == added
        && l.from <= from
        && l.to >= to
        && l.at.elapsed() < FRESH
    {
        return Ok(pick(l));
    }
    // Read from two days back to two weeks ahead at least, so the next minute's questions are answered from here.
    let now = crate::db::now();
    let (wf, wt) = (from.min(now - 2 * 86_400), to.max(now + 15 * 86_400));
    let result = read(c.provider, &api_of(c.provider), &c.key, wf, wt).await;
    let now = connected().filter(|n| n.key == c.key);
    let Some(mut now) = now else { bail!("Calendar changed while reading events. Try again.") };
    *FAILED.lock().unwrap() = result.is_err().then(|| c.key.clone());
    let (all, zone) = result?;
    // The calendar's time zone, kept for reading the times of events to add (it can change in Google's settings).
    if !zone.is_empty() && zone != now.zone {
        now.zone = zone;
        let _ = save(&now);
    }
    let look = Look { key: c.key.clone(), added, from: wf, to: wt, at: Instant::now(), events: all };
    let out = pick(&look);
    *CACHE.lock().unwrap() = Some(look);
    Ok(out)
}

fn client() -> Result<reqwest::Client> {
    // No redirects: the token is only ever sent to the service's own address.
    Ok(reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).timeout(Duration::from_secs(30)).build()?)
}

fn rfc3339(t: i64) -> String {
    DateTime::from_timestamp(t, 0).unwrap_or_default().format("%Y-%m-%dT%H:%M:%SZ").to_string()
}

/// A paging link is followed only when it's on the same service, under the same path, as `api`.
fn same_service(next: &str, api: &str) -> bool {
    let (Ok(n), Ok(a)) = (url::Url::parse(next), url::Url::parse(api)) else { return false };
    n.scheme() == a.scheme() && n.host_str() == a.host_str() && n.port_or_known_default() == a.port_or_known_default() && n.username().is_empty() && n.password().is_none() && n.path().starts_with(&format!("{}/", a.path().trim_end_matches('/')))
}

/// Every event in [from, to) from the service at `api`, read with the sign-in kept under `key`; and the calendar's time
/// zone, when the service says (Google does, on every page).
async fn read(provider: Provider, api: &str, key: &str, from: i64, to: i64) -> Result<(Vec<Event>, String)> {
    let http = client()?;
    let (mut out, mut zone) = (vec![], String::new());
    let mut next = Some(match provider {
        Provider::Microsoft => {
            let mut u = url::Url::parse(&format!("{api}/me/calendarView"))?;
            u.query_pairs_mut()
                .append_pair("startDateTime", &rfc3339(from))
                .append_pair("endDateTime", &rfc3339(to))
                .append_pair("$top", "100")
                .append_pair("$select", "subject,start,end,isAllDay,isCancelled,responseStatus,attendees,organizer");
            u
        }
        Provider::Google => google_page(api, from, to, None)?,
    });
    for _ in 0..MAX_PAGES {
        let Some(u) = next.take() else { break };
        let page = get(&http, provider, key, u).await?;
        match provider {
            Provider::Microsoft => {
                out.extend(graph_events(&page));
                if let Some(n) = page["@odata.nextLink"].as_str() {
                    if !same_service(n, api) {
                        bail!("Outlook's next page pointed somewhere else; stopped");
                    }
                    next = Some(url::Url::parse(n)?);
                }
            }
            Provider::Google => {
                out.extend(google_events(&page));
                if let Some(z) = page["timeZone"].as_str().filter(|z| z.parse::<chrono_tz::Tz>().is_ok()) {
                    zone = z.into();
                }
                if let Some(t) = page["nextPageToken"].as_str().filter(|t| !t.is_empty()) {
                    next = Some(google_page(api, from, to, Some(t))?);
                }
            }
        }
    }
    if next.is_some() {
        bail!("Too many calendar events to read the whole period. Try a shorter date range.");
    }
    out.retain(|e| e.end > from && e.start < to);
    out.sort_by_key(|e| e.start);
    Ok((out, zone))
}

fn google_page(api: &str, from: i64, to: i64, token: Option<&str>) -> Result<url::Url> {
    let mut u = url::Url::parse(&format!("{api}/calendars/primary/events"))?;
    {
        let mut q = u.query_pairs_mut();
        q.append_pair("timeMin", &rfc3339(from)).append_pair("timeMax", &rfc3339(to)).append_pair("singleEvents", "true").append_pair("orderBy", "startTime").append_pair("maxResults", "250");
        if let Some(t) = token {
            q.append_pair("pageToken", t);
        }
    }
    Ok(u)
}

/// One page, with the token; a refused token is dropped and the request made once more with a fresh one.
async fn get(http: &reqwest::Client, provider: Provider, key: &str, u: url::Url) -> Result<Value> {
    for again in [false, true] {
        let token = crate::oauth::access_token(key, provider.name()).await?;
        let mut req = http.get(u.clone()).bearer_auth(token).header(reqwest::header::ACCEPT, "application/json");
        if provider == Provider::Microsoft {
            req = req.header("Prefer", "outlook.timezone=\"UTC\"");
        }
        let mut resp = req.send().await.map_err(|e| e.without_url()).with_context(|| format!("couldn't reach {}", provider.name()))?;
        let status = resp.status();
        if status == reqwest::StatusCode::UNAUTHORIZED && !again {
            crate::oauth::forget_access(key);
            continue;
        }
        let mut bytes = vec![];
        while let Some(chunk) = resp.chunk().await.map_err(|e| e.without_url())? {
            bytes.extend_from_slice(&chunk);
            if bytes.len() > MAX_PAGE_BYTES {
                bail!("{} sent too much for one page of a calendar", provider.name());
            }
        }
        if !status.is_success() {
            let v: Value = serde_json::from_slice(&bytes).unwrap_or_default();
            let why = v["error"]["message"].as_str().or(v["error"].as_str()).unwrap_or(status.as_str()).chars().take(200).collect::<String>();
            match status.as_u16() {
                401 | 403 => bail!("{} refused reading the calendar ({why}); sign in again in Settings → Read your calendar", provider.name()),
                _ => bail!("{} couldn't read the calendar ({status}: {why})", provider.name()),
            }
        }
        return serde_json::from_slice(&bytes).context("the calendar's answer wasn't readable");
    }
    unreachable!()
}

/// Organiser first, then the invitees, by name (else address), each once.
fn named(people: impl Iterator<Item = (String, String)>) -> (Vec<String>, Vec<String>) {
    let (mut names, mut emails) = (vec![], vec![]);
    for (name, email) in people {
        let email = email.trim().to_ascii_lowercase();
        let n = Some(name.trim().to_string()).filter(|n| !n.is_empty()).unwrap_or_else(|| email.clone());
        if !n.is_empty() && !names.contains(&n) {
            names.push(n);
        }
        if !email.is_empty() && !emails.contains(&email) {
            emails.push(email);
        }
    }
    (names, emails)
}

fn title(s: Option<&str>) -> String {
    s.map(|t| t.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|t| !t.is_empty()).unwrap_or_else(|| "Meeting".into())
}

/// Microsoft Graph's dateTimeTimeZone: UTC when asked for (`Prefer`), else an IANA zone, else read as UTC.
fn graph_time(v: &Value) -> Option<i64> {
    let t = NaiveDateTime::parse_from_str(v["dateTime"].as_str()?, "%Y-%m-%dT%H:%M:%S%.f").ok()?;
    match v["timeZone"].as_str().unwrap_or("UTC") {
        "UTC" | "" => Some(t.and_utc().timestamp()),
        z => match z.parse::<chrono_tz::Tz>() {
            Ok(tz) => tz.from_local_datetime(&t).earliest().map(|d| d.timestamp()),
            Err(_) => Some(t.and_utc().timestamp()),
        },
    }
}

/// A page of Graph's calendarView.
pub(crate) fn graph_events(page: &Value) -> Vec<Event> {
    let Some(list) = page["value"].as_array() else { return vec![] };
    list.iter()
        .filter(|e| !e["isAllDay"].as_bool().unwrap_or(false) && !e["isCancelled"].as_bool().unwrap_or(false))
        .filter(|e| e["responseStatus"]["response"].as_str() != Some("declined"))
        .filter_map(|e| {
            let start = graph_time(&e["start"])?;
            let end = graph_time(&e["end"]).filter(|&t| t >= start).unwrap_or(start + 3600);
            let addr = |p: &Value| (p["emailAddress"]["name"].as_str().unwrap_or("").to_string(), p["emailAddress"]["address"].as_str().unwrap_or("").to_string());
            let organiser = e["organizer"].is_object().then(|| addr(&e["organizer"]));
            let invited = e["attendees"].as_array().into_iter().flatten().filter(|a| a["type"].as_str() != Some("resource")).map(addr);
            let (attendees, emails) = named(organiser.into_iter().chain(invited));
            Some(Event { title: title(e["subject"].as_str()), start, end, attendees, emails })
        })
        .collect()
}

/// Google's start/end: `dateTime` (RFC 3339) for a timed event, `date` for an all-day one (None: left out).
fn google_time(v: &Value) -> Option<i64> {
    DateTime::parse_from_rfc3339(v["dateTime"].as_str()?).ok().map(|d| d.timestamp())
}

/// A page of Google Calendar's events list (singleEvents: repeats come already expanded).
pub(crate) fn google_events(page: &Value) -> Vec<Event> {
    let Some(list) = page["items"].as_array() else { return vec![] };
    list.iter()
        .filter(|e| e["status"].as_str() != Some("cancelled"))
        .filter(|e| !e["attendees"].as_array().into_iter().flatten().any(|a| a["self"].as_bool() == Some(true) && a["responseStatus"].as_str() == Some("declined")))
        .filter_map(|e| {
            let start = google_time(&e["start"])?;
            let end = google_time(&e["end"]).filter(|&t| t >= start).unwrap_or(start + 3600);
            let person = |p: &Value| (p["displayName"].as_str().unwrap_or("").to_string(), p["email"].as_str().unwrap_or("").to_string());
            let organiser = e["organizer"].is_object().then(|| person(&e["organizer"]));
            let invited = e["attendees"].as_array().into_iter().flatten().filter(|a| a["resource"].as_bool() != Some(true)).map(person);
            let (attendees, emails) = named(organiser.into_iter().chain(invited));
            Some(Event { title: title(e["summary"].as_str()), start, end, attendees, emails })
        })
        .collect()
}

// ---------------- adding ----------------

/// What a Google event says when it's added: what was approved, nothing else. No attendees (so no invitations go out),
/// no repeat, no video call; marked as Mimir's in a private property only this app can read. An all-day event ends the
/// next day (Google's end date is exclusive). Times carry the calendar's zone, so it shows them as the card did.
fn event_body(ev: &crate::caldav::NewEvent, id: &str, zone: &str) -> Value {
    let at = |t: i64| match zone.parse::<chrono_tz::Tz>() {
        Ok(tz) => serde_json::json!({"dateTime": tz.timestamp_opt(t, 0).single().map(|d| d.to_rfc3339()).unwrap_or_else(|| rfc3339(t)), "timeZone": zone}),
        Err(_) => serde_json::json!({"dateTime": rfc3339(t)}),
    };
    let (start, end) = match ev.when {
        crate::caldav::When::Day(d) => (serde_json::json!({"date": d.to_string()}), serde_json::json!({"date": (d + chrono::Duration::days(1)).to_string()})),
        crate::caldav::When::At(from, to) => (at(from), at(to)),
    };
    let mut b = serde_json::json!({"id": id, "summary": ev.title.trim(), "start": start, "end": end, "extendedProperties": {"private": {"mimir": "1"}}});
    if !ev.location.trim().is_empty() {
        b["location"] = ev.location.trim().into();
    }
    if !ev.notes.trim().is_empty() {
        b["description"] = ev.notes.trim().into();
    }
    b
}

/// An event id Google takes: base32hex (a–v, 0–9), 5 to 1024 characters.
pub fn event_id_ok(id: &str) -> bool {
    (5..=1024).contains(&id.len()) && id.chars().all(|c| matches!(c, 'a'..='v' | '0'..='9'))
}

/// Said when Google may or may not have the event: the bot looks before trying again, which would be a new call.
const UNSURE: &str = "Google Calendar didn't answer in time, so the event may or may not have been added. Look with calendar_list before trying again, so it isn't added twice";

/// Add one event to the account's primary calendar, with the id made for this approved call: if a first try did land
/// (an answer lost on the way back), trying again finds it instead of adding it twice. Never repeated blindly: after a
/// timeout, a 429 or a 5xx it first asks Google whether the event is there. Returns the event's link.
/// Once a request has gone out, whatever came of it, every look reads the calendar again (`changed`): after "may or may
/// not have been added" the bot is told to look with calendar_list, which must not answer from a look taken before.
pub async fn insert(c: &Connected, ev: &crate::caldav::NewEvent<'_>, id: &str, zone: &str) -> Result<String> {
    if !event_id_ok(id) {
        bail!("not a Google Calendar event id");
    }
    let (api, name) = (google_api(), c.provider.name());
    let url = url::Url::parse(&format!("{api}/calendars/primary/events?sendUpdates=none"))?;
    let body = event_body(ev, id, zone);
    let wait_for = Duration::from_secs(if cfg!(test) { 2 } else { 20 });
    let http = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).timeout(wait_for).build()?;
    let (mut refreshed, mut again, mut sent) = (false, false, false);
    let out = async {
        loop {
            let token = crate::oauth::access_token(&c.key, name).await?;
            let answer = http.post(url.clone()).bearer_auth(token).header(reqwest::header::ACCEPT, "application/json").json(&body).send().await;
            sent |= !matches!(&answer, Err(e) if e.is_connect());
            let resp = match answer {
                Ok(r) => r,
                // It never got there.
                Err(e) if e.is_connect() => bail!("couldn't reach {name}; nothing was added"),
                // Sent, but no answer: it may have landed.
                Err(_) if !again => {
                    again = true;
                    match look(&http, &api, c, id).await? {
                        Seen::There(link) => return Ok(link),
                        Seen::Missing => continue,
                    }
                }
                Err(_) => bail!(UNSURE),
            };
            let status = resp.status().as_u16();
            let wait = resp.headers().get("retry-after").and_then(|v| v.to_str().ok()?.parse::<u64>().ok()).unwrap_or(1).min(5);
            let v: Value = crate::tools::capped_text(resp, 1_000_000).await.ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
            let why = v["error"]["message"].as_str().unwrap_or("").chars().take(200).collect::<String>();
            let reasons = google_reasons(&v);
            let busy = status == 429 || (status == 403 && reasons.iter().any(|r| r.contains("ratelimit") || r.contains("quota")));
            match status {
                200..=299 => return Ok(link_of(&v)),
                401 if !refreshed => {
                    refreshed = true;
                    crate::oauth::forget_access(&c.key);
                }
                401 => bail!("{name} didn't accept the sign-in any more; sign in again in Settings → Read your calendar. Nothing was added"),
                // The id is taken: by this same call, which got there before.
                409 => match look(&http, &api, c, id).await? {
                    Seen::There(link) => return Ok(link),
                    Seen::Missing => bail!("{name} says this event is there already; nothing new was added"),
                },
                _ if (busy || status >= 500) && !again => {
                    again = true;
                    tokio::time::sleep(Duration::from_secs(wait)).await;
                    if let Seen::There(link) = look(&http, &api, c, id).await? {
                        return Ok(link);
                    }
                }
                _ if busy => bail!("{name} is busy (too many requests); nothing was added. Try again in a minute"),
                403 if reasons.iter().any(|r| r.contains("scope") || r.contains("insufficientpermissions")) => {
                    // Taken back in Google's settings since: stop offering it until the person signs in again.
                    let _ = adding_off();
                    bail!("Google didn't allow adding events with this sign-in (any more). Nothing was added. To turn it on: Settings → Read your calendar → Let bots add events, and leave it ticked on Google's screen")
                }
                403 if reasons.iter().any(|r| r.contains("accessnotconfigured") || r.contains("service_disabled")) => {
                    bail!("the Google Calendar API is turned off in the Google Cloud project of the app you signed in with: turn it on there (APIs & Services → Library → Google Calendar API). Nothing was added")
                }
                s if s >= 500 => match look(&http, &api, c, id).await? {
                    Seen::There(link) => return Ok(link),
                    Seen::Missing => bail!("{name} had a problem ({s}) and the event isn't there; try again later"),
                },
                s => bail!("{name} didn't add the event ({s}{})", if why.is_empty() { String::new() } else { format!(": {why}") }),
            }
        }
    }
    .await;
    if sent {
        changed();
    }
    out
}

/// Google's reasons for a refusal, lower case: `errors[].reason` and `details[].reason`.
fn google_reasons(v: &Value) -> Vec<String> {
    let e = &v["error"];
    e["errors"].as_array().into_iter().flatten().chain(e["details"].as_array().into_iter().flatten()).filter_map(|r| r["reason"].as_str()).map(str::to_lowercase).collect()
}

/// The event's link in Google Calendar, only if it is one (it goes in the reply).
fn link_of(v: &Value) -> String {
    v["htmlLink"].as_str().filter(|l| l.starts_with("https://www.google.com/calendar/") || l.starts_with("https://calendar.google.com/")).unwrap_or("").to_string()
}

enum Seen {
    There(String),
    Missing,
}

/// Whether the event with this id is on the calendar (with its link). One that was added and then deleted is an error:
/// it isn't added again. Can't tell: UNSURE.
async fn look(http: &reqwest::Client, api: &str, c: &Connected, id: &str) -> Result<Seen> {
    let token = crate::oauth::access_token(&c.key, c.provider.name()).await?;
    let Ok(r) = http.get(format!("{api}/calendars/primary/events/{id}")).bearer_auth(token).header(reqwest::header::ACCEPT, "application/json").send().await else { bail!(UNSURE) };
    match r.status().as_u16() {
        404 | 410 => Ok(Seen::Missing),
        200 => {
            let v: Value = serde_json::from_str(&crate::tools::capped_text(r, 1_000_000).await.unwrap_or_default()).unwrap_or_default();
            if v["status"] == "cancelled" {
                bail!("this event was added before and has since been deleted in Google Calendar, so it wasn't added again");
            }
            Ok(Seen::There(link_of(&v)))
        }
        _ => bail!(UNSURE),
    }
}

/// For the UI: the connected account, the app IDs kept for signing in again, and whether the iCal link is there too.
pub fn status(db: &crate::db::Db) -> Value {
    let s = |k: &str| db.setting(k).ok().flatten().unwrap_or_default();
    serde_json::json!({
        "connected": connected().map(|c| serde_json::json!({
            "provider": c.provider, "name": c.provider.name(), "user": c.user,
            "ended": crate::oauth::load(&c.key).is_none_or(|s| s.refresh.is_empty()),
            "failed": FAILED.lock().unwrap().as_ref() == Some(&c.key),
            "write": c.write,
            "adds": matches!(crate::calendar::writer(db), Some(crate::calendar::Writer::Google(_)))
        })),
        // Where bots add events (one place decides: calendar::writer), so the person can see it.
        "adds_to": crate::calendar::writer(db).map(|w| w.label()),
        "microsoft_client_id": Some(s("calendar_ms_client_id")).filter(|v| !v.is_empty()).unwrap_or_else(|| s("outlook_client_id")),
        "microsoft_tenant": Some(s("calendar_ms_tenant")).filter(|v| !v.is_empty()).unwrap_or_else(|| s("outlook_tenant")),
        "google_client_id": s("calendar_google_client_id"),
        "ical": crate::host::secret_get(crate::calendar::SECRET).is_some(),
    })
}

/// Keep the app's IDs (not the secret: that's in the secret store with the sign-in) for next time.
pub fn remember(db: &crate::db::Db, provider: Provider, client_id: &str, tenant: &str) -> Result<()> {
    match provider {
        Provider::Microsoft => {
            db.set_setting("calendar_ms_client_id", client_id.trim())?;
            db.set_setting("calendar_ms_tenant", tenant.trim())
        }
        Provider::Google => db.set_setting("calendar_google_client_id", client_id.trim()),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use serde_json::json;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    pub(crate) fn secrets() {
        let p = std::env::temp_dir().join(format!("mimir-calcloud-{}-{}.db", std::process::id(), crate::random_hex(4).unwrap()));
        crate::host::install_secrets(std::sync::Arc::new(crate::host::DbSecrets(crate::db::Db::open(&p).unwrap())));
    }

    fn at(s: &str) -> i64 {
        DateTime::parse_from_rfc3339(s).unwrap().timestamp()
    }

    /// A service answering each request in turn with (status, body), made knowing its own address; hands back each
    /// request as received (first line, headers and body). Status 0: no answer at all (the connection just hangs).
    pub(crate) async fn service(make: impl FnOnce(&str) -> Vec<(u16, String)>) -> (String, tokio::sync::mpsc::UnboundedReceiver<String>) {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://127.0.0.1:{}", l.local_addr().unwrap().port());
        let answers = make(&base);
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        tokio::spawn(async move {
            for (status, body) in answers {
                let (mut s, _) = l.accept().await.unwrap();
                let _ = tx.send(request(&mut s).await);
                if status == 0 {
                    tokio::time::sleep(Duration::from_secs(10)).await;
                    continue;
                }
                let msg = format!("HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len());
                s.write_all(msg.as_bytes()).await.unwrap();
            }
        });
        (base, rx)
    }

    /// One request, whole: until the headers and as much body as they announce are in.
    async fn request(s: &mut tokio::net::TcpStream) -> String {
        let (mut got, mut b) = (vec![], vec![0u8; 16384]);
        loop {
            let n = s.read(&mut b).await.unwrap_or(0);
            got.extend_from_slice(&b[..n]);
            let text = String::from_utf8_lossy(&got).to_string();
            let Some(end) = text.find("\r\n\r\n") else {
                if n == 0 {
                    break;
                }
                continue;
            };
            let len = text[..end].lines().find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap_or(0))).unwrap_or(0);
            if n == 0 || got.len() >= end + 4 + len {
                break;
            }
        }
        String::from_utf8_lossy(&got).into_owned()
    }

    /// A service answering every request by what it is (a GET or a POST, say), for as long as the test runs.
    pub(crate) async fn service_by(answer: impl Fn(&str) -> (u16, String) + Send + 'static) -> (String, tokio::sync::mpsc::UnboundedReceiver<String>) {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://127.0.0.1:{}", l.local_addr().unwrap().port());
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        tokio::spawn(async move {
            while let Ok((mut s, _)) = l.accept().await {
                let req = request(&mut s).await;
                let (status, body) = answer(&req);
                let _ = tx.send(req);
                let msg = format!("HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len());
                let _ = s.write_all(msg.as_bytes()).await;
            }
        });
        (base, rx)
    }

    pub(crate) fn signed_in_as(key: &str, token: &str) {
        let saved = crate::oauth::Saved { token_url: "http://127.0.0.1:9/token".into(), client_id: "c".into(), refresh: "r".into(), ..Default::default() };
        crate::host::secret_set(key, &serde_json::to_string(&saved).unwrap()).unwrap();
        crate::host::secret_set(&format!("{key}:access"), &json!({"token": token, "expires_at": crate::db::now() + 3600}).to_string()).unwrap();
    }

    #[test]
    fn reads_graph_calendar_view() {
        let page = json!({"value": [
            {"subject": "Weekly  sync", "start": {"dateTime": "2026-10-07T09:00:00.0000000", "timeZone": "UTC"}, "end": {"dateTime": "2026-10-07T09:30:00.0000000", "timeZone": "UTC"},
             "organizer": {"emailAddress": {"name": "Sam Lee", "address": "Sam@Acme.com"}},
             "attendees": [{"type": "required", "emailAddress": {"name": "Sam Lee", "address": "sam@acme.com"}}, {"type": "required", "emailAddress": {"name": "", "address": "ana@client.io"}}, {"type": "resource", "emailAddress": {"name": "Room 4", "address": "room4@acme.com"}}]},
            {"subject": "Amsterdam time", "start": {"dateTime": "2026-10-07T11:00:00", "timeZone": "Europe/Amsterdam"}, "end": {"dateTime": "2026-10-07T12:00:00", "timeZone": "Europe/Amsterdam"}},
            {"subject": "Holiday", "isAllDay": true, "start": {"dateTime": "2026-10-07T00:00:00", "timeZone": "UTC"}, "end": {"dateTime": "2026-10-08T00:00:00", "timeZone": "UTC"}},
            {"subject": "Cancelled", "isCancelled": true, "start": {"dateTime": "2026-10-07T13:00:00", "timeZone": "UTC"}, "end": {"dateTime": "2026-10-07T14:00:00", "timeZone": "UTC"}},
            {"subject": "Declined", "responseStatus": {"response": "declined"}, "start": {"dateTime": "2026-10-07T15:00:00", "timeZone": "UTC"}, "end": {"dateTime": "2026-10-07T16:00:00", "timeZone": "UTC"}},
            {"subject": null, "start": {"dateTime": "nonsense"}}
        ]});
        let ev = graph_events(&page);
        assert_eq!(ev.len(), 2, "{ev:?}");
        assert_eq!((ev[0].title.as_str(), ev[0].start, ev[0].end), ("Weekly sync", at("2026-10-07T09:00:00Z"), at("2026-10-07T09:30:00Z")));
        assert_eq!(ev[0].attendees, vec!["Sam Lee", "ana@client.io"], "rooms aren't people; the organiser once");
        assert_eq!(ev[0].emails, vec!["sam@acme.com", "ana@client.io"]);
        assert_eq!(ev[1].start, at("2026-10-07T09:00:00Z"), "11:00 Amsterdam (summer time)");
        assert!(crate::calendar::trigger("calendar:60:outside").unwrap().unwrap().matches(&ev[0]), "routines time off it like off iCal");
    }

    #[test]
    fn reads_google_events() {
        let page = json!({"items": [
            {"summary": "Pitch", "status": "confirmed", "start": {"dateTime": "2026-10-07T15:00:00+02:00"}, "end": {"dateTime": "2026-10-07T16:00:00+02:00"},
             "organizer": {"email": "me@acme.com", "self": true},
             "attendees": [{"email": "me@acme.com", "self": true, "responseStatus": "accepted"}, {"email": "ana@client.io", "displayName": "Ana"}, {"email": "c_room@resource.calendar.google.com", "resource": true}]},
            {"summary": "Birthday", "start": {"date": "2026-10-07"}, "end": {"date": "2026-10-08"}},
            {"summary": "Gone", "status": "cancelled", "start": {"dateTime": "2026-10-07T09:00:00Z"}, "end": {"dateTime": "2026-10-07T10:00:00Z"}},
            {"summary": "Said no", "attendees": [{"email": "me@acme.com", "self": true, "responseStatus": "declined"}], "start": {"dateTime": "2026-10-07T09:00:00Z"}, "end": {"dateTime": "2026-10-07T10:00:00Z"}}
        ]});
        let ev = google_events(&page);
        assert_eq!(ev.len(), 1, "{ev:?}");
        assert_eq!((ev[0].title.as_str(), ev[0].start, ev[0].end - ev[0].start), ("Pitch", at("2026-10-07T13:00:00Z"), 3600));
        assert_eq!(ev[0].attendees, vec!["me@acme.com", "Ana"]);
        assert_eq!(ev[0].emails, vec!["me@acme.com", "ana@client.io"]);
    }

    #[test]
    fn paging_links_stay_on_the_service() {
        let api = "https://graph.microsoft.com/v1.0";
        assert!(same_service("https://graph.microsoft.com/v1.0/me/calendarView?$skiptoken=x", api));
        for bad in [
            "https://evil.example/v1.0/me/calendarView",
            "http://graph.microsoft.com/v1.0/me/calendarView",
            "https://graph.microsoft.com.evil.example/v1.0/x",
            "https://graph.microsoft.com:8443/v1.0/x",
            "https://user@graph.microsoft.com/v1.0/x",
            "https://graph.microsoft.com/beta/me",
            "https://graph.microsoft.com/v1.0",
            "/v1.0/me/calendarView",
            "javascript:alert(1)",
        ] {
            assert!(!same_service(bad, api), "{bad}");
        }
        assert_eq!(Provider::Microsoft.api(), GRAPH);
        assert_eq!(Provider::Google.api(), GOOGLE_API);
        assert!(GRAPH.starts_with("https://") && GOOGLE_API.starts_with("https://") && MS_LOGIN.starts_with("https://") && GOOGLE_TOKEN.starts_with("https://"));
    }

    #[test]
    fn asks_only_to_read_unless_adding_is_ticked() {
        assert!(MS_SCOPES.contains("Calendars.Read") && !MS_SCOPES.contains("ReadWrite") && !MS_SCOPES.contains("Mail") && !MS_SCOPES.contains("IMAP"));
        assert!(GOOGLE_SCOPES.contains("calendar.readonly") && !GOOGLE_SCOPES.contains("calendar ") && !GOOGLE_SCOPES.ends_with("/calendar") && !GOOGLE_SCOPES.contains("gmail"));
        assert!(!GOOGLE_SCOPES.contains("events"), "reading never asks to write");
        assert_eq!(GOOGLE_WRITE, "https://www.googleapis.com/auth/calendar.events.owned", "only events on calendars you own, not calendar settings or sharing");
    }

    /// Test-only: this thread's account record and Google address, so tests running at once don't share one.
    pub(crate) fn own_record(api: Option<&str>) {
        let name = format!("test_calendar_cloud_{}", crate::random_hex(4).unwrap());
        TEST_META.with(|m| *m.borrow_mut() = Some(name));
        TEST_API.with(|a| *a.borrow_mut() = api.map(String::from));
    }

    pub(crate) fn google_account(key: &str, user: &str, write: bool, zone: &str) {
        save(&Connected { provider: Provider::Google, user: user.into(), key: key.into(), write, zone: zone.into() }).unwrap();
    }

    fn id_token(client: &str, email: &str) -> String {
        use base64::Engine;
        let b = |v: Value| base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(v.to_string());
        format!("{}.{}.x", b(json!({"alg": "none"})), b(json!({"iss": "https://accounts.google.com", "aud": client, "email": email, "email_verified": true, "exp": crate::db::now() + 600})))
    }

    /// Adding counts only when Google's answer says it was granted (the person can untick it on Google's screen);
    /// reading carries on either way. Asked or not, the box decides what's asked for.
    #[tokio::test]
    async fn adding_counts_only_if_google_granted_it() {
        let _one = crate::oauth::SERIAL.lock().await;
        secrets();
        let page = json!({"timeZone": "Europe/Amsterdam", "items": []}).to_string();
        let (base, _seen) = service(|_| vec![(200, page.clone()), (200, page.clone()), (200, page.clone())]).await;
        own_record(Some(&format!("{base}/calendar/v3")));
        let client = "123-abc.apps.googleusercontent.com";
        let read = "https://www.googleapis.com/auth/calendar.readonly";
        for (asked, scope, write) in [(true, format!("openid email {read}"), false), (true, format!("openid {read} {GOOGLE_WRITE} email"), true), (false, format!("openid email {read} {GOOGLE_WRITE}"), false)] {
            let u = url::Url::parse(&sign_in(Provider::Google, client, "", "GOCSPX-x", false, asked).await.unwrap()).unwrap();
            let q: std::collections::HashMap<String, String> = u.query_pairs().into_owned().collect();
            assert_eq!(q["scope"].contains(GOOGLE_WRITE), asked, "{}", q["scope"]);
            assert!(q["scope"].contains(read), "reading is always asked for, so unticking adding leaves it working");
            let key = PENDING.lock().unwrap().as_ref().unwrap().1.clone();
            crate::oauth::cancel();
            signed_in_as(&key, "tok");
            let got = signed_in(&json!({"id_token": id_token(client, "me@gmail.com"), "scope": scope})).await.unwrap();
            assert_eq!((got.asked, got.write, got.user.as_str()), (asked, write, "me@gmail.com"));
            let c = connected().unwrap();
            assert_eq!((c.write, c.zone.as_str()), (write, "Europe/Amsterdam"), "the calendar's own zone is kept from the first look");
            assert_eq!(can_add(&c), write);
        }
        // Turned off in Settings: reading stays, adding stops, until a new sign-in.
        adding_off().unwrap();
        assert!(connected().is_some_and(|c| !c.write));
        // Reading unticked: no connection at all, said plainly.
        sign_in(Provider::Google, client, "", "GOCSPX-x", false, true).await.unwrap();
        let key = PENDING.lock().unwrap().as_ref().unwrap().1.clone();
        crate::oauth::cancel();
        signed_in_as(&key, "tok");
        let e = signed_in(&json!({"id_token": id_token(client, "me@gmail.com"), "scope": format!("openid email {GOOGLE_WRITE}")})).await.err().unwrap();
        assert!(e.to_string().contains("leave “See your calendars” ticked"), "{e}");
        disconnect().unwrap();
        assert!(sign_in(Provider::Microsoft, "3f2c-11", "", "", false, true).await.is_err(), "adding is Google's only");
    }

    fn new_event<'a>(when: crate::caldav::When) -> crate::caldav::NewEvent<'a> {
        crate::caldav::NewEvent { title: "Dentist", when, location: "Main St 4", notes: "Bring the card" }
    }

    #[test]
    fn the_event_is_only_what_was_approved() {
        let b = event_body(&new_event(crate::caldav::When::At(at("2026-10-13T13:00:00Z"), at("2026-10-13T14:00:00Z"))), "mimirabc12", "Europe/Amsterdam");
        assert_eq!(b["start"], json!({"dateTime": "2026-10-13T15:00:00+02:00", "timeZone": "Europe/Amsterdam"}));
        assert_eq!(b["end"]["dateTime"], "2026-10-13T16:00:00+02:00");
        assert_eq!(b["extendedProperties"]["private"]["mimir"], "1", "marked as Mimir's");
        for no in ["attendees", "recurrence", "conferenceData", "reminders", "visibility"] {
            assert!(b.get(no).is_none(), "{no}");
        }
        assert_eq!((b["summary"].as_str(), b["location"].as_str(), b["description"].as_str()), (Some("Dentist"), Some("Main St 4"), Some("Bring the card")));
        let day = event_body(&new_event(crate::caldav::When::Day(chrono::NaiveDate::from_ymd_opt(2026, 12, 31).unwrap())), "mimirabc12", "");
        assert_eq!((day["start"]["date"].as_str(), day["end"]["date"].as_str()), (Some("2026-12-31"), Some("2027-01-01")), "the end day is exclusive");
        let utc = event_body(&new_event(crate::caldav::When::At(at("2026-10-13T13:00:00Z"), at("2026-10-13T14:00:00Z"))), "mimirabc12", "");
        assert_eq!(utc["start"], json!({"dateTime": "2026-10-13T13:00:00Z"}), "no zone known: the moment itself");
        assert!(event_id_ok("mimir0123456789abcdefuv") && !event_id_ok("mimirw") && !event_id_ok("abc") && !event_id_ok("mimir-1") && !event_id_ok("MIMIR123"));
    }

    /// The POST: to the fixed address's primary calendar, telling nobody (sendUpdates=none), with the call's own id. A
    /// refused token is refreshed once; an answer lost on the way (here a 503) is looked up by id before trying again,
    /// and a 409 (the id is there: this call landed before) counts as added, with its link.
    #[tokio::test]
    async fn inserting_never_adds_twice() {
        let _one = crate::oauth::SERIAL.lock().await;
        secrets();
        let (token_base, _) = service(|_| vec![(200, r#"{"access_token":"tok2","expires_in":3600}"#.into())]).await;
        let saved = crate::oauth::Saved { token_url: format!("{token_base}/token"), client_id: "c".into(), client_secret: Some("s".into()), refresh: "r".into(), ..Default::default() };
        crate::host::secret_set("oauth:calendar:w1", &serde_json::to_string(&saved).unwrap()).unwrap();
        crate::host::secret_set("oauth:calendar:w1:access", &json!({"token": "stale", "expires_at": crate::db::now() + 3600}).to_string()).unwrap();
        let link = "https://www.google.com/calendar/event?eid=abc";
        let ok = json!({"id": "mimir0a", "htmlLink": link}).to_string();
        let (base, mut seen) = service(|_| vec![
            (401, r#"{"error":{"message":"expired"}}"#.into()),
            (503, r#"{"error":{"message":"backend"}}"#.into()),
            (404, r#"{"error":{"message":"Not Found"}}"#.into()),
            (200, ok.clone()),
            (409, r#"{"error":{"message":"The requested identifier already exists."}}"#.into()),
            (200, json!({"id": "mimir0a", "status": "confirmed", "htmlLink": link}).to_string()),
            (200, json!({"id": "mimir0a", "htmlLink": "https://evil.example/x"}).to_string()),
            (503, "{}".into()),
            (404, "{}".into()),
            (502, "{}".into()),
            (200, json!({"id": "mimir0a", "status": "confirmed", "htmlLink": link}).to_string()),
        ])
        .await;
        own_record(Some(&format!("{base}/calendar/v3")));
        google_account("oauth:calendar:w1", "me@gmail.com", true, "Europe/Amsterdam");
        let c = connected().unwrap();
        let ev = new_event(crate::caldav::When::At(at("2026-10-13T13:00:00Z"), at("2026-10-13T14:00:00Z")));
        assert_eq!(insert(&c, &ev, "mimir0a", &c.zone).await.unwrap(), link);
        let first = seen.recv().await.unwrap();
        assert!(first.starts_with("POST /calendar/v3/calendars/primary/events?sendUpdates=none "), "{first}");
        assert!(first.to_ascii_lowercase().contains("bearer stale") && first.contains(r#""id":"mimir0a""#) && !first.contains("attendees"), "{first}");
        let again = seen.recv().await.unwrap();
        assert!(again.starts_with("POST ") && again.to_ascii_lowercase().contains("bearer tok2"), "refreshed once after the 401: {again}");
        assert!(seen.recv().await.unwrap().starts_with("GET /calendar/v3/calendars/primary/events/mimir0a "), "after the 503 it looks first");
        let last = seen.recv().await.unwrap();
        assert!(last.starts_with("POST ") && last.contains(r#""id":"mimir0a""#), "then tries once more, with the same id");
        // The same call sent again: Google has the id, so it's the one already there.
        assert_eq!(insert(&c, &ev, "mimir0a", &c.zone).await.unwrap(), link);
        // A link that isn't Google's isn't passed on.
        assert_eq!(insert(&c, &ev, "mimir0a", &c.zone).await.unwrap(), "");
        // A 5xx twice: the second try may still have landed, so it looks again before saying it isn't there.
        assert_eq!(insert(&c, &ev, "mimir0a", &c.zone).await.unwrap(), link);
        crate::oauth::sign_out("oauth:calendar:w1").unwrap();
    }

    /// Refusals say what to do, and none leaves anything half-done: a scope taken back in Google's settings turns
    /// adding off here; the API turned off gets a plain hint; a timeout that Google can't confirm says it may be there.
    #[tokio::test]
    async fn refusals_say_what_to_do() {
        let _one = crate::oauth::SERIAL.lock().await;
        secrets();
        signed_in_as("oauth:calendar:w2", "tok");
        let scope = json!({"error": {"code": 403, "message": "Request had insufficient authentication scopes.", "errors": [{"reason": "insufficientPermissions"}], "details": [{"reason": "ACCESS_TOKEN_SCOPE_INSUFFICIENT"}]}}).to_string();
        let api_off = json!({"error": {"code": 403, "message": "Google Calendar API has not been used in project 1 before or it is disabled.", "errors": [{"reason": "accessNotConfigured"}]}}).to_string();
        let busy = json!({"error": {"code": 429, "message": "Rate Limit Exceeded"}}).to_string();
        let (base, _seen) = service(|_| vec![(403, scope), (403, api_off), (429, busy.clone()), (404, "{}".into()), (429, busy), (0, String::new()), (0, String::new())]).await;
        own_record(Some(&format!("{base}/calendar/v3")));
        google_account("oauth:calendar:w2", "me@gmail.com", true, "");
        let c = connected().unwrap();
        let ev = new_event(crate::caldav::When::At(at("2026-10-13T13:00:00Z"), at("2026-10-13T14:00:00Z")));
        let e = insert(&c, &ev, "mimir0b", "").await.unwrap_err().to_string();
        assert!(e.contains("didn't allow adding events") && e.contains("Let bots add events"), "{e}");
        assert!(!connected().unwrap().write && !can_add(&connected().unwrap()), "no longer offered");
        let e = insert(&c, &ev, "mimir0b", "").await.unwrap_err().to_string();
        assert!(e.contains("Google Calendar API is turned off"), "{e}");
        let e = insert(&c, &ev, "mimir0b", "").await.unwrap_err().to_string();
        assert!(e.contains("busy") && e.contains("nothing was added"), "429, looked up (not there), 429 again: {e}");
        let t = std::time::Instant::now();
        let e = insert(&c, &ev, "mimir0b", "").await.unwrap_err().to_string();
        assert!(e.contains("may or may not have been added") && e.contains("calendar_list"), "{e}");
        assert!(t.elapsed() < Duration::from_secs(12), "{:?}", t.elapsed());
        assert!(!e.contains("tok") && !e.contains("127.0.0.1"), "no token or address in an error: {e}");
        assert!(insert(&c, &ev, "Not-An-Id", "").await.is_err());
        crate::oauth::sign_out("oauth:calendar:w2").unwrap();
    }

    /// "May or may not have been added" tells the bot to look with calendar_list. That look reads the calendar again: the
    /// one calendar_create's overlap check took just before the add can't show an event that did land, and trusting it
    /// would have the bot ask for (and add) it twice. Both ways there: no answer to the POST, and a 503; then no answer
    /// to the look-up either.
    #[tokio::test]
    async fn after_an_unsure_add_the_next_look_reads_again() {
        use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
        let _one = crate::oauth::SERIAL.lock().await;
        secrets();
        signed_in_as("oauth:calendar:w4", "tok");
        let t = crate::db::now();
        let (landed, busy) = (std::sync::Arc::new(AtomicUsize::new(0)), std::sync::Arc::new(AtomicBool::new(false)));
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://127.0.0.1:{}", l.local_addr().unwrap().port());
        let (landed2, busy2) = (landed.clone(), busy.clone());
        tokio::spawn(async move {
            while let Ok((mut s, _)) = l.accept().await {
                let (landed, busy) = (landed2.clone(), busy2.clone());
                tokio::spawn(async move {
                    let req = request(&mut s).await;
                    let item = |s: &str| json!({"summary": s, "start": {"dateTime": rfc3339(t + 3600)}, "end": {"dateTime": rfc3339(t + 7200)}});
                    let body = if req.starts_with("POST ") {
                        landed.fetch_add(1, SeqCst);
                        if !busy.load(SeqCst) {
                            return tokio::time::sleep(Duration::from_secs(10)).await;
                        }
                        (503, "{}".to_string())
                    } else if req.contains("/events/") {
                        return tokio::time::sleep(Duration::from_secs(10)).await;
                    } else {
                        let mut items = vec![item("Before")];
                        items.extend((0..landed.load(SeqCst)).map(|_| item("Dentist")));
                        (200, json!({"items": items}).to_string())
                    };
                    let msg = format!("HTTP/1.1 {} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}", body.0, body.1.len(), body.1);
                    let _ = s.write_all(msg.as_bytes()).await;
                });
            }
        });
        own_record(Some(&format!("{base}/calendar/v3")));
        google_account("oauth:calendar:w4", "me@gmail.com", true, "");
        let c = connected().unwrap();
        let ev = new_event(crate::caldav::When::At(t + 3600, t + 7200));
        for (round, five) in [(1, false), (2, true)] {
            busy.store(five, SeqCst);
            assert_eq!(events(&c, t, t + 86400).await.unwrap().len(), round, "the look the overlap check takes");
            let e = insert(&c, &ev, &format!("mimir0c{round}"), "").await.unwrap_err().to_string();
            assert!(e.contains("may or may not have been added"), "{e}");
            assert_eq!(events(&c, t, t + 86400).await.unwrap().len(), round + 1, "calendar_list reads again, and sees what landed (503: {five})");
        }
        crate::oauth::sign_out("oauth:calendar:w4").unwrap();
    }

    /// An event added in another process (Claude's tools run in one): this one's look is read again, not kept for ten
    /// minutes.
    #[tokio::test]
    async fn an_event_added_elsewhere_is_seen_at_once() {
        let _one = crate::oauth::SERIAL.lock().await;
        secrets();
        signed_in_as("oauth:calendar:w3", "tok");
        let t = crate::db::now();
        let item = |s: &str| json!({"summary": s, "start": {"dateTime": rfc3339(t + 3600)}, "end": {"dateTime": rfc3339(t + 7200)}});
        let (base, mut seen) = service(|_| vec![(200, json!({"items": [item("Before")]}).to_string()), (200, json!({"items": [item("Before"), item("Added")]}).to_string())]).await;
        own_record(Some(&format!("{base}/calendar/v3")));
        google_account("oauth:calendar:w3", "me@gmail.com", true, "");
        let c = connected().unwrap();
        assert_eq!(events(&c, t, t + 86400).await.unwrap().len(), 1);
        assert_eq!(events(&c, t, t + 86400).await.unwrap().len(), 1, "kept");
        seen.recv().await.unwrap();
        // What `changed` leaves for the other processes.
        crate::host::secret_set(&added_key(), "another-process").unwrap();
        assert_eq!(events(&c, t, t + 86400).await.unwrap().len(), 2, "read again");
        assert!(seen.recv().await.is_some());
        crate::oauth::sign_out("oauth:calendar:w3").unwrap();
    }

    /// Graph: the token goes with every page, the next page is followed on the same service, and one pointing
    /// elsewhere stops the read instead of sending the token there.
    #[tokio::test]
    async fn graph_pages_with_the_token() {
        let _one = crate::oauth::SERIAL.lock().await;
        secrets();
        signed_in_as("oauth:calendar:t1", "tok1");
        let ev = |s: &str, t: &str| json!({"subject": s, "start": {"dateTime": t, "timeZone": "UTC"}, "end": {"dateTime": t, "timeZone": "UTC"}});
        let (base, mut seen) = service(|base| {
            vec![
                (200, json!({"value": [ev("First", "2026-10-07T09:00:00")], "@odata.nextLink": format!("{base}/v1.0/me/calendarView?$skiptoken=2")}).to_string()),
                (200, json!({"value": [ev("Second", "2026-10-07T10:00:00")], "@odata.nextLink": "https://evil.example/v1.0/me/calendarView"}).to_string()),
            ]
        })
        .await;
        let err = read(Provider::Microsoft, &format!("{base}/v1.0"), "oauth:calendar:t1", at("2026-10-05T00:00:00Z"), at("2026-10-12T00:00:00Z")).await.unwrap_err();
        assert!(format!("{err:#}").contains("pointed somewhere else"), "{err:#}");
        let first = seen.recv().await.unwrap();
        assert!(first.starts_with("GET /v1.0/me/calendarView?startDateTime=2026-10-05T00%3A00%3A00Z&endDateTime=2026-10-12T00%3A00%3A00Z"), "{first}");
        assert!(first.to_ascii_lowercase().contains("authorization: bearer tok1") && first.contains("outlook.timezone=\"UTC\""), "{first}");
        assert!(seen.recv().await.unwrap().starts_with("GET /v1.0/me/calendarView?$skiptoken=2"));
        crate::oauth::sign_out("oauth:calendar:t1").unwrap();
    }

    /// Google: pages by token on the fixed address; a refused token is refreshed once and the page asked again.
    #[tokio::test]
    async fn google_pages_and_retries_a_refused_token() {
        let _one = crate::oauth::SERIAL.lock().await;
        secrets();
        // The refresh: a token endpoint that gives tok2.
        let (token_base, _) = service(|_| vec![(200, r#"{"access_token":"tok2","expires_in":3600}"#.into())]).await;
        let saved = crate::oauth::Saved { token_url: format!("{token_base}/token"), client_id: "c".into(), client_secret: Some("s".into()), refresh: "r".into(), ..Default::default() };
        crate::host::secret_set("oauth:calendar:g1", &serde_json::to_string(&saved).unwrap()).unwrap();
        crate::host::secret_set("oauth:calendar:g1:access", &json!({"token": "stale", "expires_at": crate::db::now() + 3600}).to_string()).unwrap();
        let item = |s: &str, t: &str| json!({"summary": s, "start": {"dateTime": t}, "end": {"dateTime": t}});
        let (base, mut seen) = service(|_| vec![
            (401, r#"{"error":{"message":"expired"}}"#.into()),
            (200, json!({"items": [item("One", "2026-10-07T09:00:00Z")], "nextPageToken": "p&2"}).to_string()),
            (200, json!({"items": [item("Two", "2026-10-08T09:00:00Z")]}).to_string()),
        ])
        .await;
        let api = format!("{base}/calendar/v3");
        let got = read(Provider::Google, &api, "oauth:calendar:g1", at("2026-10-05T00:00:00Z"), at("2026-10-12T00:00:00Z")).await.unwrap().0;
        assert_eq!(got.iter().map(|e| e.title.as_str()).collect::<Vec<_>>(), vec!["One", "Two"]);
        let r1 = seen.recv().await.unwrap();
        assert!(r1.starts_with("GET /calendar/v3/calendars/primary/events?timeMin=2026-10-05T00%3A00%3A00Z") && r1.contains("singleEvents=true"), "{r1}");
        assert!(r1.to_ascii_lowercase().contains("bearer stale"));
        assert!(seen.recv().await.unwrap().to_ascii_lowercase().contains("bearer tok2"), "refreshed after the 401");
        assert!(seen.recv().await.unwrap().contains("pageToken=p%262"), "the page token is sent encoded");
        crate::oauth::sign_out("oauth:calendar:g1").unwrap();
    }

    /// Disconnecting forgets the sign-in and its tokens; nothing is left to read with.
    #[tokio::test]
    async fn disconnect_forgets_everything() {
        let _one = crate::oauth::SERIAL.lock().await;
        secrets();
        // Isolate this account from concurrent tests of calendar availability.
        const RECORD: &str = "test_calendar_cloud_disconnect";
        disconnect_at(RECORD).unwrap(); // idempotent when already disconnected
        signed_in_as("oauth:calendar:d1", "tok");
        crate::host::secret_set(RECORD, &serde_json::to_string(&Connected { provider: Provider::Google, user: "me@x.com".into(), key: "oauth:calendar:d1".into(), write: true, zone: String::new() }).unwrap()).unwrap();
        assert_eq!(account_at(RECORD).unwrap().user, "me@x.com");
        disconnect_at(RECORD).unwrap();
        assert!(account_at(RECORD).is_none() && crate::oauth::load("oauth:calendar:d1").is_none() && crate::host::secret_get("oauth:calendar:d1:access").is_none());
    }

    /// Bad app details are refused before anything is opened; Google needs its secret.
    #[tokio::test]
    async fn sign_in_checks_the_app() {
        let _one = crate::oauth::SERIAL.lock().await;
        secrets();
        assert!(sign_in(Provider::Microsoft, "not an id!", "", "", false, false).await.is_err());
        assert!(sign_in(Provider::Microsoft, "3f2c-11", "evil/../x", "", false, false).await.is_err());
        assert!(sign_in(Provider::Google, "123-abc.apps.googleusercontent.com", "", "", false, false).await.is_err(), "no secret");
        assert!(sign_in(Provider::Google, "123-abc.example.com", "", "GOCSPX-x", false, false).await.is_err());
        let u = url::Url::parse(&sign_in(Provider::Google, "123-abc.apps.googleusercontent.com", "", "GOCSPX-x", false, false).await.unwrap()).unwrap();
        assert_eq!(u.host_str(), Some("accounts.google.com"));
        let q: std::collections::HashMap<String, String> = u.query_pairs().into_owned().collect();
        assert_eq!(q["scope"], GOOGLE_SCOPES);
        assert_eq!(q["access_type"], "offline");
        assert!(!u.as_str().contains("GOCSPX"), "the secret never goes on the address");
        assert!(signing_in());
        let u = url::Url::parse(&sign_in(Provider::Microsoft, "3f2c-11", "", "", false, false).await.unwrap()).unwrap();
        assert_eq!((u.host_str(), u.path()), (Some("login.microsoftonline.com"), "/common/oauth2/v2.0/authorize"));
        assert_eq!(u.query_pairs().find(|(k, _)| k == "scope").unwrap().1, MS_SCOPES);
        crate::oauth::cancel();
        assert!(!signing_in(), "a cancelled browser return cannot complete");
    }
}
