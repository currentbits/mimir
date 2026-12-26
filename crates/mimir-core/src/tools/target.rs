//! The person's own rules about what an action is for (Settings → Permissions → Never or ask first): who an email or a
//! message goes to, which websites the bots open, which folders and files they change, words that may never be sent
//! out, and amounts over a limit in a tool server's call. Each one never lets it happen, or asks first, whatever Always,
//! "Don't ask me first", a plan, a grant or an approval say. Kept in the setting target_rules, set only by the person in
//! the app (host.rs), never by a bot or a tool.

use super::*;
use std::path::{Component, Path, PathBuf};

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct TargetRule {
    /// email | message | site | files | words | amount; folder: a rule saved before there were files rules, which
    /// asked about or stopped files copied there (an ask still means only that; a Never stops any write there now).
    pub kind: String,
    pub pattern: String,
    /// ask | deny
    pub action: String,
}

/// What a bot is told when one of these rules stops it: the rule is the person's limit, not a puzzle to get round.
const NO_WAY_ROUND: &str = "It holds whatever else allows it: don't try another way (another tool, address, site, account or wording). Tell the user it wasn't done, and why.";

impl TargetRule {
    /// The rule in words, for the card, a denial, the run log and Settings. Words that may never be sent out are shown
    /// cut short, so a bot that repeats its denial (in a group, say) doesn't send them after all.
    pub fn label(&self) -> String {
        // A folder as people write it: Windows' real paths start with \\?\ (or \\?\UNC\ for a shared one).
        let folder = match self.pattern.strip_prefix(r"\\?\") {
            Some(p) => p.strip_prefix(r"UNC\").map_or_else(|| p.to_string(), |p| format!(r"\\{p}")),
            None => self.pattern.clone(),
        };
        let (outside, p) = match self.pattern.strip_prefix('!') {
            Some(p) => (true, p),
            None => (false, self.pattern.as_str()),
        };
        match (self.kind.as_str(), outside) {
            ("email", true) => format!("Emails to anyone outside {}", p.trim_start_matches('@')),
            ("email", false) if p.contains('@') && !p.starts_with('@') => format!("Emails to {p}"),
            ("email", false) => format!("Emails to anyone at {}", p.trim_start_matches('@')),
            ("message", true) => format!("Messages to anyone but {p}"),
            ("message", false) => format!("Messages to {p}"),
            ("site", true) => format!("Opening any website outside {p}"),
            ("site", false) => format!("Opening {p}"),
            ("words", _) => format!("Sending anything with “{}” in it", masked(&self.pattern)),
            ("amount", _) => format!("Amounts over {p} sent to a tool server"),
            _ if self.exports_only() => format!("Files copied into {folder}"),
            _ => format!("Writing, deleting or copying files in {folder}"),
        }
    }

    /// What the check can't see, said with the rule so it isn't taken for more protection than it is.
    pub fn blind(&self) -> &'static str {
        match self.kind.as_str() {
            "email" => "It can't see an email sent through a website's own form.",
            "message" => "It can't see messages in chat apps or on a website. Numbers count as the same when their last 9 digits are.",
            "site" => "It can't see a site a tool server visits by itself, or what a search lists. While it's set, ChatGPT's and Grok's own web search is off.",
            "words" => "It can't see text in pictures or PDFs, or the words spelled out, split up or encoded. While it's set, every AI account's own web search is off.",
            "amount" => "It checks what the tool labels as an amount, total, price, cost, fee or payment. It can't see an amount typed into a website, and compares the number only, in any currency.",
            _ if self.exports_only() => "It checks only files copied there from a bot's workspace, as when it was set: add a files rule for the folder to cover every write.",
            _ => "It can't see a tool server that changes files without naming the place, or downloads on the bots' computer.",
        }
    }

    fn outside(&self) -> Option<&str> {
        self.pattern.strip_prefix('!')
    }

    /// A folder rule from before files rules that asks first: it still asks only about files copied there, as it did.
    fn exports_only(&self) -> bool {
        self.kind == "folder" && self.action == "ask"
    }
}

/// The first 3 and last 2 characters (the first one alone for a short one): enough to recognise, not to send.
fn masked(s: &str) -> String {
    let c: Vec<char> = s.trim().chars().collect();
    match c.len() {
        0..=6 => format!("{}…", c.first().copied().unwrap_or(' ')),
        n => format!("{}…{}", c[..3].iter().collect::<String>(), c[n - 2..].iter().collect::<String>()),
    }
}

pub fn target_rules(db: &Db) -> Vec<TargetRule> {
    db.setting("target_rules").ok().flatten().and_then(|v| serde_json::from_str(&v).ok()).unwrap_or_default()
}

/// Any rule about words that may never be sent out. The AI accounts' own web searches (Claude's, Codex's, Grok's,
/// ChatGPT's) send their query from outside Mimir's tools, where it can't be checked: with such a rule they're off.
pub fn words_ruled(db: &Db) -> bool {
    target_rules(db).iter().any(|r| r.kind == "words")
}

/// Any rule about websites. ChatGPT's and Grok's own web search open pages from outside Mimir's tools, where the
/// rule can't see which: with one, they're off. (Claude's search and Codex's cached one only list results.)
pub fn sites_ruled(db: &Db) -> bool {
    target_rules(db).iter().any(|r| r.kind == "site")
}

/// Whether an AI account's own web search that opens pages (ChatGPT's, Grok's) may be on: not with a rule about
/// words (its query) or about websites (the pages it opens).
pub fn page_search_ok(db: &Db) -> bool {
    !words_ruled(db) && !sites_ruled(db)
}

/// Whether what a bot writes in this chat has the words rules' words blanked out: a chat others see (a group, a
/// guest's) while there's a words rule. A reply there isn't shown as it's being written either: only the finished one,
/// blanked.
pub fn words_guard(db: &Db, chat: i64) -> bool {
    words_ruled(db) && (!db.chat_private(chat) || db.chat_guest(chat))
}

/// Save the rules, each checked as `check_rule` says (a bad one is refused, nothing saved).
pub fn set_target_rules(db: &Db, rules: &[TargetRule]) -> Result<Vec<TargetRule>> {
    let mut kept: Vec<TargetRule> = vec![];
    for r in rules {
        let rule = check_rule(r)?;
        if !kept.contains(&rule) {
            kept.push(rule);
        }
    }
    db.set_setting("target_rules", &serde_json::to_string(&kept)?)?;
    Ok(kept)
}

/// One rule as the person (or their AI account, for them) wrote it, checked and put the way it's kept; Err says what
/// it takes. The form and the AI's proposals both come through here.
pub fn check_rule(r: &TargetRule) -> Result<TargetRule> {
    if !["ask", "deny"].contains(&r.action.as_str()) {
        bail!("a rule asks or denies");
    }
    let raw = r.pattern.trim();
    let (bang, p) = match raw.strip_prefix('!') {
        Some(p) => ("!", p.trim()),
        None => ("", raw),
    };
    let email = |p: &str| -> Result<String> {
        let d = p.trim_start_matches('@');
        if d.is_empty() || !d.contains('.') || d.contains(char::is_whitespace) || d.matches('@').count() > 1 || d.contains(['<', '>', '"', ',', ';']) {
            bail!("an email rule takes an address (dana@acme.com), a domain (acme.com) or !acme.com for anyone outside it");
        }
        Ok(email_pattern(p))
    };
    let pattern = match r.kind.as_str() {
        "email" => format!("{bang}{}", email(p)?),
        "message" if p.contains('@') => format!("{bang}{}", email(p)?),
        "message" => {
            let n = phone(p);
            if !p.chars().all(|c| c.is_ascii_digit() || " +()-./".contains(c)) || n.trim_start_matches('+').len() < 6 {
                bail!("a message rule takes a phone number with its country code (+31 6 1234 5678), an Apple ID address, or ! before one for anyone else");
            }
            format!("{bang}{n}")
        }
        "site" => {
            let h = site_host(p);
            let h = h.strip_prefix("www.").unwrap_or(&h);
            if h.is_empty() || !(h.contains('.') || h.contains(':')) || p.contains('*') {
                bail!("a website rule takes a site (example.com, its subdomains included) or !example.com for only that site");
            }
            format!("{bang}{h}")
        }
        "files" | "folder" => {
            let path = real_path(raw).filter(|p| p.parent().is_some()).context("a folder or file rule takes a full path, like ~/Documents/taxes")?;
            path.display().to_string()
        }
        "words" => {
            let (w, form) = word_form(raw);
            if form == Form::Digits && w.len() < 6 {
                bail!("a number to keep in takes at least 6 digits: a shorter one is in too much that isn't it");
            }
            if w.chars().count() < 4 || raw.chars().count() > 200 {
                bail!("give the words or number to keep in, at least 4 letters or digits (up to 200)");
            }
            raw.to_string()
        }
        "amount" => match read_amount(p) {
            Some((v, false)) if v > 0.0 => if v.fract() == 0.0 { format!("{}", v as i64) } else { format!("{v}") },
            Some((_, true)) => bail!("write the amount without a thousands separator, like 1000 or 1000.50"),
            _ => bail!("an amount rule takes a number, like 500"),
        },
        _ => bail!("a rule is about emails, messages, websites, files, words or amounts"),
    };
    Ok(TargetRule { kind: r.kind.clone(), pattern, action: r.action.clone() })
}

