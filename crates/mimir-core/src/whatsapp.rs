//! WhatsApp through Meta's Cloud API. Replies go out through the Graph API; messages come in on a webhook Meta calls
//! (`POST /whatsapp` on `mimir server`, signed with the Meta app's secret), so it needs the server at an https address.
//! The bot is a WhatsApp Business number of its own. Direct chats only. Up to three short choices are buttons; more, or
//! longer ones, are numbered as on Signal. WhatsApp lets a business write only within 24 hours of the person's last
//! message; after that it wants an approved template, which Mimir doesn't send.
// ponytail: no streaming drafts (WhatsApp can't edit a sent message); typing shows instead
// ponytail: no templates, so a routine's result more than 24 hours after you last wrote isn't delivered

use crate::db::{Approval, Db};
use crate::runtime::{CATCH_UP_SECS, Chan, Core, File, MAX_FILE, Row, Sender, Slot, card_text};
use crate::signal::{Picks, choose, numbered};
use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

/// WhatsApp's own cap on a text message.
const MAX_TEXT: usize = 4096;
/// How long after the person's last message a business may still write to them.
const WINDOW_SECS: i64 = 86_400;

#[derive(Clone)]
pub(crate) struct WhatsApp {
    http: reqwest::Client,
    /// The Graph API, with its version.
    api: String,
    /// The bot's phone number id (Meta's, not the number itself).
    id: String,
    token: String,
    /// The Meta app's secret, which signs the webhook's calls.
    secret: String,
    picks: Picks,
    /// Chat → when they last wrote and that message's id (the typing indicator goes on it).
    heard: Arc<Mutex<HashMap<String, (i64, String)>>>,
    /// Message ids already taken: Meta delivers a message again when the webhook was slow to answer.
    seen: Arc<Mutex<VecDeque<String>>>,
    /// The bot's database and id while it runs (not for `mimir doctor`'s check): when each chat last wrote is kept
    /// there, so the 24-hour window holds after a restart too.
    store: Option<(Db, i64)>,
    /// Its number, marked as served here while the bot runs (see NUMBERS).
    _number: Option<Arc<Number>>,
    /// Recent messages that are a run's result, newest last: (message id, run). A `failed` status for one shows in
    /// its run as not sent.
    // ponytail: in memory, so a failure Meta reports after a restart is only logged
    results: Arc<Mutex<VecDeque<(String, i64)>>>,
}

/// Set by `mimir server`, which takes the webhook. Anywhere else nothing reaches the bot.
static SERVED: AtomicBool = AtomicBool::new(false);
/// A listening bot's app secret, and where its part of a webhook call goes.
type Listener = (String, mpsc::UnboundedSender<Value>);
/// The bots listening, by phone number id.
static HOOKS: LazyLock<Mutex<HashMap<String, Listener>>> = LazyLock::new(Default::default);
/// A number's app secret, how many bots here run it, and when it started or last listened.
type Served = (String, usize, i64);
/// The numbers of the bots running here, listening or not yet (starting, or reconnecting after a hiccup): their app
/// secret, how many run it and since when. A call for one of these whose listener isn't up is answered "later", so Meta
/// sends it again instead of it being lost; one for a number no bot here has is acknowledged and dropped (Meta would
/// otherwise keep trying it for days). One that hasn't listened for CATCH_UP_SECS (its token ran out) has its calls
/// dropped too, as a message that old isn't answered any more.
static NUMBERS: LazyLock<Mutex<HashMap<String, Served>>> = LazyLock::new(Default::default);
/// The changes of webhook calls already handed to a bot (a hash of each): when a call is answered "later" for one
/// number, Meta sends all of it again, and another number's part mustn't be taken twice.
static TAKEN: LazyLock<Mutex<VecDeque<u64>>> = LazyLock::new(Default::default);

/// How a webhook call is answered.
#[derive(Debug, PartialEq)]
pub enum Hooked {
    /// Taken (or not for a bot here): 200.
    Taken,
    /// Not signed with the app's secret: 401.
    Unsigned,
    /// For a bot here that isn't listening yet: 503, so Meta tries again.
    Later,
}

/// `mimir server` takes WhatsApp's webhook at /whatsapp.
pub fn serve_webhook() {
    SERVED.store(true, Ordering::Relaxed);
}

/// Meta's check when the webhook is set up: the challenge back, if the verify token is a listening bot's phone number id.
// ponytail: the phone number id as the verify token. The handshake guards nothing; every call after it is signed.
pub fn verify(mode: &str, token: &str, challenge: &str) -> Option<String> {
    (mode == "subscribe" && HOOKS.lock().unwrap().contains_key(token)).then(|| challenge.to_string())
}

/// A call to the webhook (`sig`: X-Hub-Signature-256). Each change for a listening bot's number goes to it if the call
/// is signed with that bot's app secret (once: one taken from an earlier try of the same call isn't again).
pub fn webhook(sig: Option<&str>, body: &[u8]) -> Hooked {
    let Ok(v) = serde_json::from_slice::<Value>(body) else { return Hooked::Unsigned };
    let sig = sig.unwrap_or("").trim().trim_start_matches("sha256=").to_ascii_lowercase();
    let (hooks, numbers, mut taken) = (HOOKS.lock().unwrap(), NUMBERS.lock().unwrap(), TAKEN.lock().unwrap());
    let (mut unsigned, mut later) = (false, false);
    for value in v["entry"].as_array().into_iter().flatten().flat_map(|e| e["changes"].as_array().into_iter().flatten()).map(|c| &c["value"]) {
        let Some(id) = value["metadata"]["phone_number_id"].as_str() else { continue };
        let (secret, to) = match (hooks.get(id), numbers.get(id)) {
            (Some((secret, to)), _) => (secret, Some(to)),
            (None, Some((secret, _, since))) if crate::db::now() - since <= CATCH_UP_SECS => (secret, None),
            (None, _) => continue,
        };
        if !crate::events::same(&sig, &crate::events::hex(&crate::events::hmac(secret.as_bytes(), body))) {
            unsigned = true;
            continue;
        }
        let key = {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            (id, value.to_string()).hash(&mut h);
            h.finish()
        };
        if taken.contains(&key) {
            continue;
        }
        // Its listener gone between the lookup and now counts as not up yet.
        if to.is_some_and(|to| to.send(value.clone()).is_ok()) {
            taken.push_back(key);
            if taken.len() > 1000 {
                taken.pop_front();
            }
        } else {
            later = true;
        }
    }
    if unsigned {
        Hooked::Unsigned
    } else if later {
        Hooked::Later
    } else {
        Hooked::Taken
    }
}

