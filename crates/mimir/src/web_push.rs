//! Phone and browser notifications: Web Push (RFC 8030), signed with VAPID (RFC 8292). A device that gave its keys gets
//! what it chose to hear about (approvals, failures, finished work), encrypted for it alone (RFC 8291, aes128gcm): the
//! push service sees that something went, when, and its size, never what it says. Without "Show details" that is one
//! generic line per kind ("A routine failed"); with it, the bot, the routine or chat and the first words, masked like
//! a webhook's. Allow / Deny on a short, low-risk ask carry a token for that approval, action and device, which
//! `/push/act` checks (`Push::act`). A device from before keys (an empty push) still gets one for approvals only. No
//! app token leaves Mimir, and the service worker keeps nothing.
use anyhow::{Context, Result, bail, ensure};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use mimir_core::{db::{Approval, Db, PushRun, now}, host::{DbSecrets, SecretStore}};
use reqwest::{StatusCode, Url};
use ring::{aead, agreement, digest, hmac, rand::{SecureRandom, SystemRandom}, signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair, KeyPair}};
use serde_json::{Value, json};
use std::{collections::{HashMap, HashSet}, sync::{Arc, Mutex}, time::Duration};

const KEY: &str = "web_push_key";
/// Signs the Allow / Deny tokens; its own key, so nothing else Mimir signs can pass for one.
const ACT_KEY: &str = "web_push_act_key";
const DEVICES: &str = "web_push_devices";
/// More new things than this at once become one summary.
const BURST: usize = 3;
/// Bad Allow / Deny tries for one device in `BAD_WINDOW` seconds before its every try is refused until it's over.
const BAD_TRIES: u32 = 20;
const BAD_WINDOW: i64 = 600;

fn parse_endpoint(raw: &str) -> Result<Url> {
    ensure!(raw.len() <= 2048, "Push address too long");
    let url = Url::parse(raw).context("Invalid push address")?;
    let host = url.host_str().unwrap_or_default();
    let known = matches!(host, "fcm.googleapis.com" | "updates.push.services.mozilla.com" | "web.push.apple.com")
        || host.ends_with(".notify.windows.com");
    ensure!(known && url.scheme() == "https" && url.port().is_none() && url.username().is_empty()
        && url.password().is_none() && url.fragment().is_none() && url.path().len() > 1, "Unsupported browser push service");
    Ok(url)
}

fn key(store: &DbSecrets) -> Result<EcdsaKeyPair> {
    let rng = SystemRandom::new();
    let bytes = match store.get(KEY) {
        Some(s) => B64.decode(s)?,
        None => {
            let bytes = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng)
                .map_err(|_| anyhow::anyhow!("Could not create push key"))?;
            store.set(KEY, &B64.encode(bytes.as_ref()))?;
            bytes.as_ref().to_vec()
        }
    };
    EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &bytes, &rng).map_err(|_| anyhow::anyhow!("Invalid push key"))
}

