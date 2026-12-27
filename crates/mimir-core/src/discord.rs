//! Discord via the Gateway (outbound WebSocket) + REST.
//! Bot setup: enable the Message Content intent in the Developer Portal, invite the bot with
//! Send Messages + Read Message History + Attach Files (+ Send Messages in Threads). It answers DMs, and in servers only when
//! @-mentioned; a thread under a paired channel counts as that channel, and is answered in the thread.
// ponytail: no RESUME — on any gateway hiccup we reconnect and re-IDENTIFY

use crate::db::Approval;
use crate::lanes::Lanes;
use crate::runtime::{Chan, Command, Core, File, Row, Sender, Slot, card_text, parse_command, parse_decision, verdict_for};
use anyhow::{Context, Result, bail};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::task::JoinHandle;
use tokio_tungstenite::tungstenite::Message;

/// MIMIR_DISCORD_API, MIMIR_DISCORD_GATEWAY: a test double (scripts/mock-discord.py).
/// The longest a 429's retry_after is waited for before trying once more, in seconds.
const RETRY_CAP: f64 = 30.0;
static API: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| std::env::var("MIMIR_DISCORD_API").unwrap_or_else(|_| "https://discord.com/api/v10".into()));
static GATEWAY: std::sync::LazyLock<String> =
    std::sync::LazyLock::new(|| std::env::var("MIMIR_DISCORD_GATEWAY").unwrap_or_else(|_| "wss://gateway.discord.gg/?v=10&encoding=json".into()));
/// GUILD_MESSAGES | GUILD_MESSAGE_REACTIONS | DIRECT_MESSAGES | DIRECT_MESSAGE_REACTIONS | MESSAGE_CONTENT. Reactions
/// aren't privileged: nothing to switch on in Discord's portal.
const INTENTS: u64 = (1 << 9) | (1 << 10) | (1 << 12) | (1 << 13) | (1 << 15);

#[derive(Clone)]
pub(crate) struct Discord {
    http: reqwest::Client,
    /// The REST API's address (API; a test's own server).
    base: String,
    token: String,
    /// Channel → the @-mention waiting for an answer: the bot's next message there replies to it.
    mentions: Arc<Mutex<HashMap<String, String>>>,
    /// Paired channel → the thread of the last mention there, and when: replies go into it, not the channel.
    threads: Arc<Mutex<HashMap<String, (String, Instant)>>>,
    /// Channel id → its parent channel if it's a thread (None if it isn't), so a thread uses its channel's pairing.
    parents: Arc<Mutex<HashMap<String, Option<String>>>>,
    /// Each paired chat's messages (a thread's go with its channel's), in order, beside the others' (kept across
    /// reconnects, so a chat's order holds then too).
    lanes: Lanes,
}

/// How long a mention's thread stays the place to answer (later posts, e.g. routines, go to the channel).
const THREAD_FOR: Duration = Duration::from_secs(30 * 60);

/// Text of a MESSAGE_CREATE meant for the bot: DMs, or server messages that @-mention it.
pub(crate) fn message_for_bot(d: &Value, my_id: &str) -> Option<String> {
    if d["author"]["bot"].as_bool() == Some(true) {
        return None;
    }
    let text = d["content"].as_str()?;
    if d["guild_id"].is_null() {
        return Some(text.trim().to_string());
    }
    let mentioned = d["mentions"].as_array()?.iter().any(|m| m["id"] == my_id);
    mentioned.then(|| text.replace(&format!("<@{my_id}>"), "").replace(&format!("<@!{my_id}>"), "").trim().to_string())
}

impl Discord {
    pub(crate) fn new(token: &str) -> Result<Self> {
        Ok(Discord { http: reqwest::Client::builder().timeout(Duration::from_secs(30)).build()?, base: API.clone(), token: token.trim().into(), mentions: Default::default(), threads: Default::default(), parents: Default::default(), lanes: Default::default() })
    }

    /// A new message in `channel`; the first one after an @-mention is a reply to it, so it's clear who it answers.
    fn post(&self, channel: &str, mut body: Value) -> Value {
        if let Some(id) = self.mentions.lock().unwrap().remove(channel) {
            body["message_reference"] = json!({"message_id": id, "fail_if_not_exists": false});
        }
        body
    }

    /// Where a message for a paired channel goes: the thread of a recent mention there, if any.
    fn dest(&self, channel: &str) -> String {
        let threads = self.threads.lock().unwrap();
        threads.get(channel).filter(|(_, at)| at.elapsed() < THREAD_FOR).map_or(channel, |(t, _)| t.as_str()).to_string()
    }

