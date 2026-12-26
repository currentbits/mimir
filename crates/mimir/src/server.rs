//! `mimir server`: the self-hosted mode. Runs every bot 24/7 and serves the web UI plus
//! `POST /api/<cmd>` (the same commands the desktop app uses), behind an admin token, and an OpenAI-compatible
//! `/v1/chat/completions` whose tokens each reach one bot.
//! Put it behind a TLS proxy (Caddy/Traefik) for anything beyond localhost.

use anyhow::{Context, Result};
use axum::extract::{DefaultBodyLimit, Path, Query, Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Extension, Json, Router};
use mimir_core::db::Db;
use mimir_core::host::{DbSecrets, Host};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use tower_http::compression::CompressionLayer;
use tower_http::cors::{Any, CorsLayer};
use tower_http::services::{ServeDir, ServeFile};

#[derive(Clone)]
struct App {
    host: Arc<Host>,
    token: Arc<String>,
    push: Arc<crate::web_push::Push>,
}

/// MIMIR_ADMIN_TOKEN, else one generated on first run and kept in the database.
pub fn admin_token(db: &Db) -> Result<(String, bool)> {
    if let Ok(t) = std::env::var("MIMIR_ADMIN_TOKEN")
        && !t.trim().is_empty()
    {
        // It's the only lock on the server: a short one can be guessed.
        if t.trim().len() < 24 {
            anyhow::bail!("MIMIR_ADMIN_TOKEN is too short: use at least 24 characters (for example `openssl rand -hex 24`)");
        }
        return Ok((t.trim().to_string(), false));
    }
    if let Some(t) = db.setting("admin_token")? {
        return Ok((t, false));
    }
    let t = mimir_core::random_hex(24)?;
    db.set_setting("admin_token", &t)?;
    Ok((t, true))
}

/// Constant-time so the token can't be guessed byte by byte from response timing.
fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn bearer(headers: &HeaderMap) -> Option<&str> {
    headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()).and_then(|v| v.strip_prefix("Bearer "))
}

fn authorized(headers: &HeaderMap, token: &str) -> bool {
    bearer(headers).is_some_and(|t| same(t, token))
}

/// Runs before the request body is read, so without the token nothing big is accepted.
async fn require_token(State(app): State<App>, req: axum::extract::Request, next: axum::middleware::Next) -> Response {
    if !authorized(req.headers(), &app.token) {
        return (StatusCode::UNAUTHORIZED, Json(json!({"error": "wrong or missing admin token"}))).into_response();
    }
    next.run(req).await
}

/// The bot a chat API token reaches, and the token's own chat (set by `require_chat_token`).
#[derive(Clone, Copy)]
struct ChatBot(i64, i64);

/// Errors the way OpenAI's API words them, so clients show the message.
fn oai_error(status: StatusCode, message: &str) -> Response {
    (status, Json(json!({"error": {"message": message, "type": "invalid_request_error"}}))).into_response()
}

/// The chat API takes its own tokens, each for one bot; the admin token isn't one of them. Checked before the body
/// is read, like the admin API.
async fn require_chat_token(State(app): State<App>, mut req: Request, next: Next) -> Response {
    match bearer(req.headers()).and_then(|t| mimir_core::host::chat_token_bot(&app.host.db, t)) {
        Some((bot, chat)) => {
            req.extensions_mut().insert(ChatBot(bot, chat));
            next.run(req).await
        }
        None => oai_error(StatusCode::UNAUTHORIZED, "wrong or missing token: make one under Settings, Chat API"),
    }
}

/// The text of the last user message: a string, or the text parts of a list of parts.
fn last_user_text(req: &Value) -> String {
    let Some(m) = req["messages"].as_array().and_then(|m| m.iter().rev().find(|m| m["role"] == "user")) else { return String::new() };
    match &m["content"] {
        Value::String(s) => s.clone(),
        Value::Array(parts) => parts.iter().filter_map(|p| p["text"].as_str()).collect::<Vec<_>>().join("\n"),
        _ => String::new(),
    }
}