/// A message to the bot, from the webhook's `value`.
#[derive(Debug, PartialEq, Default)]
pub(crate) struct Incoming {
    /// Their WhatsApp id (their number, without +): also the chat.
    from: String,
    name: String,
    id: String,
    text: String,
    /// The bot's message they replied to.
    quoted: Option<String>,
    /// Forwarded: someone else's words.
    forwarded: bool,
    /// A button they tapped: its data.
    tapped: Option<String>,
    /// (name, mime, media id, recorded in WhatsApp as a voice note)
    file: Option<(String, String, String, bool)>,
    sent: Option<i64>,
}

/// The direct messages in a webhook `value`: text, a button tapped, or a file. Not statuses, reactions or groups'.
pub(crate) fn messages_of(value: &Value) -> Vec<Incoming> {
    let name_of = |from: &str| value["contacts"].as_array().into_iter().flatten().find(|c| c["wa_id"] == from).and_then(|c| c["profile"]["name"].as_str()).unwrap_or("").to_string();
    let mut out = vec![];
    for m in value["messages"].as_array().into_iter().flatten() {
        let (Some(from), Some(id)) = (m["from"].as_str(), m["id"].as_str()) else { continue };
        if m["group_id"].is_string() {
            continue;
        }
        let kind = m["type"].as_str().unwrap_or("");
        let mut i = Incoming { from: from.into(), name: name_of(from), id: id.into(), ..Default::default() };
        match kind {
            "text" => i.text = m["text"]["body"].as_str().unwrap_or("").trim().into(),
            "interactive" => {
                let r = &m["interactive"];
                i.tapped = r["button_reply"]["id"].as_str().or(r["list_reply"]["id"].as_str()).map(String::from);
            }
            "image" | "audio" | "document" | "video" | "sticker" => {
                let f = &m[kind];
                let Some(media) = f["id"].as_str() else { continue };
                let mime = f["mime_type"].as_str().unwrap_or("").split(';').next().unwrap_or("").trim().to_string();
                let ext = mime.rsplit('/').next().filter(|e| !e.is_empty() && e.chars().all(char::is_alphanumeric)).unwrap_or("bin");
                let name = f["filename"].as_str().filter(|n| !n.is_empty()).map(String::from).unwrap_or_else(|| format!("{media}.{ext}"));
                i.file = Some((name, mime, media.into(), f["voice"] == true));
                i.text = f["caption"].as_str().unwrap_or("").trim().into();
            }
            _ => continue,
        }
        if i.text.is_empty() && i.tapped.is_none() && i.file.is_none() {
            continue;
        }
        let c = &m["context"];
        i.quoted = c["id"].as_str().map(String::from);
        i.forwarded = c["forwarded"] == true || c["frequently_forwarded"] == true;
        i.sent = m["timestamp"].as_str().and_then(|t| t.parse().ok());
        out.push(i);
    }
    out
}

/// Who added a reaction in a direct chat (an empty emoji takes one away). Only a sign they were there (db/unread.rs),
/// never a message to the bot.
pub(crate) fn reactions_of(value: &Value) -> Vec<String> {
    let added = |m: &Value| m["type"] == "reaction" && m["group_id"].is_null() && m["reaction"]["emoji"].as_str().is_some_and(|e| !e.is_empty());
    value["messages"].as_array().into_iter().flatten().filter(|m| added(m)).filter_map(|m| m["from"].as_str().map(String::from)).collect()
}

/// Up to three choices of at most 20 characters, on a message of at most 1024: WhatsApp's reply buttons.
fn buttons(text: &str, rows: &[Row]) -> Option<Value> {
    let all: Vec<&(String, String)> = rows.iter().flatten().collect();
    let fits = (1..=3).contains(&all.len()) && text.chars().count() <= 1024 && all.iter().all(|(l, d)| l.chars().count() <= 20 && !d.starts_with("https://"));
    fits.then(|| {
        let b: Vec<Value> = all.iter().map(|(l, d)| json!({"type": "reply", "reply": {"id": d, "title": l}})).collect();
        json!({"type": "interactive", "interactive": {"type": "button", "body": {"text": text}, "action": {"buttons": b}}})
    })
}

impl WhatsApp {
    /// (phone number id, access token, app secret). The Graph API is MIMIR_WHATSAPP_API's, else Meta's.
    pub(crate) fn new(id: &str, token: &str, secret: &str) -> Result<Self> {
        let (id, token, secret) = (id.trim(), token.trim(), secret.trim());
        if id.is_empty() || !id.chars().all(|c| c.is_ascii_digit()) {
            bail!("WhatsApp needs the bot's phone number id (digits, from the app's WhatsApp → API Setup page), not the number");
        }
        if token.is_empty() || secret.is_empty() {
            bail!("WhatsApp needs an access token and the Meta app's secret");
        }
        let api = std::env::var("MIMIR_WHATSAPP_API").unwrap_or_else(|_| "https://graph.facebook.com/v23.0".into());
        Ok(WhatsApp {
            http: reqwest::Client::builder().timeout(Duration::from_secs(60)).build()?,
            api: api.trim_end_matches('/').into(),
            id: id.into(),
            token: token.into(),
            secret: secret.into(),
            picks: Default::default(),
            heard: Default::default(),
            seen: Default::default(),
            store: None,
            _number: None,
            results: Default::default(),
        })
    }