    /// The paired chat a message or button press in `raw` belongs to: `raw` itself, or for a thread under a paired
    /// channel, that channel.
    async fn home(&self, me: &Chan, core: &Core, raw: &str) -> String {
        if core.is_paired(me, raw).unwrap_or(false) {
            return raw.to_string();
        }
        let known = self.parents.lock().unwrap().get(raw).cloned();
        let parent = match known {
            Some(p) => p,
            None => {
                // 10, 11, 12: announcement, public and private threads.
                let path = format!("/channels/{raw}");
                let mut got = self.api(reqwest::Method::GET, &path, None).await;
                if got.is_err() {
                    // Once more (a rate limit, a hiccup): otherwise the owner's message in a thread goes unanswered.
                    tokio::time::sleep(Duration::from_secs(2)).await;
                    got = self.api(reqwest::Method::GET, &path, None).await;
                }
                let parent = match got {
                    Ok(c) if matches!(c["type"].as_u64(), Some(10..=12)) => c["parent_id"].as_str().map(String::from),
                    Ok(_) => None,
                    Err(e) => {
                        eprintln!("discord: can't tell if {raw} is a thread: {e:#}");
                        return raw.to_string();
                    }
                };
                self.parents.lock().unwrap().insert(raw.to_string(), parent.clone());
                parent
            }
        };
        parent.filter(|p| core.is_paired(me, p).unwrap_or(false)).unwrap_or_else(|| raw.to_string())
    }

    async fn api(&self, method: reqwest::Method, path: &str, mut body: Option<Value>) -> Result<Value> {
        if let Some(b) = &mut body {
            // Every message the bot writes: no pings (@everyone, roles, people), and no link previews, which Discord
            // fetches on its own (a link written by a misled bot could carry data out without anyone clicking it).
            let quiet = |m: &mut Value| {
                if m.is_object() {
                    m["allowed_mentions"] = json!({"parse": []});
                    m["flags"] = json!(m["flags"].as_u64().unwrap_or(0) | 4);
                }
            };
            if path.starts_with("/interactions/") {
                quiet(&mut b["data"]);
            } else if path.contains("/messages") {
                quiet(b);
            }
        }
        // A 429 says when to try again (retry_after, in seconds): waited for (up to RETRY_CAP) and tried once more.
        let mut tries = 0;
        loop {
            tries += 1;
            let mut req = self.http.request(method.clone(), format!("{}{path}", self.base)).header("Authorization", format!("Bot {}", self.token));
            if let Some(b) = &body {
                req = req.json(b);
            }
            // reqwest's errors name the address, and an interaction's holds its token: neither goes into an error.
            let resp = req.send().await.map_err(|e| anyhow::anyhow!("discord {}: {}", shown(path), e.without_url()))?;
            let status = resp.status();
            let text = resp.text().await.map_err(|e| e.without_url())?;
            if status == reqwest::StatusCode::TOO_MANY_REQUESTS && tries == 1 {
                let wait = serde_json::from_str::<Value>(&text).ok().and_then(|v| v["retry_after"].as_f64()).unwrap_or(1.0);
                tokio::time::sleep(Duration::from_secs_f64(wait.clamp(0.1, RETRY_CAP))).await;
                continue;
            }
            if !status.is_success() {
                bail!("discord {}: {status} {}", shown(path), crate::tools::truncate(&text, 200));
            }
            return Ok(serde_json::from_str(&text).unwrap_or(Value::Null));
        }
    }

    /// A file the bot sends (needs Attach Files), as an attachment in the same place as a reply.
    pub(crate) async fn upload(&self, channel: &str, name: &str, bytes: Vec<u8>) -> Result<()> {
        // Discord's limit for a bot's file since 2026-09-03; bigger ones would only come back as a 413.
        if bytes.len() > 20 << 20 {
            bail!("it's over 20 MB, more than Discord takes");
        }
        let to = self.dest(channel);
        let payload = json!({"attachments": [{"id": 0, "filename": name}], "allowed_mentions": {"parse": []}});
        let form = reqwest::multipart::Form::new().text("payload_json", payload.to_string()).part("files[0]", reqwest::multipart::Part::bytes(bytes).file_name(name.to_string()));
        let resp = self.http.post(format!("{}/channels/{to}/messages", self.base)).header("Authorization", format!("Bot {}", self.token)).multipart(form).send().await?;
        let status = resp.status();
        if !status.is_success() {
            bail!("discord upload: {status} {}", crate::tools::truncate(&resp.text().await.unwrap_or_default(), 200));
        }
        Ok(())
    }

