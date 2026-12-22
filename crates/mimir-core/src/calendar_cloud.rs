//! Reading your calendar through the calendar service's own sign-in, in place of (or next to) the iCal link:
//! Outlook / Microsoft 365 over Microsoft Graph (`/me/calendarView`), and Google Calendar (`calendars/primary/events`).
//! Read-only: the only scopes asked for are Calendars.Read and calendar.readonly (plus who signed in), each in its own
//! sign-in that the person starts in Settings; a mail sign-in is never widened to cover the calendar.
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
}

/// The connected account, if any.
pub fn connected() -> Option<Connected> {
    account_at(META)
}

fn account_at(name: &str) -> Option<Connected> {
    serde_json::from_str(&crate::host::secret_get(name)?).ok()
}

// ---------------- signing in ----------------

/// The sign-in in progress: (service, where its tokens go, the app's client id to check the ID token).
static PENDING: Mutex<Option<(Provider, String, String)>> = Mutex::new(None);

fn plain(s: &str, extra: &str) -> bool {
    !s.is_empty() && s.len() < 200 && s.chars().all(|c| c.is_ascii_alphanumeric() || extra.contains(c))
}

/// Begin signing in to read the calendar, with the person's own app. Microsoft: the client ID and, for a work app that
/// only takes its own organisation, the tenant. Google: the client ID and secret of a "Desktop app" client (Google
/// wants the secret, though it isn't one in a desktop app); no secret given reuses the one kept for that client.
/// `listen`: this computer's browser comes back to Mimir (desktop); else the address is pasted (a server).
pub async fn sign_in(provider: Provider, client_id: &str, tenant: &str, client_secret: &str, listen: bool) -> Result<String> {
    let client_id = client_id.trim();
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
            let extra = [("scope", GOOGLE_SCOPES), ("access_type", "offline"), ("prompt", "consent select_account"), ("include_granted_scopes", "false")];
            crate::oauth::begin(&key, provider.name(), GOOGLE_AUTHORIZE, saved, redirect, &extra, Some((GOOGLE_ISSUER.into(), false)))?
        }
    };
    *PENDING.lock().unwrap() = Some((provider, key, client_id.into()));
    Ok(url)
}

/// The sign-in in progress is the calendar's (not Outlook mail's or a tool server's).
pub fn signing_in() -> bool {
    PENDING.lock().unwrap().as_ref().is_some_and(|(_, k, _)| crate::oauth::pending_key().as_deref() == Some(k))
}