    /// The bot runs, with this database: when each chat last wrote is kept, and its number counts as served here (a
    /// webhook call for it is asked again while it connects) until the bot stops.
    pub(crate) fn serving(mut self, db: Db, bot: i64) -> Self {
        self._number = Some(Number::new(&self.id, &self.secret));
        self.store = Some((db, bot));
        self
    }

    /// When this chat last wrote: since this run, or as kept before a restart.
    fn heard_at(&self, chat: &str) -> Option<i64> {
        if let Some((at, _)) = self.heard.lock().unwrap().get(chat) {
            return Some(*at);
        }
        let (db, bot) = self.store.as_ref()?;
        db.setting(&format!("whatsapp_heard:{bot}:{chat}")).ok().flatten()?.parse().ok()
    }

    /// They wrote (`at`, message `id`): the window opens again from then.
    fn heard_now(&self, chat: &str, at: i64, id: &str) {
        let at = at.max(self.heard_at(chat).unwrap_or(0));
        self.heard.lock().unwrap().insert(chat.to_string(), (at, id.to_string()));
        if let Some((db, bot)) = &self.store
            && let Err(e) = db.set_setting(&format!("whatsapp_heard:{bot}:{chat}"), &at.to_string())
        {
            eprintln!("whatsapp: {e:#}");
        }
    }

    /// Meta's word that a message didn't arrive (past the 24 hours, the number blocked it): said in its run, if it was
    /// one's result, which until then showed it as sent.
    fn failed(&self, s: &Value) {
        let e = &s["errors"][0];
        let why = match e["code"].as_i64() {
            Some(131047) => "WhatsApp lets the bot write only within 24 hours of your last message".to_string(),
            _ => e["title"].as_str().or(e["message"].as_str()).unwrap_or("WhatsApp didn't deliver it").to_string(),
        };
        eprintln!("whatsapp: a message to {} wasn't delivered: {why}", s["recipient_id"]);
        let run = s["id"].as_str().and_then(|id| self.results.lock().unwrap().iter().find(|(m, _)| m == id).map(|(_, run)| *run));
        if let (Some(run), Some((db, _))) = (run, &self.store)
            && let Err(e) = db.run_redelivered(run, &format!("{} to whatsapp: {why}", crate::db::NOT_SENT))
        {
            eprintln!("whatsapp: run #{run}: {e:#}");
        }
    }

    /// Meta's word that the person read a message (where their read receipts are on): if it was a routine's result,
    /// it's read (db/unread.rs). Only in the chat it went to.
    fn read(&self, s: &Value) {
        let run = s["id"].as_str().and_then(|id| self.results.lock().unwrap().iter().find(|(m, _)| m == id).map(|(_, run)| *run));
        if let (Some(run), Some((db, _)), Some(to)) = (run, &self.store, s["recipient_id"].as_str())
            && let Err(e) = db.chat_lookup("whatsapp", to).and_then(|chat| chat.map_or(Ok(false), |chat| db.run_read(chat, run, crate::db::now())))
        {
            eprintln!("whatsapp: run #{run}: {e:#}");
        }
    }

    /// A Graph API call; Meta's own words when it fails.
    async fn call(&self, req: reqwest::RequestBuilder) -> Result<Value> {
        let resp = req.bearer_auth(&self.token).send().await.map_err(|e| e.without_url())?;
        let status = resp.status();
        let v: Value = resp.json().await.unwrap_or_default();
        if !status.is_success() {
            bail!("whatsapp: {status} {}", v["error"]["message"].as_str().unwrap_or(""));
        }
        Ok(v)
    }

    /// Sends a message (`body`: its type and content) to a chat; its id. `run`: the run whose result it is.
    async fn post(&self, to: &str, mut body: Value, run: Option<i64>) -> Result<String> {
        // Past the window Meta takes the message and drops it later: say so now, so it shows as not sent.
        if self.heard_at(to).is_some_and(|at| crate::db::now() - at > WINDOW_SECS) {
            bail!("WhatsApp lets the bot write only within 24 hours of your last message: send it anything to get this");
        }
        body["messaging_product"] = json!("whatsapp");
        body["to"] = json!(to);
        let v = self.call(self.http.post(format!("{}/{}/messages", self.api, self.id)).json(&body)).await?;
        let msg = v["messages"][0]["id"].as_str().unwrap_or_default().to_string();
        self.picks.sent(to, &msg);
        if let Some(run) = run.filter(|_| !msg.is_empty()) {
            let mut results = self.results.lock().unwrap();
            results.push_back((msg.clone(), run));
            if results.len() > 500 {
                results.pop_front();
            }
        }
        Ok(msg)
    }

    /// Text, in parts under WhatsApp's cap; the last part's id. `reply`: the message it answers.
    async fn send(&self, to: &str, text: &str, reply: Option<&str>) -> Result<String> {
        self.send_parts(to, text, reply, &mut 0, None).await
    }

    /// The same, from part `sent` on (those before it went in an earlier try), counting each part that goes.
    async fn send_parts(&self, to: &str, text: &str, reply: Option<&str>, sent: &mut usize, run: Option<i64>) -> Result<String> {
        let chars: Vec<char> = text.chars().collect();
        let mut msg = String::new();
        for part in chars.chunks(MAX_TEXT).skip(*sent) {
            let mut body = json!({"type": "text", "text": {"body": part.iter().collect::<String>()}});
            if let Some(r) = reply {
                body["context"] = json!({"message_id": r});
            }
            msg = self.post(to, body, run).await?;
            *sent += 1;
        }
        Ok(msg)
    }

