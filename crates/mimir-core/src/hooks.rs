//! Webhooks out (Settings → Webhooks out): a small signed JSON to one address when something happens, for Home
//! Assistant, ntfy or n8n. Signed like the calls Mimir takes (`X-Hub-Signature-256: sha256=<hmac>`), sent through the
//! outbox (kind "webhook", the address as its `ext`), so a failed send is tried again. Message text only if asked.

use crate::db::{Db, Outgoing};
use serde_json::{Value, json};
use std::time::Duration;

/// The keychain entry the bodies are signed with.
pub const SECRET: &str = "webhook_out_secret";
/// Every event, in the order Settings shows them.
pub const EVENTS: [&str; 4] = ["routine_finished", "routine_failed", "approval_waiting", "reply_sent"];

pub enum Event<'a> {
    RoutineFinished { routine: i64, text: &'a str },
    RoutineFailed { routine: i64, error: &'a str },
    Approval { id: i64, tool: &'a str, summary: &'a str },
    Reply { text: &'a str },
}

/// Settings: the address, which events, whether the text goes too.
pub fn settings(db: &Db) -> (Option<String>, Vec<String>, bool) {
    let get = |k| db.setting(k).ok().flatten().filter(|v| !v.is_empty());
    let events = get("webhook_out_events").map(|v| v.split(',').map(String::from).collect()).unwrap_or_default();
    (get("webhook_out_url"), events, get("webhook_out_text").as_deref() == Some("on"))
}

/// The body for an event, or None when it isn't one to send.
pub fn body(db: &Db, bot: i64, chat: i64, ev: &Event) -> Option<(String, String)> {
    let (_, events, with_text) = settings(db);
    let (name, routine, summary, text, hash) = match ev {
        Event::RoutineFinished { routine, text } => ("routine_finished", Some(*routine), format!("Routine #{routine} finished"), *text, "#inbox".to_string()),
        Event::RoutineFailed { routine, error } => ("routine_failed", Some(*routine), format!("Routine #{routine} failed"), *error, "#inbox".to_string()),
        Event::Approval { id, tool, summary } => ("approval_waiting", None, format!("An approval is waiting: {tool}"), *summary, format!("#approval-{id}")),
        Event::Reply { text } => ("reply_sent", None, "A reply was sent".to_string(), *text, "#inbox".to_string()),
    };
    if !events.iter().any(|e| e == name) {
        return None;
    }
    let bot_name = db.bot(bot).map(|b| b.name).unwrap_or_default();
    let chat_title = db.chats().unwrap_or_default().into_iter().find(|c| c.chat_id == chat).map(|c| c.title);
    let link = db.setting("public_url").ok().flatten().map(|u| format!("{}/{hash}", u.trim_end_matches('/')));
    let mut b = json!({
        "event": name, "at": crate::db::now(), "summary": summary, "link": link, "routine": routine,
        "bot": {"id": bot, "name": bot_name}, "chat": {"id": chat, "title": chat_title},
    });
    if with_text {
        // A chart as its one line: the cut never lands in its numbers, and nobody's sent a chart line. Then secrets masked,
        // and a words rule's words blanked: a webhook goes outside Mimir, from any chat.
        b["text"] = Value::from(crate::tools::truncate(&crate::tools::blank_words(db, &crate::redact::mask(db, &crate::chart::words(text)).text), 4_000));
    }
    Some((name.into(), b.to_string()))
}

/// Kept in the outbox and sent now (in the background) if it's one of the chosen events. Never fails what called it.
pub fn fire(db: &Db, bot: i64, chat: i64, ev: Event) {
    let Some(url) = settings(db).0 else { return };
    let Some((_, body)) = body(db, bot, chat, &ev) else { return };
    let id = match db.outbox_add(bot, chat, "webhook", &url, None, &body, "[]", "[]", None) {
        Ok(id) => id,
        Err(e) => return eprintln!("webhook out: {e:#}"),
    };
    // Not in an async runtime (a test, a CLI): the scheduler's next pass sends it.
    if let Ok(rt) = tokio::runtime::Handle::try_current() {
        let (db, o) = (db.clone(), Outgoing { id, chat_id: chat, kind: "webhook".into(), ext: url, draft: None, text: body, rows: "[]".into(), files: "[]".into(), run_id: None, sent: 0 });
        rt.spawn(async move { send(&db, &o).await });
    }
}

/// The signature header's value for a body: None when no secret is set. A secret that's set but can't be read (a locked
/// keychain) is an error, so the send fails and is tried again rather than going out unsigned.
pub fn signature(body: &str) -> anyhow::Result<Option<String>> {
    sign(crate::host::secret_try_get(SECRET), body)
}

fn sign(secret: anyhow::Result<Option<String>>, body: &str) -> anyhow::Result<Option<String>> {
    let Some(s) = secret.map_err(|e| anyhow::anyhow!("couldn't read the signing secret, so nothing was sent unsigned: {e:#}"))? else { return Ok(None) };
    Ok(Some(format!("sha256={}", crate::events::hex(&crate::events::hmac(s.as_bytes(), body.as_bytes())))))
}

pub async fn post(url: &str, body: &str) -> anyhow::Result<()> {
    post_signed(url, body, signature(body)?).await
}

/// Delivered only on a 2xx. Redirects aren't followed (the body is signed for this address): one says the host it
/// points to, not the whole address, which may carry a token.
async fn post_signed(url: &str, body: &str, sig: Option<String>) -> anyhow::Result<()> {
    let http = reqwest::Client::builder().timeout(Duration::from_secs(15)).redirect(reqwest::redirect::Policy::none()).build()?;
    let event = serde_json::from_str::<Value>(body).ok().and_then(|v| v["event"].as_str().map(String::from)).unwrap_or_default();
    let mut req = http.post(url).header("content-type", "application/json").header("x-mimir-event", event).body(body.to_string());
    if let Some(sig) = sig {
        req = req.header("x-hub-signature-256", sig);
    }
    // The address can hold a key (a Home Assistant webhook's id): kept out of errors and the log.
    let res = req.send().await.map_err(|e| e.without_url())?;
    let status = res.status();
    if status.is_redirection() {
        let to = res.headers().get(reqwest::header::LOCATION).and_then(|l| l.to_str().ok()).and_then(|l| res.url().join(l).ok()).and_then(|u| u.host_str().map(String::from));
        match to {
            Some(host) => anyhow::bail!("answered {status}: the address redirects to {host}; use that address instead"),
            None => anyhow::bail!("answered {status} (a redirect); use the address it redirects to instead"),
        }
    }
    if !status.is_success() {
        anyhow::bail!("answered {status}");
    }
    Ok(())
}

/// One from the outbox: gone once the address took it (any 2xx), else tried again later.
pub async fn send(db: &Db, o: &Outgoing) {
    settle(db, o, post(&o.ext, &o.text).await);
}

fn settle(db: &Db, o: &Outgoing, sent: anyhow::Result<()>) {
    let r = match sent {
        Ok(()) => db.outbox_sent(o.id),
        Err(e) => {
            eprintln!("webhook out to {} failed: {e:#}", crate::redact::site(&o.ext));
            db.outbox_failed(o.id, &format!("{e:#}"), 0).map(|_| ())
        }
    };
    if let Err(e) = r {
        eprintln!("webhook out: {e:#}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_chosen_events_and_no_text_unless_asked() {
        let p = std::env::temp_dir().join(format!("mimir-hooks-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&p);
        let db = Db::open(&p).unwrap();
        let ev = Event::RoutineFailed { routine: 7, error: "the secret plan" };
        assert!(body(&db, 1, 0, &ev).is_none(), "nothing chosen");
        db.set_setting("webhook_out_events", "routine_failed,approval_waiting").unwrap();
        db.set_setting("public_url", "https://bots.example/").unwrap();
        let (name, b) = body(&db, 1, 0, &ev).unwrap();
        let v: Value = serde_json::from_str(&b).unwrap();
        assert_eq!((name.as_str(), v["routine"].as_i64(), v["link"].as_str()), ("routine_failed", Some(7), Some("https://bots.example/#inbox")));
        assert!(!b.contains("secret plan"), "no text unless asked: {b}");
        assert!(body(&db, 1, 0, &Event::Reply { text: "hi" }).is_none());
        db.set_setting("webhook_out_text", "on").unwrap();
        let (_, b) = body(&db, 1, 0, &Event::Approval { id: 3, tool: "email_send", summary: "Send it" }).unwrap();
        let v: Value = serde_json::from_str(&b).unwrap();
        assert_eq!((v["text"].as_str(), v["link"].as_str()), (Some("Send it"), Some("https://bots.example/#approval-3")));
        // A words rule's words don't leave in it, from your own chat too.
        crate::tools::set_target_rules(&db, &[crate::tools::TargetRule { kind: "words".into(), pattern: "Project Falcon".into(), action: "deny".into() }]).unwrap();
        let (_, b) = body(&db, 1, crate::host::LOCAL_CHAT, &Event::Approval { id: 4, tool: "email_send", summary: "Mail about project-falcon to Sam" }).unwrap();
        assert_eq!(serde_json::from_str::<Value>(&b).unwrap()["text"], "Mail about •••• to Sam");
        // Queued for the scheduler when there's no async runtime to send it now.
        db.set_setting("webhook_out_url", "http://127.0.0.1:9/hook").unwrap();
        fire(&db, 1, 0, Event::RoutineFailed { routine: 7, error: "x" });
        let left = db.outbox_take(1, crate::db::now() + crate::db::OUTBOX_STALE + 1).unwrap();
        assert!(left.iter().any(|o| o.kind == "webhook" && o.ext == "http://127.0.0.1:9/hook"));
    }

    /// A one-shot HTTP server answering `head` (status line and headers) to every request; counts the requests.
    async fn answering(head: &'static str) -> (String, std::sync::Arc<std::sync::atomic::AtomicUsize>) {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let (addr, hits) = (l.local_addr().unwrap(), std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0)));
        let count = hits.clone();
        tokio::spawn(async move {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            while let Ok((mut s, _)) = l.accept().await {
                let mut buf = vec![0u8; 65536];
                let _ = s.read(&mut buf).await;
                count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let _ = s.write_all(format!("{head}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").as_bytes()).await;
            }
        });
        (format!("http://{addr}/hook"), hits)
    }

    #[tokio::test]
    async fn a_redirect_is_not_delivered_and_says_where_to() {
        let p = std::env::temp_dir().join(format!("mimir-hooks-301-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&p);
        let db = Db::open(&p).unwrap();
        let (url, _) = answering("HTTP/1.1 301 Moved Permanently\r\nLocation: https://ntfy.example/mytopic?auth=s3cret").await;
        let id = db.outbox_add(1, 0, "webhook", &url, None, "{}", "[]", "[]", None).unwrap();
        let o = Outgoing { id, chat_id: 0, kind: "webhook".into(), ext: url.clone(), draft: None, text: "{}".into(), rows: "[]".into(), files: "[]".into(), run_id: None, sent: 0 };
        let r = post_signed(&url, "{}", None).await;
        let e = format!("{:#}", r.as_ref().unwrap_err());
        assert!(e.contains("redirects to ntfy.example") && !e.contains("s3cret"), "{e}");
        settle(&db, &o, r);
        let left = db.outbox_take(1, crate::db::now() + crate::db::OUTBOX_STALE + 1).unwrap();
        assert!(left.iter().any(|x| x.id == id), "kept in the outbox to try again");
        // Any 2xx is delivered.
        let (ok, _) = answering("HTTP/1.1 204 No Content").await;
        post_signed(&ok, "{}", None).await.unwrap();
    }

    /// A webhook's address can be its key (Home Assistant's /api/webhook/<id>): a failed send doesn't carry it on.
    #[tokio::test]
    async fn the_address_stays_out_of_errors() {
        let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
        let e = format!("{:#}", post_signed(&format!("http://{closed}/api/webhook/HOOK-ID"), "{}", None).await.unwrap_err());
        assert!(!e.contains("HOOK-ID"), "{e}");
    }

    #[tokio::test]
    async fn never_unsigned_when_the_secret_cant_be_read() {
        // Set but unreadable (a locked keychain): no body goes out, and the send fails so it's tried again.
        let e = sign(Err(anyhow::anyhow!("keychain locked")), "{}").unwrap_err();
        assert!(format!("{e:#}").contains("signing secret"), "{e:#}");
        // None set: unsigned is fine. Set: signed.
        assert_eq!(sign(Ok(None), "{}").unwrap(), None);
        assert!(sign(Ok(Some("k".into())), "{}").unwrap().unwrap().starts_with("sha256="));
    }
}