/// After the service's sign-in (the token endpoint's answer): who signed in, a first look at this week, and the account
/// is saved, replacing the one before. Returns (service, address, events this week).
pub async fn signed_in(answer: &Value) -> Result<(Provider, String, usize)> {
    let (provider, key, client_id) = PENDING.lock().unwrap().take().context("no calendar sign-in in progress")?;
    let out = async {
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
        let n = read(provider, provider.api(), &key, t - 86_400, t + 6 * 86_400).await?.len();
        Ok((user, n))
    }
    .await;
    match out {
        Ok((user, n)) => {
            let before = connected();
            crate::host::secret_set(META, &serde_json::to_string(&Connected { provider, user: user.clone(), key: key.clone() })?)?;
            if let Some(old) = before.filter(|o| o.key != key) {
                let _ = crate::oauth::sign_out(&old.key);
            }
            forget();
            Ok((provider, user, n))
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
    disconnect_at(META)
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

/// Events overlapping [from, to) on the connected account, in order; cancelled, declined and all-day ones left out.
pub async fn events(c: &Connected, from: i64, to: i64) -> Result<Vec<Event>> {
    let pick = |l: &Look| l.events.iter().filter(|e| e.end > from && e.start < to).cloned().collect::<Vec<_>>();
    if let Some(l) = CACHE.lock().unwrap().as_ref()
        && l.key == c.key
        && l.from <= from
        && l.to >= to
        && l.at.elapsed() < FRESH
    {
        return Ok(pick(l));
    }
    // Read from two days back to two weeks ahead at least, so the next minute's questions are answered from here.
    let now = crate::db::now();
    let (wf, wt) = (from.min(now - 2 * 86_400), to.max(now + 15 * 86_400));
    let result = read(c.provider, c.provider.api(), &c.key, wf, wt).await;
    if connected().as_ref() != Some(c) {
        bail!("Calendar changed while reading events. Try again.");
    }
    *FAILED.lock().unwrap() = result.is_err().then(|| c.key.clone());
    let all = result?;
    let look = Look { key: c.key.clone(), from: wf, to: wt, at: Instant::now(), events: all };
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

/// Every event in [from, to) from the service at `api`, read with the sign-in kept under `key`.
async fn read(provider: Provider, api: &str, key: &str, from: i64, to: i64) -> Result<Vec<Event>> {
    let http = client()?;
    let mut out = vec![];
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
    Ok(out)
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
                401 | 403 => bail!("{} refused reading the calendar ({why}); sign in again in Settings → Calendar", provider.name()),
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

/// For the UI: the connected account, the app IDs kept for signing in again, and whether the iCal link is there too.
pub fn status(db: &crate::db::Db) -> Value {
    let s = |k: &str| db.setting(k).ok().flatten().unwrap_or_default();
    serde_json::json!({
        "connected": connected().map(|c| serde_json::json!({
            "provider": c.provider, "name": c.provider.name(), "user": c.user,
            "ended": crate::oauth::load(&c.key).is_none_or(|s| s.refresh.is_empty()),
            "failed": FAILED.lock().unwrap().as_ref() == Some(&c.key)
        })),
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
mod tests {
    use super::*;
    use serde_json::json;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    fn secrets() {
        let p = std::env::temp_dir().join(format!("mimir-calcloud-{}-{}.db", std::process::id(), crate::random_hex(4).unwrap()));
        crate::host::install_secrets(std::sync::Arc::new(crate::host::DbSecrets(crate::db::Db::open(&p).unwrap())));
    }

    fn at(s: &str) -> i64 {
        DateTime::parse_from_rfc3339(s).unwrap().timestamp()
    }

    /// A service answering each request in turn with (status, body), made knowing its own address; hands back each
    /// request as received (first line and headers).
    async fn service(make: impl FnOnce(&str) -> Vec<(u16, String)>) -> (String, tokio::sync::mpsc::UnboundedReceiver<String>) {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://127.0.0.1:{}", l.local_addr().unwrap().port());
        let answers = make(&base);
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        tokio::spawn(async move {
            for (status, body) in answers {
                let (mut s, _) = l.accept().await.unwrap();
                let mut b = vec![0u8; 16384];
                let n = s.read(&mut b).await.unwrap_or(0);
                let _ = tx.send(String::from_utf8_lossy(&b[..n]).into_owned());
                let msg = format!("HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len());
                s.write_all(msg.as_bytes()).await.unwrap();
            }
        });
        (base, rx)
    }

    fn signed_in_as(key: &str, token: &str) {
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
    fn asks_only_to_read() {
        assert!(MS_SCOPES.contains("Calendars.Read") && !MS_SCOPES.contains("ReadWrite") && !MS_SCOPES.contains("Mail") && !MS_SCOPES.contains("IMAP"));
        assert!(GOOGLE_SCOPES.contains("calendar.readonly") && !GOOGLE_SCOPES.contains("calendar ") && !GOOGLE_SCOPES.ends_with("/calendar") && !GOOGLE_SCOPES.contains("gmail"));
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
        let got = read(Provider::Google, &api, "oauth:calendar:g1", at("2026-10-05T00:00:00Z"), at("2026-10-12T00:00:00Z")).await.unwrap();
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
        crate::host::secret_set(RECORD, &serde_json::to_string(&Connected { provider: Provider::Google, user: "me@x.com".into(), key: "oauth:calendar:d1".into() }).unwrap()).unwrap();
        assert_eq!(account_at(RECORD).unwrap().user, "me@x.com");
        disconnect_at(RECORD).unwrap();
        assert!(account_at(RECORD).is_none() && crate::oauth::load("oauth:calendar:d1").is_none() && crate::host::secret_get("oauth:calendar:d1:access").is_none());
    }

    /// Bad app details are refused before anything is opened; Google needs its secret.
    #[tokio::test]
    async fn sign_in_checks_the_app() {
        let _one = crate::oauth::SERIAL.lock().await;
        secrets();
        assert!(sign_in(Provider::Microsoft, "not an id!", "", "", false).await.is_err());
        assert!(sign_in(Provider::Microsoft, "3f2c-11", "evil/../x", "", false).await.is_err());
        assert!(sign_in(Provider::Google, "123-abc.apps.googleusercontent.com", "", "", false).await.is_err(), "no secret");
        assert!(sign_in(Provider::Google, "123-abc.example.com", "", "GOCSPX-x", false).await.is_err());
        let u = url::Url::parse(&sign_in(Provider::Google, "123-abc.apps.googleusercontent.com", "", "GOCSPX-x", false).await.unwrap()).unwrap();
        assert_eq!(u.host_str(), Some("accounts.google.com"));
        let q: std::collections::HashMap<String, String> = u.query_pairs().into_owned().collect();
        assert_eq!(q["scope"], GOOGLE_SCOPES);
        assert_eq!(q["access_type"], "offline");
        assert!(!u.as_str().contains("GOCSPX"), "the secret never goes on the address");
        assert!(signing_in());
        let u = url::Url::parse(&sign_in(Provider::Microsoft, "3f2c-11", "", "", false).await.unwrap()).unwrap();
        assert_eq!((u.host_str(), u.path()), (Some("login.microsoftonline.com"), "/common/oauth2/v2.0/authorize"));
        assert_eq!(u.query_pairs().find(|(k, _)| k == "scope").unwrap().1, MS_SCOPES);
        crate::oauth::cancel();
        assert!(!signing_in(), "a cancelled browser return cannot complete");
    }
}