    /// Buttons when they fit, else a numbered list.
    async fn send_rows(&self, to: &str, text: String, rows: &[Row], card: bool) -> Result<String> {
        self.send_rows_from(to, text, rows, card, &mut 0, None).await
    }

    async fn send_rows_from(&self, to: &str, mut text: String, rows: &[Row], card: bool, sent: &mut usize, run: Option<i64>) -> Result<String> {
        if let Some(body) = buttons(&text, rows) {
            return self.post(to, body, run).await;
        }
        let data = numbered(&mut text, rows, card);
        let msg = self.send_parts(to, &text, None, sent, run).await?;
        self.picks.offer(to, msg.clone(), card, data);
        Ok(msg)
    }

    pub(crate) async fn upload(&self, chat: &str, name: &str, bytes: Vec<u8>) -> Result<()> {
        let mime = match name.rsplit('.').next().unwrap_or("").to_lowercase().as_str() {
            "png" => "image/png",
            "jpg" | "jpeg" => "image/jpeg",
            "pdf" => "application/pdf",
            "txt" => "text/plain",
            _ => "application/octet-stream",
        };
        let part = reqwest::multipart::Part::bytes(bytes).file_name(name.to_string()).mime_str(mime)?;
        let form = reqwest::multipart::Form::new().text("messaging_product", "whatsapp").text("type", mime).part("file", part);
        let v = self.call(self.http.post(format!("{}/{}/media", self.api, self.id)).multipart(form)).await?;
        let media = v["id"].as_str().context("WhatsApp gave no media id")?;
        let body = if mime.starts_with("image/") { json!({"type": "image", "image": {"id": media}}) } else { json!({"type": "document", "document": {"id": media, "filename": name}}) };
        self.post(chat, body, None).await.map(drop)
    }

    /// Final reply as plain text (WhatsApp's own markup isn't Markdown), with any buttons. A routine's result is
    /// matched to its run (its outbox entry says the same), so a `failed` status Meta sends later shows there.
    pub(crate) async fn finish(&self, chat: &str, _draft: Option<&str>, text: &str, rows: &[Row], sent: &mut usize) -> Result<()> {
        let run = self.store.as_ref().and_then(|(db, bot)| db.outbox_run(*bot, "whatsapp", chat, text).ok().flatten());
        self.send_rows_from(chat, crate::fmt::plain(text), rows, false, sent, run).await.map(drop)
    }

    pub(crate) async fn draft_post(&self, _chat: &str, _text: &str) -> Option<String> {
        None
    }

    /// Only a card is ever "edited" (there are no drafts): its outcome comes as a reply to it, and its numbers stop working.
    pub(crate) async fn draft_edit(&self, chat: &str, msg: &str, text: &str) {
        self.picks.drop(chat, msg);
        if let Err(e) = self.send(chat, text, Some(msg).filter(|m| !m.is_empty())).await {
            eprintln!("whatsapp: {e:#}");
        }
    }

    /// WhatsApp shows typing on the message being answered, for up to 25 seconds or until the reply.
    pub(crate) fn typing(&self, chat: &str) -> JoinHandle<()> {
        let (s, msg) = (self.clone(), self.heard.lock().unwrap().get(chat).map(|(_, m)| m.clone()));
        tokio::spawn(async move {
            let Some(msg) = msg else { return };
            let body = json!({"messaging_product": "whatsapp", "status": "read", "message_id": msg, "typing_indicator": {"type": "text"}});
            loop {
                let _ = s.http.post(format!("{}/{}/messages", s.api, s.id)).bearer_auth(&s.token).json(&body).send().await;
                tokio::time::sleep(Duration::from_secs(20)).await;
            }
        })
    }

    /// A long reply's notice, with its buttons (two short ones always fit). It can't be edited: no id is kept.
    pub(crate) async fn notice(&self, chat: &str, text: &str, rows: &[Row]) -> Result<Option<String>> {
        self.send_rows(chat, text.to_string(), rows, false).await.map(|_| None)
    }

    pub(crate) async fn card(&self, chat: &str, a: &Approval) -> Result<Option<String>> {
        self.send_rows(chat, card_text(a), &crate::runtime::card_buttons(a), true).await.map(Some)
    }

    /// The token reaches the bot's number: the number.
    pub(crate) async fn check(&self) -> Result<String> {
        let v = self.call(self.http.get(format!("{}/{}?fields=display_phone_number", self.api, self.id))).await.context("can't reach the bot's number on WhatsApp")?;
        Ok(v["display_phone_number"].as_str().unwrap_or(&self.id).to_string())
    }

    pub(crate) async fn listen(&self, me: &Chan, core: Arc<Core>, slot: Slot) -> Result<()> {
        if !SERVED.load(Ordering::Relaxed) {
            bail!("WhatsApp needs Mimir running as a server (mimir server) at an https address Meta can reach");
        }
        let handle = self.check().await?;
        let (tx, mut rx) = mpsc::unbounded_channel();
        let _hooked = Hook::new(&self.id, &self.secret, tx);
        slot.connected(handle);
        while let Some(v) = rx.recv().await {
            for s in v["statuses"].as_array().into_iter().flatten() {
                match s["status"].as_str() {
                    Some("failed") => self.failed(s),
                    Some("read") => self.read(s),
                    _ => {}
                }
            }
            for from in reactions_of(&v) {
                if let Err(e) = core.reacted(me, &from, &from) {
                    eprintln!("whatsapp reaction: {e:#}");
                }
            }
            for m in messages_of(&v) {
                if let Err(e) = self.on_message(me, &core, m).await {
                    eprintln!("whatsapp message: {e:#}");
                }
            }
        }
        bail!("the webhook stopped")
    }

    /// A message not taken before, and not one Meta kept from more than a day ago.
    fn fresh(&self, m: &Incoming) -> bool {
        let mut seen = self.seen.lock().unwrap();
        if seen.contains(&m.id) || m.sent.is_some_and(|t| crate::db::now() - t > CATCH_UP_SECS) {
            return false;
        }
        seen.push_back(m.id.clone());
        if seen.len() > 500 {
            seen.pop_front();
        }
        true
    }