/// OpenAI-compatible chat for Shortcuts, Home Assistant and the like: one bot, in the token's own chat. Mimir keeps
/// the conversation itself, so only the last user message is the turn; the rest of `messages` is ignored.
async fn chat_completions(State(app): State<App>, Extension(ChatBot(bot, chat)): Extension<ChatBot>, body: axum::body::Bytes) -> Response {
    let req: Value = match serde_json::from_slice(&body) {
        Ok(v) => v,
        Err(e) => return oai_error(StatusCode::BAD_REQUEST, &format!("bad request body: {e}")),
    };
    let text = last_user_text(&req);
    if text.trim().is_empty() {
        return oai_error(StatusCode::BAD_REQUEST, "no user message to answer");
    }
    // Whoever holds the token isn't necessarily the person: at the bot's monthly budget they wait, like a guest, told
    // the way the API tells other limits (429), so a program can tell.
    if let Ok(true) = app.host.db.budget_reached(bot, mimir_core::db::now()) {
        return oai_error(StatusCode::TOO_MANY_REQUESTS, mimir_core::say::tr("I've used this month's share, sorry. I'm back on the 1st, or sooner if the person who runs me allows more."));
    }
    let reply = match app.host.call("send_local", &json!({"bot_id": bot, "chat_id": chat, "text": text})).await {
        Ok(Value::String(s)) => s,
        Ok(v) => v.to_string(),
        Err(e) => return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({"error": {"message": format!("{e:#}"), "type": "server_error"}}))).into_response(),
    };
    let model = app.host.db.bot(bot).map(|b| b.name).unwrap_or_default();
    let (id, created) = (format!("chatcmpl-{}", mimir_core::random_hex(12).unwrap_or_default()), mimir_core::db::now());
    // ponytail: the whole reply as one chunk once it's done; real token streaming if a client needs it
    if req["stream"] == true {
        let chunk = |delta: Value, finish: Value| {
            format!("data: {}\n\n", json!({"id": id, "object": "chat.completion.chunk", "created": created, "model": model, "choices": [{"index": 0, "delta": delta, "finish_reason": finish}]}))
        };
        let body = chunk(json!({"role": "assistant", "content": reply}), Value::Null) + &chunk(json!({}), json!("stop")) + "data: [DONE]\n\n";
        return ([(header::CONTENT_TYPE, "text/event-stream")], body).into_response();
    }
    Json(json!({
        "id": id, "object": "chat.completion", "created": created, "model": model,
        "choices": [{"index": 0, "message": {"role": "assistant", "content": reply}, "finish_reason": "stop"}],
        "usage": {"prompt_tokens": 0, "completion_tokens": 0, "total_tokens": 0},
    }))
    .into_response()
}

/// The one "model" a token reaches: its bot. Clients ask for this to check the connection.
async fn models(State(app): State<App>, Extension(ChatBot(bot, _)): Extension<ChatBot>) -> Response {
    let name = app.host.db.bot(bot).map(|b| b.name).unwrap_or_default();
    Json(json!({"object": "list", "data": [{"id": name, "object": "model", "created": 0, "owned_by": "mimir"}]})).into_response()
}

/// A routine's webhook (Routines → When called). No admin token: its own secret, as the bearer token or an HMAC of the
/// body in X-Hub-Signature-256 (how GitHub signs; X-Signature-256 too). A `github:` routine takes only its events
/// (X-GitHub-Event); others get 200 without a run, so GitHub doesn't show them as failed.
async fn hook(State(app): State<App>, Path(id): Path<i64>, headers: HeaderMap, body: axum::body::Bytes) -> Response {
    let sig = ["x-hub-signature-256", "x-signature-256"].iter().find_map(|h| headers.get(*h)).and_then(|v| v.to_str().ok());
    let event = headers.get("x-github-event").and_then(|v| v.to_str().ok());
    match mimir_core::events::webhook(&app.host.db, id, bearer(&headers), sig, event, &body) {
        Ok(true) => (StatusCode::ACCEPTED, Json(json!({"ok": true}))).into_response(),
        Ok(false) => (StatusCode::OK, Json(json!({"ok": true, "ignored": "not an event this routine waits for"}))).into_response(),
        Err(mimir_core::events::Refused::Paused) => (StatusCode::CONFLICT, Json(json!({"error": "this routine is paused"}))).into_response(),
        Err(mimir_core::events::Refused::Repeat) => (StatusCode::CONFLICT, Json(json!({"error": "this call was already received"}))).into_response(),
        Err(mimir_core::events::Refused::Secret) => (StatusCode::UNAUTHORIZED, Json(json!({"error": "wrong or missing secret"}))).into_response(),
    }
}