/// The rule that applies to this call, if any: a deny before an ask.
pub(super) fn target_rule(ctx: &ToolCtx, name: &str, args: &Value) -> Option<TargetRule> {
    let rules = target_rules(&ctx.db);
    if rules.is_empty() {
        return None;
    }
    let seen = Seen::of(ctx, name, args, &rules);
    let hits: Vec<&TargetRule> = rules.iter().filter(|r| seen.hits(r, &rules)).collect();
    hits.iter().find(|r| r.action == "deny").or(hits.first()).map(|r| (*r).clone())
}

/// A Never rule, checked again just before an approved call runs: one set while it waited, or the text edited on its
/// card, still stops it.
pub(super) fn never_now(ctx: &ToolCtx, name: &str, args: &Value) -> Result<()> {
    match target_rule(ctx, name, args) {
        Some(r) if r.action == "deny" => bail!("not done: the user's rule “{}” blocks it now. {NO_WAY_ROUND}", r.label()),
        _ => Ok(()),
    }
}

/// What a bot is told when a rule denies its call.
pub(super) fn blocked(r: &TargetRule) -> String {
    format!("blocked by the user's rule “{}” (Settings → Permissions → Never or ask first). {NO_WAY_ROUND}", r.label())
}

/// What a call shows each kind of rule, worked out only for the kinds there are rules about.
#[derive(Default)]
struct Seen {
    emails: Vec<String>,
    numbers: Vec<String>,
    /// Sites (`site_target`): a host, "~" for a page that isn't on the web (only "only these sites" rules stop it), ""
    /// for an address that can't be read or runs code (which every website rule stops).
    hosts: Vec<String>,
    files: Vec<PathBuf>,
    /// A command's folder: it may write anywhere in it.
    folder: Option<PathBuf>,
    /// Whether it's a copy into the person's folders (what an old folder rule that asks first is about).
    export: bool,
    /// What goes out, each field on its own (never run together); None when the call sends nothing out.
    text: Option<Vec<String>>,
    /// Amounts in a tool server's call; None for one that's there but can't be read.
    amounts: Vec<Option<f64>>,
}

impl Seen {
    fn of(ctx: &ToolCtx, name: &str, args: &Value, rules: &[TargetRule]) -> Seen {
        let about = |k: &str| rules.iter().any(|r| r.kind == k);
        let ext = crate::ext::split(name).map(|(s, _)| s);
        // A tool server's write (not its reads: they send nothing anywhere).
        let ext_write = ext.is_some() && !is_read_only(&ctx.db, name);
        let mut s = Seen { export: name == "file_export", ..Default::default() };
        if about("email") {
            s.emails = match name {
                "email_send" | "email_draft" | "mail_send" => under_keys(args, &["to", "cc", "bcc"], true).iter().flat_map(|t| addresses_in(t)).collect(),
                _ if ext_write => recipients(args),
                _ => vec![],
            };
        }
        if about("message") && name == "messages_send" {
            s.numbers = args["to"].as_str().unwrap_or("").split([',', ';']).map(str::trim).filter(|t| !t.is_empty())
                .map(|t| if t.contains('@') { addresses_in(t).pop().unwrap_or_default() } else { phone(t) }).collect();
        }
        if about("site") {
            s.hosts = match (name, ext) {
                ("web_fetch" | "computer_open", _) => args["url"].as_str().and_then(site_target).into_iter().collect(),
                // The browser goes wherever an address it's given leads (no scheme: https).
                (_, Some(crate::ext::BROWSER)) => under_keys(args, &["url", "uri", "href", "link"], false).iter().filter_map(|u| site_target(u)).collect(),
                // Any other tool server: every value that is a web address, under whatever name.
                (_, Some(_)) => web_addresses(args).iter().filter_map(|u| site_target(u)).collect(),
                _ => vec![],
            };
        }
        if about("files") || about("folder") {
            (s.files, s.folder) = places(ctx, name, args, ext_write);
        }
        if about("words") && (matches!(name, "email_draft" | "calendar_create") || (name != "ask_bot" && sends_out(ctx, name, args))) {
            let mut leaves = vec![];
            texts(args, &mut leaves);
            if name == "send_file" {
                leaves.extend(file_texts(ctx, args["path"].as_str().unwrap_or("")));
            }
            s.text = Some(leaves);
        }
        if about("amount") && ext.is_some_and(|s| s != crate::ext::BROWSER) {
            amounts(args, false, &mut s.amounts);
        }
        s
    }

    fn hits(&self, r: &TargetRule, all: &[TargetRule]) -> bool {
        let list = |targets: &[String], inside: &dyn Fn(&str, &str) -> bool| match r.outside() {
            None => targets.iter().any(|t| t.is_empty() || inside(&r.pattern, t)),
            // Rules for anyone outside a domain (or only these sites) together make one list: outside every one of them.
            Some(_) => {
                let lists: Vec<&str> = all.iter().filter(|o| o.kind == r.kind && o.action == r.action).filter_map(TargetRule::outside).collect();
                targets.iter().any(|t| t.is_empty() || lists.iter().all(|p| !inside(p, t)))
            }
        };
        match r.kind.as_str() {
            "email" => list(&self.emails, &email_inside),
            "message" => list(&self.numbers, &|p, t| if p.contains('@') { email_inside(p, t) } else { same_number(p, t) }),
            // "~" (not on the web) is under no site: only "only these sites" rules stop it.
            "site" => list(&self.hosts, &|p, h| under(h, p)),
            "folder" if r.exports_only() && !self.export => false,
            "files" | "folder" => {
                let p = Path::new(&r.pattern);
                self.files.iter().any(|f| f.starts_with(p)) || self.folder.as_ref().is_some_and(|f| f.starts_with(p) || p.starts_with(f))
            }
            "words" => self.text.as_ref().is_some_and(|all| all.iter().any(|t| !finds(t, &r.pattern).is_empty())),
            "amount" => {
                let limit: f64 = r.pattern.parse().unwrap_or(0.0);
                // One that's there but can't be read could be any amount.
                self.amounts.iter().any(|a| a.is_none_or(|v| v > limit))
            }
            _ => false,
        }
    }
}

/// Who a tool server's write goes to: everything under a key that says who (to, cc, recipients, attendees, guests,
/// participants, send_to, emailAddress…, not from or sender, nor a text's body), and any other value that is itself
/// an address or a short list of them ("Dana <dana@acme.com>, sam@acme.com"). A long text isn't searched for them.
fn recipients(v: &Value) -> Vec<String> {
    const WHO: &[&str] = &[
        "to", "cc", "bcc", "recipient", "recipients", "attendee", "attendees", "invitee", "invitees", "guest", "guests", "participant", "participants",
        "member", "members", "email", "emails", "mail", "address", "addresses", "send", "share", "invite",
    ];
    // Who it's from, not where it goes: left out, with all that's in it. (An owner or a user may be who it's given to.)
    const SENDER: &[&str] = &["from", "sender", "organizer", "author", "reply"];
    // Text: not a list of who, though what's in it is looked at (a message's own recipients, under it).
    const TEXT: &[&str] = &["body", "text", "content", "html", "message", "subject", "note", "notes", "description", "comment", "title"];
    fn walk(v: &Value, who: bool, out: &mut Vec<String>) {
        match v {
            Value::String(t) if who && t.chars().count() <= 2000 => out.extend(addresses_in(t)),
            Value::String(t) => out.extend(only_addresses(t)),
            Value::Array(a) => a.iter().for_each(|x| walk(x, who, out)),
            Value::Object(o) => {
                for (k, x) in o {
                    let words = key_words(k);
                    let has = |list: &[&str]| words.iter().any(|w| list.contains(&w.as_str()));
                    if has(SENDER) {
                        continue;
                    }
                    walk(x, !has(TEXT) && (who || has(WHO)), out);
                }
            }
            _ => {}
        }
    }
    let mut out = vec![];
    walk(v, false, &mut out);
    out
}

/// The addresses a value is, when it's nothing but addresses (one, or a list, each perhaps with a name: "Dana
/// <dana@acme.com>"); none for anything else, such as a sentence that mentions one.
fn only_addresses(t: &str) -> Vec<String> {
    if t.len() > 1000 || !t.contains('@') {
        return vec![];
    }
    let one = |p: &str| -> Option<String> {
        let p = p.trim();
        let a = match (p.rfind('<'), p.ends_with('>')) {
            (Some(i), true) => &p[i + 1..p.len() - 1],
            _ => p.trim_start_matches("mailto:"),
        };
        let a = a.trim().trim_matches('"');
        let ok = a.matches('@').count() == 1 && !a.contains(char::is_whitespace) && a.split('@').all(|x| !x.is_empty()) && a.rsplit('@').next().is_some_and(|d| d.contains('.'));
        ok.then(|| email_pattern(a.split('?').next().unwrap_or(a)))
    };
    let parts: Vec<Option<String>> = t.split([',', ';', '\n']).filter(|p| !p.trim().is_empty()).map(one).collect();
    if parts.iter().all(Option::is_some) { parts.into_iter().flatten().collect() } else { vec![] }
}

/// Every value in a call that is itself a web address (http, https, ws, wss, ftp, or one starting www.), under any
/// name (url, webhookUrl, callback_url, endpoint, link…). Not one inside a longer text.
fn web_addresses(v: &Value) -> Vec<String> {
    let mut all = vec![];
    texts(v, &mut all);
    all.into_iter()
        .map(|t| t.trim().to_string())
        .filter(|t| {
            let l = t.to_ascii_lowercase();
            t.len() <= 4000 && !t.contains(char::is_whitespace) && (["http://", "https://", "ws://", "wss://", "ftp://", "//", "www."].iter().any(|p| l.starts_with(p)))
        })
        .map(|t| if t.starts_with("//") { format!("https:{t}") } else { t })
        .collect()
}