    async fn on_message(&self, me: &Chan, core: &Arc<Core>, m: Incoming) -> Result<()> {
        if !self.fresh(&m) {
            return Ok(());
        }
        self.heard_now(&m.from, m.sent.unwrap_or_else(crate::db::now), &m.id);
        let (chat, from) = (m.from.as_str(), Sender { id: &m.from, dm: true });
        if let Some(data) = &m.tapped {
            return choose(me, core, chat, from, data).await;
        }
        if m.file.is_none()
            && let Some(data) = self.picks.picked(chat, &m.text, m.quoted.as_deref())
        {
            return choose(me, core, chat, from, &data).await;
        }
        if m.file.is_none()
            && let Some(card) = m.quoted.as_deref()
            && let Some(data) = core.card_pick(me, chat, card, &m.text)?
        {
            return choose(me, core, chat, from, &data).await;
        }
        // A reply to a card waiting for an answer, not a number: no, and why.
        if m.file.is_none()
            && let Some(card) = m.quoted.as_deref()
            && core.deny_by_reply(me, chat, from, card, &m.text)?
        {
            return Ok(());
        }
        if let Some((name, mime, media, voice)) = m.file {
            if m.forwarded {
                core.taint(me, chat, from)?;
            }
            // A forwarded voice note is someone else's words, like an audio file.
            let files = [File { name, mime, size: 0, url: media, voice: voice && !m.forwarded }];
            return core.incoming_files(me, chat, from, &m.text, &files, m.sent, |f| self.download(f.url.clone())).await;
        }
        let title = format!("WhatsApp {}", m.name);
        if m.forwarded {
            let said = crate::with_document("(I forwarded you a message.)", "a forwarded message", &m.text);
            return core.incoming_outside(me, chat, from, title.trim_end(), &said, m.sent).await;
        }
        core.incoming(me, chat, from, title.trim_end(), &m.text, m.sent).await
    }

    /// A file someone sent: Meta gives a short-lived address for it, fetched with the token. At most MAX_FILE: one
    /// Meta says is bigger isn't fetched, and one that turns out bigger than it said is cut off there.
    async fn download(&self, media: String) -> Result<Vec<u8>> {
        if media.is_empty() || !media.chars().all(|c| c.is_ascii_digit()) {
            bail!("that isn't a WhatsApp file");
        }
        let v = self.call(self.http.get(format!("{}/{media}", self.api))).await?;
        if v["file_size"].as_u64().or_else(|| v["file_size"].as_str()?.parse().ok()).is_some_and(|n| n > MAX_FILE) {
            bail!("it's over 20 MB");
        }
        let url = v["url"].as_str().context("WhatsApp gave no address for the file")?;
        // The address is signed (anyone holding it can fetch the file for a while): kept out of errors, as everywhere.
        let mut resp = self.http.get(url).bearer_auth(&self.token).send().await.and_then(|r| r.error_for_status()).map_err(|e| e.without_url())?;
        let mut bytes = vec![];
        while let Some(c) = resp.chunk().await.map_err(|e| e.without_url())? {
            bytes.extend_from_slice(&c);
            if bytes.len() as u64 > MAX_FILE {
                bail!("it's over 20 MB");
            }
        }
        Ok(bytes)
    }
}

/// A bot's place in HOOKS while it listens; gone when it stops (unless a newer listener for its number took it).
struct Hook(String, mpsc::UnboundedSender<Value>);

impl Hook {
    fn new(id: &str, secret: &str, tx: mpsc::UnboundedSender<Value>) -> Self {
        HOOKS.lock().unwrap().insert(id.into(), (secret.into(), tx.clone()));
        Hook(id.into(), tx)
    }
}

/// A running bot's number in NUMBERS; gone when the last bot with it stops.
pub(crate) struct Number(String);

impl Number {
    fn new(id: &str, secret: &str) -> Arc<Self> {
        let mut numbers = NUMBERS.lock().unwrap();
        let n = numbers.entry(id.into()).or_insert_with(|| (secret.into(), 0, 0));
        n.0 = secret.into();
        n.1 += 1;
        n.2 = crate::db::now();
        Arc::new(Number(id.into()))
    }
}

impl Drop for Number {
    fn drop(&mut self) {
        let mut numbers = NUMBERS.lock().unwrap();
        if let Some(n) = numbers.get_mut(&self.0) {
            n.1 -= 1;
            if n.1 == 0 {
                numbers.remove(&self.0);
            }
        }
    }
}