/// Allow or Deny tapped on a phone notification (sw.js). No admin token: the push carried a token for exactly that
/// approval, action and device (`Push::act`). Not for other sites' pages: this route has no CORS (so a cross-site
/// fetch with JSON is stopped at its preflight), it takes JSON only (no form or plain-text post gets through), and a
/// browser that says the call comes from another site is turned away. Every refusal is the same answer.
async fn push_act(State(app): State<App>, headers: HeaderMap, body: axum::body::Bytes) -> Response {
    let json = headers.get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).is_some_and(|v| v.starts_with("application/json"));
    let elsewhere = headers.get("sec-fetch-site").is_some_and(|v| v != "same-origin");
    let req: Value = serde_json::from_slice(&body).unwrap_or_default();
    let acted = match (req["d"].as_str(), req["id"].as_i64(), req["a"].as_str(), req["exp"].as_i64(), req["sig"].as_str()) {
        (Some(d), Some(id), Some(a), Some(exp), Some(sig)) if json && !elsewhere => app.push.act(d, id, a, exp, sig),
        _ => crate::web_push::Acted::Refused,
    };
    match acted {
        crate::web_push::Acted::Allowed => Json(json!({"done": "allowed"})).into_response(),
        crate::web_push::Acted::Denied => Json(json!({"done": "denied"})).into_response(),
        crate::web_push::Acted::Answered => Json(json!({"done": "answered"})).into_response(),
        crate::web_push::Acted::Refused => (StatusCode::FORBIDDEN, Json(json!({"error": "refused"}))).into_response(),
    }
}

