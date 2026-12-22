//! Browser approval alerts. The push service gets an empty POST (RFC 8030) authenticated with
//! VAPID (RFC 8292). No message, approval ID, device encryption keys or app token leave Mimir.
use anyhow::{Context, Result, bail, ensure};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use mimir_core::{db::{Db, now}, host::{DbSecrets, SecretStore}};
use reqwest::{StatusCode, Url};
use ring::{digest, rand::SystemRandom, signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair, KeyPair}};
use serde_json::{Value, json};
use std::{collections::HashSet, sync::{Arc, Mutex}, time::Duration};

const KEY: &str = "web_push_key";
const DEVICES: &str = "web_push_devices";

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

pub struct Push {
    store: DbSecrets,
    admin: String,
    // Only the server process edits subscriptions. Never hold this over a network request.
    seen: Mutex<HashSet<(i64, i64)>>,
}

impl Push {
    pub fn new(db: Db, token: &str) -> Self {
        let seen = db.push_approvals().unwrap_or_default().into_iter().collect();
        Self { store: DbSecrets(db), admin: B64.encode(digest::digest(&digest::SHA256, token.as_bytes())), seen: Mutex::new(seen) }
    }

    fn devices(&self) -> Result<Vec<String>> {
        let Some(data) = self.store.get(DEVICES) else { return Ok(vec![]) };
        let (admin, devices): (String, Vec<String>) = serde_json::from_str(&data)?;
        // A new admin token invalidates subscriptions made with the old one.
        Ok(if admin == self.admin { devices } else { vec![] })
    }

    fn update(&self, endpoint: &str, add: bool) -> Result<()> {
        let mut seen = self.seen.lock().unwrap_or_else(|e| e.into_inner());
        let mut devices = self.devices()?;
        if devices.iter().any(|d| d == endpoint) == add { return Ok(()) }
        devices.retain(|d| d != endpoint);
        if add {
            parse_endpoint(endpoint)?;
            ensure!(devices.len() < 32, "Too many browsers connected");
            if devices.is_empty() {
                *seen = self.store.0.push_approvals()?.into_iter().collect();
            }
            devices.push(endpoint.into());
        }
        self.store.set(DEVICES, &serde_json::to_string(&(&self.admin, devices))?)
    }

    fn pair(&self) -> Result<EcdsaKeyPair> {
        let _guard = self.seen.lock().unwrap_or_else(|e| e.into_inner());
        key(&self.store)
    }

    pub async fn call(&self, cmd: &str, args: &Value) -> Result<Value> {
        let endpoint = args["endpoint"].as_str().unwrap_or_default();
        match cmd {
            "web_push_status" => return Ok(json!({
                "public_key": B64.encode(self.pair()?.public_key().as_ref()),
                "subscribed": self.devices()?.iter().any(|d| d == endpoint),
            })),
            "web_push_subscribe" => self.update(endpoint, true)?,
            "web_push_unsubscribe" => self.update(endpoint, false)?,
            "web_push_test" => self.send(endpoint).await?,
            _ => bail!("Unknown push command"),
        }
        Ok(json!(true))
    }

    async fn send(&self, endpoint: &str) -> Result<()> {
        ensure!(self.devices()?.iter().any(|d| d == endpoint), "Enable notifications in this browser first");
        let url = parse_endpoint(endpoint)?;
        let contact = std::env::var("MIMIR_PUSH_CONTACT").ok().filter(|s| s.starts_with("mailto:") || s.starts_with("https://"));
        let auth = authorization(&self.pair()?, &url, contact.as_deref())?;
        let client = reqwest::Client::builder().timeout(Duration::from_secs(10)).redirect(reqwest::redirect::Policy::none()).build()?;
        let status = client.post(url).header("Authorization", auth).header("TTL", "120").header("Content-Length", "0")
            .send().await.map_err(|_| anyhow::anyhow!("Could not reach the push service"))?.status();
        if matches!(status, StatusCode::NOT_FOUND | StatusCode::GONE) {
            self.update(endpoint, false)?;
            bail!("Browser subscription expired. Enable notifications again.");
        }
        ensure!(status.is_success(), "Push service returned {status}. Check MIMIR_PUSH_CONTACT on the server.");
        Ok(())
    }

    // Batch simultaneous asks and see requests from other processes, including CLI tool helpers.
    // The existing inbox owns delivery state. Push is best effort, with no replay on restart.
    fn recipients(&self) -> Result<Vec<String>> {
        let mut seen = self.seen.lock().unwrap_or_else(|e| e.into_inner());
        let devices = self.devices()?;
        if devices.is_empty() || mimir_core::runtime::quiet(&self.store.0) { return Ok(vec![]) }
        let current: HashSet<_> = self.store.0.push_approvals()?.into_iter().collect();
        let fresh = !current.is_subset(&seen);
        *seen = current;
        Ok(if fresh { devices } else { vec![] })
    }

    pub async fn run(self: Arc<Self>) {
        let mut tick = tokio::time::interval(Duration::from_secs(5));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tick.tick().await;
            if let Ok(devices) = self.recipients() {
                for endpoint in devices {
                    let push = self.clone();
                    tokio::spawn(async move {
                        if let Err(e) = push.send(&endpoint).await {
                            eprintln!("browser notification failed: {e}");
                        }
                    });
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::signature::{ECDSA_P256_SHA256_FIXED, UnparsedPublicKey};

    const ENDPOINT: &str = "https://fcm.googleapis.com/fcm/send/browser";
    fn db() -> Db {
        Db::open(std::path::Path::new(":memory:")).unwrap()
    }

    #[tokio::test]
    async fn only_supported_devices_and_current_admin() -> Result<()> {
        let db = db();
        let push = Push::new(db.clone(), "original");
        for bad in ["http://fcm.googleapis.com/p", "https://localhost/p", "https://fcm.googleapis.com.example.org/p",
            "https://example.org@web.push.apple.com/p", "https://web.push.apple.com:444/p"] {
            assert!(push.update(bad, true).is_err());
        }
        let args = json!({"endpoint":ENDPOINT});
        assert!(push.call("web_push_test", &args).await.is_err());
        let before = push.call("web_push_status", &args).await?;
        assert_eq!(before["subscribed"], false);
        push.call("web_push_subscribe", &args).await?;
        push.call("web_push_subscribe", &args).await?;
        assert_eq!(push.devices()?, [ENDPOINT]);
        let after = Push::new(db.clone(), "original").call("web_push_status", &args).await?;
        assert_eq!(before["public_key"], after["public_key"]);
        assert_eq!(after["subscribed"], true);
        assert!(Push::new(db, "rotated").devices()?.is_empty());
        push.call("web_push_unsubscribe", &args).await?;
        assert!(push.devices()?.is_empty());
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
        push.update(ENDPOINT, true)?;
        ask(mimir_core::INCOGNITO_CHAT, 60, "rule")?;
        ask(0, -1, "rule")?;
        ask(0, 60, "signing")?;
        assert!(push.recipients()?.is_empty());
        ask(1, 60, "rule")?;
        ask(0, 60, "rule")?;
        assert_eq!(push.recipients()?, [ENDPOINT]);
        assert!(push.recipients()?.is_empty());
        db.set_setting("quiet_hours", "00:00-24:00")?;
        ask(0, 60, "rule")?;
        assert!(push.recipients()?.is_empty());
        db.set_setting("quiet_hours", "")?;
        assert_eq!(push.recipients()?, [ENDPOINT]);
        assert!(push.recipients()?.is_empty());
        Ok(())
    }
}