impl Drop for Hook {
    fn drop(&mut self) {
        let mut hooks = HOOKS.lock().unwrap();
        if hooks.get(&self.0).is_some_and(|(_, tx)| tx.same_channel(&self.1)) {
            hooks.remove(&self.0);
            if let Some(n) = NUMBERS.lock().unwrap().get_mut(&self.0) {
                n.2 = crate::db::now();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// #381: Meta's file address is signed (anyone holding it can fetch the file for a while): a failed download
    /// doesn't carry it into the logs.
    #[tokio::test]
    async fn a_signed_file_address_stays_out_of_errors() {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        tokio::spawn(async move {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            while let Ok((mut s, _)) = l.accept().await {
                let mut buf = vec![0u8; 4096];
                let n = s.read(&mut buf).await.unwrap_or(0);
                let body = format!(r#"{{"url": "http://{addr}/file?sig=SIGNED-SECRET"}}"#);
                let reply = if String::from_utf8_lossy(&buf[..n]).starts_with("GET /555 ") {
                    format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len())
                } else {
                    "HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_string()
                };
                let _ = s.write_all(reply.as_bytes()).await;
            }
        });
        let mut w = WhatsApp::new("100", "tok", "sec").unwrap();
        w.api = format!("http://{addr}");
        let e = format!("{:#}", w.download("555".into()).await.unwrap_err());
        assert!(!e.contains("SIGNED-SECRET"), "{e}");
    }

    fn value(messages: Value) -> Value {
        json!({"metadata": {"phone_number_id": "100"}, "contacts": [{"wa_id": "3161", "profile": {"name": "Ana"}}], "messages": messages})
    }

    #[test]
    fn messages_taps_files_and_forwards() {
        let v = value(json!([
            {"from": "3161", "id": "w1", "timestamp": "1700000000", "type": "text", "text": {"body": " hi "}},
            {"from": "3161", "id": "w2", "type": "interactive", "interactive": {"type": "button_reply", "button_reply": {"id": "ap:7:y", "title": "Approve"}}},
            {"from": "3161", "id": "w3", "type": "audio", "audio": {"id": "555", "mime_type": "audio/ogg; codecs=opus", "voice": true}},
            {"from": "3161", "id": "w4", "type": "document", "document": {"id": "556", "mime_type": "application/pdf", "filename": "trip.pdf", "caption": "read"}},
            {"from": "3161", "id": "w5", "type": "text", "text": {"body": "look"}, "context": {"forwarded": true}},
            {"from": "3161", "id": "w6", "type": "text", "text": {"body": "no"}, "context": {"from": "15550000", "id": "card-1"}},
            {"from": "3161", "id": "w7", "type": "reaction", "reaction": {"emoji": "👍"}},
            {"from": "3161", "id": "w8", "type": "text", "text": {"body": "hi all"}, "group_id": "g1"}
        ]));
        let m = messages_of(&v);
        assert_eq!(m.len(), 6, "reactions and groups are ignored");
        assert_eq!((m[0].from.as_str(), m[0].name.as_str(), m[0].text.as_str(), m[0].sent), ("3161", "Ana", "hi", Some(1_700_000_000)));
        assert_eq!(m[1].tapped.as_deref(), Some("ap:7:y"));
        assert_eq!(m[2].file, Some(("555.ogg".into(), "audio/ogg".into(), "555".into(), true)), "a voice note named for its kind of audio");
        assert_eq!((m[3].file.as_ref().unwrap().0.as_str(), m[3].text.as_str()), ("trip.pdf", "read"));
        assert!(m[4].forwarded && !m[0].forwarded);
        assert_eq!(m[5].quoted.as_deref(), Some("card-1"));
        assert!(messages_of(&json!({"statuses": [{"status": "read"}]})).is_empty());
        // A reaction is only a sign the person was there; an empty one takes it away; a group's isn't theirs.
        let r = |emoji: &str, group: bool| json!({"messages": [{"from": "3161", "id": "r1", "type": "reaction", "reaction": {"message_id": "m1", "emoji": emoji}, "group_id": if group { json!("g1") } else { json!(null) }}]});
        assert_eq!(reactions_of(&r("👍", false)), ["3161"]);
        assert!(reactions_of(&r("", false)).is_empty() && reactions_of(&r("👍", true)).is_empty());
        assert_eq!(reactions_of(&v), ["3161"], "w7");
    }

    #[test]
    fn buttons_when_they_fit() {
        let rows: Vec<Row> = vec![vec![("Approve".into(), "ap:7:y".into()), ("Deny".into(), "ap:7:n".into())]];
        let b = buttons("Send it?", &rows).unwrap();
        assert_eq!(b["interactive"]["action"]["buttons"][1], json!({"type": "reply", "reply": {"id": "ap:7:n", "title": "Deny"}}));
        let long: Vec<Row> = vec![vec![("Approve all like this".into(), "ap:7:a".into())]];
        assert!(buttons("x", &long).is_none(), "a label over 20 characters: numbered");
        let link: Vec<Row> = vec![vec![("Edit in Mimir".into(), "https://x/#approval-7".into())]];
        assert!(buttons("x", &link).is_none(), "a link isn't a button");
        assert!(buttons(&"x".repeat(1025), &rows).is_none());
        assert!(buttons("x", &[]).is_none());
    }

    #[test]
    fn only_signed_calls_reach_a_bot() {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let _h = Hook::new("100", "s3cret", tx);
        let body = json!({"entry": [{"changes": [{"value": value(json!([]))}, {"value": {"metadata": {"phone_number_id": "999"}}}]}]}).to_string();
        let sig = format!("sha256={}", crate::events::hex(&crate::events::hmac(b"s3cret", body.as_bytes())));
        assert_eq!(webhook(Some("sha256=00"), body.as_bytes()), Hooked::Unsigned);
        assert!(rx.try_recv().is_err(), "a wrong signature delivers nothing");
        assert_eq!(webhook(Some(&sig), body.as_bytes()), Hooked::Taken);
        assert_eq!(rx.try_recv().unwrap()["metadata"]["phone_number_id"], "100");
        assert!(rx.try_recv().is_err(), "another number's part stays out");
        assert_eq!(verify("subscribe", "100", "c"), Some("c".into()));
        assert_eq!(verify("subscribe", "101", "c"), None);
        drop(_h);
        assert_eq!(verify("subscribe", "100", "c"), None, "gone when it stops listening");
    }

    fn signed(secret: &str, body: &str) -> String {
        format!("sha256={}", crate::events::hex(&crate::events::hmac(secret.as_bytes(), body.as_bytes())))
    }

    fn temp_db(name: &str) -> Db {
        let p = std::env::temp_dir().join(format!("mimir-wa-{name}-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&p);
        Db::open(&p).unwrap()
    }

    /// A pretend Graph API on a local port: each request's path → (status line, body); BASE in a short body is its address.
    async fn graph(route: fn(&str) -> (&'static str, Vec<u8>)) -> String {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        tokio::spawn(async move {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            while let Ok((mut s, _)) = l.accept().await {
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 65536];
                    let n = s.read(&mut buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]).to_string();
                    let path = req.split_whitespace().nth(1).unwrap_or("").to_string();
                    let (status, mut body) = route(&path);
                    if body.len() < 1000 {
                        body = String::from_utf8_lossy(&body).replace("BASE", &format!("http://{addr}")).into_bytes();
                    }
                    let head = format!("HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                    let _ = s.write_all(head.as_bytes()).await;
                    let _ = s.write_all(&body).await;
                });
            }
        });
        format!("http://{addr}")
    }