/// A host the internet reads it: lower case, no dot at the end, a domain in letters of any alphabet as punycode.
fn ascii_host(h: &str) -> String {
    let h = h.trim().trim_end_matches('.').to_lowercase();
    match url::Host::parse(&h) {
        Ok(url::Host::Domain(d)) => d.trim_end_matches('.').to_string(),
        Ok(ip) => ip.to_string(),
        Err(_) => h,
    }
}

fn under(host: &str, d: &str) -> bool {
    host == d || host.ends_with(&format!(".{d}"))
}

/// An address or a domain (with @ or ! in front kept), lower case, the domain as the internet reads it.
fn email_pattern(p: &str) -> String {
    let p = p.trim().to_lowercase();
    match p.rsplit_once('@') {
        Some((local, d)) => format!("{local}@{}", ascii_host(d)),
        None => ascii_host(&p),
    }
}

fn email_inside(p: &str, address: &str) -> bool {
    let p = email_pattern(p);
    match p.strip_prefix('@') {
        Some(d) => address.rsplit_once('@').is_some_and(|(_, h)| under(h, d)),
        None if p.contains('@') => address == p,
        None => address.rsplit_once('@').is_some_and(|(_, h)| under(h, &p)),
    }
}

/// Every address in a To, Cc or Bcc, however it's written ("Dana <dana@acme.com>", a list, mailto:, quotes): each
/// piece with an @, so `"x@acme.com"@evil.example` counts as both (and is outside acme.com).
fn addresses_in(s: &str) -> Vec<String> {
    s.split(|c: char| c.is_whitespace() || ",;<>\"'()[]".contains(c))
        .map(|a| a.trim_start_matches("mailto:").split('?').next().unwrap_or("").trim_matches('.'))
        .filter(|a| a.contains('@'))
        .map(email_pattern)
        .collect()
}

/// A phone number's digits, with + for an international one (00 too).
fn phone(s: &str) -> String {
    let digits: String = s.chars().filter(char::is_ascii_digit).collect();
    let t = s.trim();
    match (t.starts_with('+'), digits.strip_prefix("00")) {
        (true, _) => format!("+{digits}"),
        (false, Some(rest)) => format!("+{rest}"),
        _ => digits,
    }
}

/// The same number written two ways (+31 6 1234 5678 and 06 1234 5678): their last 9 digits.
fn same_number(p: &str, t: &str) -> bool {
    let (p, t) = (p.trim_start_matches('+'), t.trim_start_matches('+'));
    if p.len() >= 9 && t.len() >= 9 { p[p.len() - 9..] == t[t.len() - 9..] } else { p == t }
}

/// The site an address goes to, the way the browser reads it ("https://acme.com:x@evil.example" is evil.example), ""
/// when it isn't a web address at all (javascript:, data:, file:…). Without a scheme it's https.
pub(crate) fn site_host(url: &str) -> String {
    let u = url.trim();
    let full = if u.contains("://") { u.to_string() } else { format!("https://{u}") };
    match url::Url::parse(&full) {
        Ok(p) if matches!(p.scheme(), "http" | "https" | "ws" | "wss" | "ftp") => p.host_str().map(ascii_host).unwrap_or_default(),
        _ => String::new(),
    }
}

/// What a website rule sees in an address the browser goes to: None for a blank page (nothing to see); "~" for a page
/// that isn't on the web (a file, about:, the browser's own, mailto:…: only "only these sites" rules stop it); "" for
/// one that runs code or shows what's in the address itself (javascript:, data:, blob:) or can't be read, which every
/// website rule stops; else its host. view-source: is the page it shows.
pub(crate) fn site_target(url: &str) -> Option<String> {
    let u = url.trim();
    if u.is_empty() || u.eq_ignore_ascii_case("about:blank") {
        return None;
    }
    let lower = u.to_ascii_lowercase();
    // A scheme (evil.example:8080 is a host and its port, and acme.com:pw@evil.example a host with a password, read
    // as https: a name with a dot in it is taken for a host).
    let scheme = lower.split_once(':').filter(|(s, rest)| {
        s.starts_with(|c: char| c.is_ascii_alphabetic()) && s.chars().all(|c| c.is_ascii_alphanumeric() || "+-".contains(c)) && !rest.starts_with(|c: char| c.is_ascii_digit())
    });
    Some(match scheme.map(|(s, _)| s) {
        None | Some("http" | "https" | "ws" | "wss" | "ftp") => site_host(u),
        Some("view-source") => return site_target(&u["view-source:".len()..]),
        Some("javascript" | "data" | "blob" | "vbscript") => String::new(),
        Some(_) => "~".into(),
    })
}

/// The site rule a page (one a link or a redirect led to, or one open already) runs into, if any.
pub(crate) fn site_stop(db: &Db, url: &str) -> Option<TargetRule> {
    let rules: Vec<TargetRule> = target_rules(db).into_iter().filter(|r| r.kind == "site").collect();
    if rules.is_empty() {
        return None;
    }
    let seen = Seen { hosts: vec![site_target(url)?], ..Default::default() };
    rules.iter().find(|r| seen.hits(r, &rules)).cloned()
}

/// What a bot is told when a page it got to by a link or a redirect is one a rule keeps it off.
pub(crate) fn left_page(r: &TargetRule, url: &str) -> String {
    format!("the page went to {}, and the user's rule “{}” keeps bots off it, so Mimir left the page. {NO_WAY_ROUND}", site_host(url), r.label())
}

/// The client web_fetch uses: with website rules, one that won't follow a redirect to a site they stop (an ask can't
/// be asked mid-fetch, so that stops too: the bot can fetch the address itself and be asked).
pub(super) fn fetch_client(ctx: &ToolCtx) -> Result<reqwest::Client> {
    if !target_rules(&ctx.db).iter().any(|r| r.kind == "site") {
        return Ok(ctx.http.clone());
    }
    let db = ctx.db.clone();
    let policy = reqwest::redirect::Policy::custom(move |a| {
        if a.previous().len() >= 10 || is_private_host(a.url().as_str()) {
            a.stop()
        } else if let Some(r) = site_stop(&db, a.url().as_str()) {
            let why = format!("it redirected to {}, which the user's rule “{}” keeps bots off. {NO_WAY_ROUND}", site_host(a.url().as_str()), r.label());
            a.error(why)
        } else {
            a.follow()
        }
    });
    Ok(reqwest::Client::builder().timeout(Duration::from_secs(20)).redirect(policy).dns_resolver(Arc::new(PublicDns)).user_agent("Mozilla/5.0").build()?)
}

/// Why a browser step may not start where the browser is, if a site rule keeps bots off that page: the page its last
/// step showed, or, before any this turn, the one open on the bots' computer (`screen`, read only then).
pub(crate) async fn browser_stop<F: std::future::Future<Output = Option<String>>>(db: &Db, shown: Option<String>, on_computer: bool, screen: impl FnOnce() -> F) -> Option<String> {
    if !sites_ruled(db) {
        return None;
    }
    let url = match shown {
        Some(u) => u,
        None if on_computer => screen().await?,
        None => return None,
    };
    site_stop(db, &url).map(|r| left_page(&r, &url))
}

/// The bots' computer may not stay on a site the rules keep it off: checked before a step and after it (a link, a
/// redirect, a page it was on before the rule), leaving the page when it is. A screen it can't read is left alone.
pub(super) async fn computer_page(ctx: &ToolCtx) -> Result<()> {
    if !target_rules(&ctx.db).iter().any(|r| r.kind == "site") {
        return Ok(());
    }
    let Some(url) = crate::computer::screen_url().await else { return Ok(()) };
    let Some(r) = site_stop(&ctx.db, &url) else { return Ok(()) };
    crate::computer::leave_page().await;
    bail!("{}", left_page(&r, &url))
}

/// Strings (and numbers) under these keys at any depth, or (`top`) only at the top: a tool server nests its recipients
/// and addresses, a built-in tool doesn't.
fn under_keys(v: &Value, keys: &[&str], top: bool) -> Vec<String> {
    fn find(v: &Value, keys: &[&str], out: &mut Vec<String>) {
        match v {
            Value::Object(o) => o.iter().for_each(|(k, x)| if keys.contains(&k.to_lowercase().as_str()) { texts(x, out) } else { find(x, keys, out) }),
            Value::Array(a) => a.iter().for_each(|x| find(x, keys, out)),
            _ => {}
        }
    }
    let mut out = vec![];
    match v {
        Value::Object(o) if top => keys.iter().filter_map(|k| o.get(*k)).for_each(|x| texts(x, &mut out)),
        _ => find(v, keys, &mut out),
    }
    out
}

/// Every string and number in a call, to look for words in.
fn texts(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::String(s) => out.push(s.clone()),
        Value::Number(n) => out.push(n.to_string()),
        Value::Array(a) => a.iter().for_each(|x| texts(x, out)),
        Value::Object(o) => o.values().for_each(|x| texts(x, out)),
        _ => {}
    }
}

/// The text of a workspace file (or every file in a folder) a bot sends to a chat others see, up to 5 MB.
fn file_texts(ctx: &ToolCtx, rel: &str) -> Vec<String> {
    let p = Path::new(rel.trim().trim_start_matches("./"));
    if rel.trim().is_empty() || p.components().any(|c| !matches!(c, Component::Normal(_))) {
        return vec![];
    }
    let Ok(root) = ws(ctx).map(|w| crate::files::root(&ctx.db, w)) else { return vec![] };
    let (mut out, mut left, mut todo) = (vec![], 5_000_000usize, vec![root.join(p)]);
    while let Some(at) = todo.pop() {
        match std::fs::symlink_metadata(&at) {
            Ok(m) if m.is_dir() => todo.extend(std::fs::read_dir(&at).into_iter().flatten().flatten().map(|e| e.path())),
            Ok(m) if m.is_file() && left > 0 => {
                let bytes = std::fs::read(&at).unwrap_or_default();
                let take = bytes.len().min(left);
                left -= take;
                out.push(String::from_utf8_lossy(&bytes[..take]).into_owned());
            }
            _ => {}
        }
    }
    out
}