    /// Final reply (Discord speaks Markdown), with buttons under its last part; with a streamed draft, the draft
    /// becomes its first part.
    pub(crate) async fn finish(&self, channel: &str, draft: Option<&str>, text: &str, rows: &[Row], sent: &mut usize) -> Result<()> {
        // Discord caps messages at 2000 chars: whole blocks, code blocks closed (fmt::pack). The rest follows the draft
        // into its thread, if it's in one.
        let mut to = self.dest(channel);
        let parts = crate::fmt::pack(text, 1900);
        let last = parts.len().saturating_sub(1);
        // Parts already sent: what follows goes where the draft is.
        if *sent > 0
            && let Some(d) = draft
        {
            to = self.at(channel, d).0;
        }
        for (i, part) in parts.into_iter().enumerate().skip(*sent) {
            let mut body = json!({"content": part});
            if i == last && !rows.is_empty() {
                // A row of grey buttons per row (Discord takes five rows of five, labels up to 80 characters).
                let row = |r: &Row| json!({"type": 1, "components": r.iter().map(|(l, d)| json!({"type": 2, "style": 2, "label": crate::tools::truncate(l, 80), "custom_id": d})).collect::<Vec<_>>()});
                body["components"] = json!(rows.iter().take(5).map(row).collect::<Vec<_>>());
            }
            let body = Some(body);
            match draft.filter(|_| i == 0) {
                Some(d) => {
                    let (at, id) = self.at(channel, d);
                    to = at;
                    self.api(reqwest::Method::PATCH, &format!("/channels/{to}/messages/{id}"), body).await?
                }
                None => self.api(reqwest::Method::POST, &format!("/channels/{to}/messages"), body.map(|b| self.post(channel, b))).await?,
            };
            *sent += 1;
        }
        Ok(())
    }