    #[test]
    fn a_call_for_a_number_still_connecting_is_sent_again() {
        // Two numbers of one Meta app (a call is signed with its secret): bot A's (200) listens; bot B's (201) runs here
        // but its listener isn't up yet. 202 isn't anyone's here.
        let (tx, mut rx) = mpsc::unbounded_channel();
        let _a = (Number::new("200", "sa"), Hook::new("200", "sa", tx));
        let b = Number::new("201", "sa");
        let part = |id: &str| json!({"metadata": {"phone_number_id": id}, "messages": [{"from": "3161", "id": format!("m-{id}"), "type": "text", "text": {"body": "hi"}}]});
        // Not anyone's here: acknowledged, or Meta would keep trying it for days.
        let other = json!({"entry": [{"changes": [{"value": part("202")}]}]}).to_string();
        assert_eq!(webhook(Some(&signed("x", &other)), other.as_bytes()), Hooked::Taken);
        // B's alone, while it connects: "later", so Meta sends it again instead of it being lost.
        let only_b = json!({"entry": [{"changes": [{"value": part("201")}]}]}).to_string();
        assert_eq!(webhook(Some(&signed("sa", &only_b)), only_b.as_bytes()), Hooked::Later);
        assert_eq!(webhook(Some("sha256=00"), only_b.as_bytes()), Hooked::Unsigned, "still checked: a forged call isn't asked for again");
        // One call for both: A takes its part; the call is answered "later" for B's.
        let both = json!({"entry": [{"changes": [{"value": part("200")}, {"value": part("201")}]}]}).to_string();
        let sig = signed("sa", &both);
        assert_eq!(webhook(Some(&sig), both.as_bytes()), Hooked::Later);
        assert_eq!(rx.try_recv().unwrap()["metadata"]["phone_number_id"], "200");
        // Meta sends the same call again once B listens: B gets its part, A doesn't get its own twice.
        let (tb, mut rb) = mpsc::unbounded_channel();
        let _hb = Hook::new("201", "sa", tb);
        assert_eq!(webhook(Some(&sig), both.as_bytes()), Hooked::Taken);
        assert_eq!(rb.try_recv().unwrap()["metadata"]["phone_number_id"], "201");
        assert!(rx.try_recv().is_err(), "A's part was taken the first time");
        // B lost its connection just now: asked again. For over a day (its token ran out): dropped.
        drop(_hb);
        let mut later = part("201");
        later["messages"][0]["id"] = json!("m-later");
        let lost = json!({"entry": [{"changes": [{"value": later}]}]}).to_string();
        assert_eq!(webhook(Some(&signed("sa", &lost)), lost.as_bytes()), Hooked::Later);
        NUMBERS.lock().unwrap().get_mut("201").unwrap().2 -= CATCH_UP_SECS + 1;
        assert_eq!(webhook(Some(&signed("sa", &lost)), lost.as_bytes()), Hooked::Taken);
        // B stops for good: its number isn't served here any more.
        drop(b);
        assert_eq!(webhook(Some(&signed("sa", &only_b)), only_b.as_bytes()), Hooked::Taken);
    }

    #[tokio::test]
    async fn the_24_hour_window_holds_after_a_restart() {
        let db = temp_db("window");
        // Nothing listens on this port: a send that isn't refused first fails to connect instead.
        let at = |w: WhatsApp| WhatsApp { api: "http://127.0.0.1:9".into(), ..w };
        let w = at(WhatsApp::new("300", "t", "s").unwrap().serving(db.clone(), 1));
        w.heard_now("3161", crate::db::now() - 2 * 86_400, "w1");
        w.heard_now("3162", crate::db::now() - 60, "w2");
        drop(w);
        // A restart: nothing in memory any more.
        let w = at(WhatsApp::new("300", "t", "s").unwrap().serving(db.clone(), 1));
        let e = w.post("3161", json!({"type": "text", "text": {"body": "your brief"}}), None).await.unwrap_err();
        assert!(format!("{e:#}").contains("within 24 hours"), "refused, so the run says not sent: {e:#}");
        let e = w.post("3162", json!({"type": "text", "text": {"body": "your brief"}}), None).await.unwrap_err();
        assert!(!format!("{e:#}").contains("within 24 hours"), "inside the window it's sent: {e:#}");
        // A later message moves it on; an older one delivered late doesn't move it back.
        w.heard_now("3161", crate::db::now(), "w3");
        w.heard_now("3161", crate::db::now() - 3 * 86_400, "w0");
        assert!(w.heard_at("3161").is_some_and(|t| crate::db::now() - t < 60));
    }