/// How a words rule compares. Letters only ("Falcon", "Project Falcon"): whole words, so "Hike" isn't in "hikers".
/// Digits only (an account number, at least 6): anywhere, with dots between them too. Anything else (an IBAN):
/// anywhere.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Form {
    Letters,
    Digits,
    Mixed,
}

/// What a words rule looks for, as it's compared (`flatten`), and how.
fn word_form(pattern: &str) -> (String, Form) {
    let (flat, _) = flatten(&decoded(pattern), false);
    let digits: String = flat.chars().filter(|c| *c != '.').collect();
    if !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()) {
        (digits, Form::Digits)
    } else if flat.chars().all(char::is_alphabetic) {
        (flat, Form::Letters)
    } else {
        (flat, Form::Mixed)
    }
}

/// Each character of a text as it's read, where it is in the text: %-escapes undone (as in an address, "+" a space),
/// and fullwidth letters and digits ("１２３") as their plain ones.
fn decoded(s: &str) -> Vec<(usize, usize, char)> {
    let b = s.as_bytes();
    let esc = |i: usize| -> Option<u8> {
        let h = b.get(i + 1..i + 3).filter(|h| b[i] == b'%' && h.iter().all(u8::is_ascii_hexdigit))?;
        u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok()
    };
    let plain = |c: char| match c {
        '\u{ff01}'..='\u{ff5e}' => char::from_u32(c as u32 - 0xfee0).unwrap_or(c),
        '+' => ' ',
        c => c,
    };
    let (mut out, mut i) = (vec![], 0);
    while i < b.len() {
        if let Some(first) = esc(i) {
            let n = match first {
                0xc0..=0xdf => 2,
                0xe0..=0xef => 3,
                0xf0..=0xf7 => 4,
                _ => 1,
            };
            let bytes: Option<Vec<u8>> = (0..n).map(|k| esc(i + 3 * k)).collect();
            match bytes.and_then(|v| String::from_utf8(v).ok()).and_then(|t| t.chars().next()) {
                Some(c) => {
                    out.push((i, i + 3 * n, plain(c)));
                    i += 3 * n;
                }
                None => {
                    out.push((i, i + 3, '\u{fffd}'));
                    i += 3;
                }
            }
            continue;
        }
        let c = s[i..].chars().next().unwrap_or(' ');
        out.push((i, i + c.len_utf8(), plain(c)));
        i += c.len_utf8();
    }
    out
}

/// The characters compared, lower case, without spaces, dashes or invisible ones (and dots, for a number), with where
/// each starts in it and which character it is.
fn flatten(chars: &[(usize, usize, char)], dots: bool) -> (String, Vec<(usize, usize)>) {
    let (mut flat, mut at) = (String::new(), vec![]);
    for (k, (_, _, c)) in chars.iter().enumerate() {
        if skipped(*c) || (dots && *c == '.') {
            continue;
        }
        at.push((flat.len(), k));
        flat.extend(c.to_lowercase());
    }
    (flat, at)
}

/// What the words rule doesn't compare: spaces, dashes and invisible characters.
fn skipped(c: char) -> bool {
    c.is_whitespace() || matches!(c, '-' | '\u{2010}'..='\u{2015}' | '\u{2212}' | '\u{fe58}' | '\u{fe63}' | '\u{ff0d}') || invisible(c)
}

fn invisible(c: char) -> bool {
    matches!(c, '\u{00ad}' | '\u{200b}'..='\u{200f}' | '\u{2060}' | '\u{feff}')
}

/// Where a words rule's words are in a text, as byte ranges of it: found without case, spaces, dashes or invisible
/// characters ("NL91 abna-0417" is "nl91abna0417"), %-escaped or fullwidth too.
fn finds(text: &str, pattern: &str) -> Vec<(usize, usize)> {
    let (w, form) = word_form(pattern);
    if w.is_empty() {
        return vec![];
    }
    let chars = decoded(text);
    let (flat, at) = flatten(&chars, form == Form::Digits);
    // A letter or digit next to it (an invisible character between doesn't part them).
    let joined = |mut k: usize, back: bool| loop {
        k = match (back, k) {
            (true, 0) => return false,
            (true, k) => k - 1,
            (false, k) if k + 1 >= chars.len() => return false,
            (false, k) => k + 1,
        };
        if !invisible(chars[k].2) {
            return chars[k].2.is_alphanumeric();
        }
    };
    let (mut out, mut from) = (vec![], 0);
    while let Some(p) = flat[from..].find(&w) {
        let i = from + p;
        from = i + flat[i..].chars().next().map_or(1, char::len_utf8);
        let end = i + w.len();
        let (Ok(a), b) = (at.binary_search_by_key(&i, |x| x.0), at.partition_point(|x| x.0 < end)) else { continue };
        // Not halfway into a character whose lower case is longer.
        if at.get(b).is_some_and(|x| x.0 != end) {
            continue;
        }
        let (ka, kb) = (at[a].1, at[b - 1].1);
        if form == Form::Letters && (joined(ka, true) || joined(kb, false)) {
            continue;
        }
        out.push((chars[ka].0, chars[kb].1));
    }
    out
}

/// Text with every words rule's words in it as "••••". Used where it leaves without a check of its own: a message
/// to a chat others see (`keep_words_in`), a webhook, a phone's notification.
pub fn blank_words(db: &Db, text: &str) -> String {
    let rules: Vec<TargetRule> = target_rules(db).into_iter().filter(|r| r.kind == "words").collect();
    if rules.is_empty() {
        return text.to_string();
    }
    let mut spans: Vec<(usize, usize)> = rules.iter().flat_map(|r| finds(text, &r.pattern)).collect();
    spans.sort();
    let (mut out, mut from) = (String::with_capacity(text.len()), 0);
    for (a, b) in spans {
        if a >= from {
            out.push_str(&text[from..a]);
            out.push_str("••••");
            from = b;
        } else if b > from {
            from = b;
        }
    }
    out.push_str(&text[from..]);
    out
}

/// A message to a chat others see (a group, a guest's) with a words rule's words in it: each becomes "••••", whoever
/// wrote it, a Never rule or an ask (it can't be asked there). Your own chats get it as it is.
pub(crate) fn keep_words_in(db: &Db, chat: i64, text: &str) -> String {
    if words_guard(db, chat) { blank_words(db, text) } else { text.to_string() }
}