async fn card(State(app): State<App>, Path(key): Path<String>) -> Response {
    match mimir_core::ext::card_page(&app.host.db, &key) {
        Some((html, csp)) => match HeaderValue::from_str(&csp) {
            Ok(csp) => ([(header::CONTENT_TYPE, HeaderValue::from_static("text/html; charset=utf-8")), (header::CONTENT_SECURITY_POLICY, csp)], html).into_response(),
            Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
        },
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

/// Meta's check when WhatsApp's webhook is set up (the verify token is the bot's phone number id).
async fn whatsapp_verify(Query(q): Query<std::collections::HashMap<String, String>>) -> Response {
    let get = |k: &str| q.get(k).map(String::as_str).unwrap_or("");
    match mimir_core::whatsapp::verify(get("hub.mode"), get("hub.verify_token"), get("hub.challenge")) {
        Some(c) => c.into_response(),
        None => StatusCode::FORBIDDEN.into_response(),
    }
}

/// WhatsApp's messages for the bots. No admin token: each call is signed with the Meta app's secret.
async fn whatsapp(headers: HeaderMap, body: axum::body::Bytes) -> StatusCode {
    let sig = headers.get("x-hub-signature-256").and_then(|v| v.to_str().ok());
    match mimir_core::whatsapp::webhook(sig, &body) {
        mimir_core::whatsapp::Hooked::Taken => StatusCode::OK,
        mimir_core::whatsapp::Hooked::Unsigned => StatusCode::UNAUTHORIZED,
        // A bot here whose listener is still starting: Meta sends it again later instead of it being lost.
        mimir_core::whatsapp::Hooked::Later => StatusCode::SERVICE_UNAVAILABLE,
    }
}

async fn api(State(app): State<App>, Path(cmd): Path<String>, body: axum::body::Bytes) -> Response {
    let args: Value = if body.is_empty() {
        json!({})
    } else {
        match serde_json::from_slice(&body) {
            Ok(v) => v,
            Err(e) => return (StatusCode::BAD_REQUEST, Json(json!({"error": format!("bad request body: {e}")}))).into_response(),
        }
    };
    let result = if cmd.starts_with("web_push_") {
        app.push.call(&cmd, &args).await
    } else {
        app.host.call(&cmd, &args).await
    };
    match result {
        Ok(v) => Json(v).into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, Json(json!({"error": format!("{e:#}")}))).into_response(),
    }
}

/// Every response: the web UI can't be framed by another site (clickjacking an Approve button), loads only its own
/// scripts, and browsers don't guess content types. The microphone is for the app's own page (dictation), never a
/// frame in it; the camera and location for nobody.
async fn harden(req: Request, next: Next) -> Response {
    let asset = req.uri().path().starts_with("/assets/");
    let card = req.uri().path().starts_with("/card/");
    let mut r = next.run(req).await;
    // Vite names each built file after its content, so a browser may keep one forever. Not a missing one, which the
    // fallback answers with index.html.
    let keep = asset && r.status().is_success() && r.headers().get(header::CONTENT_TYPE).is_none_or(|t| !t.as_bytes().starts_with(b"text/html"));
    let h = r.headers_mut();
    // A card brings its own CSP (sandboxed, framed by the app only).
    if !card {
        h.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
        h.insert(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static("default-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; frame-ancestors 'none'; base-uri 'none'; form-action 'none'"),
        );
    }
    // A tool server's card gets nothing (its frame has no `allow` either).
    h.insert("permissions-policy", HeaderValue::from_static(if card { "microphone=(), camera=(), geolocation=()" } else { "microphone=(self), camera=(), geolocation=()" }));
    h.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    h.insert(header::REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
    // Anything else, nothing a browser or a proxy in between should keep: index.html updates with the server, and
    // answers are private.
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static(if keep { "public, max-age=31536000, immutable" } else { "no-store" }));
    r
}

fn ui_dir() -> Option<PathBuf> {
    let candidates = [std::env::var("MIMIR_UI_DIR").ok(), Some("ui/dist".into()), Some("/app/ui".into())];
    candidates.into_iter().flatten().map(PathBuf::from).find(|d| d.join("index.html").is_file())
}

/// Every route but the web UI's files.
fn routes(state: App) -> Router {
    Router::new()
        // Photos and files dropped into the chat are sent base64 (up to 20 MB as files); the token is checked first.
        .route(
            "/api/{cmd}",
            post(api).layer(DefaultBodyLimit::max(32 * 1024 * 1024)).route_layer(axum::middleware::from_fn_with_state(state.clone(), require_token)),
        )
        .route("/v1/chat/completions", post(chat_completions).route_layer(axum::middleware::from_fn_with_state(state.clone(), require_chat_token)))
        .route("/v1/models", get(models).route_layer(axum::middleware::from_fn_with_state(state.clone(), require_chat_token)))
        .route("/hook/{id}", post(hook).layer(DefaultBodyLimit::max(256 * 1024)))
        .route("/whatsapp", get(whatsapp_verify).post(whatsapp).layer(DefaultBodyLimit::max(1024 * 1024)))
        // A tool server's card (MCP Apps): no token (an iframe can't send one); its key is the lock.
        .route("/card/{key}", get(card))
        .route("/healthz", get(|| async { "ok" }))
        // Token auth (no cookies), so any origin may call it: the desktop app in remote mode needs this.
        .layer(CorsLayer::new().allow_origin(Any).allow_methods([Method::GET, Method::POST]).allow_headers([header::AUTHORIZATION, header::CONTENT_TYPE]))
        // After the CORS layer, so outside it: only the app's own service worker calls this.
        .route("/push/act", post(push_act).layer(DefaultBodyLimit::max(1024)))
        .with_state(state)
}

pub async fn run(db: Db, home: PathBuf, listen: &str) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        // The database holds memories and channel tokens: owner-only.
        let _ = std::fs::set_permissions(home.join("mimir.db"), std::fs::Permissions::from_mode(0o600));
    }
    let (token, fresh) = admin_token(&db)?;
    // For `mimir doctor`: whether it answers beyond this machine.
    db.set_setting("server_listen", listen)?;
    mimir_core::whatsapp::serve_webhook();
    let host = Arc::new(Host::new(db.clone(), home, Arc::new(DbSecrets(db)), tokio::runtime::Handle::current(), "server"));
    host.restart_all();

    let push = Arc::new(crate::web_push::Push::new(host.db.clone(), &token));
    tokio::spawn(push.clone().run());
    let mut app = routes(App { host, token: Arc::new(token.clone()), push });
    match ui_dir() {
        Some(dir) => {
            eprintln!("serving web UI from {}", dir.display());
            app = app.fallback_service(ServeDir::new(&dir).fallback(ServeFile::new(dir.join("index.html"))));
        }
        None => eprintln!("web UI not found (set MIMIR_UI_DIR to ui/dist); serving the API only"),
    }

    let app = app.layer(CompressionLayer::new()).layer(axum::middleware::from_fn(harden));
    let listener = tokio::net::TcpListener::bind(listen).await.with_context(|| format!("can't listen on {listen}"))?;
    eprintln!("mimir server on http://{listen}");
    if fresh {
        // Not the token itself: logs are kept and shipped where the token shouldn't go.
        eprintln!("made an admin token: run `mimir admin-token` to see it");
    }
    axum::serve(listener, app).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_check() {
        let mut h = HeaderMap::new();
        assert!(!authorized(&h, "abc"));
        h.insert(header::AUTHORIZATION, "Bearer abc".parse().unwrap());
        assert!(authorized(&h, "abc"));
        assert!(!authorized(&h, "abd"));
        assert!(!authorized(&h, "abcd"));
        h.insert(header::AUTHORIZATION, "abc".parse().unwrap());
        assert!(!authorized(&h, "abc"), "Bearer prefix required");
    }

    /// The headers every answer carries: dictation's microphone for the app's page only, never a card's frame.
    #[tokio::test]
    async fn hardened_headers() {
        let app = Router::new().route("/", get(|| async { "page" })).route("/card/{key}", get(|| async { "card" })).layer(axum::middleware::from_fn(harden));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let at = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await });
        let get = |path: &'static str| async move { reqwest::get(format!("http://{at}{path}")).await.unwrap().headers().clone() };
        let (page, card) = (get("/").await, get("/card/k").await);
        assert_eq!(page["permissions-policy"], "microphone=(self), camera=(), geolocation=()");
        assert_eq!(card["permissions-policy"], "microphone=(), camera=(), geolocation=()");
        assert_eq!(page["x-frame-options"], "DENY");
        assert!(card.get("x-frame-options").is_none(), "a card is framed by the app");
    }

    #[tokio::test]
    async fn a_phone_tap_needs_its_token_and_no_other_site_can_send_one() {
        let home = std::env::temp_dir().join(format!("mimir-push-act-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).unwrap();
        let db = Db::open(&home.join("mimir.db")).unwrap();
        let host = Arc::new(Host::new(db.clone(), home.clone(), Arc::new(DbSecrets(db.clone())), tokio::runtime::Handle::current(), "server"));
        let push = Arc::new(crate::web_push::Push::new(db.clone(), "admin-token-for-this-test-only"));
        let endpoint = json!({"endpoint": "https://fcm.googleapis.com/fcm/send/x", "details": true,
            "keys": {"p256dh": "BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4", "auth": "BTBZMqHH6r4Tts7J_aSIgg"}});
        push.call("web_push_subscribe", &endpoint).await.unwrap();
        push.call("web_push_prefs", &endpoint).await.unwrap();
        let id = db.approval_create(1, 0, "calendar_create", "Add to your calendar: Fri, \"Swim\"", 300, "rule", None).unwrap();
        let act = push.pass().unwrap().remove(0).1.body.unwrap()["act"].clone();
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/push/act", l.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(l, routes(App { host, token: Arc::new("admin-token-for-this-test-only".into()), push })).await });
        let c = reqwest::Client::new();
        let body = |sig: &str| json!({"d": act["d"], "id": id, "a": "allow", "exp": act["exp"], "sig": sig}).to_string();
        // Another site's page: its preflight gets no CORS answer, and a simple or cross-site post is refused unread.
        let pre = c.request(Method::OPTIONS, &url).header("Origin", "https://elsewhere.example").header("Access-Control-Request-Method", "POST")
            .header("Access-Control-Request-Headers", "content-type").send().await.unwrap();
        assert!(pre.headers().get("access-control-allow-origin").is_none());
        let api = c.request(Method::OPTIONS, url.replace("/push/act", "/api/info")).header("Origin", "https://elsewhere.example")
            .header("Access-Control-Request-Method", "POST").send().await.unwrap();
        assert!(api.headers().get("access-control-allow-origin").is_some(), "the API keeps its CORS");
        let sig = act["allow"].as_str().unwrap();
        let send = |ct: &'static str, site: Option<&'static str>, b: String| {
            let mut r = c.post(&url).header("Content-Type", ct).body(b);
            if let Some(s) = site {
                r = r.header("Sec-Fetch-Site", s);
            }
            async move { r.send().await.unwrap() }
        };
        for r in [send("text/plain", None, body(sig)).await, send("application/json", Some("cross-site"), body(sig)).await,
            send("application/json", Some("same-site"), body(sig)).await, send("application/json", None, body("AAAA")).await] {
            assert_eq!(r.status(), StatusCode::FORBIDDEN);
            assert_eq!(r.json::<Value>().await.unwrap(), json!({"error": "refused"}), "one answer for every refusal");
        }
        assert_eq!(send("application/json", None, format!("{:2000}", body(sig))).await.status(), StatusCode::PAYLOAD_TOO_LARGE);
        assert_eq!(db.approval_status(id).unwrap(), "pending");
        // The service worker's own call, no admin token: allowed once; again, already answered.
        let r = send("application/json", Some("same-origin"), body(sig)).await;
        assert_eq!(r.json::<Value>().await.unwrap(), json!({"done": "allowed"}));
        assert_eq!(db.approval_status(id).unwrap(), "approved");
        assert_eq!(send("application/json", Some("same-origin"), body(sig)).await.json::<Value>().await.unwrap(), json!({"done": "answered"}));
        let _ = std::fs::remove_dir_all(&home);
    }

    #[tokio::test]
    async fn at_its_monthly_budget_the_chat_api_answers_429_with_the_reason() {
        let home = std::env::temp_dir().join(format!("mimir-api-budget-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).unwrap();
        let db = Db::open(&home.join("mimir.db")).unwrap();
        let host = Arc::new(Host::new(db.clone(), home.clone(), Arc::new(DbSecrets(db.clone())), tokio::runtime::Handle::current(), "server"));
        let token = host.call("chat_token_add", &json!({"bot_id": 1, "name": "Speaker"})).await.unwrap().as_str().unwrap().to_string();
        let run = db.run_start(1, 0, "message", None, "test").unwrap();
        db.run_finish(run, Ok(&mimir_core::db::Usage { tokens_in: 50, ..Default::default() })).unwrap();
        db.budget_set(&mimir_core::db::Scope::Bot(1), Some(mimir_core::db::Budget { unit: mimir_core::db::Unit::Tokens, amount: 10.0 })).unwrap();
        let push = Arc::new(crate::web_push::Push::new(db.clone(), "admin-token-for-this-test-only"));
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/v1/chat/completions", l.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(l, routes(App { host, token: Arc::new("admin-token-for-this-test-only".into()), push })).await });
        let r = reqwest::Client::new().post(&url).bearer_auth(&token).json(&json!({"messages": [{"role": "user", "content": "hi"}]})).send().await.unwrap();
        assert_eq!(r.status(), StatusCode::TOO_MANY_REQUESTS);
        assert!(r.json::<Value>().await.unwrap()["error"]["message"].as_str().unwrap().contains("this month's share"));
        assert!(db.hold("hold:budget:bot:1").unwrap().is_some(), "and Needs you asks");
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn last_user_message() {
        let req = json!({"messages": [{"role": "system", "content": "s"}, {"role": "user", "content": "first"}, {"role": "assistant", "content": "a"},
            {"role": "user", "content": [{"type": "text", "text": "lights"}, {"type": "image_url"}, {"type": "text", "text": "off"}]}]});
        assert_eq!(last_user_text(&req), "lights\noff");
        assert_eq!(last_user_text(&json!({"messages": [{"role": "user", "content": "hi"}]})), "hi");
        assert_eq!(last_user_text(&json!({"messages": [{"role": "system", "content": "s"}]})), "");
        assert_eq!(last_user_text(&json!({})), "");
    }
}