    #[tokio::test]
    async fn a_failed_delivery_shows_in_its_run() {
        let db = temp_db("failed");
        let chat = db.pair_external("whatsapp", "3161", "Ana").unwrap();
        let run = db.run_start(1, chat, "routine", None, "m").unwrap();
        db.run_delivered(run, "sent to whatsapp").unwrap();
        db.outbox_add(1, chat, "whatsapp", "3161", None, "Your **brief**", "[]", "[]", Some(run)).unwrap();
        let api = graph(|_| ("200 OK", br#"{"messages": [{"id": "wamid.R1"}]}"#.to_vec())).await;
        let w = WhatsApp { api, ..WhatsApp::new("301", "t", "s").unwrap().serving(db.clone(), 1) };
        w.finish("3161", None, "Your **brief**", &[], &mut 0).await.unwrap();
        // Meta takes it, then says later it didn't arrive.
        w.failed(&json!({"id": "wamid.R1", "status": "failed", "recipient_id": "3161", "errors": [{"code": 131047, "title": "Re-engagement message"}]}));
        let d = db.runs(Some(chat), 1).unwrap()[0].delivered.clone().unwrap();
        assert!(d.starts_with("not sent to whatsapp") && d.contains("24 hours"), "{d}");
        // Another message's failure leaves the run alone.
        db.run_delivered(run, "sent to whatsapp").unwrap();
        w.failed(&json!({"id": "wamid.other", "status": "failed", "errors": [{"title": "x"}]}));
        assert_eq!(db.runs(Some(chat), 1).unwrap()[0].delivered.as_deref(), Some("sent to whatsapp"));
    }

    #[tokio::test]
    async fn the_same_words_in_two_runs_never_mark_the_wrong_one() {
        let db = temp_db("same-words");
        let (ana, ben) = (db.pair_external("whatsapp", "3161", "Ana").unwrap(), db.pair_external("whatsapp", "3162", "Ben").unwrap());
        let run = |chat| {
            let r = db.run_start(1, chat, "routine", None, "m").unwrap();
            db.run_delivered(r, "sent to whatsapp").unwrap();
            r
        };
        let delivered = |r: i64| db.c().query_row("SELECT delivered FROM runs WHERE id=?1", [r], |x| x.get::<_, String>(0)).unwrap();
        // Each send gets its own message id.
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let api = graph(|_| ("200 OK", format!(r#"{{"messages": [{{"id": "wamid.S{}"}}]}}"#, N.fetch_add(1, std::sync::atomic::Ordering::SeqCst)).into_bytes())).await;
        let w = WhatsApp { api, ..WhatsApp::new("303", "t", "s").unwrap().serving(db.clone(), 1) };
        let fail = |id: String| json!({"id": id, "status": "failed", "errors": [{"code": 131047}]});
        let last = || format!("wamid.S{}", N.load(std::sync::atomic::Ordering::SeqCst) - 1);
        // Two chats, the same words: Ana's failure marks Ana's run only.
        let (ra, rb) = (run(ana), run(ben));
        let oa = db.outbox_add(1, ana, "whatsapp", "3161", None, "Nothing new today", "[]", "[]", Some(ra)).unwrap();
        db.outbox_add(1, ben, "whatsapp", "3162", None, "Nothing new today", "[]", "[]", Some(rb)).unwrap();
        w.finish("3161", None, "Nothing new today", &[], &mut 0).await.unwrap();
        w.failed(&fail(last()));
        assert!(delivered(ra).starts_with("not sent"), "{}", delivered(ra));
        assert_eq!(delivered(rb), "sent to whatsapp", "Ben's run, same words, untouched");
        db.outbox_sent(oa).unwrap();
        // One chat, two runs saying the same at once: which one failed can't be told, so neither is marked.
        let (r1, r2) = (run(ana), run(ana));
        db.outbox_add(1, ana, "whatsapp", "3161", None, "Nothing new today", "[]", "[]", Some(r1)).unwrap();
        let o2 = db.outbox_add(1, ana, "whatsapp", "3161", None, "Nothing new today", "[]", "[]", Some(r2)).unwrap();
        w.finish("3161", None, "Nothing new today", &[], &mut 0).await.unwrap();
        w.failed(&fail(last()));
        assert_eq!((delivered(r1), delivered(r2)), ("sent to whatsapp".into(), "sent to whatsapp".into()));
        // An earlier run's message waiting to be tried again (its claim gone stale) isn't the one being sent now.
        db.c().execute("UPDATE outbox SET claimed_at = claimed_at - 3600 WHERE id <> ?1", [o2]).unwrap();
        w.finish("3161", None, "Nothing new today", &[], &mut 0).await.unwrap();
        w.failed(&fail(last()));
        assert_eq!(delivered(r1), "sent to whatsapp");
        assert!(delivered(r2).starts_with("not sent"), "{}", delivered(r2));
    }

    #[tokio::test]
    async fn a_download_stops_at_20_mb() {
        let api = graph(|path| match path {
            "/7" => ("200 OK", br#"{"url": "BASE/big", "file_size": 30000000}"#.to_vec()),
            // Says it's small; it isn't.
            "/8" => ("200 OK", br#"{"url": "BASE/big", "file_size": 1000}"#.to_vec()),
            "/9" => ("200 OK", br#"{"url": "BASE/small", "file_size": "5"}"#.to_vec()),
            "/big" => ("200 OK", vec![b'x'; 21_000_000]),
            _ => ("200 OK", b"hello".to_vec()),
        })
        .await;
        let w = WhatsApp { api, ..WhatsApp::new("302", "t", "s").unwrap() };
        let e = w.download("7".into()).await.map(|b| b.len()).unwrap_err();
        assert!(format!("{e:#}").contains("over 20 MB"), "{e:#}");
        let e = w.download("8".into()).await.map(|b| b.len()).unwrap_err();
        assert!(format!("{e:#}").contains("over 20 MB"), "cut off while it streams, whatever it said: {e:#}");
        assert_eq!(w.download("9".into()).await.unwrap(), b"hello");
    }

    #[test]
    fn needs_the_number_id_and_keys() {
        assert!(WhatsApp::new("+31612345678", "t", "s").is_err());
        assert!(WhatsApp::new("100", "", "s").is_err());
        let w = WhatsApp::new(" 100 ", "t", "s").unwrap();
        let m = |id: &str, sent| Incoming { id: id.into(), sent, ..Default::default() };
        assert!(w.fresh(&m("w1", Some(crate::db::now()))));
        assert!(!w.fresh(&m("w1", Some(crate::db::now()))), "delivered again");
        assert!(!w.fresh(&m("w2", Some(crate::db::now() - 2 * 86_400))), "kept by Meta from days ago");
    }
}