    /// A message the bot posted and edits later (a draft, a card), as "<where it is>/<id>": a thread is a channel of
    /// its own, and where replies go can change while it's being written.
    fn at<'a>(&self, channel: &str, posted: &'a str) -> (String, &'a str) {
        match posted.split_once('/') {
            Some((to, id)) => (to.to_string(), id),
            None => (self.dest(channel), posted),
        }
    }

    pub(crate) async fn draft_post(&self, channel: &str, text: &str) -> Option<String> {
        let to = self.dest(channel);
        let m = self.api(reqwest::Method::POST, &format!("/channels/{to}/messages"), Some(self.post(channel, json!({"content": text})))).await.ok()?;
        m["id"].as_str().map(|id| format!("{to}/{id}"))
    }

    pub(crate) async fn draft_edit(&self, channel: &str, posted: &str, text: &str) {
        let (to, id) = self.at(channel, posted);
        let _ = self.api(reqwest::Method::PATCH, &format!("/channels/{to}/messages/{id}"), Some(json!({"content": text, "components": []}))).await;
    }

    pub(crate) fn typing(&self, channel: &str) -> JoinHandle<()> {
        let (d, path) = (self.clone(), format!("/channels/{}/typing", self.dest(channel)));
        tokio::spawn(async move {
            loop {
                let _ = d.api(reqwest::Method::POST, &path, None).await;
                tokio::time::sleep(Duration::from_secs(8)).await;
            }
        })
    }

    pub(crate) async fn card(&self, channel: &str, a: &Approval) -> Result<Option<String>> {
        // One row (Discord allows five buttons in it): green Approve, red Deny, grey for the rest.
        let buttons: Vec<Value> = crate::runtime::card_buttons(a)
            .into_iter()
            .flatten()
            .map(|(label, data)| {
                if data.starts_with("https://") {
                    return json!({"type": 2, "style": 5, "label": label, "url": data});
                }
                let style = if data.ends_with(":y") { 3 } else if data.ends_with(":n") { 4 } else { 2 };
                json!({"type": 2, "style": style, "label": label, "custom_id": data})
            })
            .collect();
        let body = json!({"content": card_text(a), "components": [{"type": 1, "components": buttons}]});
        let to = self.dest(channel);
        let m = self.api(reqwest::Method::POST, &format!("/channels/{to}/messages"), Some(self.post(channel, body))).await?;
        Ok(m["id"].as_str().map(|id| format!("{to}/{id}")))
    }

    /// A long reply's notice, with its buttons: where it is, to edit.
    pub(crate) async fn notice(&self, channel: &str, text: &str, rows: &[Row]) -> Result<Option<String>> {
        let to = self.dest(channel);
        let m = self.api(reqwest::Method::POST, &format!("/channels/{to}/messages"), Some(self.post(channel, notice_body(text, rows)))).await?;
        Ok(m["id"].as_str().map(|id| format!("{to}/{id}")))
    }

    /// A notice's new text and buttons (none: they go).
    pub(crate) async fn notice_edit(&self, channel: &str, posted: &str, text: &str, rows: &[Row]) -> Result<()> {
        let (to, id) = self.at(channel, posted);
        self.api(reqwest::Method::PATCH, &format!("/channels/{to}/messages/{id}"), Some(notice_body(text, rows))).await.map(drop)
    }

    /// For `mimir doctor`: the token works. The bot's name.
    pub(crate) async fn check(&self) -> Result<String> {
        let me = self.api(reqwest::Method::GET, "/users/@me", None).await.context("Discord rejected the bot token")?;
        Ok(me["username"].as_str().unwrap_or("?").to_string())
    }

    pub(crate) async fn listen(&self, me: &Chan, core: Arc<Core>, slot: Slot) -> Result<()> {
        self.api(reqwest::Method::GET, "/users/@me", None).await.context("Discord rejected the bot token")?;
        let (mut ws, _) = tokio_tungstenite::connect_async(GATEWAY.as_str()).await?;
        let hello = next_json(&mut ws).await?;
        let every = hello["d"]["heartbeat_interval"].as_u64().context("no HELLO from gateway")?;
        ws.send(Message::text(
            json!({"op": 2, "d": {"token": self.token, "intents": INTENTS, "properties": {"os": std::env::consts::OS, "browser": "mimir", "device": "mimir"}}})
                .to_string(),
        ))
        .await?;

        let mut heartbeat = tokio::time::interval(Duration::from_millis(every));
        heartbeat.tick().await;
        // Messages are handed to their chat's lane beside the gateway: heartbeats keep going while one waits on
        // Discord's API, the AI or a download, and one chat's voice note doesn't hold up another. What came while away
        // (READY) goes first. A tap is answered on its own, within the 3 s Discord gives. This hand-off ends once the
        // connection does and it's done.
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<(bool, Value)>();
        let (dc, me2, core2) = (self.clone(), me.clone(), core.clone());
        tokio::spawn(async move {
            let mut my_id = String::new();
            while let Some((ready, d)) = rx.recv().await {
                if ready {
                    my_id = d["user"]["id"].as_str().unwrap_or("").to_string();
                    dc.catch_up(&me2, &core2, &my_id).await;
                } else {
                    dc.hand_on(&me2, &core2, d, &my_id).await;
                }
            }
        });
        let mut seq = Value::Null;
        // A heartbeat Discord didn't acknowledge (op 11) by the next one: the connection is dead, though still open.
        let mut acked = true;
        loop {
            tokio::select! {
                _ = heartbeat.tick() => {
                    if !acked {
                        bail!("Discord didn't acknowledge the last heartbeat");
                    }
                    acked = false;
                    ws.send(Message::text(json!({"op": 1, "d": seq}).to_string())).await?
                }
                msg = ws.next() => {
                    let text = match msg.context("gateway closed")?? {
                        Message::Text(t) => t,
                        Message::Close(Some(f)) if u16::from(f.code) == 4014 =>
                            bail!("Discord refused the Message Content intent: enable it under Bot → Privileged Gateway Intents"),
                        Message::Close(f) => bail!("gateway closed: {f:?}"),
                        _ => continue,
                    };
                    let v: Value = serde_json::from_str(&text)?;
                    if !v["s"].is_null() {
                        seq = v["s"].clone();
                    }
                    match v["op"].as_i64() {
                        Some(1) => ws.send(Message::text(json!({"op": 1, "d": seq}).to_string())).await?,
                        Some(11) => acked = true,
                        Some(7) | Some(9) => bail!("gateway asked to reconnect"),
                        Some(0) => {
                            let d = &v["d"];
                            match v["t"].as_str().unwrap_or("") {
                                "READY" => {
                                    slot.connected(format!("@{}", d["user"]["username"].as_str().unwrap_or("bot")));
                                    let _ = tx.send((true, d.clone()));
                                }
                                "MESSAGE_CREATE" => drop(tx.send((false, d.clone()))),
                                // Only a sign the person was there (db/unread.rs): nothing goes to the bot. Someone
                                // else's reaction costs no lookup.
                                "MESSAGE_REACTION_ADD" if d["user_id"].as_str().is_some_and(|u| core.pairs_any(me, u)) => {
                                    let (dc, me, core, d) = (self.clone(), me.clone(), core.clone(), d.clone());
                                    tokio::spawn(async move {
                                        let raw = d["channel_id"].as_str().unwrap_or("");
                                        let home = if d["guild_id"].is_null() { raw.to_string() } else { dc.home(&me, &core, raw).await };
                                        if let Err(e) = core.reacted(&me, &home, d["user_id"].as_str().unwrap_or("")) {
                                            eprintln!("discord event: {e:#}");
                                        }
                                    });
                                }
                                "INTERACTION_CREATE" => {
                                    let (dc, me, core, d) = (self.clone(), me.clone(), core.clone(), d.clone());
                                    tokio::spawn(async move {
                                        if let Err(e) = dc.on_button(&me, &core, &d).await {
                                            eprintln!("discord event: {e:#}");
                                        }
                                    });
                                }
                                _ => {}
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    /// A later message from the paired person in the thread the bot was last mentioned in: for the bot, without
    /// another @-mention. Anyone else's stays ignored.
    async fn followed(&self, me: &Chan, core: &Arc<Core>, d: &Value) -> Option<String> {
        let raw = d["channel_id"].as_str()?;
        if d["guild_id"].is_null() || d["author"]["bot"].as_bool() == Some(true) || !self.threads.lock().unwrap().values().any(|(t, _)| t == raw) {
            return None;
        }
        let home = self.home(me, core, raw).await;
        let mut threads = self.threads.lock().unwrap();
        let t = threads.get_mut(&home).filter(|(t, at)| t == raw && at.elapsed() < THREAD_FOR)?;
        if !core.is_owner(me, &home, d["author"]["id"].as_str().unwrap_or("")) {
            return None;
        }
        t.1 = Instant::now();
        d["content"].as_str().map(|c| c.trim().to_string()).filter(|c| !c.is_empty())
    }

    /// A live message to its chat's lane: a thread's goes with its channel's, since they share what's been seen. "stop"
    /// for the reply being written there is done at once, not behind a file the chat is still busy with; it's still
    /// marked seen in its turn (marking it now would make that file's message look already seen).
    async fn hand_on(&self, me: &Chan, core: &Arc<Core>, d: Value, my_id: &str) {
        let raw = d["channel_id"].as_str().unwrap_or("");
        let said = message_for_bot(&d, my_id);
        // Chatter in a server, and not in the thread the bot follows: nothing to do (no lookup of where it is either).
        if said.is_none() && (d["guild_id"].is_null() || !self.threads.lock().unwrap().values().any(|(t, _)| t == raw)) {
            return;
        }
        let home = if d["guild_id"].is_null() { raw.to_string() } else { self.home(me, core, raw).await };
        let id = d["id"].as_str().and_then(|i| i.parse::<u128>().ok());
        let stopped = id.is_some_and(|k| core.seen(me, &home).is_none_or(|s| s < k))
            && said.is_some_and(|t| matches!(parse_command(&t), Command::Stop(_)))
            && core.stop(me, &home, Sender { id: d["author"]["id"].as_str().unwrap_or(""), dm: d["guild_id"].is_null() }).unwrap_or(false);
        let (dc, me, core, my_id) = (self.clone(), me.clone(), core.clone(), my_id.to_string());
        self.lanes.push(&home.clone(), async move {
            if stopped {
                if let Some(k) = id {
                    core.mark_seen(&me, &home, k);
                }
            } else if let Err(e) = dc.on_message(&me, &core, &d, &my_id).await {
                eprintln!("discord event: {e:#}");
            }
        });
    }

    /// A message (live, or fetched on reconnect): text, or attachments with it.
    async fn on_message(&self, me: &Chan, core: &Arc<Core>, d: &Value, my_id: &str) -> Result<()> {
        let Some(t) = (match message_for_bot(d, my_id) {
            Some(t) => Some(t),
            None => self.followed(me, core, d).await,
        }) else {
            return Ok(());
        };
        let raw = d["channel_id"].as_str().unwrap_or("");
        let home = if d["guild_id"].is_null() { raw.to_string() } else { self.home(me, core, raw).await };
        let ch = home.as_str();
        if let Some(id) = d["id"].as_str().and_then(|i| i.parse().ok())
            && !core.mark_seen(me, ch, id)
        {
            return Ok(());
        }
        if !d["guild_id"].is_null()
            && let Some(id) = d["id"].as_str()
            && core.is_owner(me, ch, d["author"]["id"].as_str().unwrap_or(""))
        {
            self.mentions.lock().unwrap().insert(ch.to_string(), id.to_string());
            // Asked in a thread under the paired channel: answer there.
            if raw != ch {
                self.threads.lock().unwrap().insert(ch.to_string(), (raw.to_string(), Instant::now()));
            } else {
                self.threads.lock().unwrap().remove(ch);
            }
        }
        let title = if d["guild_id"].is_null() { format!("Discord DM {}", d["author"]["username"].as_str().unwrap_or("")) } else { format!("Discord #{ch}") };
        let sent = d["timestamp"].as_str().and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok()).map(|t| t.timestamp());
        let from = Sender { id: d["author"]["id"].as_str().unwrap_or(""), dm: d["guild_id"].is_null() };
        let files = files_of(d);
        if !files.is_empty() {
            return core.incoming_files(me, ch, from, &t, &files, sent, |f| self.download(f.url.clone())).await;
        }
        // A reply to one of the bot's messages: which one. To a card waiting for an answer: no, and why.
        let r = &d["referenced_message"];
        if let Some(card) = r["id"].as_str().filter(|_| r["author"]["id"] == my_id)
            && core.deny_by_reply(me, ch, from, card, &t)?
        {
            return Ok(());
        }
        let t = match r["content"].as_str().filter(|q| r["author"]["id"] == my_id && !q.trim().is_empty()) {
            Some(quoted) => crate::with_reply(&t, quoted),
            None => t,
        };
        core.incoming(me, ch, from, &title, &t, sent).await
    }

    /// What came in the paired chats while Mimir was away (the gateway doesn't replay it), up to a day back. Each goes to
    /// its chat's lane before anything live does.
    async fn catch_up(&self, me: &Chan, core: &Arc<Core>, my_id: &str) {
        let day_ago = snowflake_at(crate::db::now() - crate::runtime::CATCH_UP_SECS);
        for (ch, dm) in core.paired_on(me) {
            let Some(seen) = core.seen(me, &ch) else { continue };
            let mut after = seen.max(day_ago);
            // Pages of 50 after the cursor, oldest page first; busy channels count chatter too.
            // ponytail: at most 20 pages (1000 messages) per channel
            for _ in 0..20 {
                let page = match self.api(reqwest::Method::GET, &format!("/channels/{ch}/messages?after={after}&limit=50"), None).await {
                    Ok(v) => v.as_array().cloned().unwrap_or_default(),
                    Err(e) => {
                        eprintln!("discord catch-up {ch}: {e:#}");
                        break;
                    }
                };
                let full = page.len() == 50;
                // Newest first within a page; answer in the order they were written.
                for mut m in page.into_iter().rev() {
                    let Some(id) = m["id"].as_str().and_then(|i| i.parse::<u128>().ok()) else { continue };
                    // Fetched messages don't say which server they're in; the gateway's do, and that's what tells a
                    // DM from a server message that needs a mention.
                    if !dm {
                        m["guild_id"] = json!("?");
                    }
                    let (dc, me, core, ch, my_id) = (self.clone(), me.clone(), core.clone(), ch.clone(), my_id.to_string());
                    self.lanes.push(&ch.clone(), async move {
                        if let Err(e) = dc.on_message(&me, &core, &m, &my_id).await {
                            eprintln!("discord catch-up {ch}: {e:#}");
                        }
                        // Chatter not meant for the bot is seen too, so the next catch-up starts after it.
                        core.mark_seen(&me, &ch, id);
                    });
                    after = after.max(id);
                }
                if !full {
                    break;
                }
            }
        }
    }

    /// An attachment someone sent, from Discord's own file hosts.
    async fn download(&self, url: String) -> Result<Vec<u8>> {
        let u = url::Url::parse(&url)?;
        // (Or the test double's, scripts/mock-discord.py: no token goes with a download.)
        let double = std::env::var_os("MIMIR_DISCORD_API").is_some() && url.starts_with(&format!("{}/files/", *API));
        if !double && (u.scheme() != "https" || !matches!(u.host_str(), Some("cdn.discordapp.com" | "media.discordapp.net"))) {
            bail!("that file isn't on Discord's file host");
        }
        Ok(self.http.get(u).send().await.and_then(|r| r.error_for_status()).map_err(|e| e.without_url())?.bytes().await.map_err(|e| e.without_url())?.to_vec())
    }

    async fn on_button(&self, me: &Chan, core: &Arc<Core>, d: &Value) -> Result<()> {
        let data = d["data"]["custom_id"].as_str().unwrap_or("");
        if parse_decision(data).is_none() && !data.starts_with("tp:") {
            return Ok(());
        }
        let raw = d["channel_id"].as_str().unwrap_or("");
        let channel = &if d["guild_id"].is_null() { raw.to_string() } else { self.home(me, core, raw).await };
        // 7 = update the message the button is on; 4 + ephemeral flag = private reply.
        let from = Sender { id: d["member"]["user"]["id"].as_str().or(d["user"]["id"].as_str()).unwrap_or(""), dm: d["guild_id"].is_null() };
        let private = |text: String| json!({"type": 4, "data": {"content": text, "flags": 64}});
        let body = match parse_decision(data) {
            Some((id, choice)) => match core.decide(me, channel, from, id, choice) {
                Ok(Some(a)) => json!({"type": 7, "data": {"content": verdict_for(&a, choice), "components": []}}),
                Ok(None) => private(crate::say::tr("This request is no longer pending.").into()),
                Err(e) => private(e.to_string()),
            },
            // The buttons give way to a small line saying what the tap did; the message above them stays.
            None => match core.tap(me, channel, from, data).await {
                // What put them up changes the message itself: what the tap did, to the person who tapped.
                Ok(Some(did)) if did.leave => private(did.said),
                Ok(Some(did)) => json!({"type": 7, "data": {"content": format!("{}\n-# {}", d["message"]["content"].as_str().unwrap_or(""), crate::tools::truncate(&did.said, 90)), "components": []}}),
                Ok(None) => return Ok(()),
                Err(e) => private(e.to_string()),
            },
        };
        let path = format!("/interactions/{}/{}/callback", d["id"].as_str().unwrap_or(""), d["token"].as_str().unwrap_or(""));
        self.api(reqwest::Method::POST, &path, Some(body)).await?;
        Ok(())
    }
}

/// A notice's text with a row of grey buttons, mentioning nobody.
fn notice_body(text: &str, rows: &[Row]) -> Value {
    let row = |r: &Row| json!({"type": 1, "components": r.iter().map(|(l, d)| json!({"type": 2, "style": 2, "label": crate::tools::truncate(l, 80), "custom_id": d})).collect::<Vec<_>>()});
    json!({"content": text, "components": rows.iter().take(5).map(row).collect::<Vec<_>>(), "allowed_mentions": {"parse": []}})
}

/// A REST path as an error may show it: an interaction's (or its webhook's) token is left out, since it can post as the
/// app for 15 minutes.
fn shown(path: &str) -> String {
    if !(path.starts_with("/interactions/") || path.starts_with("/webhooks/")) {
        return path.to_string();
    }
    path.split('/').enumerate().map(|(i, p)| if i == 3 { "…" } else { p }).collect::<Vec<_>>().join("/")
}

/// The smallest Discord id at a unix time (ids start with milliseconds since 2015).
fn snowflake_at(unix: i64) -> u128 {
    ((unix * 1000 - 1_420_070_400_000).max(0) as u128) << 22
}

/// A message's attachments (a voice message is one, audio/ogg).
fn files_of(d: &Value) -> Vec<File> {
    let files = d["attachments"].as_array().map(Vec::as_slice).unwrap_or_default();
    files
        .iter()
        .map(|f| File {
            name: f["filename"].as_str().unwrap_or("file").into(),
            mime: f["content_type"].as_str().unwrap_or("").split(';').next().unwrap_or("").trim().into(),
            size: f["size"].as_u64().unwrap_or(0),
            url: f["url"].as_str().unwrap_or("").into(),
            // A voice message recorded in Discord carries its waveform; an uploaded audio file doesn't.
            voice: f["waveform"].is_string(),
        })
        .collect()
}

async fn next_json<S>(ws: &mut S) -> Result<Value>
where
    S: StreamExt<Item = Result<Message, tokio_tungstenite::tungstenite::Error>> + Unpin,
{
    while let Some(m) = ws.next().await {
        if let Message::Text(t) = m? {
            return Ok(serde_json::from_str(&t)?);
        }
    }
    bail!("gateway closed before HELLO")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_voice_message_is_yours_an_audio_file_isnt() {
        let d = json!({"attachments": [
            {"filename": "voice-message.ogg", "content_type": "audio/ogg", "size": 9, "url": "u", "waveform": "AAAA", "duration_secs": 2.0},
            {"filename": "song.mp3", "content_type": "audio/mpeg", "size": 9, "url": "u"}
        ]});
        let f = files_of(&d);
        assert!(f[0].voice && !f[1].voice);
    }

    /// Network: proves the rustls WebSocket path and HELLO parsing against the real gateway (no token needed).
    #[tokio::test]
    #[ignore]
    async fn gateway_hello() {
        let (mut ws, _) = tokio_tungstenite::connect_async(GATEWAY.as_str()).await.unwrap();
        let hello = next_json(&mut ws).await.unwrap();
        assert_eq!(hello["op"], 10);
        assert!(hello["d"]["heartbeat_interval"].as_u64().unwrap() > 1000);
    }

    #[test]
    fn first_post_after_a_mention_replies_to_it() {
        let d = Discord::new("t").unwrap();
        assert!(d.post("C1", json!({"content": "x"}))["message_reference"].is_null());
        d.mentions.lock().unwrap().insert("C1".into(), "99".into());
        assert_eq!(d.post("C1", json!({"content": "draft"}))["message_reference"]["message_id"], "99");
        assert!(d.post("C1", json!({"content": "part 2"}))["message_reference"].is_null(), "only once");
    }

    #[test]
    fn replies_go_in_the_mention_thread() {
        let d = Discord::new("t").unwrap();
        assert_eq!(d.dest("C1"), "C1");
        d.threads.lock().unwrap().insert("C1".into(), ("T7".into(), Instant::now()));
        assert_eq!(d.dest("C1"), "T7");
        assert_eq!(d.dest("C2"), "C2", "other channels unaffected");
        d.threads.lock().unwrap().insert("C1".into(), ("T7".into(), Instant::now() - THREAD_FOR));
        assert_eq!(d.dest("C1"), "C1", "an old mention: back to the channel");
        assert_eq!(d.at("C1", "T7/55"), ("T7".to_string(), "55"), "a draft stays where it was posted");
        assert_eq!(d.at("C1", "55"), ("C1".to_string(), "55"));
        // Discord's own example id: 175928847299117063 was made at 1462015105796 ms.
        assert!(snowflake_at(1_462_015_105) <= 175928847299117063 && 175928847299117063 < snowflake_at(1_462_015_106));
    }

    /// #381: an interaction's callback path holds its token (it can post as the app for 15 minutes): a failed callback
    /// says which call failed without it, whether Discord answered or couldn't be reached.
    #[tokio::test]
    async fn an_interaction_token_stays_out_of_errors() {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        tokio::spawn(async move {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            while let Ok((mut s, _)) = l.accept().await {
                let _ = s.read(&mut [0; 4096]).await;
                let _ = s.write_all(b"HTTP/1.1 500 Internal Server Error\r\nContent-Length: 4\r\nConnection: close\r\n\r\noops").await;
            }
        });
        let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
        let mut d = Discord::new("t").unwrap();
        for base in [format!("http://{addr}"), format!("http://{closed}")] {
            d.base = base;
            let e = d.api(reqwest::Method::POST, "/interactions/77/SECRET-TOKEN/callback", Some(json!({"type": 4, "data": {}}))).await.unwrap_err();
            let e = format!("{e:#}");
            assert!(!e.contains("SECRET-TOKEN") && e.contains("/interactions/77/"), "{e}");
        }
    }

    #[test]
    fn filters_messages() {
        let dm = json!({"content":" hey ","author":{"id":"1","username":"w"},"channel_id":"9"});
        assert_eq!(message_for_bot(&dm, "B").as_deref(), Some("hey"));
        let guild_mention = json!({"content":"<@B> status?","guild_id":"G","author":{"id":"1"},"mentions":[{"id":"B"}]});
        assert_eq!(message_for_bot(&guild_mention, "B").as_deref(), Some("status?"));
        let nick_mention = json!({"content":"<@!B> hi","guild_id":"G","author":{"id":"1"},"mentions":[{"id":"B"}]});
        assert_eq!(message_for_bot(&nick_mention, "B").as_deref(), Some("hi"));
        let chatter = json!({"content":"lunch?","guild_id":"G","author":{"id":"1"},"mentions":[]});
        assert_eq!(message_for_bot(&chatter, "B"), None);
        let voice = json!({"content":"","author":{"id":"1"},"attachments":[{"filename":"voice-message.ogg","content_type":"audio/ogg; codecs=opus","size":9,"url":"https://cdn.discordapp.com/v.ogg"}]});
        assert_eq!(message_for_bot(&voice, "B").as_deref(), Some(""));
        assert_eq!(files_of(&voice)[0].mime, "audio/ogg");
        let bot = json!({"content":"beep","author":{"id":"2","bot":true}});
        assert_eq!(message_for_bot(&bot, "B"), None);
    }
}