fn authorization(pair: &EcdsaKeyPair, url: &Url, contact: Option<&str>) -> Result<String> {
    let header = B64.encode(br#"{"typ":"JWT","alg":"ES256"}"#);
    let mut claims = json!({"aud":url.origin().ascii_serialization(), "exp":now() + 3600});
    if let Some(sub) = contact {
        claims["sub"] = json!(sub);
    }
    let body = format!("{header}.{}", B64.encode(claims.to_string()));
    let signature = pair.sign(&SystemRandom::new(), body.as_bytes()).map_err(|_| anyhow::anyhow!("Could not sign push request"))?;
    Ok(format!("vapid t={body}.{}, k={}", B64.encode(signature.as_ref()), B64.encode(pair.public_key().as_ref())))
}

/// A browser's base64url, with or without padding.
fn unb64(s: &str) -> Result<Vec<u8>> {
    B64.decode(s.trim_end_matches('=')).context("Invalid key")
}

/// The keys a browser gave with its subscription: a point on P-256 (65 bytes, uncompressed) and a 16-byte secret.
fn check_keys(p256dh: &str, auth: &str) -> Result<()> {
    let (point, secret) = (unb64(p256dh)?, unb64(auth)?);
    ensure!(point.len() == 65 && point[0] == 4 && secret.len() == 16, "This browser's push keys aren't valid");
    // Agreeing with it is how ring checks the point is on the curve.
    let mine = agreement::EphemeralPrivateKey::generate(&agreement::ECDH_P256, &SystemRandom::new()).map_err(|_| anyhow::anyhow!("Could not check push keys"))?;
    agreement::agree_ephemeral(mine, &agreement::UnparsedPublicKey::new(&agreement::ECDH_P256, &point), |_| ())
        .map_err(|_| anyhow::anyhow!("This browser's push keys aren't valid"))
}

fn mac(key: &[u8], parts: &[&[u8]]) -> hmac::Tag {
    let mut c = hmac::Context::with_key(&hmac::Key::new(hmac::HMAC_SHA256, key));
    for p in parts {
        c.update(p);
    }
    c.sign()
}

/// RFC 8291 §3.4 and RFC 8188, from the shared ECDH secret on: one record, nothing padded beyond the delimiter.
fn seal(ecdh: &[u8], as_public: &[u8], ua_public: &[u8], auth: &[u8], salt: &[u8; 16], plain: &[u8]) -> Result<Vec<u8>> {
    // What one 4096-byte push may carry (RFC 8291 §4).
    ensure!(plain.len() <= 3993, "Notification too long");
    let prk_key = mac(auth, &[ecdh]);
    let ikm = mac(prk_key.as_ref(), &[b"WebPush: info\0", ua_public, as_public, &[1]]);
    let prk = mac(salt, &[ikm.as_ref()]);
    let cek = mac(prk.as_ref(), &[b"Content-Encoding: aes128gcm\0", &[1]]);
    let nonce = mac(prk.as_ref(), &[b"Content-Encoding: nonce\0", &[1]]);
    let fail = |_| anyhow::anyhow!("Could not encrypt the notification");
    let key = aead::LessSafeKey::new(aead::UnboundKey::new(&aead::AES_128_GCM, &cek.as_ref()[..16]).map_err(fail)?);
    let mut body = [plain, &[2]].concat();
    key.seal_in_place_append_tag(aead::Nonce::try_assume_unique_for_key(&nonce.as_ref()[..12]).map_err(fail)?, aead::Aad::empty(), &mut body).map_err(fail)?;
    Ok([salt.as_slice(), &4096u32.to_be_bytes(), &[as_public.len() as u8], as_public, &body].concat())
}

/// A push body only this device can read: a fresh key pair and salt each time.
fn encrypt(p256dh: &str, auth: &str, plain: &[u8]) -> Result<Vec<u8>> {
    let (ua_public, auth) = (unb64(p256dh)?, unb64(auth)?);
    let rng = SystemRandom::new();
    let fail = |_| anyhow::anyhow!("Could not encrypt the notification");
    let mine = agreement::EphemeralPrivateKey::generate(&agreement::ECDH_P256, &rng).map_err(fail)?;
    let as_public = mine.compute_public_key().map_err(fail)?.as_ref().to_vec();
    let mut salt = [0u8; 16];
    rng.fill(&mut salt).map_err(fail)?;
    let ecdh = agreement::agree_ephemeral(mine, &agreement::UnparsedPublicKey::new(&agreement::ECDH_P256, &ua_public), |s| s.to_vec()).map_err(fail)?;
    seal(&ecdh, &as_public, &ua_public, &auth, &salt, plain)
}

/// A browser that gets notifications, and what it chose to hear about. No keys: one from before, which only gets an
/// empty push for approvals until the app is next open there and sends them (`syncWebPush`). Gone: its push service
/// said the address is no more; it gets nothing, and is kept only so the browser's new address can take over its
/// choices (`subscribe`).
#[derive(Clone, Debug)]
pub(crate) struct Device {
    endpoint: String,
    p256dh: String,
    auth: String,
    approvals: bool,
    failures: bool,
    finished: bool,
    details: bool,
    gone: bool,
}

impl Device {
    fn keyed(&self) -> bool {
        !self.p256dh.is_empty() && !self.auth.is_empty()
    }

    /// From before keys: just an address, hearing of approvals only, as it did.
    fn old(endpoint: String) -> Self {
        Device { endpoint, p256dh: String::new(), auth: String::new(), approvals: true, failures: false, finished: false, details: false, gone: false }
    }

    fn read(v: &Value) -> Option<Self> {
        let (text, on) = (|k: &str| v[k].as_str().unwrap_or_default().to_string(), |k: &str, or: bool| v[k].as_bool().unwrap_or(or));
        let endpoint = v["endpoint"].as_str()?.to_string();
        Some(Device {
            endpoint, p256dh: text("p256dh"), auth: text("auth"), approvals: on("approvals", true), failures: on("failures", false), finished: on("finished", false),
            details: on("details", false), gone: on("gone", false),
        })
    }

    fn json(&self) -> Value {
        json!({"endpoint": self.endpoint, "p256dh": self.p256dh, "auth": self.auth, "approvals": self.approvals, "failures": self.failures, "finished": self.finished, "details": self.details, "gone": self.gone})
    }
}

/// What the tokens name a device by: not its address, which stays between Mimir and that browser's push service.
fn device_id(endpoint: &str) -> String {
    B64.encode(&digest::digest(&digest::SHA256, endpoint.as_bytes()).as_ref()[..16])
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Cat {
    Approval,
    Failed,
    Finished,
}

#[derive(Clone, Debug)]
enum What {
    Approval(i64),
    Failed { run: PushRun, paused: bool },
    Finished(PushRun),
}

impl What {
    fn cat(&self) -> Cat {
        match self {
            What::Approval(_) => Cat::Approval,
            What::Failed { .. } => Cat::Failed,
            What::Finished(_) => Cat::Finished,
        }
    }
}

/// Something new, waiting to go: `at` when it was found, `quiet` if it waited through quiet hours.
#[derive(Clone, Debug)]
struct Item {
    what: What,
    at: i64,
    quiet: bool,
}

/// One push for one device: an empty one (no keys) or what the service worker shows.
#[derive(Debug)]
pub(crate) struct Out {
    topic: String,
    urgency: &'static str,
    ttl: i64,
    pub(crate) body: Option<Value>,
}

/// One notification's words, before they're put in a push.
struct Note {
    title: String,
    body: String,
    tag: String,
    open: (&'static str, i64),
    /// An approval Allow / Deny may answer from here (`Approval::lock_screen_allow`, shown whole and unmasked).
    act: Option<i64>,
}

/// What an Allow / Deny tap came to. Every way it can be refused looks the same from outside.
#[derive(Debug, PartialEq)]
pub enum Acted {
    Allowed,
    Denied,
    Answered,
    Refused,
}

/// What the 5-second pass remembers. Nothing is replayed after a restart, and a device that subscribes doesn't get
/// what came before it: this goes on whether any device listens or not.
#[derive(Default)]
struct State {
    /// Pending approvals already handled.
    seen: HashSet<i64>,
    /// Runs that ended up to here are handled.
    mark: i64,
    /// Routines whose failures in a row (or a one-off's failure) phones already heard of, and those whose pause.
    streaks: HashSet<i64>,
    paused: HashSet<i64>,
    /// Routines' phone settings as last read, and when: a one-off's goes with it the moment it's done.
    phones: HashMap<i64, (String, i64)>,
    held: Vec<Item>,
}

pub struct Push {
    store: DbSecrets,
    admin: String,
    // Only the server process edits subscriptions. Never hold this over a network request.
    state: Mutex<State>,
    /// Bad Allow / Deny tries per device (its id): since when, how many.
    bad: Mutex<HashMap<String, (i64, u32)>>,
}

/// Collapsed to one line, masked like a webhook's text (secrets, and a words rule's words: a lock screen is seen by
/// whoever is near it), and cut to `n` characters.
fn clip(db: &Db, text: &str, n: usize) -> String {
    let line = mimir_core::tools::blank_words(db, &mimir_core::redact::mask(db, text).text).split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= n { line } else { format!("{}…", line.chars().take(n - 1).collect::<String>().trim_end()) }
}

fn count(n: usize, one: &str, many: &str) -> String {
    if n == 1 { one.into() } else { many.replace("{n}", &n.to_string()) }
}

impl Push {
    pub fn new(db: Db, token: &str) -> Self {
        let mut state = State { seen: db.push_approvals().unwrap_or_default().into_iter().map(|a| a.0).collect(), mark: now() - 2, ..Default::default() };
        if let Ok((fails, paused)) = db.push_failing() {
            state.streaks = fails.into_keys().collect();
            state.paused = paused;
        }
        Self { store: DbSecrets(db), admin: B64.encode(digest::digest(&digest::SHA256, token.as_bytes())), state: Mutex::new(state), bad: Mutex::new(HashMap::new()) }
    }

    fn db(&self) -> &Db {
        &self.store.0
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn devices(&self) -> Result<Vec<Device>> {
        let Some(data) = self.store.get(DEVICES) else { return Ok(vec![]) };
        // Now {admin, devices: [Device]}; before keys (admin, [endpoint]).
        let v: Value = serde_json::from_str(&data)?;
        let (admin, devices) = match &v {
            Value::Array(old) => (old.first().unwrap_or(&Value::Null), old.get(1).and_then(Value::as_array).into_iter().flatten().filter_map(|e| Some(Device::old(e.as_str()?.into()))).collect()),
            _ => (&v["admin"], v["devices"].as_array().into_iter().flatten().filter_map(Device::read).collect()),
        };
        // A new admin token invalidates subscriptions made with the old one.
        Ok(if admin.as_str() == Some(&self.admin) { devices } else { vec![] })
    }

    /// The devices that get notifications (not those gone).
    fn live(&self) -> Result<Vec<Device>> {
        Ok(self.devices()?.into_iter().filter(|d| !d.gone).collect())
    }

    /// Change the devices under the state's lock (another edit or the pass may be reading them).
    fn edit(&self, f: impl FnOnce(&mut Vec<Device>) -> Result<()>) -> Result<()> {
        let _guard = self.lock();
        let mut devices = self.devices()?;
        f(&mut devices)?;
        self.store.set(DEVICES, &json!({"admin": self.admin, "devices": devices.iter().map(Device::json).collect::<Vec<_>>()}).to_string())
    }

    /// Add this browser, or give a device from before its keys (it keeps hearing of approvals only until you choose).
    /// `replaces`: the id this browser's previous address had (the app keeps it), when the browser replaced its
    /// subscription: the new address takes over that device's choices and its place. Says the device's id.
    fn subscribe(&self, endpoint: &str, keys: &Value, replaces: &str) -> Result<String> {
        let (p256dh, auth) = (keys["p256dh"].as_str().unwrap_or_default(), keys["auth"].as_str().unwrap_or_default());
        if !p256dh.is_empty() || !auth.is_empty() {
            check_keys(p256dh, auth)?;
        }
        parse_endpoint(endpoint)?;
        self.edit(|devices| {
            if let Some(d) = devices.iter_mut().find(|d| d.endpoint == endpoint) {
                if !p256dh.is_empty() {
                    (d.p256dh, d.auth) = (p256dh.into(), auth.into());
                }
                d.gone = false;
                return Ok(());
            }
            let keyed = !p256dh.is_empty();
            let mut new = Device { endpoint: endpoint.into(), p256dh: p256dh.into(), auth: auth.into(), approvals: true, failures: keyed, finished: false, details: false, gone: false };
            if let Some(i) = devices.iter().position(|d| !replaces.is_empty() && device_id(&d.endpoint) == replaces) {
                let old = devices.remove(i);
                (new.approvals, new.failures, new.finished, new.details) = (old.approvals, old.failures, old.finished, old.details);
            }
            // Full: a gone one makes room first.
            if devices.len() >= 32
                && let Some(i) = devices.iter().position(|d| d.gone)
            {
                devices.remove(i);
            }
            ensure!(devices.len() < 32, "Too many browsers connected");
            devices.push(new);
            Ok(())
        })?;
        Ok(device_id(endpoint))
    }

    /// Its push service no longer knows this address: nothing more goes there, and its choices wait for the browser's
    /// new one.
    fn expired(&self, endpoint: &str) -> Result<()> {
        self.edit(|devices| {
            for d in devices.iter_mut().filter(|d| d.endpoint == endpoint) {
                d.gone = true;
            }
            Ok(())
        })
    }

    fn unsubscribe(&self, endpoint: &str) -> Result<()> {
        self.edit(|devices| {
            devices.retain(|d| d.endpoint != endpoint);
            Ok(())
        })
    }

    /// This browser's choices: only the person, in the app's settings, signed in.
    fn prefs(&self, endpoint: &str, args: &Value) -> Result<()> {
        self.edit(|devices| {
            let d = devices.iter_mut().find(|d| d.endpoint == endpoint && !d.gone).context("Turn notifications on in this browser first")?;
            ensure!(d.keyed(), "Turn notifications off and on again in this browser first");
            for (name, field) in [("approvals", &mut d.approvals), ("failures", &mut d.failures), ("finished", &mut d.finished), ("details", &mut d.details)] {
                if let Some(v) = args[name].as_bool() {
                    *field = v;
                }
            }
            Ok(())
        })
    }

    fn pair(&self) -> Result<EcdsaKeyPair> {
        let _guard = self.lock();
        key(&self.store)
    }

    fn act_key(&self) -> Result<hmac::Key> {
        let _guard = self.lock();
        let bytes = match self.store.get(ACT_KEY) {
            Some(s) => B64.decode(s)?,
            None => {
                let mut b = [0u8; 32];
                SystemRandom::new().fill(&mut b).map_err(|_| anyhow::anyhow!("Could not create a key"))?;
                self.store.set(ACT_KEY, &B64.encode(b))?;
                b.to_vec()
            }
        };
        Ok(hmac::Key::new(hmac::HMAC_SHA256, &bytes))
    }

    /// What a token signs: the admin token (hashed), the device, the approval, the action, until when, and exactly
    /// what the notification showed.
    fn signed(&self, device: &str, id: i64, action: &str, exp: i64, shown: &str) -> String {
        let shown = B64.encode(digest::digest(&digest::SHA256, shown.as_bytes()));
        format!("{}|{device}|{id}|{action}|{exp}|{shown}", self.admin)
    }

    pub async fn call(&self, cmd: &str, args: &Value) -> Result<Value> {
        let endpoint = args["endpoint"].as_str().unwrap_or_default();
        match cmd {
            "web_push_status" => {
                let d = self.live()?.into_iter().find(|d| d.endpoint == endpoint);
                return Ok(json!({
                    "public_key": B64.encode(self.pair()?.public_key().as_ref()),
                    "subscribed": d.is_some(),
                    "device": d.as_ref().map(|d| device_id(&d.endpoint)),
                    "keys": d.as_ref().is_some_and(Device::keyed),
                    "approvals": d.as_ref().is_some_and(|d| d.approvals),
                    "failures": d.as_ref().is_some_and(|d| d.failures),
                    "finished": d.as_ref().is_some_and(|d| d.finished),
                    "details": d.as_ref().is_some_and(|d| d.details),
                }));
            }
            "web_push_subscribe" => return Ok(json!(self.subscribe(endpoint, &args["keys"], args["replaces"].as_str().unwrap_or_default())?)),
            "web_push_unsubscribe" => self.unsubscribe(endpoint)?,
            "web_push_prefs" => self.prefs(endpoint, args)?,
            "web_push_test" => {
                let d = self.live()?.into_iter().find(|d| d.endpoint == endpoint).context("Enable notifications in this browser first")?;
                let body = d.keyed().then(|| json!({"title": "Mimir", "body": "Test: notifications reach this device.", "tag": "mimir-test", "open": ["inbox", 0]}));
                self.send(&d, &Out { topic: "test".into(), urgency: "normal", ttl: 120, body }).await?
            }
            _ => bail!("Unknown push command"),
        }
        Ok(json!(true))
    }

    async fn send(&self, d: &Device, out: &Out) -> Result<()> {
        let url = parse_endpoint(&d.endpoint)?;
        let contact = std::env::var("MIMIR_PUSH_CONTACT").ok().filter(|s| s.starts_with("mailto:") || s.starts_with("https://"));
        let auth = authorization(&self.pair()?, &url, contact.as_deref())?;
        let client = reqwest::Client::builder().timeout(Duration::from_secs(10)).redirect(reqwest::redirect::Policy::none()).build()?;
        let req = client.post(url).header("Authorization", auth).header("TTL", out.ttl.to_string()).header("Urgency", out.urgency).header("Topic", &out.topic);
        let req = match out.body.as_ref().filter(|_| d.keyed()) {
            Some(body) => req.header("Content-Encoding", "aes128gcm").header("Content-Type", "application/octet-stream").body(encrypt(&d.p256dh, &d.auth, body.to_string().as_bytes())?),
            None => req.header("Content-Length", "0"),
        };
        let status = req.send().await.map_err(|_| anyhow::anyhow!("Could not reach the push service"))?.status();
        if matches!(status, StatusCode::NOT_FOUND | StatusCode::GONE) {
            self.expired(&d.endpoint)?;
            bail!("Browser subscription expired. Enable notifications again.");
        }
        ensure!(status.is_success(), "Push service returned {status}. Check MIMIR_PUSH_CONTACT on the server.");
        Ok(())
    }

    /// "Ada · Morning news": the bot, and the routine or chat it's about.
    fn named(&self, bot: i64, place: Option<String>) -> String {
        let db = self.db();
        let bot = clip(db, &db.bot(bot).map(|b| b.name).unwrap_or_else(|_| "Mimir".into()), 30);
        match place.filter(|p| !p.trim().is_empty()) {
            Some(p) => format!("{bot} · {}", clip(db, &p, 40)),
            None => bot,
        }
    }

    fn chat_place(&self, chat: i64) -> Option<String> {
        (chat != 0).then(|| self.db().chat_title(chat).ok()).flatten()
    }

    fn routine_place(&self, routine: Option<i64>, chat: i64) -> Option<String> {
        routine.and_then(|r| self.db().routine(r).ok().flatten()).map(|r| r.prompt).or_else(|| self.chat_place(chat))
    }

    /// An approval's notification for a device. Without details, and always for a guest's, a family group's or a chat
    /// API token's ask, the same line as before keys: nothing about them reaches a phone beyond that.
    fn approval_note(&self, a: &Approval, details: bool) -> Note {
        let (tag, open) = (format!("mimir-ap-{}", a.id), ("approval", a.id));
        if !details || a.guest || mimir_core::host::is_api_chat(a.chat_id) {
            return Note { title: "Mimir".into(), body: "Something is waiting for your approval.".into(), tag, open, act: None };
        }
        let db = self.db();
        let place = db.approval_routine(a.id).ok().flatten().and_then(|r| db.routine(r).ok().flatten()).map(|r| r.prompt).or_else(|| self.chat_place(a.chat_id));
        // Allow only on what's shown whole, exactly as it would act: nothing masked, nothing cut, and nothing in the
        // title above it (a bot's, a routine's or a chat's name) that hides or reorders text either.
        let title = self.named(a.bot_id, place);
        let whole = a.lock_screen_allow() && mimir_core::redact::mask(db, &a.summary).text == a.summary && mimir_core::tools::blank_words(db, &a.summary) == a.summary && mimir_core::db::plain_line(&title);
        let body = if whole { a.summary.clone() } else { clip(db, &a.summary, 110) };
        Note { title, body, tag, open, act: whole.then_some(a.id) }
    }

    fn run_note(&self, what: &What, details: bool) -> Note {
        let db = self.db();
        match what {
            What::Failed { run, paused } => {
                let (tag, open) = (format!("mimir-run-{}", run.id), ("run", run.id));
                if !details {
                    let body = if *paused { "A routine kept failing, so Mimir paused it." } else if run.routine { "A routine failed." } else { "Mimir stopped a long reply." };
                    return Note { title: "Mimir".into(), body: body.into(), tag, open, act: None };
                }
                // Its first line, as Needs you shows it, masked.
                let error = clip(db, run.error.lines().next().unwrap_or_default(), 100);
                let body = if *paused { format!("Paused after failing again and again: {error}") } else if run.routine { format!("Failed: {error}") } else { error };
                Note { title: self.named(run.bot_id, self.routine_place(run.routine_id, run.chat_id)), body, tag, open, act: None }
            }
            What::Finished(run) => {
                let (tag, open) = (format!("mimir-run-{}", run.id), if run.chat_id == 0 { ("bot", run.bot_id) } else { ("chat", run.chat_id) });
                if !details {
                    return Note { title: "Mimir".into(), body: "Something finished.".into(), tag, open, act: None };
                }
                let place = if run.routine { self.routine_place(run.routine_id, run.chat_id) } else { self.chat_place(run.chat_id) };
                Note { title: self.named(run.bot_id, place), body: clip(db, &mimir_core::chart::words(&run.reply), 110), tag, open, act: None }
            }
            What::Approval(_) => unreachable!("approvals have their own note"),
        }
    }

    /// One summary for several things: how many of each, never what.
    fn summary(cats: &[Cat], tag: &str, open: (&'static str, i64)) -> Note {
        let n = |c| cats.iter().filter(|x| **x == c).count();
        let parts: Vec<String> = [
            (n(Cat::Approval), "Something is waiting for your approval", "{n} things are waiting for your approval"),
            (n(Cat::Failed), "Something failed", "{n} things failed"),
            (n(Cat::Finished), "Something finished", "{n} things finished"),
        ].into_iter().filter(|p| p.0 > 0).map(|(k, one, many)| count(k, one, many)).collect();
        Note { title: "Mimir".into(), body: format!("{}.", parts.join(". ")), tag: tag.into(), open, act: None }
    }

    /// Whether this device hears of this: its own switches, and for a routine its "On your phone" (always, never).
    fn wants(&self, d: &Device, what: &What, phones: &HashMap<i64, (String, i64)>) -> bool {
        let routine = |r: &PushRun| r.routine_id.filter(|_| r.routine);
        let phone = |r: &PushRun| routine(r).and_then(|id| phones.get(&id)).map(|p| p.0.as_str()).unwrap_or("");
        match what {
            What::Approval(_) => d.approvals,
            _ if !d.keyed() => false,
            What::Failed { run, .. } => phone(run) == "always" || (phone(run) != "never" && d.failures),
            What::Finished(run) => {
                // A digest or log-only routine is one you chose not to be interrupted by, unless it's set to always.
                let quiet_lane = routine(run).and_then(|id| self.db().routine(id).ok().flatten()).is_some_and(|r| matches!(r.delivery.as_str(), "digest" | "log"));
                phone(run) == "always" || (phone(run) != "never" && d.finished && !quiet_lane)
            }
        }
    }

    /// The 5-second pass: what's new since the last one (approvals, and runs that ended), held through quiet hours and
    /// while you're looking at Mimir, then each device's pushes. Sends nothing itself.
    pub(crate) fn pass(&self) -> Result<Vec<(Device, Out)>> {
        let db = self.db();
        let t = now();
        let mut st = self.lock();
        let current: HashMap<i64, i64> = db.push_approvals()?.into_iter().collect();
        let mut new: Vec<i64> = current.keys().filter(|id| !st.seen.contains(id)).copied().collect();
        new.sort_unstable();
        st.held.extend(new.into_iter().map(|id| Item { what: What::Approval(id), at: t, quiet: false }));
        st.seen = current.keys().copied().collect();
        // Runs that ended at least 2 s ago: by then a failure has been counted.
        let upto = t - 2;
        let runs = if upto > st.mark { db.push_runs(st.mark, upto)? } else { vec![] };
        st.mark = st.mark.max(upto);
        let (fails, holds) = db.push_failing()?;
        st.streaks.retain(|id| fails.contains_key(id));
        st.paused.retain(|id| holds.contains(id));
        for (id, phone) in db.routine_phones()? {
            st.phones.insert(id, (phone, t));
        }
        st.phones.retain(|_, (_, at)| t - *at < 120);
        for run in runs {
            let what = match (run.routine, run.ok, run.routine_id) {
                (true, true, _) if run.reply.trim().is_empty() => continue,
                (_, true, _) => What::Finished(run),
                (true, false, Some(_)) if run.error.starts_with("Stopped by you") => continue,
                (true, false, Some(id)) => {
                    let once_failed = db.routine(id)?.is_some_and(|r| r.once) && db.setting(&format!("hold:routine:{id}"))?.is_some();
                    if holds.contains(&id) && st.paused.insert(id) {
                        st.streaks.insert(id);
                        What::Failed { run, paused: true }
                    } else if (fails.get(&id).is_some_and(|n| *n >= 1) || once_failed) && st.streaks.insert(id) {
                        What::Failed { run, paused: false }
                    } else {
                        continue;
                    }
                }
                // A reply of yours that Mimir stopped (`push_runs` leaves out what you stopped yourself).
                (false, false, _) => What::Failed { run, paused: false },
                _ => continue,
            };
            st.held.push(Item { what, at: t, quiet: false });
        }
        let devices = self.live()?;
        if devices.is_empty() {
            st.held.clear();
            return Ok(vec![]);
        }
        if mimir_core::runtime::quiet(db) {
            for i in &mut st.held {
                i.quiet = true;
            }
            // A long night of finished routines: the newest few hundred are plenty for "N finished".
            let over = st.held.len().saturating_sub(300);
            st.held.drain(..over);
            return Ok(vec![]);
        }
        // Looking at Mimir: a minute's wait, then what's still waiting goes; what finished or failed meanwhile you saw
        // (Needs you shows a failure).
        let here = db.app_here();
        let (go, keep): (Vec<Item>, Vec<Item>) = std::mem::take(&mut st.held).into_iter().partition(|i| !here || t - i.at >= mimir_core::db::HOLD_SECS);
        st.held = keep;
        let phones = st.phones.clone();
        drop(st);
        let go: Vec<Item> = go.into_iter().filter(|i| match &i.what {
            What::Approval(id) => current.contains_key(id),
            What::Failed { run, .. } => !here && !db.inbox_dismissed("run", run.id).unwrap_or(false),
            What::Finished(_) => !here,
        }).collect();
        if go.is_empty() {
            return Ok(vec![]);
        }
        let approvals: Vec<Approval> = go.iter().filter_map(|i| match i.what { What::Approval(id) => db.approval(id).ok().flatten(), _ => None }).collect();
        // What's still waiting, so the phone can close what was answered elsewhere; past 50, none (it closes nothing).
        let pending = (current.len() <= 50).then(|| std::collections::BTreeSet::from_iter(current.keys().copied()));
        let badge = current.len() + db.runs_failed(t - 7 * 86400).map(|v| v.len()).unwrap_or(0);
        let mut outs = vec![];
        for d in devices {
            let mine: Vec<&Item> = go.iter().filter(|i| self.wants(&d, &i.what, &phones)).collect();
            if mine.is_empty() {
                continue;
            }
            let approval_ttl = || approvals.iter().map(|a| a.expires_at - t).max().unwrap_or(300).clamp(60, 86400);
            if !d.keyed() {
                outs.push((d, Out { topic: "approval".into(), urgency: "high", ttl: approval_ttl(), body: None }));
                continue;
            }
            let (late, fresh): (Vec<&Item>, Vec<&Item>) = mine.into_iter().partition(|i| i.quiet && i.what.cat() != Cat::Approval);
            let mut notes: Vec<(Note, Cat, i64)> = vec![];
            // After quiet hours, what finished or failed overnight: one summary of each kind, not one by one.
            for (cat, tag, open) in [(Cat::Failed, "mimir-failed", ("inbox", 0)), (Cat::Finished, "mimir-finished", ("today", 0))] {
                let n: Vec<Cat> = late.iter().map(|i| i.what.cat()).filter(|c| *c == cat).collect();
                if !n.is_empty() {
                    notes.push((Self::summary(&n, tag, open), cat, 86400));
                }
            }
            // A summary of asks alone says which, so the phone can close it once they're all answered.
            let mut covers = None;
            if fresh.len() > BURST {
                let cats: Vec<Cat> = fresh.iter().map(|i| i.what.cat()).collect();
                covers = cats.iter().all(|c| *c == Cat::Approval).then(|| fresh.iter().filter_map(|i| if let What::Approval(id) = i.what { Some(id) } else { None }).collect::<Vec<_>>());
                let cat = if cats.contains(&Cat::Approval) { Cat::Approval } else { Cat::Failed };
                notes.push((Self::summary(&cats, "mimir-summary", ("inbox", 0)), cat, if cat == Cat::Approval { approval_ttl() } else { 86400 }));
            } else {
                for i in fresh {
                    match &i.what {
                        What::Approval(id) => {
                            let Some(a) = approvals.iter().find(|a| a.id == *id) else { continue };
                            notes.push((self.approval_note(a, d.details), Cat::Approval, (a.expires_at - t).clamp(60, 86400)));
                        }
                        what => notes.push((self.run_note(what, d.details), what.cat(), 86400)),
                    }
                }
            }
            for (note, cat, ttl) in notes {
                let mut body = json!({"title": note.title, "body": note.body, "tag": note.tag, "open": [note.open.0, note.open.1], "badge": badge, "pending": pending});
                if let Some(ids) = covers.as_ref().filter(|_| note.tag == "mimir-summary") {
                    body["covers"] = json!(ids);
                }
                if let (Some(id), true) = (note.act, d.details) {
                    let exp = approvals.iter().find(|a| a.id == id).map_or(t, |a| a.expires_at).min(t + 86400);
                    let shown = format!("{}\n{}", note.title, note.body);
                    let (key, dev) = (self.act_key()?, device_id(&d.endpoint));
                    let sign = |action| B64.encode(hmac::sign(&key, self.signed(&dev, id, action, exp, &shown).as_bytes()));
                    body["act"] = json!({"id": id, "exp": exp, "d": dev, "allow": sign("allow"), "deny": sign("deny")});
                }
                // A newer notification with the same tag replaces one still on its way. The push service reads this, so it
                // says nothing: not that it's an approval, nor its number.
                let topic = B64.encode(&hmac::sign(&self.act_key()?, format!("topic\n{}\n{}", d.endpoint, note.tag).as_bytes()).as_ref()[..16]);
                let urgency = if cat == Cat::Approval { "high" } else { "normal" };
                outs.push((d.clone(), Out { topic, urgency, ttl, body: Some(body) }));
            }
        }
        Ok(outs)
    }

    /// Allow or Deny tapped on a notification: the token must be this device's, for this approval and action, not
    /// run out, and the approval still waiting, unchanged (the same words as shown) and still one a lock screen may
    /// answer; then it's decided the one way every place does, just this once. A device's bad signatures are counted
    /// and, past a few, its every try is refused for a while. Only its own: its id is in no notification anyone can read
    /// (each is encrypted for it), so nobody else can count against it and switch its buttons off; a try for no device
    /// can never pass, so it needs no counting.
    pub fn act(&self, device: &str, id: i64, action: &str, exp: i64, sig: &str) -> Acted {
        let t = now();
        let Some(d) = self.live().ok().and_then(|v| v.into_iter().find(|d| device_id(&d.endpoint) == device)) else { return Acted::Refused };
        {
            let mut bad = self.bad.lock().unwrap_or_else(|e| e.into_inner());
            bad.retain(|_, (since, _)| t - *since < BAD_WINDOW);
            if bad.get(device).is_some_and(|b| b.1 >= BAD_TRIES) {
                return Acted::Refused;
            }
        }
        let bad_try = || {
            self.bad.lock().unwrap_or_else(|e| e.into_inner()).entry(device.to_string()).or_insert((t, 0)).1 += 1;
            Acted::Refused
        };
        if !matches!(action, "allow" | "deny") || !d.keyed() || !d.details || exp <= t {
            return Acted::Refused;
        }
        let db = self.db();
        let Some(a) = db.approval_status(id).ok().and(db.approval(id).ok().flatten()) else { return Acted::Refused };
        let note = self.approval_note(&a, true);
        let Ok(key) = self.act_key() else { return Acted::Refused };
        let Ok(sig) = B64.decode(sig) else { return bad_try() };
        // Signed for exactly what the notification showed: a request that changed since doesn't match.
        if hmac::verify(&key, self.signed(device, id, action, exp, &format!("{}\n{}", note.title, note.body)).as_bytes(), &sig).is_err() {
            return bad_try();
        }
        // Answered elsewhere says so; run out (or cancelled) is for the app to explain, not "already answered".
        if a.status != "pending" {
            return if matches!(a.status.as_str(), "approved" | "denied") { Acted::Answered } else { Acted::Refused };
        }
        // Still one a lock screen may answer, now (the rules for that, or masking, may have changed since).
        if note.act != Some(id) {
            return Acted::Refused;
        }
        match mimir_core::tools::answer(db, id, action == "allow", None, mimir_core::db::Surface::ChatApp, None) {
            Ok(Some(_)) if action == "allow" => Acted::Allowed,
            Ok(Some(_)) => Acted::Denied,
            Ok(None) => Acted::Answered,
            Err(_) => Acted::Refused,
        }
    }

    pub async fn run(self: Arc<Self>) {
        let mut tick = tokio::time::interval(Duration::from_secs(5));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tick.tick().await;
            match self.pass() {
                Ok(outs) => {
                    for (d, out) in outs {
                        let push = self.clone();
                        tokio::spawn(async move {
                            if let Err(e) = push.send(&d, &out).await {
                                eprintln!("browser notification failed: {e}");
                            }
                        });
                    }
                }
                Err(e) => eprintln!("browser notifications: {e:#}"),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::signature::{ECDSA_P256_SHA256_FIXED, UnparsedPublicKey};

    const ENDPOINT: &str = "https://fcm.googleapis.com/fcm/send/browser";
    const OTHER: &str = "https://updates.push.services.mozilla.com/wpush/v2/other";
    // RFC 8291 §5 and Appendix A.
    const UA_PUBLIC: &str = "BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4";
    const AUTH: &str = "BTBZMqHH6r4Tts7J_aSIgg";
    fn db() -> Db {
        Db::open(std::path::Path::new(":memory:")).unwrap()
    }
    /// A database in a file, and another connection to it: like another process writing (a routine run, an edit).
    fn shared(name: &str) -> (Db, rusqlite::Connection) {
        let p = std::env::temp_dir().join(format!("mimir-push-{name}-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&p);
        let db = Db::open(&p).unwrap();
        let c = rusqlite::Connection::open(&p).unwrap();
        c.busy_timeout(Duration::from_secs(5)).unwrap();
        (db, c)
    }
    fn keys() -> Value {
        json!({"p256dh": UA_PUBLIC, "auth": AUTH})
    }
    fn texts(outs: &[(Device, Out)]) -> Vec<String> {
        outs.iter().map(|(_, o)| o.body.as_ref().map_or("(empty)".into(), |b| b["body"].as_str().unwrap().to_string())).collect()
    }

    #[test]
    fn encrypts_as_rfc_8291_appendix_a() {
        let salt: [u8; 16] = B64.decode("DGv6ra1nlYgDCS1FRnbzlw").unwrap().try_into().unwrap();
        let got = seal(
            &B64.decode("kyrL1jIIOHEzg3sM2ZWRHDRB62YACZhhSlknJ672kSs").unwrap(),
            &B64.decode("BP4z9KsN6nGRTbVYI_c7VJSPQTBtkgcy27mlmlMoZIIgDll6e3vCYLocInmYWAmS6TlzAC8wEqKK6PBru3jl7A8").unwrap(),
            &B64.decode(UA_PUBLIC).unwrap(),
            &B64.decode(AUTH).unwrap(),
            &salt,
            b"When I grow up, I want to be a watermelon",
        ).unwrap();
        assert_eq!(B64.encode(got), "DGv6ra1nlYgDCS1FRnbzlwAAEABBBP4z9KsN6nGRTbVYI_c7VJSPQTBtkgcy27mlmlMoZIIgDll6e3vCYLocInmYWAmS6TlzAC8wEqKK6PBru3jl7A_yl95bQpu6cVPTpK4Mqgkf1CXztLVBSt2Ks3oZwbuwXPXLWyouBWLVWGNWQexSgSxsj_Qulcy4a-fN");
    }

    #[test]
    fn only_the_device_can_read_it() {
        // A browser's side: its own key pair and secret, then what it does with a push (RFC 8291 §3.4, backwards).
        let rng = SystemRandom::new();
        let ua = agreement::EphemeralPrivateKey::generate(&agreement::ECDH_P256, &rng).unwrap();
        let ua_public = ua.compute_public_key().unwrap().as_ref().to_vec();
        let auth = [7u8; 16];
        let msg = encrypt(&B64.encode(&ua_public), &B64.encode(auth), br#"{"title":"Mimir"}"#).unwrap();
        let (salt, as_public, body) = (&msg[..16], &msg[21..86], &msg[86..]);
        assert_eq!((&msg[16..20], msg[20]), (&4096u32.to_be_bytes()[..], 65));
        let ecdh = agreement::agree_ephemeral(ua, &agreement::UnparsedPublicKey::new(&agreement::ECDH_P256, as_public), |s| s.to_vec()).unwrap();
        let ikm = mac(mac(&auth, &[&ecdh]).as_ref(), &[b"WebPush: info\0", &ua_public, as_public, &[1]]);
        let prk = mac(salt, &[ikm.as_ref()]);
        let cek = mac(prk.as_ref(), &[b"Content-Encoding: aes128gcm\0", &[1]]);
        let nonce = mac(prk.as_ref(), &[b"Content-Encoding: nonce\0", &[1]]);
        let key = aead::LessSafeKey::new(aead::UnboundKey::new(&aead::AES_128_GCM, &cek.as_ref()[..16]).unwrap());
        let mut body = body.to_vec();
        let plain = key.open_in_place(aead::Nonce::try_assume_unique_for_key(&nonce.as_ref()[..12]).unwrap(), aead::Aad::empty(), &mut body).unwrap();
        assert_eq!(plain, br#"{"title":"Mimir"}"#.iter().chain(&[2]).copied().collect::<Vec<_>>());
        assert!(encrypt(&B64.encode(&ua_public), &B64.encode(auth), &[b'x'; 3994]).is_err(), "over what a push carries");
    }

    #[tokio::test]
    async fn only_supported_devices_and_current_admin() -> Result<()> {
        let db = db();
        let push = Push::new(db.clone(), "original");
        for bad in ["http://fcm.googleapis.com/p", "https://localhost/p", "https://fcm.googleapis.com.example.org/p",
            "https://example.org@web.push.apple.com/p", "https://web.push.apple.com:444/p"] {
            assert!(push.subscribe(bad, &keys(), "").is_err());
        }
        // Keys must be a point on the curve and a 16-byte secret.
        let off_curve = B64.encode([&[4u8][..], &[1u8; 64]].concat());
        for (p, a) in [(off_curve.as_str(), AUTH), (&UA_PUBLIC[..20], AUTH), (UA_PUBLIC, "c2hvcnQ"), ("", AUTH)] {
            assert!(push.subscribe(ENDPOINT, &json!({"p256dh": p, "auth": a}), "").is_err(), "{p} {a}");
        }
        let args = json!({"endpoint": ENDPOINT, "keys": keys()});
        assert!(push.call("web_push_test", &args).await.is_err());
        let before = push.call("web_push_status", &args).await?;
        assert_eq!(before["subscribed"], false);
        push.call("web_push_subscribe", &args).await?;
        push.call("web_push_subscribe", &args).await?;
        assert_eq!(push.devices()?.len(), 1);
        let after = Push::new(db.clone(), "original").call("web_push_status", &args).await?;
        assert_eq!(before["public_key"], after["public_key"]);
        // A new device: approvals and failures, no finished work, no details.
        assert_eq!((after["subscribed"].clone(), after["keys"].clone(), after["approvals"].clone(), after["failures"].clone(), after["finished"].clone(), after["details"].clone()),
            (json!(true), json!(true), json!(true), json!(true), json!(false), json!(false)));
        assert!(Push::new(db.clone(), "rotated").devices()?.is_empty());
        push.call("web_push_prefs", &json!({"endpoint": ENDPOINT, "details": true, "failures": false})).await?;
        let d = &push.devices()?[0];
        assert!(d.details && !d.failures && d.approvals);
        assert!(push.call("web_push_prefs", &json!({"endpoint": OTHER, "details": true})).await.is_err());
        push.call("web_push_unsubscribe", &args).await?;
        assert!(push.devices()?.is_empty());
        Ok(())
    }

    #[test]
    fn a_device_from_before_keeps_approvals_only_until_you_choose() -> Result<()> {
        let db = db();
        let push = Push::new(db.clone(), "admin");
        push.store.set(DEVICES, &serde_json::to_string(&(&push.admin, [ENDPOINT]))?)?;
        let d = &push.devices()?[0];
        assert!(!d.keyed() && d.approvals && !d.failures && !d.finished && !d.details);
        assert!(push.prefs(ENDPOINT, &json!({"failures": true})).is_err(), "nothing to choose without keys");
        // syncWebPush sends its keys: still approvals only, now encrypted, until you choose more.
        push.subscribe(ENDPOINT, &keys(), "")?;
        let d = &push.devices()?[0];
        assert!(d.keyed() && d.approvals && !d.failures && !d.finished);
        // Another admin's list from before isn't read as this one's.
        push.store.set(DEVICES, &serde_json::to_string(&("someone else", [ENDPOINT]))?)?;
        assert!(push.devices()?.is_empty());
        Ok(())
    }

    #[tokio::test]
    async fn a_browsers_new_address_takes_over_its_old_ones_choices() -> Result<()> {
        let db = db();
        let push = Push::new(db.clone(), "admin");
        let old = push.subscribe(ENDPOINT, &keys(), "")?;
        assert_eq!(old, device_id(ENDPOINT));
        push.prefs(ENDPOINT, &json!({"details": true, "finished": true, "failures": false}))?;
        let choices = |e: &str| push.devices().unwrap().into_iter().find(|d| d.endpoint == e).map(|d| (d.approvals, d.failures, d.finished, d.details));
        // Its push service says the old address is gone: nothing goes there, nothing to choose for it, its choices wait.
        push.expired(ENDPOINT)?;
        assert!(push.live()?.is_empty() && push.prefs(ENDPOINT, &json!({"details": false})).is_err());
        assert_eq!(push.call("web_push_status", &json!({"endpoint": ENDPOINT})).await?["subscribed"], false);
        // The app names the address it had: the new one takes over its choices and its place.
        assert_eq!(push.subscribe(OTHER, &keys(), &old)?, device_id(OTHER));
        assert_eq!(choices(OTHER), Some((true, false, true, true)));
        assert_eq!(push.devices()?.len(), 1);
        // A live one is replaced the same way; an id nobody has, or none, starts from the defaults.
        let third = "https://web.push.apple.com/third";
        push.subscribe(third, &keys(), &device_id(OTHER))?;
        assert_eq!((choices(third), choices(OTHER)), (Some((true, false, true, true)), None));
        push.subscribe(ENDPOINT, &keys(), "no-such-device")?;
        assert_eq!(choices(ENDPOINT), Some((true, true, false, false)));
        // The same address again (gone, then back) keeps its own choices.
        push.prefs(ENDPOINT, &json!({"details": true}))?;
        push.expired(ENDPOINT)?;
        push.subscribe(ENDPOINT, &keys(), "")?;
        assert_eq!((choices(ENDPOINT), push.live()?.len()), (Some((true, true, false, true)), 2));
        // Full: a gone one makes room.
        push.expired(third)?;
        for i in 0..31 {
            push.subscribe(&format!("https://fcm.googleapis.com/fcm/send/{i}"), &keys(), "")?;
        }
        assert!(choices(third).is_none() && push.devices()?.len() == 32);
        assert!(push.subscribe("https://fcm.googleapis.com/fcm/send/one-more", &keys(), "").is_err());
        Ok(())
    }

    #[test]
    fn signs_for_service_origin_only() -> Result<()> {
        let pair = key(&DbSecrets(db()))?;
        let auth = authorization(&pair, &parse_endpoint(ENDPOINT)?, Some("mailto:admin@example.org"))?;
        let (token, public) = auth.strip_prefix("vapid t=").unwrap().split_once(", k=").unwrap();
        let (body, signature) = token.rsplit_once('.').unwrap();
        let claims: Value = serde_json::from_slice(&B64.decode(body.split_once('.').unwrap().1)?)?;
        assert_eq!(claims["aud"], "https://fcm.googleapis.com");
        assert_eq!(claims["sub"], "mailto:admin@example.org");
        assert!((now()..=now()+3600).contains(&claims["exp"].as_i64().unwrap()));
        UnparsedPublicKey::new(&ECDSA_P256_SHA256_FIXED, B64.decode(public)?).verify(body.as_bytes(), &B64.decode(signature)?).unwrap();
        Ok(())
    }

    #[test]
    fn only_new_pending_approvals_once_and_outside_quiet_hours() -> Result<()> {
        let db = db();
        let push = Push::new(db.clone(), "admin");
        let ask = |chat, ttl, kind| db.approval_create(1, chat, "email_send", "private", ttl, kind, None);
        ask(0, 60, "rule")?;
        assert!(push.pass()?.is_empty(), "nobody to tell");
        // Subscribing later doesn't bring what came before.
        push.store.set(DEVICES, &serde_json::to_string(&(&push.admin, [ENDPOINT]))?)?;
        ask(mimir_core::INCOGNITO_CHAT, 60, "rule")?;
        ask(0, -1, "rule")?;
        ask(0, 60, "signing")?;
        assert!(push.pass()?.is_empty());
        ask(1, 60, "rule")?;
        ask(0, 60, "rule")?;
        // A device from before: one empty push for both, urgent, for as long as they wait.
        let outs = push.pass()?;
        assert_eq!(outs.len(), 1);
        assert!(outs[0].1.body.is_none() && outs[0].1.urgency == "high" && (55..=60).contains(&outs[0].1.ttl));
        assert!(push.pass()?.is_empty());
        db.set_setting("quiet_hours", "00:00-24:00")?;
        ask(0, 60, "rule")?;
        assert!(push.pass()?.is_empty());
        db.set_setting("quiet_hours", "")?;
        assert_eq!(push.pass()?.len(), 1);
        assert!(push.pass()?.is_empty());
        Ok(())
    }

    #[test]
    fn what_each_device_hears_and_how_much_it_says() -> Result<()> {
        let (db, c) = shared("what_each_de");
        let push = Push::new(db.clone(), "admin");
        push.subscribe(ENDPOINT, &keys(), "")?;
        push.subscribe(OTHER, &keys(), "")?;
        push.prefs(OTHER, &json!({"details": true, "finished": true}))?;
        let t = now();
        push.lock().mark = t - 60;
        let run = |chat: i64, trigger: &str, routine: Option<i64>, status: &str, error: &str, reply: &str| {
            c.execute("INSERT INTO runs(bot_id, chat_id, trigger, routine_id, provider, status, error, started_at, ended_at, reply) VALUES (1,?1,?2,?3,'x',?4,?5,?6,?7,?8)",
                rusqlite::params![chat, trigger, routine, status, error, t - 400, t - 5, reply]).unwrap();
        };
        // Each run ends 5 s before `t`: after a pass, the ones it handled move back, so the next sees only new ones.
        let pass = || -> Result<Vec<(Device, Out)>> {
            let outs = push.pass()?;
            c.execute("UPDATE runs SET ended_at = ended_at - 100 WHERE ended_at > ?1", [t - 60])?;
            push.lock().mark = t - 6;
            Ok(outs)
        };
        let r = db.routine_create(1, 0, "0 9 * * *", "Check the weather", false)?.id;
        run(0, "routine", Some(r), "ok", "", "Rain at 4");
        let outs = pass()?;
        // Finished work is off on the first; the second says which bot and routine, and the first words, masked.
        assert_eq!(outs.len(), 1);
        let b = outs[0].1.body.as_ref().unwrap();
        assert_eq!((outs[0].0.endpoint.as_str(), b["title"].as_str().unwrap(), b["body"].as_str().unwrap()), (OTHER, "Mimir · Check the weather", "Rain at 4"));
        assert_eq!((b["open"].clone(), outs[0].1.urgency, outs[0].1.ttl), (json!(["bot", 1]), "normal", 86400));
        // A routine's first failure in a row, on both; not its next ones; then Mimir's pause, once.
        db.set_setting(&format!("routine-fails:{r}"), "1")?;
        run(0, "routine", Some(r), "error", "provider 500", "");
        let outs = pass()?;
        assert_eq!(texts(&outs), ["A routine failed.", "Failed: provider 500"]);
        assert_eq!(outs[0].1.body.as_ref().unwrap()["open"][0], "run");
        db.set_setting(&format!("routine-fails:{r}"), "2")?;
        run(0, "routine", Some(r), "error", "provider 500", "");
        assert!(pass()?.is_empty(), "not each repeat");
        db.set_setting(&format!("routine-fails:{r}"), "10")?;
        db.set_setting(&format!("hold:failing:{r}"), "{}")?;
        run(0, "routine", Some(r), "error", "provider 500", "");
        assert_eq!(texts(&pass()?)[0], "A routine kept failing, so Mimir paused it.");
        run(0, "routine", Some(r), "error", "provider 500", "");
        assert!(pass()?.is_empty());
        // It works again: the next failure is a first again. Tried again later, or stopped by you: not a failure.
        db.setting_take(&format!("routine-fails:{r}"))?;
        db.setting_take(&format!("hold:failing:{r}"))?;
        assert!(pass()?.is_empty());
        run(0, "routine", Some(r), "error", "network down Trying again at 10:05.", "");
        run(0, "routine", Some(r), "error", "Stopped by you", "");
        assert!(pass()?.is_empty());
        // "On your phone": never, and always (even with the device's switch off).
        db.set_setting(&format!("routine-fails:{r}"), "1")?;
        db.set_setting(&format!("push_routine:{r}"), "never")?;
        run(0, "routine", Some(r), "error", "provider 500", "");
        run(0, "routine", Some(r), "ok", "", "Sunny");
        assert!(pass()?.is_empty());
        db.set_setting(&format!("push_routine:{r}"), "always")?;
        run(0, "routine", Some(r), "ok", "", "Sunny");
        assert_eq!(pass()?.len(), 2);
        // A quiet check with nothing to say, a guest's routine, housekeeping: nothing.
        db.setting_take(&format!("push_routine:{r}"))?;
        db.pair(6, "A guest")?;
        c.execute("UPDATE chats SET guest=1 WHERE chat_id=6", [])?;
        run(0, "routine", Some(r), "ok", "", "");
        run(6, "routine", Some(r), "ok", "", "a guest's");
        run(0, "tidy", None, "ok", "", "tidied");
        assert!(pass()?.is_empty());
        // A reply you asked for that took 5 minutes: finished work.
        run(0, "message", None, "ok", "", "Here's the report");
        assert_eq!(texts(&pass()?), ["Here's the report"]);
        // One Mimir stopped at its time limit counts as a failure, in its own words; one you stopped is no news.
        run(0, "message", None, "error", "Stopped at the time limit (10 min)", "");
        assert_eq!(texts(&pass()?), ["Mimir stopped a long reply.", "Stopped at the time limit (10 min)"]);
        run(0, "message", None, "error", "Stopped by you", "");
        assert!(pass()?.is_empty());
        Ok(())
    }

    #[test]
    fn approvals_say_only_what_details_allow_and_allow_only_what_is_shown_whole() -> Result<()> {
        let (db, c) = shared("approvals_sa");
        let push = Push::new(db.clone(), "admin");
        push.subscribe(ENDPOINT, &keys(), "")?;
        push.subscribe(OTHER, &keys(), "")?;
        push.prefs(OTHER, &json!({"details": true}))?;
        let short = db.approval_create(1, 0, "calendar_create", "Add to your calendar: Tue 13 Oct 15:00, \"Dentist\"", 300, "rule", None)?;
        let outs = push.pass()?;
        let (plain, detailed) = (outs[0].1.body.as_ref().unwrap(), outs[1].1.body.as_ref().unwrap());
        assert_eq!((plain["title"].as_str(), plain["body"].as_str()), (Some("Mimir"), Some("Something is waiting for your approval.")));
        assert!(plain.get("act").is_none(), "no buttons without details");
        assert_eq!(detailed["body"], "Add to your calendar: Tue 13 Oct 15:00, \"Dentist\"");
        assert_eq!((detailed["tag"].as_str(), detailed["open"].clone(), detailed["pending"].clone()), (Some(&*format!("mimir-ap-{short}")), json!(["approval", short]), json!([short])));
        assert!(detailed["act"]["allow"].is_string() && detailed["act"]["d"] == device_id(OTHER));
        assert!((295..=300).contains(&outs[1].1.ttl) && outs[1].1.urgency == "high");
        // The push service sees the topic: no approval's number, and not the same on two devices.
        assert_eq!(outs[1].1.topic.len(), 22);
        assert_ne!(outs[0].1.topic, outs[1].1.topic);
        // Masked, or too long: the text (masked, cut), no buttons. A guest's: nothing more than before.
        db.approval_create(1, 0, "calendar_create", "Add to your calendar: \"key sk-abcdefghijklmnopqrstuvwxyz0123\"", 300, "rule", None)?;
        db.approval_create(1, 0, "calendar_create", &format!("Add to your calendar: {}", "x".repeat(150)), 300, "rule", None)?;
        db.pair(6, "A guest")?;
        c.execute("UPDATE chats SET guest=1 WHERE chat_id=6", [])?;
        db.approval_create(1, 6, "calendar_create", "Add to your calendar: party", 300, "rule", None)?;
        let outs: Vec<Value> = push.pass()?.into_iter().filter(|o| o.0.endpoint == OTHER).map(|o| o.1.body.unwrap()).collect();
        assert_eq!(outs.len(), 3);
        assert!(outs.iter().all(|b| b.get("act").is_none()));
        assert!(outs[0]["body"].as_str().unwrap().contains("(a secret, not shown)"), "{}", outs[0]["body"]);
        assert!(outs[1]["body"].as_str().unwrap().ends_with('…') && outs[1]["body"].as_str().unwrap().chars().count() == 110);
        assert_eq!(outs[2]["body"], "Something is waiting for your approval.");
        // Four at once: one summary, saying which asks it's about, so the phone closes it once they're answered.
        let four: Vec<i64> = (0..4).map(|_| db.approval_create(1, 0, "calendar_create", "Add it", 300, "rule", None).unwrap()).collect();
        let outs = push.pass()?;
        assert_eq!(texts(&outs), ["4 things are waiting for your approval.", "4 things are waiting for your approval."]);
        assert!(outs.iter().all(|o| o.1.body.as_ref().unwrap()["covers"] == json!(four)));
        // With something else in it, it isn't about asks alone: no list.
        let r = db.routine_create(1, 0, "0 9 * * *", "Check", false)?.id;
        db.set_setting(&format!("routine-fails:{r}"), "1")?;
        c.execute("INSERT INTO runs(bot_id, chat_id, trigger, routine_id, provider, status, error, started_at, ended_at) VALUES (1,0,'routine',?1,'x','error','boom',?2,?2)",
            rusqlite::params![r, now() - 3])?;
        push.lock().mark = now() - 10;
        for _ in 0..3 {
            db.approval_create(1, 0, "calendar_create", "Add it", 300, "rule", None)?;
        }
        let outs = push.pass()?;
        assert_eq!(texts(&outs)[0], "3 things are waiting for your approval. Something failed.");
        assert!(outs.iter().all(|o| o.1.body.as_ref().unwrap().get("covers").is_none()));
        // The calendar tool's own card, with its account (an @), brackets, dash and quotes: shown whole, with buttons.
        let card = "Add to Google Calendar (name@example.com): Fri 9 Jan 2026 15:00–16:00, \"Dentist\"";
        db.approval_create(1, 0, "calendar_create", card, 300, "rule", None)?;
        let b = push.pass()?.into_iter().find(|o| o.0.endpoint == OTHER).unwrap().1.body.unwrap();
        assert!(b["body"] == card && b["act"]["allow"].is_string(), "{b}");
        // A title that hides or reorders text (a chat's name from outside): no buttons.
        db.pair(5, "Mum\u{202e}gniteem")?;
        db.approval_create(1, 5, "calendar_create", card, 300, "rule", None)?;
        let b = push.pass()?.into_iter().find(|o| o.0.endpoint == OTHER).unwrap().1.body.unwrap();
        assert!(b["body"] == card && b.get("act").is_none(), "{b}");
        // A words rule's words: blanked on the lock screen too, so not shown whole, and no buttons.
        mimir_core::tools::set_target_rules(&db, &[mimir_core::tools::TargetRule { kind: "words".into(), pattern: "Project Falcon".into(), action: "deny".into() }])?;
        db.approval_create(1, 0, "calendar_create", "Add to your calendar: Project Falcon review", 300, "rule", None)?;
        let b = push.pass()?.into_iter().find(|o| o.0.endpoint == OTHER).unwrap().1.body.unwrap();
        assert!(b["body"] == "Add to your calendar: •••• review" && b.get("act").is_none(), "{b}");
        Ok(())
    }

    #[test]
    fn looking_at_mimir_holds_a_minute_then_sends_what_still_waits() -> Result<()> {
        let (db, c) = shared("looking_at_m");
        let push = Push::new(db.clone(), "admin");
        push.subscribe(ENDPOINT, &keys(), "")?;
        push.prefs(ENDPOINT, &json!({"finished": true}))?;
        let t = now();
        push.lock().mark = t - 60;
        db.app_seen();
        let waits = db.approval_create(1, 0, "calendar_create", "Add it", 300, "rule", None)?;
        let answered = db.approval_create(1, 0, "calendar_create", "Add that", 300, "rule", None)?;
        c.execute("INSERT INTO runs(bot_id, chat_id, trigger, routine_id, provider, status, started_at, ended_at, reply) VALUES (1,0,'message',NULL,'x','ok',?1,?2,'Done')",
            rusqlite::params![t - 400, t - 5]).unwrap();
        let r = db.routine_create(1, 0, "0 9 * * *", "Check the weather", false)?.id;
        db.set_setting(&format!("routine-fails:{r}"), "1")?;
        c.execute("INSERT INTO runs(bot_id, chat_id, trigger, routine_id, provider, status, error, started_at, ended_at) VALUES (1,0,'routine',?1,'x','error','boom',?2,?3)",
            rusqlite::params![r, t - 400, t - 5]).unwrap();
        assert!(push.pass()?.is_empty(), "held while you look");
        mimir_core::tools::answer(&db, answered, true, None, mimir_core::db::Surface::App, None)?;
        for i in &mut push.lock().held {
            i.at -= mimir_core::db::HOLD_SECS;
        }
        db.app_seen();
        // A minute on and still here: what still waits goes; what finished or failed, you saw (Needs you shows it).
        let outs = push.pass()?;
        assert_eq!(outs.len(), 1);
        assert_eq!(outs[0].1.body.as_ref().unwrap()["tag"], format!("mimir-ap-{waits}"));
        Ok(())
    }

    #[test]
    fn after_quiet_hours_one_summary_of_each_kind() -> Result<()> {
        let (db, c) = shared("after_quiet_");
        let push = Push::new(db.clone(), "admin");
        push.subscribe(ENDPOINT, &keys(), "")?;
        push.prefs(ENDPOINT, &json!({"finished": true, "details": true}))?;
        db.set_setting("quiet_hours", "00:00-24:00")?;
        let t = now();
        push.lock().mark = t - 60;
        for (r, prompt) in [(0, "one"), (1, "two")] {
            let id = db.routine_create(1, 0, "0 9 * * *", prompt, false)?.id;
            db.set_setting(&format!("routine-fails:{id}"), "1")?;
            for (status, reply) in [("ok", "said"), ("error", "")] {
                c.execute("INSERT INTO runs(bot_id, chat_id, trigger, routine_id, provider, status, error, started_at, ended_at, reply) VALUES (1,0,'routine',?1,'x',?2,'boom',?3,?4,?5)",
                    rusqlite::params![id, status, t - 400, t - 5 - r, reply]).unwrap();
            }
        }
        assert!(push.pass()?.is_empty());
        db.set_setting("quiet_hours", "")?;
        assert_eq!(texts(&push.pass()?), ["2 things failed.", "2 things finished."]);
        Ok(())
    }

    /// The token in a push, as the service worker sends it back.
    fn tap(push: &Push, b: &Value, action: &str) -> Acted {
        let a = &b["act"];
        push.act(a["d"].as_str().unwrap(), a["id"].as_i64().unwrap(), action, a["exp"].as_i64().unwrap(), a[action].as_str().unwrap())
    }

    #[test]
    fn allow_from_a_lock_screen_acts_once_on_exactly_what_was_shown() -> Result<()> {
        let (db, c) = shared("allow_from_a");
        let push = Push::new(db.clone(), "admin");
        push.subscribe(ENDPOINT, &keys(), "")?;
        push.subscribe(OTHER, &keys(), "")?;
        for e in [ENDPOINT, OTHER] {
            push.prefs(e, &json!({"details": true}))?;
        }
        let ask = |s: &str| db.approval_create(1, 0, "calendar_create", s, 300, "rule", None).unwrap();
        let id = ask("Add to your calendar: Tue 13 Oct 15:00, \"Dentist\"");
        let outs = push.pass()?;
        let (mine, other) = (outs[0].1.body.clone().unwrap(), outs[1].1.body.clone().unwrap());
        // Another action's signature, another approval, another device's token, a forged one: refused alike.
        let a = &mine["act"];
        let (d, exp) = (a["d"].as_str().unwrap(), a["exp"].as_i64().unwrap());
        assert_eq!(push.act(d, id, "allow", exp, a["deny"].as_str().unwrap()), Acted::Refused);
        assert_eq!(push.act(d, id + 1, "allow", exp, a["allow"].as_str().unwrap()), Acted::Refused);
        assert_eq!(push.act(other["act"]["d"].as_str().unwrap(), id, "allow", exp, a["allow"].as_str().unwrap()), Acted::Refused);
        assert_eq!(push.act(d, id, "allow", exp + 1, a["allow"].as_str().unwrap()), Acted::Refused);
        assert_eq!(push.act(d, id, "always", exp, a["allow"].as_str().unwrap()), Acted::Refused);
        assert_eq!(db.approval_status(id)?, "pending");
        // The real one: allowed, just this once (no rule written). A second tap, or the other phone's: answered.
        assert_eq!(tap(&push, &mine, "allow"), Acted::Allowed);
        assert_eq!(db.approval_status(id)?, "approved");
        assert_eq!(db.rule("calendar_create")?, None);
        assert_eq!(tap(&push, &mine, "allow"), Acted::Answered);
        assert_eq!(tap(&push, &other, "deny"), Acted::Answered);
        // Deny.
        let id = ask("Add to your calendar: Wed, \"Gym\"");
        let b = push.pass()?.remove(0).1.body.unwrap();
        assert_eq!(tap(&push, &b, "deny"), Acted::Denied);
        assert_eq!(db.approval_status(id)?, "denied");
        // Changed since it was shown, no longer eligible, details turned off, signed out, admin token rotated.
        let edited = ask("Add to your calendar: Thu, \"Run\"");
        let b = push.pass()?.remove(0).1.body.unwrap();
        c.execute("UPDATE approvals SET summary='Add to your calendar: Thu, \"Run\" with everyone' WHERE id=?1", [edited])?;
        assert_eq!(tap(&push, &b, "allow"), Acted::Refused);
        c.execute("UPDATE approvals SET summary='Add to your calendar: Thu, \"Run\"', kind='guarded' WHERE id=?1", [edited])?;
        assert_eq!(tap(&push, &b, "allow"), Acted::Refused);
        c.execute("UPDATE approvals SET kind='rule' WHERE id=?1", [edited])?;
        push.prefs(ENDPOINT, &json!({"details": false}))?;
        assert_eq!(tap(&push, &b, "allow"), Acted::Refused);
        push.prefs(ENDPOINT, &json!({"details": true}))?;
        assert_eq!(Push::new(db.clone(), "rotated").act(b["act"]["d"].as_str().unwrap(), edited, "allow", b["act"]["exp"].as_i64().unwrap(), b["act"]["allow"].as_str().unwrap()), Acted::Refused);
        push.unsubscribe(ENDPOINT)?;
        assert_eq!(tap(&push, &b, "allow"), Acted::Refused);
        push.subscribe(ENDPOINT, &keys(), "")?;
        push.prefs(ENDPOINT, &json!({"details": true}))?;
        // Run out: refused.
        c.execute("UPDATE approvals SET expires_at=?2 WHERE id=?1", [edited, now() - 1])?;
        assert_eq!(tap(&push, &b, "allow"), Acted::Refused);
        assert_eq!(db.approval_status(edited)?, "expired");
        // Bad tries from anyone else, without a device or with another's, never switch this phone's buttons off.
        let good = ask("Add to your calendar: Fri, \"Swim\"");
        let outs = push.pass()?;
        let (b, other) = (outs[0].1.body.clone().unwrap(), device_id(&outs[1].0.endpoint));
        for _ in 0..BAD_TRIES * 2 {
            push.act("nobody", good, "allow", now() + 60, "AAAA");
            push.act(&other, good, "allow", now() + 60, "AAAA");
        }
        assert_eq!(tap(&push, &b, "allow"), Acted::Allowed);
        // Too many bad tries for this phone itself: its every try is refused for a while, even a good one.
        let good = ask("Add to your calendar: Sat, \"Swim\"");
        let b = push.pass()?.remove(0).1.body.unwrap();
        for _ in 0..BAD_TRIES {
            push.act(b["act"]["d"].as_str().unwrap(), good, "allow", now() + 60, "AAAA");
        }
        assert_eq!(tap(&push, &b, "allow"), Acted::Refused);
        assert_eq!(db.approval_status(good)?, "pending");
        for b in push.bad.lock().unwrap().values_mut() {
            b.0 -= BAD_WINDOW;
        }
        assert_eq!(tap(&push, &b, "allow"), Acted::Allowed);
        Ok(())
    }
}