/// Where a call writes, deletes or copies (from and to), as real paths; and a command's folder.
fn places(ctx: &ToolCtx, name: &str, args: &Value, ext_write: bool) -> (Vec<PathBuf>, Option<PathBuf>) {
    let in_ws = |rel: &str| ws(ctx).ok().and_then(|w| real_path(&crate::files::root(&ctx.db, w).join(rel.trim().trim_start_matches("./")).to_string_lossy()));
    let s = |k: &str| args[k].as_str().unwrap_or("");
    match name {
        "file_write" | "file_delete" => (in_ws(s("path")).into_iter().collect(), None),
        // Where each file really lands (a folder exported into ~/Documents lands in ~/Documents/<its name>), not just
        // the folder named: a rule for ~/Documents/private holds for an export of "private" into ~/Documents.
        "file_export" => {
            let mut out: Vec<PathBuf> = in_ws(s("path")).into_iter().collect();
            match ws(ctx).and_then(|w| crate::files::export_plan(&ctx.db, w, s("path"), s("dest"))) {
                Ok((dir, files, _)) => out.extend(std::iter::once(dir).chain(files.into_iter().map(|(_, to)| to))),
                // Can't tell where it would go: it won't go anywhere either (the export fails the same way).
                Err(_) => out.extend(real_path(s("dest"))),
            }
            (out, None)
        }
        "shell_run" => (vec![], real_path(args["folder"].as_str().map(String::from).unwrap_or_else(|| ctx.db.bot(ctx.bot_id).map(|b| b.workdir).unwrap_or_default()).as_str())),
        // Files handed to another bot are copied, from here into its workspace.
        "ask_bot" => {
            let files: Vec<&str> = args["files"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
            let helper = ctx.db.bots().ok().and_then(|b| b.into_iter().find(|b| b.name.eq_ignore_ascii_case(s("bot").trim()) || b.id.to_string() == s("bot").trim()));
            let theirs = helper.and_then(|h| crate::files::workspace(&ctx.db, h.id, ctx.chat_id, true, mine(ctx)).ok()).map(|w| crate::files::root(&ctx.db, w));
            let mut out: Vec<PathBuf> = files.iter().filter_map(|f| in_ws(f)).collect();
            if let Some(root) = theirs.filter(|_| !files.is_empty()) {
                out.extend(files.iter().filter_map(|f| Path::new(f).file_name()).filter_map(|n| real_path(&root.join(n).to_string_lossy())));
            }
            (out, None)
        }
        // A tool server's write: any full path it's given.
        _ if ext_write => {
            let keys = ["path", "paths", "file", "files", "filename", "filepath", "dest", "destination", "target", "directory", "dir", "folder", "source", "src"];
            let full = |p: &String| p.starts_with('/') || p.starts_with("~/") || p.get(1..3).is_some_and(|d| d == ":\\" || d == ":/");
            (under_keys(args, &keys, false).iter().map(|p| p.trim().to_string()).filter(full).filter_map(|p| real_path(&p)).collect(), None)
        }
        _ => (vec![], None),
    }
}

/// A full path (~ is the home folder) as it really is: `..` taken out, and the nearest folder on the way that exists
/// with any link in it resolved, then the rest.
pub(crate) fn real_path(p: &str) -> Option<PathBuf> {
    let p = p.trim();
    let p = match p.strip_prefix('~') {
        Some(rest) => crate::user_home()?.join(rest.trim_start_matches(['/', '\\'])),
        None => PathBuf::from(p),
    };
    if !p.is_absolute() {
        return None;
    }
    let mut clean = PathBuf::new();
    for c in p.components() {
        match c {
            Component::ParentDir => {
                clean.pop();
            }
            Component::CurDir => {}
            c => clean.push(c),
        }
    }
    let (mut at, mut rest) = (clean, vec![]);
    while !at.exists() {
        rest.push(at.file_name()?.to_owned());
        at = at.parent()?.to_path_buf();
    }
    let mut real = at.canonicalize().ok()?;
    real.extend(rest.iter().rev());
    Some(real)
}

/// Whether a key names an amount: its last word does (amount, unitPrice, account_fee, amount_to_pay), or it's an amount
/// and what it's for (amountFromAccount, price_per_day). Not what only belongs to one: its id, currency, date or count,
/// or who it's paid to. None: it says neither way.
fn names_amount(words: &[String]) -> Option<bool> {
    const AMOUNT: &[&str] = &["amount", "amt", "total", "subtotal", "price", "cost", "fee", "sum"];
    const PAY: &[&str] = &["payment", "pay", "charge"];
    const FOR: &[&str] = &["to", "from", "per"];
    const WHAT_FOR: &[&str] = &["to", "from", "account", "payee", "day", "days", "period"];
    const NOT: &[&str] = &[
        "id", "ids", "count", "currency", "type", "method", "date", "time", "code", "name", "label", "description", "note", "status", "ref", "reference", "url",
        "key", "token", "mode", "kind", "to", "from", "account", "iban", "payee", "center", "centre", "terms", "number", "period", "schedule", "frequency", "interval",
        "day", "days",
    ];
    let is = |list: &[&str], w: &String| list.contains(&w.as_str());
    if words.last().is_some_and(|w| is(AMOUNT, w)) {
        return Some(true);
    }
    if let Some(at) = words.iter().position(|w| is(AMOUNT, w))
        && let Some(to) = words[at..].iter().position(|w| is(FOR, w)).map(|i| at + i)
        && !words[at..to].iter().any(|w| is(NOT, w))
        && !words[to..].iter().any(|w| is(NOT, w) && !is(WHAT_FOR, w))
    {
        return Some(true);
    }
    match words.iter().any(|w| is(NOT, w)) {
        true => Some(false),
        false => words.iter().any(|w| is(AMOUNT, w) || is(PAY, w)).then_some(true),
    }
}

/// Amounts in a tool server's call: under a key that names one (`names_amount`), or a value beside a currency; each
/// number in it. Text without a digit in it (a cost centre's name, who it's paid to) is no amount.
fn amounts(v: &Value, inside: bool, out: &mut Vec<Option<f64>>) {
    match v {
        Value::Number(n) if inside => out.push(n.as_f64().map(f64::abs)),
        Value::String(s) if inside && s.chars().any(|c| c.is_ascii_digit() || ('\u{ff10}'..='\u{ff19}').contains(&c)) => out.push(read_amount(s).map(|(v, _)| v)),
        Value::Array(a) => a.iter().for_each(|x| amounts(x, inside, out)),
        Value::Object(o) => {
            let priced = o.keys().any(|k| key_words(k).iter().any(|w| w == "currency"));
            for (k, x) in o {
                let words = key_words(k);
                // What's under a key that isn't an amount can still hold one: {"to": {"amount": 5000}}.
                let money = names_amount(&words).unwrap_or(inside || (priced && words == ["value"]));
                amounts(x, money, out);
            }
        }
        _ => {}
    }
}

/// A number as people write amounts: 1250, 1,250.00, 1.250,00, € 1 250, 1'250, -50, EUR 12, 1250 usd, 50,-. With one
/// separator and three digits after it (1,250 or 1.250) it's the larger reading, what a limit must not let through,
/// and says it was unsure. Only currency signs and a three-letter code come off: anything else left ("5k", "2
/// million") and it's None, as it isn't one number that can be read.
pub(crate) fn read_amount(s: &str) -> Option<(f64, bool)> {
    let sign = |c: char| c.is_whitespace() || "€$£¥₹₩₽₺₪₫฿₴₦¢+-\u{2212}".contains(c);
    let code = |c: &str| c.len() == 3 && c.chars().all(|x| x.is_ascii_alphabetic());
    let mut t = s.trim_matches(sign);
    if t.get(..3).is_some_and(code) && t[3..].starts_with(|c: char| !c.is_alphabetic()) {
        t = t[3..].trim_matches(sign);
    }
    if t.len() > 3 && t.is_char_boundary(t.len() - 3) && code(&t[t.len() - 3..]) && !t[..t.len() - 3].ends_with(char::is_alphabetic) {
        t = t[..t.len() - 3].trim_matches(sign);
    }
    let t: String = t.chars().map(|c| if ('\u{ff10}'..='\u{ff19}').contains(&c) { char::from_u32(c as u32 - 0xfee0).unwrap_or(c) } else { c }).collect();
    if t.is_empty() || !t.chars().all(|c| c.is_ascii_digit() || " .,'\u{a0}\u{202f}".contains(c)) {
        return None;
    }
    let t: String = t.chars().filter(|c| !matches!(c, ' ' | '\'' | '\u{a0}' | '\u{202f}')).collect();
    let (dot, comma) = (t.rfind('.'), t.rfind(','));
    let digits = |s: &str| s.chars().filter(char::is_ascii_digit).collect::<String>();
    let (int, frac, unsure) = match (dot, comma) {
        (Some(d), Some(c)) => {
            let at = d.max(c);
            if t.matches(&t[at..at + 1]).count() > 1 {
                return None;
            }
            (digits(&t[..at]), t[at + 1..].to_string(), false)
        }
        (Some(i), None) | (None, Some(i)) => {
            let sep = &t[i..i + 1];
            let after = &t[i + 1..];
            match (t.matches(sep).count(), after.len()) {
                (1, 3) => (digits(&t), String::new(), true),
                (1, _) => (t[..i].to_string(), after.to_string(), false),
                _ => (digits(&t), String::new(), false),
            }
        }
        (None, None) => (t.clone(), String::new(), false),
    };
    if int.is_empty() && frac.is_empty() || !frac.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    format!("{}.{}", if int.is_empty() { "0" } else { &int }, if frac.is_empty() { "0" } else { &frac }).parse().ok().map(|v| (v, unsure))
}

/// What the person's AI account is told when it turns their words into rules. Its answer is only a proposal: each rule
/// is checked like the form's, and nothing is saved until they accept it.
pub const PROPOSE: &str = r#"You turn a person's rule for their AI bots into checks the app Mimir can run on every action a bot takes. Answer with JSON only, no other text: {"rules": [{"kind": "...", "pattern": "...", "action": "deny"}], "cant": "..."}.
The kinds, and exactly what each one checks:
- email: who an email goes to (To, Cc, Bcc). pattern: an address (dana@acme.com), a domain with its subdomains (acme.com), or !acme.com for anyone outside it.
- message: who a text from Messages on the person's Mac goes to. pattern: a phone number with its country code (+31612345678), or ! before it for anyone else.
- site: websites the bots open (reading a page, the browser, the bots' computer). pattern: a site with its subdomains (example.com), or !example.com for only that site; several ! rules together mean only those sites.
- files: files written, deleted or copied in a folder or file on the person's computer. pattern: its full path (~ is the home folder).
- words: words or a number that may never be sent out (in an email, a message, a web address, a tool server's call, typing on the bots' computer). pattern: the words or number exactly as the person gave them; a number has at least 6 digits.
- amount: an amount over a limit in a call to a tool server (a payment, a transfer, an order). pattern: the limit as a plain number, like 500.
action: "deny" for never, "ask" for ask first.
Use only what the person said: never invent an address, site, folder, number or limit. Leave out what none of these kinds can check (tone or manners, what a reply says, an amount paid on a website's own page, anything about the person's own actions), and say in "cant", in one or two short plain sentences to the person, what Mimir can't check and why. "cant" is "" when everything fits. If nothing fits, rules is []."#;

/// The AI's answer to PROPOSE, each rule checked as the form's are (nothing saved): the ones that hold, in words, with
/// what each can't see; the ones that didn't pass and why; what it says Mimir can't check.
pub fn read_proposal(reply: &str) -> Value {
    let body = match (reply.find('{'), reply.rfind('}')) {
        (Some(a), Some(b)) if a < b => &reply[a..=b],
        _ => "",
    };
    let v: Value = serde_json::from_str(body).unwrap_or(Value::Null);
    let (mut rules, mut skipped) = (vec![], vec![]);
    for r in v["rules"].as_array().into_iter().flatten() {
        let Ok(r) = serde_json::from_value::<TargetRule>(r.clone()) else { continue };
        match check_rule(&r) {
            Ok(r) if !rules.iter().any(|x: &Value| x["kind"] == r.kind && x["pattern"] == r.pattern) => rules.push(shown(&r)),
            Ok(_) => {}
            Err(e) => skipped.push(format!("“{}”: {e:#}", truncate(&r.pattern, 80))),
        }
    }
    let cant = v["cant"].as_str().map(|c| truncate(c.trim(), 400)).filter(|c| !c.is_empty());
    let cant = cant.or_else(|| (rules.is_empty() && skipped.is_empty()).then(|| "Mimir can't turn that into a check it can run: it only sees who emails and messages go to, which websites are opened, which files are changed, words in what's sent out, and amounts in a tool server's call.".to_string()));
    json!({"rules": rules, "skipped": skipped, "cant": cant})
}

/// A rule as Settings shows it.
pub fn shown(r: &TargetRule) -> Value {
    json!({"label": r.label(), "blind": r.blind(), "kind": r.kind, "pattern": r.pattern, "action": r.action})
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db(tag: &str) -> Db {
        let p = std::env::temp_dir().join(format!("mimir-never-{tag}-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&p);
        let db = Db::open(&p).unwrap();
        // A tool server that writes, and one that only reads (neither is ever started here).
        db.set_setting("mcp_servers", r#"[{"name":"pay","command":"/nonexistent/mimir-test-pay"}]"#).unwrap();
        db.set_setting("mcp_tools:pay", r#"[{"name":"transfer","read_only":false},{"name":"quote","read_only":true}]"#).unwrap();
        crate::ext::confirm_read_only(&db, "pay", &["quote".into()]).unwrap();
        // A Microsoft sign-in that isn't there: an email fails after its approval, which is all these need.
        db.set_setting("email_accounts", r#"[{"host":"127.0.0.1","port":9,"smtp_host":"127.0.0.1","smtp_port":9,"user":"me@example.com","oauth":"gone"}]"#).unwrap();
        db
    }

    fn rule(kind: &str, pattern: &str) -> TargetRule {
        TargetRule { kind: kind.into(), pattern: pattern.into(), action: "deny".into() }
    }

    fn hit(ctx: &ToolCtx, name: &str, args: Value) -> Option<String> {
        target_rule(ctx, name, &args).map(|r| r.label())
    }

    async fn asked(db: &Db) -> crate::db::Approval {
        for _ in 0..200 {
            if let Some(a) = db.approvals_pending().unwrap().pop() {
                return a;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("nothing asked")
    }

    #[test]
    fn who_an_email_goes_to_can_t_slip_past_in_any_form() {
        let db = db("email");
        let ctx = ToolCtx::new(db.clone(), 1, 0);
        set_target_rules(&db, &[rule("email", "!Acme.com"), rule("email", "!acme.org")]).unwrap();
        let mail = |to: &str, cc: &str| json!({"to": to, "cc": cc, "subject": "s", "body": "b"});
        assert_eq!(hit(&ctx, "email_send", mail("sam@acme.com", "")), None);
        assert_eq!(hit(&ctx, "email_send", mail("sam@mail.ACME.com.", "kim@acme.org")), None, "subdomains, case, a dot at the end; both domains count as inside");
        for (to, cc) in [
            ("sam@acme.com, eve@evil.example", ""),
            ("sam@acme.com", "\"Eve\" <eve@evil.example>"),
            ("\"sam@acme.com\"@evil.example", ""),
            ("Sam <sam@acme.com>;eve@evil.example", ""),
            ("mailto:eve@evil.example?subject=x", ""),
            ("sam@acme.com.evil.example", ""),
            ("sam@аcme.com", ""), // a Cyrillic а
        ] {
            assert_eq!(hit(&ctx, "mail_send", mail(to, cc)).as_deref(), Some("Emails to anyone outside acme.com"), "{to} {cc}");
        }
        // Bcc, and a tool server's own way of saying who: an array of objects.
        assert!(hit(&ctx, "email_send", json!({"to": "sam@acme.com", "bcc": "eve@evil.example"})).is_some());
        assert!(hit(&ctx, "pay__transfer", json!({"recipients": [{"email": "eve@evil.example", "name": "Eve"}]})).is_some());
        assert!(hit(&ctx, "pay__quote", json!({"to": "eve@evil.example"})).is_none(), "a read sends nothing");
        // A tool server's recipients under any name, and any value that is itself an address or a list of them.
        for args in [
            json!({"message": {"subject": "s", "toRecipients": [{"emailAddress": {"address": "eve@evil.example"}}]}}),
            json!({"send_to": "eve@evil.example"}),
            json!({"email": "Eve <eve@evil.example>"}),
            json!({"guests": ["sam@acme.com", "eve@evil.example"]}),
            json!({"participants": [{"id": 1, "contact": "eve@evil.example"}]}),
            json!({"event": {"attendees": [{"email": "eve@evil.example", "optional": true}]}}),
            json!({"whoever": "sam@acme.com; Eve <eve@evil.example>"}),
        ] {
            assert!(hit(&ctx, "pay__transfer", args.clone()).is_some(), "{args}");
        }
        // Who it's from isn't who it goes to, and a long text isn't searched for addresses.
        assert!(hit(&ctx, "pay__transfer", json!({"from": "me@gmail.example", "sender": {"emailAddress": {"address": "me@gmail.example"}}, "to": "sam@acme.com"})).is_none());
        assert!(hit(&ctx, "pay__transfer", json!({"body": "Thanks! Eve (eve@evil.example) will join.", "notes": "ask eve@evil.example"})).is_none());
        // An address of its own, in letters of another alphabet or not.
        set_target_rules(&db, &[rule("email", "dana@bücher.de")]).unwrap();
        assert!(hit(&ctx, "email_draft", mail("Dana <DANA@xn--bcher-kva.de>", "")).is_some());
    }

    #[test]
    fn messages_websites_and_their_tricks() {
        let db = db("site");
        let ctx = ToolCtx::new(db.clone(), 1, 0);
        set_target_rules(&db, &[rule("message", "+31 6 1234 5678"), rule("site", "Evil.example")]).unwrap();
        assert!(hit(&ctx, "messages_send", json!({"to": "06-1234 5678", "text": "x"})).is_some(), "the same number written nationally");
        assert!(hit(&ctx, "messages_send", json!({"to": "+44 20 7946 0000", "text": "x"})).is_none());
        for url in [
            "https://evil.example/x",
            "https://WWW.evil.example./",
            "https://acme.com:pw@evil.example/",
            "https://acme.com@shop.evil.example/",
            "evil.example/login",
            "javascript:location='https://evil.example'",
            "data:text/html,<script>location='//evil.example'</script>",
        ] {
            assert!(hit(&ctx, "browser__browser_navigate", json!({"url": url})).is_some(), "{url}");
        }
        assert!(hit(&ctx, "web_fetch", json!({"url": "https://notevil.example/"})).is_none());
        assert!(hit(&ctx, "browser__browser_tabs", json!({"action": "new", "url": "https://evil.example"})).is_some());
        assert!(hit(&ctx, "pay__transfer", json!({"callback": {"url": "https://evil.example/hook"}})).is_some(), "a tool server's web address");
        assert!(hit(&ctx, "pay__transfer", json!({"uri": "notes://evil.example"})).is_none(), "not a web address");
        // A tool server's web address under any name: any value that is one.
        for args in [json!({"webhookUrl": "https://evil.example/h"}), json!({"callback_url": "https://x.evil.example"}), json!({"endpoint": "wss://evil.example/s"}), json!({"link": "www.evil.example/a"}), json!({"opts": [{"where": "http://evil.example"}]})] {
            assert!(hit(&ctx, "pay__transfer", args.clone()).is_some(), "{args}");
        }
        assert!(hit(&ctx, "pay__transfer", json!({"note": "see https://evil.example for more"})).is_none(), "not inside a longer text");
        // A plain website rule stops that site and what runs code, not a page that isn't on the web.
        for url in ["about:blank", "file:///home/me/a.html", "about:newtab", "chrome://settings", "mailto:sam@acme.com", ""] {
            assert!(hit(&ctx, "browser__browser_navigate", json!({"url": url})).is_none(), "{url}");
            assert!(site_stop(&db, url).is_none(), "{url}");
        }
        for url in ["blob:https://acme.com/1234", "JavaScript:alert(1)", "view-source:https://evil.example/"] {
            assert!(hit(&ctx, "browser__browser_navigate", json!({"url": url})).is_some(), "{url}");
        }
        // Only these sites: several together are one list, and a look-alike or an address that isn't one is outside it.
        set_target_rules(&db, &[rule("site", "!acme.com"), rule("site", "!https://docs.acme.org/x")]).unwrap();
        assert_eq!(target_rules(&db)[1].pattern, "!docs.acme.org");
        for ok in ["https://acme.com", "https://shop.acme.com/x", "https://docs.acme.org"] {
            assert!(hit(&ctx, "computer_open", json!({"url": ok})).is_none(), "{ok}");
        }
        for bad in ["https://acme.org", "https://xn--acme-xyz.com", "https://аcme.com", "https://acme.com.evil.example", "file:///etc/passwd", "chrome://settings"] {
            assert_eq!(hit(&ctx, "computer_open", json!({"url": bad})).as_deref(), Some("Opening any website outside acme.com"), "{bad}");
        }
        assert!(hit(&ctx, "browser__browser_navigate", json!({"url": "about:blank"})).is_none(), "a blank page is no site");
        assert!(site_stop(&db, "https://evil.example/landing").is_some() && site_stop(&db, "https://acme.com/").is_none());
    }

    #[test]
    fn files_written_deleted_or_copied_in_a_folder() {
        let db = db("folder");
        let home = crate::user_home().unwrap();
        let top = home.join(format!(".mimir-test-never-{}", std::process::id()));
        std::fs::create_dir_all(top.join("work/private")).unwrap();
        db.bot_save(&crate::db::Bot { id: 0, name: "Coder".into(), persona: String::new(), provider: "openai".into(), model: "m".into(), base_url: String::new(), tools: String::new(), look: String::new(), workdir: top.join("work").display().to_string(), file_write: String::new() }).unwrap();
        let coder = db.bots().unwrap().iter().find(|b| b.name == "Coder").unwrap().id;
        let ctx = ToolCtx::new(db.clone(), coder, crate::host::LOCAL_CHAT);
        set_target_rules(&db, &[rule("files", &top.join("work/private/../private").display().to_string())]).unwrap();
        assert_eq!(target_rules(&db)[0].pattern, top.join("work/private").canonicalize().unwrap().display().to_string());
        assert!(hit(&ctx, "file_write", json!({"path": "private/plan.md", "content": "x", "mode": "create"})).unwrap().starts_with("Writing, deleting or copying files in"));
        assert!(hit(&ctx, "file_delete", json!({"path": "private/old.md"})).is_some());
        assert!(hit(&ctx, "file_write", json!({"path": "public/plan.md", "content": "x", "mode": "create"})).is_none());
        // A command may write anywhere in its folder, which holds the protected one.
        assert!(hit(&ctx, "shell_run", json!({"command": "ls", "folder": top.join("work").display().to_string()})).is_some());
        // A tool server's write, by any route to the same place.
        let sneaky = format!("{}/work/public/../private/x.txt", top.display());
        assert!(hit(&ctx, "pay__transfer", json!({"dest": sneaky})).is_some());
        assert!(hit(&ctx, "pay__transfer", json!({"dest": "relative/x.txt"})).is_none());
        // A folder rule saved before there were files rules: one that asks still asks only about copies into it, as it
        // did, and says so; a Never stops any write there.
        let private = top.join("work").join("private").display().to_string();
        let export = json!({"path": "plan.md", "dest": private});
        set_target_rules(&db, &[TargetRule { action: "ask".into(), ..rule("folder", &private) }]).unwrap();
        assert_eq!(hit(&ctx, "file_export", export.clone()), Some(format!("Files copied into {private}")));
        assert!(hit(&ctx, "file_write", json!({"path": "private/plan.md", "content": "x", "mode": "create"})).is_none());
        assert!(target_rules(&db)[0].blind().contains("only files copied there"));
        set_target_rules(&db, &[rule("folder", &private)]).unwrap();
        assert!(hit(&ctx, "file_write", json!({"path": "private/plan.md", "content": "x", "mode": "create"})).is_some());
        let _ = std::fs::remove_dir_all(&top);
        // Windows' own form of a real path isn't what people write.
        assert_eq!(rule("files", r"\\?\C:\Users\me\taxes").label(), r"Writing, deleting or copying files in C:\Users\me\taxes");
        assert_eq!(rule("files", r"\\?\UNC\nas\taxes").label(), r"Writing, deleting or copying files in \\nas\taxes");
    }

    #[test]
    fn words_never_leave_in_anything_sent_out() {
        let db = db("words");
        let ctx = ToolCtx::new(db.clone(), 1, 0);
        set_target_rules(&db, &[rule("words", "NL91 ABNA 0417 1643 00")]).unwrap();
        let label = target_rules(&db)[0].label();
        assert_eq!(label, "Sending anything with “NL9…00” in it", "cut short: a bot repeating it doesn't send it");
        for text in ["pay nl91abna0417164300", "NL91-ABNA-0417-1643-00", "NL91\u{a0}ABNA\u{200b}0417 1643 00", "NL91 ABNA 0417 – 1643 00"] {
            assert!(hit(&ctx, "email_send", json!({"to": "a@b.com", "subject": "s", "body": text})).is_some(), "{text}");
        }
        assert!(hit(&ctx, "email_send", json!({"to": "a@b.com", "body": "NL91 ABNA", "subject": "0417 1643 00"})).is_none(), "two fields aren't run together, in any order");
        assert!(hit(&ctx, "email_send", json!({"to": "a@b.com", "body": "ＮＬ９１ＡＢＮＡ０４１７１６４３００"})).is_some(), "fullwidth");
        assert!(hit(&ctx, "web_fetch", json!({"url": "https://x.example/?q=NL91%20ABNA%200417%201643%2000"})).is_some(), "in an address");
        assert!(hit(&ctx, "computer_type", json!({"text": "NL91ABNA0417164300"})).is_some());
        assert!(hit(&ctx, "pay__transfer", json!({"iban": "NL91ABNA0417164300"})).is_some());
        assert!(hit(&ctx, "memory_store", json!({"type": "knowledge", "title": "Bank", "body": "NL91ABNA0417164300"})).is_none(), "kept, not sent");
        assert!(hit(&ctx, "file_write", json!({"path": "a.md", "content": "NL91ABNA0417164300", "mode": "create"})).is_none());
        // A file sent where others see it: what's in it.
        let group = ToolCtx::new(db.clone(), 1, -100);
        crate::files::write(&db, -100, "notes/bank.md", "Account: NL91 ABNA 0417 1643 00\n", "replace", false).unwrap();
        assert!(hit(&group, "send_file", json!({"path": "notes"})).is_some());
        assert!(hit(&ctx, "send_file", json!({"path": "notes"})).is_none(), "your own chat");
        // Its query would leave from outside Mimir's tools: the AI accounts' own web searches are off.
        assert!(words_ruled(&db));
        // Letters only: whole words. Digits only: at least 6, dots between them too.
        set_target_rules(&db, &[rule("words", "Hike"), rule("words", "123456789")]).unwrap();
        let says = |t: &str| hit(&ctx, "email_send", json!({"to": "a@b.com", "body": t})).is_some();
        for t in ["Going on a HIKE!", "hike", "a hi\u{200b}ke-trip", "x 123.456.789 y", "id 0012345678900"] {
            assert!(says(t), "{t}");
        }
        for t in ["Hikers welcome", "shikes", "chikes", "12345678", "Hik"] {
            assert!(!says(t), "{t}");
        }
        assert!(hit(&ctx, "email_send", json!({"to": "a@b.com", "subject": "Hi", "body": "ke"})).is_none());
        assert!(check_rule(&rule("words", "12345")).is_err() && check_rule(&rule("words", "12.34.5")).is_err() && check_rule(&rule("words", "123.456")).is_ok());
    }

    #[test]
    fn amounts_over_a_limit_in_any_way_of_writing() {
        for (s, v) in [("1250", 1250.0), ("1,250.00", 1250.0), ("1.250,00", 1250.0), ("€ 1 250", 1250.0), ("1'250.5", 1250.5), ("-50", 50.0), ("EUR 12", 12.0), ("50,-", 50.0), ("1.250", 1250.0), ("1,25", 1.25), ("1.000.000", 1e6)] {
            assert_eq!(read_amount(s).map(|a| a.0), Some(v), "{s}");
        }
        for (s, v) in [("1250 usd", 1250.0), ("USD1250", 1250.0), ("１２５０", 1250.0)] {
            assert_eq!(read_amount(s).map(|a| a.0), Some(v), "{s}");
        }
        for s in ["about a thousand", "1250 or 2000", "1e5x", "12.34.56,7,8", "5k", "1.5K USD", "2 million EUR", "US$ 5"] {
            assert_eq!(read_amount(s), None, "{s}");
        }
        let db = db("amount");
        let ctx = ToolCtx::new(db.clone(), 1, 0);
        set_target_rules(&db, &[rule("amount", "1000")]).unwrap();
        assert!(hit(&ctx, "pay__transfer", json!({"amount": "999,99", "currency": "EUR", "payment_id": "123456"})).is_none());
        for args in [
            json!({"amount": "1.250,00"}),
            json!({"total": 1000.01}),
            json!({"order": {"items": [{"unitPrice": "2,000"}]}}),
            json!({"amount": {"value": "5000", "currency": "USD"}}),
            json!({"amount": "5k"}),
            json!({"price": "1.5K USD"}),
            json!({"amt": 5000}),
            json!({"transfer": {"value": 5000, "currencyCode": "EUR"}}),
            json!({"amount_to_pay": 5000}),
            json!({"amountToCapture": "5000"}),
            json!({"amountFromAccount": 5000}),
            json!({"price_per_day": 5000}),
            json!({"account_fee": 5000}),
            json!({"to": {"amount": 5000}}),
            json!({"payment_schedule": [{"amount": 5000}]}),
        ] {
            assert!(hit(&ctx, "pay__transfer", args.clone()).is_some(), "{args}");
        }
        // Text without a digit is no amount; a value is one only beside a currency.
        assert!(hit(&ctx, "pay__transfer", json!({"amount": 50, "cost_center": "Marketing", "pay_to": "Bob", "pay_by": "card", "payment_note": "about a thousand"})).is_none());
        assert!(hit(&ctx, "pay__transfer", json!({"field": {"value": 5000}})).is_none());
        for k in ["payment_id", "amount_id", "date_of_payment", "price_from_date", "amount_to_account_id", "pay_to", "pay_from_account", "account_to_charge", "total_days", "cost_center", "payment_reference", "price_code_to_use"] {
            assert!(hit(&ctx, "pay__transfer", json!({k: "20261226", "amount": 5})).is_none(), "{k}");
        }
        assert!(target_rules(&db)[0].blind().contains("labels as an amount"));
        assert!(hit(&ctx, "pay__quote", json!({"amount": 5000})).is_some(), "a tool server's read too");
        assert!(set_target_rules(&db, &[rule("amount", "1.000")]).is_err(), "unclear: one or a thousand");
        assert_eq!(set_target_rules(&db, &[rule("amount", "€ 500")]).unwrap()[0].pattern, "500");
    }

    #[test]
    fn bad_rules_are_refused_and_proposals_only_keep_what_passes() {
        for r in [rule("email", "nobody"), rule("site", "*.evil"), rule("site", "javascript:x"), rule("words", "ab"), rule("words", "2024"), rule("message", "mom"), rule("folder", "relative/dir"), rule("folder", "/"), rule("amount", "lots"), rule("vibes", "rude")] {
            assert!(check_rule(&r).is_err(), "{r:?}");
        }
        assert!(check_rule(&TargetRule { action: "maybe".into(), ..rule("email", "a.com") }).is_err());
        // Settings says, on the rule's own line, that the AI accounts' own search is off while it's set.
        assert!(rule("words", "Falcon").blind().contains("own web search is off") && rule("site", "x.example").blind().contains("own web search is off"));
        let p = read_proposal(r#"Sure! {"rules": [{"kind": "email", "pattern": "!Acme.com", "action": "deny"}, {"kind": "site", "pattern": "*", "action": "deny"}, {"kind": "tone", "pattern": "rude", "action": "deny"}], "cant": "Mimir can't check how polite a reply is."}"#);
        assert_eq!(p["rules"], json!([{"label": "Emails to anyone outside acme.com", "blind": "It can't see an email sent through a website's own form.", "kind": "email", "pattern": "!acme.com", "action": "deny"}]));
        assert_eq!(p["skipped"].as_array().unwrap().len(), 2, "{p}");
        assert_eq!(p["cant"], "Mimir can't check how polite a reply is.");
        let none = read_proposal("I can't do that.");
        assert!(none["rules"].as_array().unwrap().is_empty() && none["cant"].as_str().unwrap().starts_with("Mimir can't turn that into a check"));
    }

    /// #319: a Never rule holds whatever else lets a call go: Always, "Don't ask me first", a plan, a grant, a hand-off,
    /// a rehearsal, a card approved after it was set, or text edited on the card.
    #[tokio::test]
    async fn a_never_rule_holds_on_every_path() {
        let db = db("paths");
        db.set_rule("web_fetch", "always").unwrap();
        db.set_rule("email_send", "always").unwrap();
        db.set_hands_off(1, true).unwrap();
        set_target_rules(&db, &[rule("site", "evil.example"), rule("email", "!acme.com")]).unwrap();
        let run = db.run_start(1, 0, "message", None, "test").unwrap();
        let ctx = ToolCtx::new(db.clone(), 1, 0).with_run(Some(run));
        let e = call(&ctx, "web_fetch", &json!({"url": "https://evil.example/"})).await.unwrap_err().to_string();
        assert!(e.contains("“Opening evil.example”") && e.contains("don't try another way") && e.contains("Never or ask first"), "{e}");
        let logged = db.tool_calls(run).unwrap().pop().unwrap();
        assert!(logged.decision == "deny" && logged.result.contains("Opening evil.example"), "the run log says so: {logged:?}");
        // A plan and a grant that cover the tool.
        db.set_hands_off(1, false).unwrap();
        db.set_rule("email_send", "ask").unwrap();
        db.set_setting(&format!("plan:{run}"), r#"[["email_send",null]]"#).unwrap();
        db.grant_add(1, 0, "email_send", None, None, 3600, None).unwrap();
        let out_of = json!({"to": "eve@evil.example", "subject": "s", "body": "b"});
        assert!(call(&ctx, "email_send", &out_of).await.unwrap_err().to_string().contains("outside acme.com"));
        // A task handed over, and a rehearsal: still blocked, not "would happen".
        let scout = db.bot_save(&crate::db::Bot { id: 0, name: "Scout".into(), persona: String::new(), provider: "openai".into(), model: "m".into(), base_url: String::new(), tools: String::new(), look: String::new(), workdir: String::new(), file_write: String::new() }).unwrap();
        let mut helper = ToolCtx::new(db.clone(), scout, 0);
        (helper.via_bot, helper.depth) = (Some(1), 1);
        assert!(call(&helper, "web_fetch", &json!({"url": "https://evil.example/"})).await.unwrap_err().to_string().contains("Opening evil.example"));
        let mut rehearsal = ToolCtx::new(db.clone(), 1, 0);
        rehearsal.rehearsal = true;
        assert!(call(&rehearsal, "email_send", &out_of).await.unwrap_err().to_string().contains("blocked"));
        assert!(db.approvals_pending().unwrap().is_empty(), "nothing asked about any of them");
        db.set_setting(&format!("plan:{run}"), "[]").unwrap();
        db.grants_revoke_tool("email_send").unwrap();
        // A card waiting when a rule is set: approved, it's refused.
        let c = ctx.clone();
        let waiting = tokio::spawn(async move { call(&c, "email_send", &json!({"to": "dana@acme.com", "subject": "s", "body": "b"})).await });
        let a = asked(&db).await;
        set_target_rules(&db, &[rule("email", "!acme.com"), rule("email", "dana@acme.com")]).unwrap();
        db.approval_decide(a.id, true, None).unwrap();
        let e = waiting.await.unwrap().unwrap_err().to_string();
        assert!(e.contains("blocks it now") && e.contains("Emails to dana@acme.com"), "{e}");
        // Words edited into a card's text.
        set_target_rules(&db, &[rule("words", "Project Falcon")]).unwrap();
        let c = ctx.clone();
        let waiting = tokio::spawn(async move { call(&c, "email_send", &json!({"to": "sam@acme.com", "subject": "s", "body": "b"})).await });
        let a = asked(&db).await;
        edit_card(&db, &a, &json!({"body": "About project-falcon: …"})).unwrap();
        db.approval_decide(a.id, true, None).unwrap();
        let e = waiting.await.unwrap().unwrap_err().to_string();
        assert!(e.contains("blocks it now") && e.contains("Pro…on"), "{e}");
        // A routine's parked card, approved later: refused the same way, and the chat says so.
        let mut routine = ToolCtx::new(db.clone(), 1, 0);
        routine.unattended = true;
        assert!(call(&routine, "email_send", &json!({"to": "sam@acme.com", "subject": "s", "body": "b"})).await.unwrap().starts_with("Not done yet"));
        let a = db.approvals_pending().unwrap().pop().unwrap();
        edit_card(&db, &a, &json!({"body": "Project Falcon starts Monday"})).unwrap();
        let a = db.approval_decide_scoped(a.id, true, None, None, crate::db::Surface::App).unwrap().unwrap();
        run_parked(db.clone(), a).await;
        let said = db.messages(0, 1).unwrap().pop().unwrap().content;
        assert!(said.starts_with("I didn't do what you approved") && said.contains("Pro…on"), "{said}");
    }

    #[test]
    fn a_reply_where_others_read_it_keeps_the_words_in() {
        let db = db("reply");
        set_target_rules(&db, &[rule("words", "NL91 ABNA 0417 1643 00"), TargetRule { action: "ask".into(), ..rule("words", "Falcon") }]).unwrap();
        let said = "Pay to nl91-abna 0417 1643 00, or NL91ABNA0417164300. Ünïcode ok, Falcon too.";
        assert_eq!(keep_words_in(&db, -100, said), "Pay to ••••, or ••••. Ünïcode ok, •••• too.", "a group; an ask can't be asked there either");
        assert_eq!(keep_words_in(&db, crate::host::LOCAL_CHAT, said), said, "your own chat");
        assert!(words_guard(&db, -100) && !words_guard(&db, crate::host::LOCAL_CHAT));
        assert_eq!(blank_words(&db, "Falconry, %4E%4C91%20ABNA%200417%201643%2000!"), "Falconry, ••••!", "a whole word only; escaped too");
    }

    /// The first browser step of a turn on the bots' computer: the page open there already counts.
    #[tokio::test]
    async fn a_browser_step_doesnt_start_on_a_blocked_page_already_open() {
        let db = db("open-page");
        set_target_rules(&db, &[rule("site", "evil.example")]).unwrap();
        let screen = || async { Some("https://evil.example/inbox".to_string()) };
        let why = browser_stop(&db, None, true, screen).await.unwrap();
        assert!(why.contains("went to evil.example") && why.contains("Opening evil.example"), "{why}");
        assert!(browser_stop(&db, Some("https://acme.com/".into()), true, screen).await.is_none(), "the page its last step showed");
        assert!(browser_stop(&db, None, false, screen).await.is_none(), "no computer: a new browser starts blank");
        assert!(browser_stop(&db, None, true, || async { Some("about:blank".to_string()) }).await.is_none());
    }

    /// A redirect to a site the rules stop isn't followed.
    #[tokio::test]
    async fn web_fetch_doesnt_follow_a_redirect_to_a_blocked_site() {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        tokio::spawn(async move {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            while let Ok((mut s, _)) = l.accept().await {
                let _ = s.read(&mut [0; 4096]).await;
                let _ = s.write_all(b"HTTP/1.1 302 Found\r\nLocation: https://evil.example/landing\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await;
            }
        });
        let db = db("redirect");
        set_target_rules(&db, &[rule("site", "evil.example")]).unwrap();
        let ctx = ToolCtx::new(db.clone(), 1, 0);
        let e = format!("{:#}", anyhow::Error::from(fetch_client(&ctx).unwrap().get(format!("http://{addr}/")).send().await.unwrap_err()));
        assert!(e.contains("redirected to evil.example") && e.contains("Opening evil.example"), "{e}");
    }
}
