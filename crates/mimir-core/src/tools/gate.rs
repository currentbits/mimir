//! Policy: which tools a bot may use here, and which calls ask the user first (approvals, plans, loops, parked calls).

use super::*;

/// The bot's tools that ask the user first under their rules (not counting per-site rules or outside content),
/// so it knows when a plan saves the person several asks.
pub fn asking_tools(ctx: &ToolCtx) -> Vec<String> {
    if hands_off(ctx) {
        return vec![];
    }
    specs_for(ctx).into_iter().map(|s| s.0).filter(|n| n != "plan_propose" && gate(&ctx.db, n, None, false).is_ok_and(|g| g.0 == "ask")).collect()
}

/// The bot is set to "Don't ask me first": what would ask runs without a card, whatever made it ask (a rule, outside
/// content, a sensitive source, a loop, a routine's drift, a saved login, a plan). A deny rule still holds; signing in
/// and taking over still need you (your own steps, not an OK); a guest's chat still asks the guest. A task handed over
/// by another bot only if both bots are set so, so no bot gets around its own asks through another.
pub(crate) fn hands_off(ctx: &ToolCtx) -> bool {
    [Some(ctx.bot_id), ctx.via_bot].into_iter().flatten().all(|b| ctx.db.hands_off(b)) && !ctx.db.chat_guest(ctx.ask_chat)
}

/// Tools that only read: built-in READ_ONLY, or external tools their server marks read-only.
pub(crate) fn is_read_only(db: &Db, tool: &str) -> bool {
    READ_ONLY.contains(&tool) || tool == "computer_screenshot" || crate::ext::find(db, tool).is_some_and(|t| t.read_only)
}

/// Mode limits on top of the bot's allowlist.
/// What a bot may do in a guest's chat: their own memory, routines, files and skills, the web, and calendar links.
/// Nothing of yours (email, calendar, meetings, saved logins and the browser, tool servers, the computer), and no new
/// bots in your app.
pub(super) const GUEST_TOOLS: [&str; 27] = [
    "memory_store", "memory_search", "memory_forget", "chat_search", "routine_create", "routine_update", "routine_list", "routine_delete", "goal_set", "goal_update", "web_fetch", "web_search", "x_search",
    "file_list", "file_read", "file_write", "file_delete", "skill_view", "skill_save", "calendar_add", "plan_propose", "ask_bot", "ask_choice", "send_file", "card_read", "card_write", "progress_set",
];

/// This bot may run commands: it has a working folder and the person switched commands on for it.
pub(crate) fn shell_on(ctx: &ToolCtx) -> bool {
    ctx.db.bot(ctx.bot_id).is_ok_and(|b| !b.workdir.is_empty()) && ctx.db.setting(&format!("shell:{}", ctx.bot_id)).ok().flatten().as_deref() == Some("on")
}

pub(super) fn usable(ctx: &ToolCtx, tool: &str) -> bool {
    !ctx.tools_off
        && (GUEST_TOOLS.contains(&tool) || !ctx.db.chat_guest(ctx.chat_id))
        // Telegram guest mode (@bot in someone else's chat): like a guest's chat, as others see the reply. One reply, so
        // no buttons or files; no other bot, which wouldn't know where its answer goes.
        && (!ctx.db.is_guest_mode(ctx.conv) || (GUEST_TOOLS.contains(&tool) && !["ask_choice", "send_file", "ask_bot"].contains(&tool)))
        // The computer only where it's switched on and can run (a self-hosted Linux server); never incognito
        // (its browser keeps history and cookies), and like email only in a chat with you alone.
        && (!tool.starts_with("computer_") || (crate::computer::usable(&ctx.db) && !ctx.incognito() && ctx.db.chat_private(ctx.chat_id)))
        && (!ctx.read_only || is_read_only(&ctx.db, tool) || QUIET_EXTRA.contains(&tool))
        && (tool != "ask_bot" || ctx.depth == 0)
        // Only in a group chat's round: a reply to the person, never a comment, a routine, a report back, another bot's
        // task or a rehearsal (none of them starts or adds to a round).
        && (tool != "bring_in" || (ctx.group.is_some() && crate::host::is_group_chat(ctx.chat_id) && ctx.depth == 0 && !ctx.unattended && !ctx.rehearsing()))
        // A goal is the chat's: kept by the bot the person talks to, never incognito (nothing there lasts).
        && (!tool.starts_with("goal_") || (ctx.depth == 0 && !ctx.incognito()))
        // A file goes with the reply to the person: not from a task handed over by another bot, nor incognito (it's kept
        // on disk to show in the chat).
        && (tool != "send_file" || (ctx.depth == 0 && !ctx.incognito()))
        // Bots are made only in a conversation with the person (not by a bot working on another's task, nor incognito,
        // where nothing it makes may last).
        && (tool != "bot_create" || (ctx.depth == 0 && !ctx.incognito()))
        // Buttons need someone to tap them in a messaging app: not a routine, not another bot's task, not the app's chat.
        && (tool != "ask_choice" || (!ctx.unattended && ctx.depth == 0 && ctx.db.chat_address(ctx.chat_id).ok().flatten().is_some()))
        // Meetings only once there are some (this computer's, or the server's).
        // Meetings are private to you: not in a group, channel or server, where the reply goes to everyone there.
        && (!tool.starts_with("meeting_") || (ctx.db.has_meetings() && ctx.db.chat_private(ctx.chat_id)))
        // Your email, once an account is set up, and only in a conversation with you alone.
        && (!tool.starts_with("email_") || (crate::email::account(&ctx.db).is_some() && ctx.db.chat_private(ctx.chat_id)))
        // The Mac's own apps: only from the desktop app on a Mac, in a chat with the person alone, never incognito.
        && (!matches!(tool, "mail_send" | "messages_send" | "app_open") || (crate::mac::here(&ctx.db) && ctx.db.chat_private(ctx.chat_id) && !ctx.incognito()))
        // Commands: only for a bot with a working folder whose person turned them on, where a sandbox exists, in a chat
        // with the person alone.
        && (tool != "shell_run" || (crate::shell::available() && shell_on(ctx) && ctx.db.chat_private(ctx.chat_id) && !ctx.incognito()))
        // The workspace keeps files on disk: not in incognito.
        && !(ctx.incognito() && tool.starts_with("file_"))
        // Web search once a search service is set up.
        && (tool != "web_search" || search_service(&ctx.db).is_some())
        // X search once an X API token is saved.
        && (tool != "x_search" || crate::host::api_key("x").is_some())
        // Your calendar, once one is linked (its iCal link or an Outlook / Google sign-in), and like meetings only in a
        // conversation with you alone.
        && (tool != "calendar_list" || (crate::calendar::linked() && ctx.db.chat_private(ctx.chat_id)))
        // Adding to it, once one is connected for that (CalDAV, or a Google sign-in allowed to add), likewise.
        && (tool != "calendar_create" || (crate::calendar::writer(&ctx.db).is_some() && ctx.db.chat_private(ctx.chat_id)))
        // The browser keeps a profile (history, cookies) on disk, so it's out too.
        && !(ctx.incognito() && (tool.starts_with("memory_") || tool.starts_with("meeting_") || tool.starts_with("email_") || tool.starts_with("calendar_create") || tool == "calendar_list" || tool == "chat_search" || tool == "skill_save" || tool.starts_with("routine_") || tool.starts_with("card_") || tool == "ask_bot" || tool.starts_with("browser__")))
}

/// Tools that only read; they never need approval, even after untrusted content.
pub const READ_ONLY: [&str; 16] = [
    "memory_search", "chat_search", "meeting_search", "meeting_read", "calendar_list", "calendar_add", "email_search", "email_read", "file_list", "file_read",
    "routine_list", "card_read", "skill_view", "web_fetch", "web_search", "x_search",
];

/// Not read-only, but a quiet check may still use them: each call waits for the person's OK in Needs you (a draft
/// is only ever saved, never sent).
pub const QUIET_EXTRA: [&str; 1] = ["email_draft"];

/// Built-in rule when the user hasn't set one: destructive actions ask, everything else is allowed.
pub fn default_action(tool: &str) -> &'static str {
    match tool {
        // Opening a site asks, like the browser's (with "always on this site"); looking, clicking and typing don't.
        "memory_forget" | "routine_delete" | "computer_open" | "bot_create" | "file_delete" | "file_export" | "email_send" | "calendar_create" | "mail_send" | "messages_send" | "app_open" => "ask",
        _ => "allow",
    }
}

/// Default for any tool, external ones included.
pub fn default_for(db: &Db, tool: &str) -> &'static str {
    match crate::ext::find(db, tool) {
        Some(t) => crate::ext::default_action(tool, t.read_only),
        None => default_action(tool),
    }
}

/// Where the rule gate() used for this tool is set, in words a bot can pass on: a per-site rule, the person's own
/// rule, or Mimir's default (all under Settings → Permissions; rules there are the same for every bot).
pub fn rule_source(db: &Db, tool: &str, site: Option<&str>) -> String {
    if let Some(h) = site.filter(|h| db.site_rule(tool, h).ok().flatten().is_some()) {
        return format!("the user's rule for {tool} on {h} (Settings → Permissions, under the sites)");
    }
    if db.rule(tool).ok().flatten().is_some() {
        return format!("the user's rule for {tool} (Settings → Permissions; it applies to every bot)");
    }
    if default_for(db, tool) == "deny" {
        return format!("Mimir's default: {tool} can run any code in a page or upload the user's files, so it's off until they allow it (Settings → Permissions → Browser actions)");
    }
    format!("Mimir's default for {tool} (Settings → Permissions)")
}

/// allow | ask | deny for this call. Untrusted content bumps "allow" to "ask" for anything that isn't
/// read-only, except the browser's own actions (reading pages is what the browser is for; its
/// navigation and page scripting are gated separately).
pub fn decide(db: &Db, tool: &str, tainted: bool) -> Result<String> {
    Ok(gate(db, tool, None, tainted)?.0)
}

/// The decision plus why an "ask" asks: `rule` (the rules say so) or `guarded` (allowed, but this
/// conversation read untrusted content). A per-site rule beats the tool's rule; guarding still applies.
pub(super) fn gate(db: &Db, tool: &str, site: Option<&str>, tainted: bool) -> Result<(String, &'static str)> {
    let by_site = match site {
        Some(h) => db.site_rule(tool, h)?,
        None => None,
    };
    let action = match by_site {
        Some(a) => a,
        None => db.rule(tool)?.unwrap_or_else(|| default_for(db, tool).to_string()),
    };
    // "Always" pressed on a card that asked after outside content (or for another reason): never asks, not even then.
    if action == "always" {
        return Ok(("allow".into(), "rule"));
    }
    // The browser's and the computer's own actions read pages by nature: they're gated per site, not guarded.
    let browser = crate::ext::split(tool).is_some_and(|(s, _)| s == crate::ext::BROWSER) || tool.starts_with("computer_");
    // plan_propose only ever asks (and refuses on its own after outside content), so asking first would be a double ask.
    // ask_choice only shows the person buttons; what they tap is theirs to pick. send_file goes to them, like the reply.
    // progress_set only ticks the run's own checklist.
    // An ask after outside content is guarded too, so it never offers "always" (a page could be asking).
    // email_hand_over only puts an email in front of the person, in Needs you.
    // bring_in only lets another of your bots answer you next, in the same chat, within the round's limit.
    let exempt = is_read_only(db, tool) || matches!(tool, "plan_propose" | "skill_save" | "ask_choice" | "send_file" | "progress_set" | "email_hand_over" | "bring_in");
    Ok(if tainted && !exempt && ((action == "allow" && !browser) || action == "ask") { ("ask".into(), "guarded") } else { (action, "rule") })
}

/// After outside content, a few calls that only look like reading can carry your data out; those ask:
/// - a web address with data in it (a query string, a long path or subdomain, a user name): `?d=<your memories>`;
/// - on the bots' computer, keys that leave the page for the address bar or a new tab, or a click on the browser's
///   own bar (then typing an address would open any site without the "open a site" ask);
/// - typing something from your memory into a page (the computer's or the browser's).
// ponytail: heuristics; a model can still spell data into a short path, one fetch at a time (each one is logged)
pub(super) fn leaks_out(ctx: &ToolCtx, name: &str, args: &Value) -> bool {
    match name {
        // After reading your email or a meeting, any address could carry a code or a name out: ask.
        "web_fetch" | "computer_open" | "browser__browser_navigate" => ctx.saw_private() || url_carries_data(args["url"].as_str().unwrap_or("")),
        // A query goes to the search service: one long enough to carry text, or holding a memory, could be your data.
        "web_search" | "x_search" => {
            let q = args["query"].as_str().unwrap_or("");
            q.chars().count() > 200 || types_memory(ctx, q)
        }
        "computer_key" => args["keys"].as_str().unwrap_or("").split_whitespace().any(|k| {
            // xdotool takes several spellings of the same combo ("control+L", "Ctrl_L+l").
            let mut parts: Vec<String> = k
                .to_ascii_lowercase()
                .split('+')
                .map(|p| match p.trim_end_matches("_l").trim_end_matches("_r") {
                    "control" | "ctl" => "ctrl".to_string(),
                    "meta" | "cmd" | "command" => "super".to_string(),
                    p => p.to_string(),
                })
                .collect();
            let key = parts.pop().unwrap_or_default();
            parts.sort();
            let combo = if parts.is_empty() { key } else { format!("{}+{key}", parts.join("+")) };
            ["ctrl+l", "alt+d", "f6", "ctrl+t", "ctrl+n", "ctrl+shift+n", "ctrl+k", "ctrl+e", "ctrl+o", "super+l"].contains(&combo.as_str())
        }),
        // The browser's tab strip and address bar are along the top of the screen.
        "computer_click" => args["y"].as_i64().is_some_and(|y| y < 90),
        "computer_type" => types_memory(ctx, args["text"].as_str().unwrap_or("")),
        n if crate::ext::split(n).is_some_and(|(s, _)| s == crate::ext::BROWSER) => {
            let typed: Vec<String> = match n.rsplit("__").next().unwrap_or("") {
                "browser_type" => vec![args["text"].as_str().unwrap_or("").to_string()],
                "browser_fill_form" => args["fields"].as_array().into_iter().flatten().filter_map(|f| f["value"].as_str().map(String::from)).collect(),
                _ => vec![],
            };
            typed.iter().any(|t| types_memory(ctx, t))
        }
        // A tool server's tool that only reads but reaches the outside (a search, a lookup) can carry data out in what
        // it's asked: long text, an address with data in it, or one of your memories.
        n if crate::ext::find(&ctx.db, n).is_some_and(|t| t.read_only && t.open_world) => {
            let mut all = vec![];
            crate::ext::strings(args, &mut all);
            ctx.saw_private() || all.iter().any(|s| s.chars().count() > 200 || (s.starts_with("http") && url_carries_data(s)) || types_memory(ctx, s))
        }
        _ => false,
    }
}

/// A URL that could be carrying data rather than just naming a page.
pub(super) fn url_carries_data(url: &str) -> bool {
    let Ok(u) = url::Url::parse(url) else { return true };
    let host = u.host_str().unwrap_or("");
    let labels: Vec<&str> = host.split('.').collect();
    // Tracking tags on a link someone shared aren't your data.
    let query = u.query_pairs().filter(|(k, _)| !(k.starts_with("utm_") || k == "fbclid" || k == "gclid")).count();
    query > 0
        || !u.username().is_empty()
        || u.password().is_some()
        || host.len() > 60
        || u.path().len() > 80
        // A long id (a shared doc's) is fine; a segment long enough to carry text isn't.
        || u.path_segments().into_iter().flatten().any(|s| s.len() > 64)
        || labels.iter().rev().skip(2).any(|l| l.len() > 24)
}

/// Text to be typed that holds one of your memories (or most of one).
fn types_memory(ctx: &ToolCtx, text: &str) -> bool {
    let t = text.to_lowercase();
    if t.trim().len() < 12 {
        return false;
    }
    ctx.db.entries(&ctx.scope()).unwrap_or_default().iter().filter(|e| e.status == "active").any(|e| {
        let b = e.body.to_lowercase();
        (b.len() >= 12 && t.contains(&b)) || (t.len() >= 16 && b.contains(t.trim()))
    })
}

/// The request-match check (setting ask_check=on): a send, delete or edit whose target isn't in what the person asked
/// (their own words) or the routine's prompt. No brief (a task from another bot, words not theirs): no check, as before.
/// The browser and the computer act step by step on pages, gated per site; they aren't checked.
pub(super) fn off_brief(ctx: &ToolCtx, name: &str, args: &Value) -> bool {
    if ctx.db.setting("ask_check").ok().flatten().as_deref() != Some("on") {
        return false;
    }
    let external = crate::ext::split(name).is_some_and(|(s, _)| s != crate::ext::BROWSER) && !is_read_only(&ctx.db, name);
    if !external && !["email_send", "calendar_create", "memory_forget", "routine_delete", "file_delete"].contains(&name) {
        return false;
    }
    let Some(brief) = ctx.run_id.and_then(|r| ctx.db.brief(r).ok().flatten()).filter(|b| crate::own_words(b)) else { return false };
    let id = args["id"].as_i64().unwrap_or(0);
    // What it acts on: who an email goes to (not its text, which the bot writes from the request), which memory or
    // routine, which file; for a tool server's tool, everything it's given.
    let target = match name {
        "email_send" => format!("{} {}", args["to"].as_str().unwrap_or(""), args["cc"].as_str().unwrap_or("")),
        "memory_forget" => ctx.db.entries(&ctx.scope()).ok().and_then(|v| v.into_iter().find(|e| e.id == id)).map(|e| format!("{id} {} {}", e.title, e.body)).unwrap_or(id.to_string()),
        "routine_delete" => ctx.db.routine(id).ok().flatten().map(|r| format!("{id} {}", r.prompt)).unwrap_or(id.to_string()),
        // The event as the bot gave it, not what Mimir adds to the call (gate::pin).
        "calendar_create" => ["title", "start", "location", "notes"].iter().filter_map(|f| args[*f].as_str()).collect::<Vec<_>>().join(" "),
        _ => {
            let mut all = vec![];
            crate::ext::strings(args, &mut all);
            all.join(" ")
        }
    };
    !crate::fits_ask(&brief, &target)
}

/// The setting that keeps a routine's earlier writes, per tool, for the drift guard (removed with it).
pub(crate) fn drift_key(routine: i64) -> String {
    format!("drift:{routine}")
}

/// What a write looked like, for comparing a routine's runs: where it went, its units and currencies, and its sizes
/// (amounts and quantities, and how many items a list held), by where they sit in the call.
#[derive(Default, serde::Serialize, serde::Deserialize)]
pub(super) struct Shape {
    to: Vec<String>,
    units: Vec<String>,
    sizes: std::collections::BTreeMap<String, f64>,
}

/// Where a write goes. Not a file path: a routine writing a new day's note each run is the usual.
const DRIFT_TO: [&str; 14] = ["to", "recipient", "recipients", "email", "cc", "bcc", "url", "address", "channel", "account", "chat_id", "phone", "repo", "destination"];
/// How much: the numbers watched (by the key's words, so `item_quantity` and `totalAmount` count).
const DRIFT_SIZE: [&str; 9] = ["quantity", "qty", "count", "amount", "total", "price", "sum", "weight", "units"];
const DRIFT_UNIT: [&str; 4] = ["unit", "units", "currency", "uom"];

/// A key's words: `item_quantity` and `itemQuantity` are both item, quantity.
fn key_words(k: &str) -> Vec<String> {
    let mut words = vec![String::new()];
    let mut prev_lower = false;
    for c in k.chars() {
        if !c.is_alphanumeric() || (c.is_uppercase() && prev_lower) {
            words.push(String::new());
        }
        if c.is_alphanumeric() {
            words.last_mut().unwrap().push(c.to_ascii_lowercase());
        }
        prev_lower = c.is_lowercase();
    }
    words.retain(|w| !w.is_empty());
    words
}

pub(super) fn shape_of(args: &Value) -> Shape {
    fn walk(v: &Value, path: &str, key: &str, s: &mut Shape) {
        let words = key_words(key);
        let has = |list: &[&str]| words.iter().any(|w| list.contains(&w.as_str()));
        match v {
            Value::Object(m) => m.iter().for_each(|(k, v)| walk(v, &if path.is_empty() { k.clone() } else { format!("{path}.{k}") }, k, s)),
            Value::Array(a) => {
                s.sizes.insert(path.to_string(), a.len() as f64);
                a.iter().for_each(|i| walk(i, path, key, s));
            }
            // By the key's last word: `to_address` and `recipient_email` go somewhere, `email_body` doesn't.
            _ if DRIFT_TO.contains(&key.to_lowercase().as_str()) || words.last().is_some_and(|w| DRIFT_TO.contains(&w.as_str())) => {
                let text = v.as_str().map(String::from).unwrap_or_else(|| v.to_string());
                for t in text.split([',', ';']).map(|t| t.trim().to_lowercase()).filter(|t| !t.is_empty()) {
                    // A site by its host: a different page on it each time isn't somewhere new.
                    let t = url::Url::parse(&t).ok().and_then(|u| u.host_str().map(String::from)).unwrap_or(t);
                    if !s.to.contains(&t) {
                        s.to.push(t);
                    }
                }
            }
            Value::Number(n) if has(&DRIFT_SIZE) => {
                let n = n.as_f64().unwrap_or(0.0);
                let e = s.sizes.entry(path.to_string()).or_insert(n);
                *e = e.max(n);
            }
            Value::String(u) if has(&DRIFT_UNIT) && !u.trim().is_empty() && u.len() <= 20 => {
                let u = u.trim().to_lowercase();
                if !s.units.contains(&u) {
                    s.units.push(u);
                }
            }
            _ => {}
        }
    }
    let mut s = Shape::default();
    walk(args, "", "", &mut s);
    s
}

/// Earlier runs needed before a routine's write is compared with them, and how many are kept.
const DRIFT_MIN: usize = 3;
const DRIFT_KEEP: usize = 20;

/// How this write differs from the routine's earlier ones, in words for its card ("new recipient bob@x.example",
/// "items: usually 1–3, this time 14"); empty when it looks like them or there's too little to go on.
// ponytail: per call, against the last 20; many small calls (one add-to-cart per item) aren't summed per run.
pub(super) fn drifted(earlier: &[Shape], now: &Shape) -> Vec<String> {
    if earlier.len() < DRIFT_MIN {
        return vec![];
    }
    let mut why: Vec<String> = now.to.iter().filter(|t| !earlier.iter().any(|e| e.to.contains(t))).map(|t| format!("new recipient {t}")).collect();
    let usual: Vec<&String> = earlier.iter().flat_map(|e| &e.units).fold(vec![], |mut v, u| {
        if !v.contains(&u) {
            v.push(u);
        }
        v
    });
    for u in now.units.iter().filter(|u| !usual.is_empty() && !usual.contains(u)) {
        why.push(format!("in {u}, usually {}", usual.iter().map(|u| u.as_str()).collect::<Vec<_>>().join(" or ")));
    }
    for (path, &n) in &now.sizes {
        let seen: Vec<f64> = earlier.iter().filter_map(|e| e.sizes.get(path).copied()).collect();
        let (lo, hi) = seen.iter().fold((f64::MAX, f64::MIN), |(lo, hi), &v| (lo.min(v), hi.max(v)));
        // Well outside: more than three times the most it ever was. Less is never riskier.
        if !seen.is_empty() && hi > 0.0 && n > 3.0 * hi {
            let label = path.rsplit('.').next().unwrap_or(path).replace('_', " ");
            let usually = if lo == hi { format!("{hi}") } else { format!("{lo}–{hi}") };
            why.push(format!("{label}: usually {usually}, this time {n}"));
        }
    }
    why
}

/// The writes the drift guard watches: an email, and a tool server's write (not the browser's or the computer's
/// steps, which act on pages one click at a time).
fn drift_watched(db: &Db, name: &str) -> bool {
    name == "email_send" || (crate::ext::split(name).is_some_and(|(s, _)| s != crate::ext::BROWSER) && !is_read_only(db, name))
}

fn drift_history(db: &Db, routine: i64) -> serde_json::Map<String, Value> {
    db.setting(&drift_key(routine)).ok().flatten().and_then(|v| serde_json::from_str(&v).ok()).unwrap_or_default()
}

/// The drift guard: in a routine's run, a write it may do without asking that looks unlike its earlier runs asks this
/// once, saying why. Only ever allow → ask.
pub(super) fn drift(ctx: &ToolCtx, name: &str, args: &Value) -> Vec<String> {
    let Some(routine) = ctx.run_id.and_then(|r| ctx.db.run_routine(r).ok().flatten()).filter(|_| drift_watched(&ctx.db, name)) else { return vec![] };
    let earlier: Vec<Shape> = drift_history(&ctx.db, routine).get(name).and_then(|v| serde_json::from_value(v.clone()).ok()).unwrap_or_default();
    drifted(&earlier, &shape_of(args))
}

/// A routine's write went ahead (by itself, or once you approved it): it counts as usual from now on.
pub(crate) fn drift_note(db: &Db, routine: i64, name: &str, args: &Value) -> Result<()> {
    if !drift_watched(db, name) {
        return Ok(());
    }
    let mut all = drift_history(db, routine);
    let mut earlier: Vec<Shape> = all.get(name).and_then(|v| serde_json::from_value(v.clone()).ok()).unwrap_or_default();
    earlier.push(shape_of(args));
    let from = earlier.len().saturating_sub(DRIFT_KEEP);
    all.insert(name.to_string(), serde_json::to_value(&earlier[from..])?);
    db.set_setting(&drift_key(routine), &Value::Object(all).to_string())
}

/// What the person marked sensitive (Settings → Sensitive sources): tool servers by name, single tools
/// (`bank__balance`), memory scopes (`chat:7`). Never set by Mimir itself.
pub fn sensitive_list(db: &Db) -> Vec<String> {
    db.setting("sensitive").ok().flatten().and_then(|v| serde_json::from_str(&v).ok()).unwrap_or_default()
}

/// Whether this server, tool or memory scope is marked sensitive (a tool also through its server).
pub(crate) fn is_sensitive(db: &Db, name: &str) -> bool {
    let list = sensitive_list(db);
    list.iter().any(|s| s == name || crate::ext::split(name).is_some_and(|(server, _)| server == s))
}

/// A server whose name looks like banking, money or health: suggested (never set) as sensitive.
pub fn looks_sensitive(name: &str) -> bool {
    const WORDS: [&str; 22] = [
        "bank", "finance", "money", "broker", "invest", "trading", "stripe", "paypal", "plaid", "wise", "revolut", "monzo", "ynab", "tax", "health", "medical",
        "doctor", "patient", "pharma", "fitbit", "oura", "clinic",
    ];
    let n = name.to_ascii_lowercase();
    WORDS.iter().any(|w| n.contains(w))
}

/// After a run read a sensitive source, these are the ways data leaves: an email, a web request (fetch, search, the
/// computer's browser), a hand-off to another bot, a message to another chat, a memory the household's guests read,
/// and any tool server's write (or its
/// read that reaches the internet, carrying what it's asked).
pub(super) fn sends_out(ctx: &ToolCtx, name: &str, args: &Value) -> bool {
    match name {
        // A sign-in types a login into a site, like typing does.
        "email_send" | "mail_send" | "messages_send" | "web_fetch" | "web_search" | "x_search" | "ask_bot" | "computer_open" | "computer_type" | "computer_signin" => true,
        "routine_create" => args["for"].as_str().is_some_and(|f| !f.trim().is_empty()),
        "memory_store" => args["household"].as_bool() == Some(true),
        "send_file" => ctx.db.chat_guest(ctx.chat_id) || !ctx.db.chat_private(ctx.chat_id),
        n => crate::ext::find(&ctx.db, n).is_some_and(|t| {
            // Reading the sensitive server again, or the browser looking at its page, sends nothing new out.
            let server = crate::ext::split(n).map(|(s, _)| s).unwrap_or("");
            !t.read_only || (t.open_world && server != crate::ext::BROWSER && !is_sensitive(&ctx.db, n))
        }),
    }
}

/// The setting that says a conversation read the person's private data (cleared with its taint).
pub(crate) fn private_key(bot: i64, conv: i64) -> String {
    format!("private:{bot}:{conv}")
}

/// The setting that says a routine was made or rewritten after reading a sensitive source (removed with it).
pub(crate) fn routine_private_key(id: i64) -> String {
    format!("routine-private:{id}")
}

/// The setting that says a hand-off (or its helper) read the person's private data: for the helper running later, and
/// the turn that reports back.
pub(crate) fn delegation_private_key(id: i64) -> String {
    format!("private-delegation:{id}")
}

/// Set on a task handed over with `later` and `in_own_chat`: the helper does it in its own chat.
pub(crate) fn delegation_own_key(id: i64) -> String {
    format!("own-delegation:{id}")
}

fn site_scoped(name: &str) -> bool {
    matches!(name, "web_fetch" | "browser__browser_navigate" | "computer_open")
}

/// The website a call acts on, for per-site rules ("always allow opening github.com").
pub(super) fn site_of(name: &str, args: &Value) -> Option<String> {
    if !site_scoped(name) {
        return None;
    }
    // Parsed like the browser will, so "github.com:x@evil.example" is evil.example; one with a user name or password
    // gets no site (no per-site "always" can cover it).
    let u = url::Url::parse(args.get("url")?.as_str()?).ok()?;
    if !u.username().is_empty() || u.password().is_some() {
        return None;
    }
    let host = u.host_str()?.to_lowercase();
    let host = host.trim_start_matches("www.").to_string();
    (!host.is_empty()).then_some(host)
}

/// A rule about what an action is for (Settings → Permissions → Ask first rules): emails to an address, to anyone at a
/// domain or anyone outside it (`!acme.com`), or files copied into a folder. It asks (or denies) whatever the tool's
/// rule, Always or "Don't ask me first" say. Kept in the setting target_rules.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct TargetRule {
    /// email | folder
    pub kind: String,
    pub pattern: String,
    /// ask | deny
    pub action: String,
}

impl TargetRule {
    /// The rule in words, for the card, a denial and Settings.
    pub fn label(&self) -> String {
        let p = self.pattern.trim_start_matches(['!', '@']);
        match (self.kind.as_str(), self.pattern.starts_with('!'), self.pattern.contains('@') && !self.pattern.starts_with('@')) {
            ("email", true, _) => format!("Emails to anyone outside {p}"),
            ("email", false, true) => format!("Emails to {p}"),
            ("email", ..) => format!("Emails to anyone at {p}"),
            _ => format!("Files copied into {}", self.pattern),
        }
    }

    fn matches(&self, ctx: &ToolCtx, name: &str, args: &Value) -> bool {
        match (self.kind.as_str(), name) {
            ("email", "email_send" | "email_draft" | "mail_send") => {
                let to = recipients(args);
                let p = self.pattern.to_lowercase();
                let at = |d: &str, a: &str| a.rsplit_once('@').is_some_and(|(_, h)| h == d || h.ends_with(&format!(".{d}")));
                match p.strip_prefix('!') {
                    Some(d) => to.iter().any(|a| !at(d.trim_start_matches('@'), a)),
                    None if p.contains('@') && !p.starts_with('@') => to.contains(&p),
                    None => to.iter().any(|a| at(p.trim_start_matches('@'), a)),
                }
            }
            // Where each file really lands (a folder exported into ~/Documents lands in ~/Documents/<its name>), not just
            // the folder named: a rule for ~/Documents/private holds for an export of "private" into ~/Documents.
            ("folder", "file_export") => {
                let (path, dest) = (args["path"].as_str().unwrap_or(""), args["dest"].as_str().unwrap_or(""));
                match ws(ctx).and_then(|w| crate::files::export_plan(&ctx.db, w, path, dest)) {
                    Ok((dir, files, _)) => dir.starts_with(&self.pattern) || files.iter().any(|(_, to)| to.starts_with(&self.pattern)),
                    // Can't tell where it would go: it won't go anywhere either (the export fails the same way).
                    Err(_) => crate::files::real_dir(&ctx.db, dest).is_ok_and(|d| d.starts_with(&self.pattern)),
                }
            }
            _ => false,
        }
    }
}

/// Every address an email goes to (to and cc), in lower case.
fn recipients(args: &Value) -> Vec<String> {
    ["to", "cc"]
        .iter()
        .filter_map(|k| args[*k].as_str())
        .flat_map(|s| s.split([',', ';', ' ', '<', '>', '"']))
        .map(|a| a.trim().trim_matches(['\'', '(', ')']).to_lowercase())
        .filter(|a| a.contains('@'))
        .collect()
}

pub fn target_rules(db: &Db) -> Vec<TargetRule> {
    db.setting("target_rules").ok().flatten().and_then(|v| serde_json::from_str(&v).ok()).unwrap_or_default()
}

/// Save the rules, each checked: an email pattern is an address, a domain or !domain; a folder is a real one (kept with
/// links resolved, like an export's destination).
pub fn set_target_rules(db: &Db, rules: &[TargetRule]) -> Result<Vec<TargetRule>> {
    let mut kept: Vec<TargetRule> = vec![];
    for r in rules {
        let pattern = r.pattern.trim().to_string();
        if !["ask", "deny"].contains(&r.action.as_str()) {
            bail!("a rule asks or denies");
        }
        let pattern = match r.kind.as_str() {
            "email" => {
                let d = pattern.trim_start_matches(['!', '@']);
                if d.is_empty() || !d.contains('.') || d.contains(char::is_whitespace) || d.matches('@').count() > 1 {
                    bail!("an email rule takes an address (dana@acme.com), a domain (acme.com) or !acme.com for anyone outside it");
                }
                pattern.to_lowercase()
            }
            "folder" => crate::files::real_dir(db, &pattern)?.display().to_string(),
            _ => bail!("a rule is about emails or folders"),
        };
        let rule = TargetRule { kind: r.kind.clone(), pattern, action: r.action.clone() };
        if !kept.contains(&rule) {
            kept.push(rule);
        }
    }
    db.set_setting("target_rules", &serde_json::to_string(&kept)?)?;
    Ok(kept)
}

/// The rule that applies to this call, if any: a deny before an ask.
pub(super) fn target_rule(ctx: &ToolCtx, name: &str, args: &Value) -> Option<TargetRule> {
    let hits: Vec<TargetRule> = target_rules(&ctx.db).into_iter().filter(|r| r.matches(ctx, name, args)).collect();
    hits.iter().find(|r| r.action == "deny").or(hits.first()).cloned()
}

/// What Mimir itself puts in a call before anything else looks at it, never the bot: a command's folder; for an event,
/// which calendar it goes to (its id, and its name for the card and the log), the zone its time is read in, an id made
/// for this one call (so sending the same call again can't add it twice, while two calls for the same event add two),
/// and its text as card and calendar both get it. Kept with the call while it waits for an OK.
pub(super) fn pin(ctx: &ToolCtx, name: &str, args: &Value) -> Result<Option<Value>> {
    let mut a = args.clone();
    match name {
        "shell_run" => a["folder"] = json!(ctx.db.bot(ctx.bot_id)?.workdir),
        "calendar_create" => {
            let w = crate::calendar::writer(&ctx.db);
            a["calendar"] = json!(w.as_ref().map(|w| w.id()).unwrap_or_default());
            a["calendar_name"] = json!(w.as_ref().map(|w| w.label()).unwrap_or_default());
            a["zone"] = json!(w.as_ref().map(|w| w.zone()).unwrap_or_default());
            a["event_id"] = json!(format!("mimir{}", crate::random_hex(16)?));
            for (f, lines) in [("title", false), ("location", false), ("notes", true)] {
                if let Some(t) = args[f].as_str() {
                    a[f] = json!(event_text(t, lines));
                }
            }
        }
        _ => return Ok(None),
    }
    Ok(Some(a))
}

/// Allowing calendar_create without asking (Allow, Always, "for 24 hours") was for the calendar its card named. Once
/// events go somewhere else (another account, another service), it asks again. Before this was kept, only CalDAV could
/// add events, so an allow from then isn't one for Google.
pub(crate) fn allowed_for_this_calendar(db: &Db) -> Result<()> {
    const KEY: &str = "calendar_adds_to";
    let Some(w) = crate::calendar::writer(db) else { return Ok(()) };
    let was = db.setting(KEY)?;
    if was.as_deref() == Some(w.id().as_str()) {
        return Ok(());
    }
    if (was.is_some() || matches!(w, crate::calendar::Writer::Google(_))) && matches!(db.rule("calendar_create")?.as_deref(), Some("allow" | "always")) {
        db.set_rule("calendar_create", "default")?;
    }
    if was.is_some() {
        db.grants_revoke_tool("calendar_create")?;
    }
    db.set_setting(KEY, &w.id())
}

/// The zone an event's time is read in: the one pinned to the call, else (a call not pinned yet) the calendar's.
fn event_zone(ctx: &ToolCtx, args: &Value) -> String {
    match args["zone"].as_str() {
        Some(z) => z.to_string(),
        None => crate::calendar::writer(&ctx.db).map(|w| w.zone()).unwrap_or_default(),
    }
}

/// Human-readable one-liner for an approval card.
pub(super) fn describe(ctx: &ToolCtx, name: &str, args: &Value) -> String {
    // A change to the part of a file or card the person commented on: which part, from what to what.
    if let Some(d) = crate::comment::describe(ctx, name, args) {
        return d;
    }
    let id = args.get("id").and_then(Value::as_i64).unwrap_or(0);
    match name {
        "memory_forget" => {
            let title = ctx.db.entries(&ctx.scope()).ok().and_then(|v| v.into_iter().find(|e| e.id == id)).map(|e| e.title).unwrap_or_default();
            format!("Forget memory #{id} \"{title}\"")
        }
        "routine_delete" => {
            let r = ctx.db.routines(ctx.chat_id).ok().and_then(|v| v.into_iter().find(|r| r.id == id));
            format!("Delete routine #{id}{}", r.map(|r| format!(" ({}: {})", r.cron, r.prompt)).unwrap_or_default())
        }
        "memory_store" => format!("Remember \"{}\": {}", args["title"].as_str().unwrap_or(""), args["body"].as_str().unwrap_or("")),
        "routine_update" => format!(
            "Change routine #{id}:{}{}",
            args["cron"].as_str().map(|c| format!(" [{c}]")).unwrap_or_default(),
            args["prompt"].as_str().map(|p| format!(" {p}")).unwrap_or_default()
        ),
        "goal_set" => format!("Set the goal: {} (done when {})", args["goal"].as_str().unwrap_or(""), args["done_when"].as_str().unwrap_or("")),
        // Done takes its follow-ups with it: the card says how many.
        "goal_update" if args["status"].as_str() == Some("done") => {
            let n = ctx.db.goal_routines(ctx.chat_id).map(|v| v.len()).unwrap_or(0);
            let gone = match n {
                0 => String::new(),
                1 => "; this removes 1 follow-up".into(),
                n => format!("; this removes {n} follow-ups"),
            };
            format!("Mark the goal done{gone}: {}", args["progress"].as_str().unwrap_or(""))
        }
        "goal_update" => format!("Goal{}: {}", args["status"].as_str().map(|s| format!(" {s}")).unwrap_or_default(), args["progress"].as_str().unwrap_or("")),
        "routine_create" => {
            let to = args["for"].as_str().filter(|f| !f.trim().is_empty()).map(|f| format!(" in {f}'s own chat")).unwrap_or_default();
            match args["at"].as_str().filter(|a| !a.trim().is_empty()) {
                Some(at) if args["followup"].as_bool() == Some(true) => format!("Follow-up at {at}{to}: {}", args["prompt"].as_str().unwrap_or("")),
                Some(at) => format!("Once at {at}{to}: {}", args["prompt"].as_str().unwrap_or("")),
                None => format!(
                    "Create routine [{}]{to}{} {}",
                    args["cron"].as_str().unwrap_or(""),
                    args["until"].as_str().filter(|u| !u.trim().is_empty()).map(|u| format!(" until {u}")).unwrap_or_default(),
                    args["prompt"].as_str().unwrap_or("")
                ),
            }
        }
        "memory_search" => format!("Search memory: {}", args["query"].as_str().unwrap_or("")),
        "web_fetch" => format!("Read {}", args["url"].as_str().unwrap_or("")),
        "web_search" => format!("Search the web: {}", args["query"].as_str().unwrap_or("")),
        "x_search" => format!("Search X: {}", args["query"].as_str().unwrap_or("")),
        "email_search" => format!("Look through your email{}", args["query"].as_str().or(args["from"].as_str()).map(|q| format!(": {q}")).unwrap_or_default()),
        "email_read" => format!("Read email #{}", args["id"]),
        "file_list" => "List the workspace's files".into(),
        "file_read" => format!("Read {}", args["path"].as_str().unwrap_or("?")),
        "file_write" => format!("{} {}: {}", match args["mode"].as_str() { Some("append") => "Add to", Some("replace") => "Rewrite", _ => "Create" }, args["path"].as_str().unwrap_or("?"), truncate(args["content"].as_str().unwrap_or(""), 300)),
        "file_delete" => format!("Delete the file {}", args["path"].as_str().unwrap_or("?")),
        "shell_run" => format!(
            "Run in {}:\n$ {}",
            args["folder"].as_str().map(String::from).unwrap_or_else(|| ctx.db.bot(ctx.bot_id).map(|b| b.workdir).unwrap_or_default()),
            args["command"].as_str().unwrap_or("?")
        ),
        // Who first, in full; then the whole text.
        "mail_send" => format!(
            "Send from Mail on this Mac to {}{}\nSubject: {}\n\n{}",
            args["to"].as_str().unwrap_or("?"),
            args["cc"].as_str().filter(|c| !c.trim().is_empty()).map(|c| format!(" (cc {c})")).unwrap_or_default(),
            args["subject"].as_str().unwrap_or(""),
            args["body"].as_str().unwrap_or("")
        ),
        "messages_send" => format!("Send from Messages on this Mac to {}:\n{}", args["to"].as_str().unwrap_or("?"), args["text"].as_str().unwrap_or("")),
        "app_open" => format!("Open {} on this Mac{}", args["app"].as_str().unwrap_or("?"), args["path"].as_str().map(|p| format!(" with {p}")).unwrap_or_default()),
        // Where first (in full), then what, and what it would overwrite.
        "file_export" => match crate::files::export_plan(&ctx.db, ws(ctx).unwrap_or(ctx.chat_id), args["path"].as_str().unwrap_or(""), args["dest"].as_str().unwrap_or("")) {
            Ok((dir, files, there)) => format!(
                "Copy to {} on {}: {}{}{}",
                dir.display(),
                crate::files::machine(),
                files.iter().take(12).map(|(f, _)| f.as_str()).collect::<Vec<_>>().join(", "),
                if files.len() > 12 { format!(" and {} more", files.len() - 12) } else { String::new() },
                if there > 0 { format!(". Replaces {there} file(s) already there.") } else { String::new() }
            ),
            Err(e) => format!("Copy {} to {}: {e}", args["path"].as_str().unwrap_or("?"), args["dest"].as_str().unwrap_or("?")),
        },
        "send_file" => match args["path"].as_str().filter(|_| args["screenshot"].as_bool() != Some(true)) {
            Some(p) => format!("Send the file {p} to this chat{}", args["format"].as_str().map(|f| format!(" as {f}")).unwrap_or_default()),
            None => "Send a screenshot of the computer's screen to this chat".into(),
        },
        // Who it's to first, then the text (an email to send, all of it: what you approve is what goes).
        "email_send" | "email_draft" => describe_email(name, args),
        "chat_search" => format!("Search earlier chats: {}", args["query"].as_str().unwrap_or("")),
        "meeting_search" => match args["query"].as_str() {
            Some(q) if !q.trim().is_empty() => format!("Search meetings: {q}"),
            _ => "List recent meetings".into(),
        },
        "meeting_read" => format!("Read meeting #{}", args["id"]),
        "calendar_list" => format!("Look at your calendar{}", args["from"].as_str().map(|f| format!(" from {f}")).unwrap_or_default()),
        "calendar_add" => format!("Calendar link: {} at {}", args["title"].as_str().unwrap_or("?"), args["start"].as_str().unwrap_or("?")),
        // Which calendar and account, when (in the zone it's read in), then what and where: the whole event is on the card.
        "calendar_create" => format!(
            "Add to {}: {}, \"{}\"{}{}",
            args["calendar_name"].as_str().filter(|n| !n.is_empty()).map(String::from).or_else(|| crate::calendar::writer(&ctx.db).map(|w| w.label())).unwrap_or_else(|| "your calendar".into()),
            event_when(args["start"].as_str().unwrap_or(""), args["minutes"].as_i64().unwrap_or(60), &event_zone(ctx, args)).map(|w| w.1).unwrap_or_else(|_| args["start"].as_str().unwrap_or("?").to_string()),
            args["title"].as_str().unwrap_or("?"),
            args["location"].as_str().filter(|l| !l.trim().is_empty()).map(|l| format!(" at {l}")).unwrap_or_default(),
            args["notes"].as_str().filter(|n| !n.trim().is_empty()).map(|n| format!(" — {n}")).unwrap_or_default()
        ),
        "routine_list" => "List routines".into(),
        "card_read" => "Read the pinned cards".into(),
        "card_write" => format!("Update the card \"{}\"", args["title"].as_str().unwrap_or("")),
        "progress_set" => {
            let steps = args["steps"].as_array().map_or(0, Vec::len);
            let done = args["steps"].as_array().into_iter().flatten().filter(|s| s["done"] == true).count();
            format!("Checklist: {done} of {steps} done")
        }
        "ask_choice" => format!("Ask \"{}\" with buttons", truncate(args["question"].as_str().unwrap_or(""), 120)),
        "skill_view" => format!("Read skill \"{}\"", args["name"].as_str().unwrap_or("")),
        "skill_save" => format!("Save as a skill: {}", args["title"].as_str().unwrap_or("")),
        "computer_screenshot" => "Look at the computer's screen".into(),
        "computer_handoff" => format!("Ask you to take over the computer: {}", args["reason"].as_str().unwrap_or("")),
        "computer_signin" => "Sign in to the site on the computer".into(),
        "computer_click" => format!("Click the computer at {},{}", args["x"], args["y"]),
        "computer_type" => format!("Type on the computer: {}", args["text"].as_str().unwrap_or("")),
        "computer_key" => format!("Press {} on the computer", args["keys"].as_str().unwrap_or("")),
        "computer_scroll" => format!("Scroll {} on the computer", args["direction"].as_str().unwrap_or("")),
        "computer_open" => format!("Open {} on the computer", args["url"].as_str().unwrap_or("")),
        "ask_bot" => format!("Ask {}: {}", args["bot"].as_str().unwrap_or("?"), args["task"].as_str().unwrap_or("")),
        "bring_in" => format!("Ask {} to join: {}", args["bot"].as_str().unwrap_or("?").trim_start_matches('@'), args["reason"].as_str().unwrap_or("")),
        // The whole role: it becomes the new bot's standing instructions, so the card must show what you approve.
        "bot_create" => format!(
            "Create a bot \"{}\" with this role: {} (tools: {})",
            args["name"].as_str().unwrap_or("?"),
            args["role"].as_str().unwrap_or(""),
            match args["tools"].as_array() {
                Some(t) if !t.is_empty() => t.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", "),
                _ => "the same as mine".into(),
            }
        ),
        _ => describe_external(name, args).unwrap_or_else(|| format!("{name} {args}")),
    }
}

/// An email on its card: who it's to first, never cut short (card_fields' rule), then the subject and text. An email to
/// send shows all of it; a draft, the start.
pub fn describe_email(name: &str, args: &Value) -> String {
    let body = args["body"].as_str().unwrap_or("");
    format!(
        "{} an email to {}{}{}: \"{}\" — {}",
        if name == "email_send" { "Send" } else { "Draft" },
        crate::email::addresses_shown(args["to"].as_str().unwrap_or("?")),
        args["cc"].as_str().filter(|c| !c.trim().is_empty()).map(|c| format!(" (cc {})", crate::email::addresses_shown(c))).unwrap_or_default(),
        args["account"].as_str().filter(|a| !a.trim().is_empty()).map(|a| format!(" from {a}")).unwrap_or_default(),
        args["subject"].as_str().unwrap_or(""),
        if name == "email_send" { body.to_string() } else { truncate(body, 400) }
    )
}

/// The checks on an email's text, before anyone is asked and again after you edit it: a one-line subject, and an email
/// to send whole on the card.
fn email_fits(name: &str, args: &Value) -> Result<()> {
    crate::email::header_text(args["subject"].as_str().unwrap_or(""))?;
    if name == "email_send" && describe_email(name, args).chars().count() > 1150 {
        bail!("too long to show whole on the approval card: save it with email_draft for the user to send");
    }
    if args["body"].as_str().map_or(0, |b| b.chars().count()) > 20_000 {
        bail!("an email body can be up to 20,000 characters");
    }
    Ok(())
}

/// An external tool call in words: "notes: Edit file (path: /x.md; edits: […])".
pub(super) fn describe_external(name: &str, args: &Value) -> Option<String> {
    let (server, tool) = crate::ext::split(name)?;
    let mut words = tool.trim_start_matches("browser_").split('_').filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ").chars().collect::<Vec<_>>();
    if let Some(c) = words.first_mut() {
        *c = c.to_ascii_uppercase();
    }
    let what: String = words.into_iter().collect();
    let args = card_fields(args);
    Some(if args.is_empty() { format!("{server}: {what}") } else { format!("{server}: {what} ({args})") })
}

/// Arguments in words, for a card: where it goes first (at any depth) and never cut short; other values cut on their
/// own, so a long body can't push the recipient off the card.
fn card_fields(v: &Value) -> String {
    const WHERE: [&str; 13] = ["to", "recipient", "recipients", "email", "cc", "bcc", "url", "address", "channel", "path", "repo", "account", "chat_id"];
    fn is_where(k: &str) -> bool {
        WHERE.contains(&k.to_ascii_lowercase().as_str())
    }
    // Whether a destination is somewhere inside: such a field comes before the others.
    fn has_where(v: &Value) -> bool {
        match v {
            Value::Object(m) => m.iter().any(|(k, v)| is_where(k) || has_where(v)),
            Value::Array(a) => a.iter().any(has_where),
            _ => false,
        }
    }
    // A value; `whole` under a destination key, so a list of recipients is cut per item, never as one string.
    fn shown(v: &Value, whole: bool) -> String {
        let cut = if whole { 300 } else { 120 };
        match v {
            Value::Object(_) => format!("{{{}}}", card_fields(v)),
            Value::Array(a) if whole || has_where(v) => format!("[{}]", a.iter().map(|i| shown(i, whole)).collect::<Vec<_>>().join(", ")),
            Value::String(s) => truncate(s, cut),
            other => truncate(&other.to_string(), cut),
        }
    }
    let Some(m) = v.as_object() else { return String::new() };
    let mut fields: Vec<(&String, &Value)> = m.iter().collect();
    fields.sort_by_key(|(k, v)| !is_where(k) && !has_where(v));
    fields.iter().map(|(k, v)| format!("{k}: {}", shown(v, is_where(k)))).collect::<Vec<_>>().join("; ")
}

/// An approved plan's actions for this run: (tool, site). A site-less entry covers every call of that tool.
pub(super) fn plan_of(ctx: &ToolCtx) -> Vec<(String, Option<String>)> {
    let Some(run) = ctx.run_id else { return vec![] };
    ctx.db.setting(&format!("plan:{run}")).ok().flatten().and_then(|v| serde_json::from_str(&v).ok()).unwrap_or_default()
}

/// Does the approved plan cover this call?
pub(super) fn planned(plan: &[(String, Option<String>)], name: &str, site: Option<&str>) -> bool {
    plan.iter().any(|(t, s)| t == name && (s.is_none() || s.as_deref() == site))
}

/// plan_propose: one approval for a multi-step job. Only tools that exist for this bot are listed; the card shows
/// the steps and what will run, and approving stores the plan for this run (cleared when the run ends).
pub(super) async fn propose_plan(ctx: &ToolCtx, args: &Value) -> Result<String> {
    if ctx.unattended {
        bail!("plans need the person there to approve them; in a routine, just do the steps (each ask waits in their inbox).");
    }
    let run = ctx.run_id.context("no run to attach the plan to")?;
    // After outside content one OK can't cover actions a page might have steered: not an error, though (that read as
    // a failure and cost the plan); the bot carries on and each step asks on its own card.
    if ctx.is_tainted() {
        return Ok("Noted, no plan card: this conversation read outside content, so each action asks the user on its own card \
                   (they see why). Go ahead step by step, and tell them to expect one ask per step."
            .into());
    }
    // One line per step: a step can't add lines that look like more of the card.
    let steps: Vec<String> = args["steps"].as_array().into_iter().flatten().filter_map(|s| s.as_str()).map(|s| truncate(&s.split_whitespace().collect::<Vec<_>>().join(" "), 200)).take(12).collect();
    let bot = ctx.db.bot(ctx.bot_id)?;
    let mut actions: Vec<(String, Option<String>)> = vec![];
    for a in args["actions"].as_array().into_iter().flatten() {
        let Some(tool) = a["tool"].as_str().map(canonical) else { continue };
        let tool = tool.as_str();
        let exists = specs().iter().any(|(n, ..)| *n == tool) || crate::ext::find(&ctx.db, tool).is_some();
        if !exists || tool == "plan_propose" || !usable(ctx, tool) || !bot.allows(tool) {
            continue;
        }
        let site = a["site"].as_str().map(|s| s.trim().trim_start_matches("www.").to_lowercase()).filter(|s| !s.is_empty());
        if site.as_ref().is_some_and(|s| s.contains(char::is_whitespace) || s.contains(char::is_control)) {
            bail!("a plan's site must be a single host name");
        }
        if !actions.contains(&(tool.to_string(), site.clone())) {
            actions.push((tool.to_string(), site));
        }
    }
    if steps.is_empty() || actions.is_empty() {
        bail!("a plan needs its steps and at least one of your tools in actions (by name, e.g. memory_forget or browser__browser_navigate)");
    }
    let uses: Vec<String> = actions.iter().map(|(tool, site)| {
        let label = describe_tool(tool);
        match site {
            Some(host) => format!("{label} on {host}"),
            None if site_scoped(tool) => format!("{label} on any site"),
            None => label,
        }
    }).collect();
    // What it pre-approves comes first: long steps can't push it off the card.
    let summary = format!(
        "Uses: {}\nPlan:\n{}",
        uses.join(", "),
        steps.iter().enumerate().map(|(i, s)| format!("{}. {s}", i + 1)).collect::<Vec<_>>().join("\n")
    );
    if !trusted(&ctx.db, "plan_propose", None) {
        wait_for_approval_with(ctx, "plan_propose", args, &summary, "plan", None).await?;
    }
    // Add to what's already allowed in this reply ("all like this" earlier), don't replace it.
    let mut plan = plan_of(ctx);
    plan.extend(actions.into_iter().filter(|a| !plan_of(ctx).contains(a)));
    ctx.db.set_setting(&format!("plan:{run}"), &serde_json::to_string(&plan)?)?;
    Ok("The user approved the plan. Go ahead: those actions won't ask again during this reply.".into())
}

/// Making a bot and sending an email need more than a plain Allow. Only explicit trust can skip these asks.
pub(super) fn always_ask(name: &str, decision: String, why: &'static str, tainted: bool) -> (String, &'static str) {
    if !matches!(name, "bot_create" | "email_send") || decision == "deny" {
        return (decision, why);
    }
    let kind = if tainted { "guarded" } else if name == "bot_create" { "bot" } else { "send" };
    ("ask".into(), kind)
}

pub(super) fn precheck(ctx: &ToolCtx, name: &str, args: &Value) -> Result<()> {
    // In a comment's run: only the selected part of its item changes (comment.rs).
    crate::comment::precheck(ctx, name, args)?;
    let len = |k: &str| args[k].as_str().map_or(0, |s| s.chars().count());
    match name {
        "shell_run" if len("command") == 0 || describe(ctx, name, args).chars().count() > CARD_FITS => {
            bail!("one command line that fits on the approval card whole (about 1000 characters): split it, or put it in a script file in the folder and run that")
        }
        // Who and what, before anyone is asked: the card must show all of it.
        "mail_send" => {
            crate::mac::mail_args(args["to"].as_str().unwrap_or(""), args["cc"].as_str().unwrap_or(""), "", "")?;
            if len("subject") > 200 || describe(ctx, name, args).chars().count() > CARD_FITS {
                bail!("too long to show whole on the approval card (about 1100 characters with who it's to): shorten it, or save it as a file and send that");
            }
            if ctx.db.sent_today(ctx.chat_id, "mail_send")? >= SENDS_A_DAY {
                bail!("20 emails were sent from Mail in this chat in the last day; that's the limit");
            }
        }
        "messages_send" => {
            crate::mac::handle(args["to"].as_str().unwrap_or(""))?;
            if len("text") == 0 || describe(ctx, name, args).chars().count() > CARD_FITS {
                bail!("a message is 1 to about 1100 characters: the whole text has to fit on the approval card");
            }
        }
        "app_open" => {
            crate::mac::app_name(args["app"].as_str().unwrap_or(""))?;
        }
        // Where it goes and what it would overwrite, before anyone is asked.
        "file_export" => {
            let (dir, _, there) = crate::files::export_plan(&ctx.db, ws(ctx)?, s(args, "path")?, s(args, "dest")?)?;
            if there > 0 && args["replace"].as_bool() != Some(true) {
                bail!("{there} of these already exist in {}; pass replace: true to overwrite them (the card will say so), or pick another folder", dir.display());
            }
        }
        // Memories are short facts; a long one would also outgrow its approval card.
        "memory_store" if len("title") > 120 || len("body") > 1000 => {
            bail!("too long for a memory (title up to 120 characters, body up to 1000): keep it to the fact, or split it")
        }
        "computer_handoff" if args["reason"].as_str().is_none_or(|r| r.trim().is_empty()) || len("reason") > 300 => {
            bail!("say briefly what the person needs to do (up to 300 characters)")
        }
        "routine_update" => {
            if len("prompt") > 1000 || len("cron") > 100 {
                bail!("a routine's prompt can be up to 1000 characters: say what to do, briefly");
            }
            if args["prompt"].as_str().is_some_and(|p| p.trim().is_empty()) {
                bail!("a routine needs a prompt");
            }
            // Bots never change a schedule on their own: in a routine's run (nobody there), its times and end stay.
            if ctx.unattended && (args["cron"].is_string() || args["until"].is_string()) {
                bail!("a routine can't change when it runs or ends on its own; say what you'd change in your report and the person can");
            }
            if let Some(cron) = args["cron"].as_str()
                && crate::db::min_gap_minutes(cron)? < 15
            {
                bail!("routines a bot sets run at most every 15 minutes; pick a slower schedule");
            }
            if let Some(cron) = args["cron"].as_str() {
                calendar_linked(ctx, cron)?;
            }
            if let Some(w) = args["watch"].as_str() {
                // Nor what it watches: a run that read a page could point its own check at another one, or at the inbox.
                // (The same watch again changes nothing.)
                let id = args["id"].as_i64().unwrap_or(0);
                let current = ctx.db.routine(id)?.filter(|r| r.chat_id == ctx.chat_id).map(|r| r.watch);
                if ctx.unattended && current.as_deref() != Some(w.trim()) {
                    bail!("a routine can't change what it watches on its own; say what you'd change in your report and the person can");
                }
                crate::watch::allowed(&ctx.db, ctx.chat_id, w)?;
            }
            if let Some(u) = args["until"].as_str().filter(|u| !u.trim().is_empty()) {
                until_time(u)?;
            }
        }
        "routine_create" => {
            let mut chat = ctx.chat_id;
            if args["for"].as_str().is_some_and(|f| !f.trim().is_empty()) {
                // Only you send things to other people's chats: a guest (or a family group) can't.
                if ctx.db.chat_guest(ctx.chat_id) {
                    bail!("only the person who runs you can set reminders for others");
                }
                // A follow-up is the bot checking back in this chat, not a reminder for someone else.
                if args["followup"].as_bool() == Some(true) {
                    bail!("a follow-up is for this chat; to remind someone else, leave out followup");
                }
                chat = remind_target(ctx, args)?.map_or(chat, |t| t.0);
            }
            if len("prompt") > 1000 || len("cron") > 100 {
                bail!("a routine's prompt can be up to 1000 characters: say what to do, briefly");
            }
            // A bot can't set up something that burns through the person's AI account: at most every 15 minutes, and
            // a limited number per chat. (Routines you make yourself in the app aren't limited.)
            match args["at"].as_str().filter(|a| !a.trim().is_empty()) {
                Some(at) => {
                    let t = local_time(at)?;
                    if t <= crate::db::now() || t > crate::db::now() + 366 * 86400 {
                        bail!("'at' must be in the future, within a year");
                    }
                    // A run booking the next one-off would otherwise repeat every minute.
                    if ctx.unattended && t < crate::db::now() + 15 * 60 {
                        bail!("from a routine, a one-off runs at least 15 minutes from now");
                    }
                }
                None if crate::db::min_gap_minutes(s(args, "cron").map_err(|_| anyhow::anyhow!("give cron for a recurring routine, or at for a one-off"))?)? < 15 => {
                    bail!("routines a bot creates run at most every 15 minutes; pick a slower schedule")
                }
                None => calendar_linked(ctx, s(args, "cron")?)?,
            }
            if let Some(w) = args["watch"].as_str().filter(|w| !w.trim().is_empty()) {
                // In the chat it's made in: someone else's (`for`) is never yours alone, so it can't watch your inbox.
                crate::watch::allowed(&ctx.db, chat, w)?;
                if !args["quiet"].as_bool().unwrap_or(false) {
                    bail!("watch is for quiet checks: set quiet=true too");
                }
            }
            let at = args["at"].as_str().is_some_and(|a| !a.trim().is_empty());
            if args["followup"].as_bool() == Some(true) && !at {
                bail!("a follow-up is a one-off: give at, when you'll check back");
            }
            if let Some(u) = args["until"].as_str().filter(|u| !u.trim().is_empty()) {
                if at {
                    bail!("until is for a repeating routine; a one-off runs once at its time");
                }
                if until_time(u)? <= crate::db::now() {
                    bail!("until must be in the future");
                }
            }
            if ctx.db.routines(chat)?.len() >= 25 {
                bail!("this chat already has 25 routines; ask the person to remove some first");
            }
        }
        "bot_create" => {
            new_bot(ctx, args)?;
            if describe(ctx, name, args).chars().count() > 1200 {
                bail!("too long to show whole on the approval card: shorten the role or list fewer tools");
            }
        }
        // Checked before anyone is asked: the addresses, the subject, that the whole email fits on the approval card,
        // and at most 20 sent a day from a chat (a loop, or a page talking the bot into it, can't spam from your account).
        "email_send" => {
            if crate::email::addresses(args["to"].as_str().unwrap_or(""))?.is_empty() {
                bail!("who is it to?");
            }
            crate::email::addresses(args["cc"].as_str().unwrap_or(""))?;
            email_fits(name, args)?;
            if ctx.db.sent_today(ctx.chat_id, "email_send")? >= SENDS_A_DAY {
                bail!("20 emails were sent from this chat in the last day; draft this one instead");
            }
        }
        // Before anyone is asked: a real time, not long past (a day's grace, to note what just happened), and an event
        // short enough to be read whole on the card, whatever comes before it there.
        "calendar_create" => {
            if len("title") == 0 || len("title") > 200 || len("location") > 300 || len("notes") > 800 {
                bail!("a title (up to 200 characters), a place (300) and notes (800)");
            }
            let zone = event_zone(ctx, args);
            let past = match event_when(s(args, "start")?, args["minutes"].as_i64().unwrap_or(60), &zone)?.0 {
                crate::caldav::When::At(from, _) => from < crate::db::now() - 86400,
                crate::caldav::When::Day(d) => {
                    let today = match zone.parse::<chrono_tz::Tz>() {
                        Ok(tz) => chrono::Utc::now().with_timezone(&tz).date_naive(),
                        Err(_) => chrono::Local::now().date_naive(),
                    };
                    d < today - chrono::Duration::days(1)
                }
            };
            if past {
                bail!("that's in the past");
            }
            if describe(ctx, name, args).chars().count() > 1000 {
                bail!("too long to show whole on the approval card: shorten the notes");
            }
        }
        "email_draft" => {
            if crate::email::addresses(args["to"].as_str().unwrap_or(""))?.is_empty() {
                bail!("who is it to?");
            }
            crate::email::addresses(args["cc"].as_str().unwrap_or(""))?;
            email_fits(name, args)?;
        }
        "ask_bot" if len("task") > 1000 => bail!("a task for another bot can be up to 1000 characters: say what you need, briefly"),
        "computer_type" if len("text") > 1000 => bail!("type at most 1000 characters at a time"),
        // Like web_fetch: the browser doesn't go to this computer or the local network (a page could ask for your router).
        "browser__browser_navigate" | "browser__browser_tabs" | "computer_open" if args["url"].as_str().is_some_and(is_private_host) => {
            bail!("refusing to open local/private addresses")
        }
        // A new tab with an address would open the page past browser_navigate's asks and checks.
        "browser__browser_tabs" if args.get("url").is_some_and(|u| !u.is_null()) => {
            bail!("open the tab without a url, then go to the page with browser_navigate")
        }
        _ => {}
    }
    Ok(())
}

/// What an approval card shows: all of it up to a size every chat app can display, and if it's longer, a plain note
/// that it was cut (memories, routine prompts and hand-offs are capped below that, so theirs is always whole).
/// What a card may hold for a send that must show whole (with room for a helper's "for X" line): see card_text.
const CARD_FITS: usize = 1150;

fn card_text(summary: &str) -> String {
    const MAX: usize = 1200;
    // Characters that silently reverse or reorder the text after them show as what they are, so the card reads the
    // way it will act.
    let summary: String = summary.chars().map(|c| if matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{200e}' | '\u{200f}' | '\u{061c}') { '⁇' } else { c }).collect();
    let summary = summary.as_str();
    let n = summary.chars().count();
    if n <= MAX { summary.to_string() } else { format!("{}… (+{} more characters not shown)", summary.chars().take(MAX).collect::<String>(), n - MAX) }
}

/// A card for a task handed to another bot comes from the bot the person talks to, but the helper acts: it says so.
pub(super) fn for_helper(ctx: &ToolCtx, summary: String) -> String {
    match ctx.via_bot.filter(|v| *v != ctx.bot_id) {
        Some(v) => {
            let name = |id| ctx.db.bot(id).map(|b| b.name).unwrap_or_else(|_| "Another bot".into());
            format!("{}, on a task from {}: {summary}", name(ctx.bot_id), name(v))
        }
        None => summary,
    }
}

/// A tool's name in words, for a plan card: "browser: navigate", "Forget a memory".
pub(crate) fn describe_tool(name: &str) -> String {
    match crate::ext::split(name) {
        Some((server, tool)) => format!("{server}: {}", tool.trim_start_matches("browser_").replace('_', " ")),
        // In words, like Settings → Permissions in the app (its TOOL_LABEL).
        None => match name {
        "ask_bot" => "hand tasks to other bots",
        "bring_in" => "bring another bot in, in a group chat",
        "ask_choice" => "ask with buttons",
        "progress_set" => "keep a checklist",
        "bot_create" => "make new bots",
        "calendar_add" => "give calendar links",
        "calendar_create" => "add calendar events",
        "calendar_list" => "look at your calendar",
        "card_write" => "update pinned cards",
        "chat_search" => "search earlier conversations",
        "computer_click" => "click on the computer",
        "computer_handoff" => "ask you to take over the computer",
        "computer_key" => "press keys on the computer",
        "computer_open" => "open sites on the computer",
        "computer_screenshot" => "look at the computer's screen",
        "computer_scroll" => "scroll on the computer",
        "computer_signin" => "use saved logins",
        "computer_type" => "type on the computer",
        "email_draft" => "draft emails",
        "email_hand_over" => "hand replies to you",
        "email_read" => "read your email",
        "email_search" => "search your email",
        "email_send" => "send emails",
        "file_delete" => "delete files",
        "file_export" => "copy files to your folders",
        "shell_run" => "run commands in its working folder",
        "mail_send" => "send emails from Mail on your Mac",
        "messages_send" => "send messages from your Mac",
        "app_open" => "open apps on your Mac",
        "file_list" => "list files",
        "file_read" => "read files",
        "file_write" => "write files",
        "goal_set" => "set goals",
        "goal_update" => "update goals",
        "meeting_read" => "read a meeting transcript",
        "meeting_search" => "search your meetings",
        "memory_forget" => "forget a memory",
        "memory_search" => "look up memories",
        "memory_store" => "remember things",
        "plan_propose" => "propose plans",
        "routine_create" => "create routines",
        "routine_delete" => "delete a routine",
        "routine_list" => "list routines",
        "routine_update" => "change routines",
        "send_file" => "send files",
        "skill_save" => "save skills",
        "skill_view" => "read its skills",
        "web_fetch" => "read web pages",
        "web_search" => "search the web",
        "x_search" => "search X",
            _ => return name.replace('_', " "),
        }
        .into(),
    }
}

/// The fields of a call you may edit on its card before it goes: an email's subject and body. Never who it's to.
pub fn editable(tool: &str) -> &'static [&'static str] {
    match tool {
        "email_send" | "email_draft" => &["subject", "body"],
        _ => &[],
    }
}

/// What a card you can edit holds, as it starts out (None for a tool without any): the editable fields, and who it's to
/// and from, to show (never taken back from it).
fn draft_of(name: &str, args: &Value) -> Option<Value> {
    (!editable(name).is_empty()).then(|| {
        let mut d: serde_json::Map<_, _> = ["to", "cc", "account", "subject", "body"].iter().map(|f| (f.to_string(), json!(args[*f].as_str().unwrap_or("")))).collect();
        // What the edit view shows for who it's to: look-alikes flagged, as on the card.
        for f in ["to", "cc"] {
            d.insert(format!("{f}_shown"), json!(crate::email::addresses_shown(args[f].as_str().unwrap_or(""))));
        }
        d.into()
    })
}

/// The call with the card's edited text in it. Only the editable fields are taken, as text; everything else (who it's
/// to above all) stays as the bot asked, even if the stored draft says otherwise. Edited, it's checked again as the bot's
/// own call was.
pub fn with_draft(ctx: &ToolCtx, name: &str, args: &Value, draft: Option<&Value>) -> Result<Value> {
    let mut out = args.clone();
    for f in editable(name) {
        if let Some(v) = draft.and_then(|d| d[*f].as_str()) {
            out[*f] = json!(v);
        }
    }
    if out != *args {
        precheck(ctx, name, &out).map_err(|e| anyhow::anyhow!("your edit couldn't go as it is ({e:#}); nothing was done"))?;
    }
    Ok(out)
}

/// Your edits to a pending card, checked and kept: only its editable fields, as text, and still fitting on the card. The
/// card then says what will go.
pub fn edit_card(db: &Db, a: &crate::db::Approval, edits: &Value) -> Result<()> {
    let (Some(draft), Some(edits)) = (a.draft.as_ref(), edits.as_object()) else { bail!("this request can't be edited") };
    let mut out = draft.clone();
    for (k, v) in edits {
        let Some(v) = v.as_str().filter(|_| editable(&a.tool).contains(&k.as_str())) else { bail!("only the text can be edited, not {k}") };
        out[k] = json!(v);
    }
    email_fits(&a.tool, &out)?;
    // Only the email's part of the card changes: a note before it (a sensitive source read) stays.
    let (was, now) = (card_text(&describe_email(&a.tool, draft)), card_text(&describe_email(&a.tool, &out)));
    let summary = if a.summary.contains(&was) { a.summary.replacen(&was, &now, 1) } else { now };
    if !db.approval_edit(a.id, &out, &summary)? {
        bail!("this request is no longer pending");
    }
    Ok(())
}

/// For a save that didn't happen: its text exists nowhere else, so it goes in the reply (kept in the chat's history).
fn unsaved(tool: &str) -> &'static str {
    if matches!(tool, "file_write" | "memory_store" | "card_write" | "skill_save") {
        " What you meant to save wasn't saved anywhere: put it in your reply in full, so it isn't lost."
    } else {
        ""
    }
}

/// Why an ask timed out, from its delivery record: one the person saw and didn't answer is not one that never reached them.
pub(crate) fn unanswered(delivery: &str) -> String {
    match delivery.split_once(':') {
        Some(("shown", app)) if app.starts_with("app") => format!(
            "it was shown in the Mimir app, but nobody answered within 5 minutes{}",
            app.split_once("; card failed:").map(|(_, e)| format!(" (its chat-app card couldn't be sent: {e})")).unwrap_or_default()
        ),
        Some(("shown", place)) => format!("its card was sent on {place}, but nobody answered within 5 minutes"),
        Some(("failed", e)) => format!("its card couldn't be sent, so the user never saw it ({e})"),
        _ => "it never reached the user: no chat app is connected for this chat and the Mimir app wasn't open".into(),
    }
}

/// Block until the user approves, denies, or the request expires. Works across processes via SQLite.
/// `kind` says why it asks (rule | guarded | login); `site` is the website, for a per-site "always".
/// Approved, it gives back the call's arguments with any text you edited on the card (`args` itself otherwise).
pub(crate) async fn wait_for_approval_with(ctx: &ToolCtx, name: &str, args: &Value, summary: &str, kind: &str, site: Option<&str>) -> Result<Value> {
    // "Don't ask me first" skips a card, but never one that must always be asked: a command, a change to the person's own
    // files, or one of their Ask first rules.
    if hands_off(ctx) && !matches!(kind, "shell" | "userfile" | "target") {
        return Ok(args.clone());
    }
    let summary = for_helper(ctx, card_text(summary));
    let kind = approval_kind(ctx, kind);
    let id = ctx.db.approval_for_run(ctx.via_bot.unwrap_or(ctx.bot_id), ctx.ask_chat, name, &summary, APPROVAL_TTL_SECS, kind, site, ctx.run_id)?;
    if let Some(d) = draft_of(name, args) {
        ctx.db.approval_set_draft(id, &d)?;
    }
    loop {
        match ctx.db.approval_status(id)?.as_str() {
            "approved" => {
                let a = ctx.db.approval(id)?;
                return with_draft(ctx, name, args, a.as_ref().and_then(|a| a.draft.as_ref()));
            }
            "denied" => {
                let reason = ctx.db.approval(id)?.and_then(|a| a.reason);
                // Saying no is a strong hint for the tidy-up (an action that merely failed is not).
                if !ctx.incognito() {
                    let said = reason.as_ref().map(|r| format!("{summary} (Denied: {r})"));
                    ctx.db.signal_add(ctx.bot_id, ctx.chat_id, "denied", said.as_deref().unwrap_or(&summary))?;
                }
                match reason {
                    // Their own words: the bot changes course instead of only giving up.
                    Some(r) => bail!("the user denied this action ({summary}) and said why, in their own words: \"Denied: {r}\". Don't retry it as it was: do what they said instead, or ask them if it isn't clear.{}", unsaved(name)),
                    None => bail!("the user denied this action ({summary}). Don't retry it; tell the user it was not done.{}", unsaved(name)),
                }
            }
            "expired" => {
                let why = unanswered(&ctx.db.approval(id)?.and_then(|a| a.delivery).unwrap_or_default());
                bail!("approval request timed out ({summary}): {why}. The action was not done; tell the user that, and why.{}", unsaved(name))
            }
            _ => tokio::time::sleep(Duration::from_millis(500)).await,
        }
    }
}

/// What a loop-breaker card says before the step itself.
pub(super) const LOOP_CARD: &str = "The bot keeps repeating this step. Let it go on? ";

/// Whether this call would repeat the run's last one, two or three calls over and over (since the last loop ask).
/// A call is its tool and its card text: the same arguments as far as the person can see.
pub(super) fn looping(ctx: &ToolCtx, name: &str, summary: &str) -> Result<bool> {
    // Looking again is often fine (a screenshot while a page loads, scrolling down a long one).
    let times = if is_read_only(&ctx.db, name) || name == "computer_scroll" { LOOP_READS } else { LOOP_ACTIONS };
    let summary = truncate(summary, 300);
    if let Some(key) = &ctx.card_key {
        // Compare clicks without keeping another copy of their text or arguments.
        use sha2::{Digest, Sha256};
        let step = format!("{:x}", Sha256::digest(serde_json::to_vec(&(key, name, &summary))?));
        let past = ctx.db.tool_card_step(key, &step, 3 * LOOP_READS - 1)?;
        return Ok(loops(&past, step, times));
    }
    let Some(run) = ctx.run_id else { return Ok(false) };
    let calls = ctx.db.tool_calls(run)?;
    let from = calls.iter().rposition(|c| c.decision == "loop").map_or(0, |i| i + 1);
    let past: Vec<(&str, &str)> = calls[from..].iter().map(|c| (c.tool.as_str(), c.summary.as_str())).collect();
    Ok(loops(&past, (name, summary.as_str()), times))
}

/// Rounds of the same steps before a run is stopped and asked: actions, and calls that only read.
const LOOP_ACTIONS: usize = 3;
pub(crate) const LOOP_READS: usize = 5;

/// True when `next` completes `times` rounds in a row of the same cycle of one to three calls.
pub(super) fn loops<T: Clone + Eq>(past: &[T], next: T, times: usize) -> bool {
    let mut seq = past.to_vec();
    seq.push(next);
    (1..=3).any(|n| seq.len() >= n * times && {
        let tail = &seq[seq.len() - n * times..];
        tail.iter().zip(&tail[n..]).all(|(a, b)| a == b)
    })
}

/// How long a parked approval waits in the inbox.
pub(super) const PARKED_TTL_SECS: i64 = 24 * 3600;

/// Only direct, unguarded requests may offer temporary access.
fn approval_kind<'a>(ctx: &ToolCtx, kind: &'a str) -> &'a str {
    if kind != "rule" {
        kind
    } else if ctx.db.chat_guest(ctx.ask_chat) {
        "guest"
    } else if ctx.via_bot.is_some() || ctx.depth > 0 {
        // The card is sent by the requesting bot, which must not gain the helper's permission.
        "delegated"
    } else if ctx.is_tainted() {
        "guarded"
    } else {
        kind
    }
}

/// An unattended run can't wait for a person. Park the exact call in the inbox and carry on.
pub(super) fn park(ctx: &ToolCtx, name: &str, args: &Value, summary: &str, why: &str, site: Option<&str>) -> Result<String> {
    let summary = for_helper(ctx, card_text(summary));
    let parked = parked_call(ctx, args, draft_of(name, args))?;
    ctx.db.approval_insert(ctx.via_bot.unwrap_or(ctx.bot_id), ctx.ask_chat, name, &summary, PARKED_TTL_SECS, approval_kind(ctx, why), site, ctx.run_id, Some(parked))?;
    Ok(format!("Not done yet: this needs the user's OK, so it is waiting in their Mimir inbox and will run as soon as they approve ({summary}). Mention briefly that it's waiting."))
}

/// After a parked approval is approved: run the stored call and say so in the chat.
pub async fn run_parked(db: Db, a: crate::db::Approval) {
    let Ok(Some((raw, tainted, actor))) = db.approval_args(a.id) else { return };
    let Ok(args) = serde_json::from_str::<Value>(&raw) else { return };
    let ctx = match parked_ctx(&db, &a, actor.as_deref(), tainted) {
        Ok(ctx) => ctx,
        Err(e) => {
            let _ = db.log_parked_result(&a, false, &format!("not run: invalid approval context ({e})"));
            return;
        }
    };
    // A routine asked the person to take over its computer, and they're done: the routine runs again from the start.
    if a.tool == "computer_handoff" {
        let routine = args["routine"].as_i64().filter(|id| db.routine(*id).ok().flatten().is_some());
        let again = match (routine, args["prompt"].as_str()) {
            (Some(id), _) => db.routine_run_soon(id).map(|_| id),
            // A one-off that already finished: once more, as a new one-off.
            (None, Some(prompt)) => db.routine_once(a.bot_id, a.chat_id, crate::db::now() + 60, prompt, args["quiet"].as_bool().unwrap_or(false)).map(|r| r.id),
            (None, None) => Err(anyhow::anyhow!("the routine is gone")),
        };
        let note = match again {
            Ok(_) => "Thanks. I'll run that routine again now, from where you left the computer.".to_string(),
            Err(e) => format!("Thanks. I couldn't run the routine again ({e:#}); ask me to, and I'll carry on."),
        };
        let _ = db.log(a.bot_id, a.chat_id, "assistant", &note, None);
        return;
    }
    // It runs as the routine that asked would have: the bot doing it (a helper, for a task handed over), in its chat,
    // unattended, and still marked if that run had read outside content (so a memory it saves stays unconfirmed, a
    // routine it makes stays marked).
    // What runs is exactly what was approved, with any text edited on the card; and only if it may still run now.
    let ready = with_draft(&ctx, &a.tool, &args, a.draft.as_ref()).and_then(|args| still_allowed(&ctx, &a, &args).map(|_| args));
    let args = match ready {
        Ok(args) => args,
        Err(e) => {
            let why = truncate(&format!("{e:#}"), 400);
            let _ = db.log_parked_result(&a, false, &format!("not run: {why}"));
            let note = format!("I didn't do what you approved ({}): {why}", a.summary);
            let _ = db.log(a.bot_id, a.chat_id, "assistant", &note, None);
            return;
        }
    };
    let out = exec(&ctx, &a.tool, &args).await;
    // A screenshot taken for a model that isn't there to look at it: not kept.
    if let Ok(r) = &out
        && let (Some(img), _) = crate::computer::tool_image(&a.tool, r, &db.dir())
    {
        let _ = std::fs::remove_file(img);
    }
    let result = match &out {
        Ok(r) => truncate(&crate::computer::tool_image(&a.tool, r, &db.dir()).1, 400),
        Err(e) => truncate(&format!("{e:#}"), 400),
    };
    let _ = db.log_parked_result(&a, out.is_ok(), &result);
    if out.is_ok()
        && let Ok(Some(routine)) = db.approval_routine(a.id)
    {
        let _ = drift_note(&db, routine, &a.tool, &args);
    }
    let note = if out.is_ok() { format!("Done, as you approved: {}", a.summary) } else { format!("I tried what you approved ({}), but it failed: {result}", a.summary) };
    let _ = db.log(a.bot_id, a.chat_id, "assistant", &note, None);
}

/// Who a parked call runs as, kept with it (`run_parked`): a task handed over runs as the helper, in its own chat, for
/// the bot that asked, with the same limits as when it asked.
#[derive(serde::Serialize, serde::Deserialize)]
struct ParkedActor {
    bot: i64,
    chat: i64,
    conv: i64,
    via_bot: Option<i64>,
    depth: u8,
    own_chat: bool,
    read_only: bool,
    person: Option<i64>,
    private: Option<String>,
}

pub(super) fn parked_call(ctx: &ToolCtx, args: &Value, draft: Option<Value>) -> Result<crate::db::ParkedCall> {
    let actor = ParkedActor {
        bot: ctx.bot_id, chat: ctx.chat_id, conv: ctx.conv, via_bot: ctx.via_bot, depth: ctx.depth,
        own_chat: ctx.own_chat, read_only: ctx.read_only, person: ctx.person,
        private: ctx.saw_private().then(|| ctx.private_value()),
    };
    Ok(crate::db::ParkedCall {
        args: args.to_string(), tainted: ctx.is_tainted(), actor: serde_json::to_string(&actor)?, draft: draft.map(|d| d.to_string()),
    })
}

/// A missing actor identifies a legacy card. Corrupt context must never fall back to another bot's permissions.
fn parked_ctx(db: &Db, a: &crate::db::Approval, who: Option<&str>, tainted: bool) -> Result<ToolCtx> {
    let mut ctx = if let Some(raw) = who {
        let actor: ParkedActor = serde_json::from_str(raw)?;
        let mut ctx = ToolCtx::new(db.clone(), actor.bot, actor.chat);
        ctx.conv = actor.conv;
        ctx.via_bot = actor.via_bot;
        ctx.depth = actor.depth;
        ctx.own_chat = actor.own_chat;
        ctx.read_only = actor.read_only;
        ctx.person = actor.person;
        if let Some(kept) = actor.private {
            ctx.restore_private(&kept);
        }
        ctx
    } else {
        ToolCtx::new(db.clone(), a.bot_id, a.chat_id)
    };
    ctx.ask_chat = a.chat_id;
    ctx.unattended = true;
    if tainted {
        ctx.pre_taint();
    }
    Ok(ctx)
}

/// Checked again when a parked call is approved, since the person may have changed things while it waited (#360): its
/// goal paused or done, a Deny or Ask first rule set, the tool taken from the bot or no longer usable in that chat, the
/// bot that handed the task over gone or no longer allowed to hand tasks over, and the call's own limits (the 20 emails
/// a day among them). An ask is fine: it was just answered. Err says why it won't run.
pub(super) fn still_allowed(ctx: &ToolCtx, a: &crate::db::Approval, args: &Value) -> Result<()> {
    crate::comment::parked(ctx, a.id, &a.tool, args)?;
    if let Some(why) = ctx.db.approval_goal_halted(a.id)? {
        bail!("{why}, so its work waits; resume the goal and I'll ask again");
    }
    if let Some(via) = ctx.via_bot {
        let asker = ctx.db.bot(via).map_err(|_| anyhow::anyhow!("the bot that handed this task over is gone"))?;
        if !asker.allows("ask_bot") {
            bail!("{} may no longer hand tasks to other bots", asker.name);
        }
    }
    precheck(ctx, &a.tool, args)?;
    let v = evaluate(ctx, &a.tool, args)?;
    if !v.enabled {
        bail!("{} isn't enabled for this bot here any more", describe_tool(&a.tool));
    }
    if v.decision == "deny" {
        match &v.target {
            Some(r) if v.why == "target" => bail!("your rule “{}” blocks it now", r.label()),
            _ => bail!("it's set to deny now, by {}", rule_source(&ctx.db, &a.tool, v.site.as_deref())),
        }
    }
    Ok(())
}

/// Sends a day from one chat, each kind (email_send, mail_send): a loop, or a page talking a bot into it, can't spam
/// from your account.
pub(super) const SENDS_A_DAY: i64 = 20;

/// Send within the day's cap: a place is taken before sending and given back if the send fails. Taken in one write, so
/// asks approved together (Allow all) can't all pass the count first; the count lives apart from the run log.
pub(super) async fn capped_send(ctx: &ToolCtx, tool: &str, send: impl std::future::Future<Output = Result<String>>) -> Result<String> {
    let Some(slot) = ctx.db.send_reserve(ctx.chat_id, tool, SENDS_A_DAY)? else {
        bail!("{SENDS_A_DAY} emails were sent from this chat in the last day; that's the limit, so this one wasn't sent")
    };
    let out = send.await;
    if out.is_err() {
        let _ = ctx.db.send_release(slot);
    }
    out
}

/// Call after any approval decision (app or messaging button): an approved parked call runs now.
/// "Always" on an approval: from now on this tool (or this tool on this website) runs without asking, not even after
/// outside content. Signing in, taking over and a routine's drift have no rule to change.
pub fn always_allow(db: &Db, a: &crate::db::Approval) -> Result<()> {
    if a.status != "approved" {
        return Ok(());
    }
    // Signing in and taking over are the person's own steps: there's nothing to allow.
    if matches!(a.kind.as_str(), "signin" | "takeover") {
        bail!("approved once; this needs you every time");
    }
    // A routine doing something unlike its earlier runs: approved, it's the usual now; there's no rule to change.
    if a.kind == "drift" {
        bail!("approved once; from now on this counts as usual for the routine");
    }
    // Always means not being asked again: a plain "allow" would still ask after the next web page, which reads as Always
    // not working. A guest's card was a plain ask in their chat: allowed, still guarded.
    let action = if a.kind == "guest" { "allow" } else { "always" };
    match a.site.as_deref() {
        Some(site) => db.set_site_rule(&a.tool, site, action),
        None => db.set_rule(&a.tool, action),
    }
}

/// Answer an approval, the one way every place does it (the app, a chat app's button, the tray): `scope` is one of
/// `Approval::answers` for where it was answered (None: just this once, or a deny), and anything else is refused
/// before anything changes. `chat`: only an approval of this chat (a chat app's card); None for the app.
/// What lasts beyond this one call is written before the approval is: the waiting tool may go on, and ask again,
/// the moment it's approved. Returns None when it was already answered (or ran out).
pub fn answer(db: &Db, id: i64, approve: bool, scope: Option<&str>, at: crate::db::Surface, chat: Option<i64>) -> Result<Option<crate::db::Approval>> {
    let Some(ap) = db.approval_decide_scoped(id, approve, chat, scope, at)? else {
        return Ok(None);
    };
    after_decision(db, &ap);
    Ok(Some(ap))
}

/// Settings → Permissions. Evaluate a sample destination without contacting the site or sending any mail.
pub fn preview(db: &Db, bot: i64, tool: &str, destination: Option<&str>, outside: bool, sensitive: bool) -> Result<Value> {
    let b = db.bot(bot)?;
    let ctx = ToolCtx::new(db.clone(), bot, crate::host::LOCAL_CHAT);
    if outside {
        ctx.pre_taint();
    }
    if sensitive {
        ctx.pre_sensitive("a source you marked sensitive");
    }
    let destination = destination.map(str::trim).filter(|s| !s.is_empty());
    let email = matches!(tool, "email_send" | "email_draft" | "mail_send");
    let args = match destination {
        Some(to) if email => {
            let to = crate::email::addresses(to)?;
            if to.is_empty() {
                bail!("enter an email address");
            }
            json!({"to": to})
        }
        Some(h) => {
            let url = if h.contains("://") { h.to_string() } else { format!("https://{h}") };
            let args = json!({"url": url});
            if site_of(tool, &args).is_none() {
                bail!("enter a website without login details");
            }
            args
        }
        None => json!({}),
    };
    let v = evaluate(&ctx, tool, &args)?;
    let site = v.site.clone();
    let what = describe_tool(tool).to_lowercase();
    let mut why = vec![];
    let decision = match v.decision.as_str() {
        _ if v.why == "target" => {
            let rule = v.target.as_ref().context("missing target rule")?;
            let result = if rule.action == "deny" { "blocks this action" } else { "requires approval" };
            why.push(format!("Your rule “{}” {result}.", rule.label()));
            rule.action.as_str()
        }
        "deny" if !v.enabled => {
            why.push(if b.allows(tool) {
                format!("{} can't {what} here yet: it needs setting up first (an email account, a calendar, a search service…), or it doesn't work in this kind of chat.", b.name)
            } else {
                format!("{} can't {what}: it isn't in its tools (its page → What it can do).", b.name)
            });
            "deny"
        }
        "deny" => {
            why.push(match site.as_deref().filter(|h| db.site_rule(tool, h).ok().flatten().is_some()) {
                Some(h) => format!("Blocked by your rule for {h}."),
                None if db.rule(tool)?.is_some() => "Blocked by your rule for it (every bot).".into(),
                None => "Blocked by Mimir's default: it could run any code in a page or upload your files.".into(),
            });
            "deny"
        }
        "grant" => {
            why.push("A grant you gave this bot in this chat covers it, until it ends.".into());
            "allow"
        }
        "allow" | "plan" => {
            if v.trusted && db.hands_off(bot) {
                why.push(format!("{} is set to “Don’t ask me first”: what would ask runs without a card.", b.name));
            } else if v.trusted {
                why.push(format!("Always was chosen for it{}: every bot, every chat, even after outside content.", site.as_deref().map(|h| format!(" on {h}")).unwrap_or_default()));
            } else if is_read_only(db, tool) {
                why.push("It only reads. This request is allowed by your current rules.".into());
            } else {
                why.push("Your rules allow it (Settings → Permissions).".into());
            }
            "allow"
        }
        _ => {
            why.push(
                match v.why {
                    "guarded" => "It asks because the conversation read outside content (a page, a file, a tool’s result), which could be the one asking.",
                    "sensitive" => "It asks because the run read from a source you marked sensitive: after that, everything that goes out asks.",
                    "send" => "Each email asks, showing who it’s to and what it says.",
                    "bot" => "A new bot asks every time.",
                    "shell" => "A command asks every time, showing exactly what runs.",
                    "remind" => "Sending to someone else’s chat asks the first time for each person.",
                    "userfile" => "Changing one of your own files asks every time.",
                    _ => "Your rules say ask first (Settings → Permissions).",
                }
                .to_string(),
            );
            "ask"
        }
    };
    // What could still change the answer for a real call.
    if decision != "deny" {
        if decision == "ask" && v.why == "rule" && !outside && !sensitive {
            let chats = db.grants()?.into_iter()
                .filter(|g| g.live && g.bot_id == bot && g.chat_id != ctx.chat_id && g.tool == tool && g.site == site)
                .map(|g| g.chat_id).collect::<std::collections::HashSet<_>>();
            if !chats.is_empty() {
                why.push(format!("Temporary access applies in {} other chat{}.", chats.len(), if chats.len() == 1 { "" } else { "s" }));
            }
        }
        if email && destination.is_none() && target_rules(db).iter().any(|r| r.kind == "email") {
            why.push("Enter the recipients to check your email rules.".into());
        }
        if tool == "file_export" && target_rules(db).iter().any(|r| r.kind == "folder") {
            why.push("Your folder rules can still ask or block depending on where the files go.".into());
        }
        // The same call after outside content, from the same evaluator.
        if decision == "allow" && !outside {
            let read = ToolCtx::new(db.clone(), bot, crate::host::LOCAL_CHAT);
            read.pre_taint();
            if sensitive {
                read.pre_sensitive("a source you marked sensitive");
            }
            if evaluate(&read, tool, &args)?.decision == "ask" {
                why.push("After outside content it would ask.".into());
            }
        }
    }
    Ok(json!({"decision": decision, "why": why, "bot": b.name, "tool": describe_tool(tool), "site": site}))
}

fn hint_off_key(tool: &str, site: Option<&str>) -> String {
    format!("rule_hint_off:{tool}:{}", site.unwrap_or(""))
}

/// For Needs you: what you allowed 5 times in 30 days and never denied, while the rules still ask before it ("always
/// allow it?"). Accepting is Always, like the card's button; dismissing stops it for that pair.
pub fn rule_hints(db: &Db) -> Result<Vec<Value>> {
    let since = crate::db::now() - 30 * 86400;
    Ok(db
        .approvals_allowed_often(since, 5)?
        .into_iter()
        .filter(|(tool, site, ..)| db.setting(&hint_off_key(tool, site.as_deref())).ok().flatten().is_none())
        .filter(|(tool, site, ..)| gate(db, tool, site.as_deref(), false).is_ok_and(|(a, _)| a == "ask"))
        .map(|(tool, site, times, bot)| json!({"tool": tool, "site": site, "times": times, "bot_id": bot}))
        .collect())
}

pub fn rule_hint_dismiss(db: &Db, tool: &str, site: Option<&str>) -> Result<()> {
    db.set_setting(&hint_off_key(tool, site), "1")
}

/// The person pressed Always on a card that asked for more than its rule: this tool (on this site) never asks again.
pub(crate) fn trusted(db: &Db, tool: &str, site: Option<&str>) -> bool {
    let by_site = site.and_then(|h| db.site_rule(tool, h).ok().flatten());
    by_site.or_else(|| db.rule(tool).ok().flatten()).as_deref() == Some("always")
}

/// The button text for "always" on a chat-app card: the whole tool, or the tool on one site.
pub fn always_label(a: &crate::db::Approval) -> String {
    let s = match a.site.as_deref() {
        Some(site) => crate::say::trf("Always on {site}", &[("site", site)]),
        None if a.kind == "plan" => crate::say::tr("Always approve plans").into(),
        None => crate::say::trf("Always: {tool}", &[("tool", &describe_tool(&a.tool))]),
    };
    // Buttons are short on every app (Slack allows 75 characters).
    truncate(&s, 60)
}

pub fn after_decision(db: &Db, a: &crate::db::Approval) {
    if a.parked && a.status == "approved" {
        tokio::spawn(run_parked(db.clone(), a.clone()));
    }
    // A routine's ask said no to with a reason: its run has moved on, so the reason goes into the chat's conversation,
    // in the person's words, for the bot's next turn there (and to the tidy-up, like a live no).
    if let Some(why) = a.reason.as_deref().filter(|_| a.parked && a.status == "denied") {
        let said = denied_note(&a.summary, why);
        let _ = db.log(a.bot_id, a.chat_id, "user", &said, None);
        let _ = db.signal_add(a.bot_id, a.chat_id, "denied", &format!("{} (Denied: {why})", a.summary));
    }
}

/// What a no with a reason to a routine's ask says in the chat: what it was about, then the person's words.
pub fn denied_note(summary: &str, why: &str) -> String {
    format!("About what a routine asked to do ({}): Denied: {why}", truncate(summary, 300))
}

#[cfg(test)]
mod parked_tests {
    //! #360: an ask that waited is checked again when it's approved later.
    use super::*;

    fn fresh(name: &str) -> Db {
        let p = std::env::temp_dir().join(format!("mimir-parked-{name}-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&p);
        Db::open(&p).unwrap()
    }

    fn unattended(db: &Db, bot: i64, chat: i64, run: Option<i64>) -> ToolCtx {
        let mut ctx = ToolCtx::new(db.clone(), bot, chat).with_run(run);
        ctx.unattended = true;
        ctx
    }

    fn approve(db: &Db) -> crate::db::Approval {
        let a = db.approvals_pending().unwrap().pop().expect("an ask waiting");
        db.approval_decide(a.id, true, None).unwrap().unwrap()
    }

    fn last_line(db: &Db, chat: i64) -> String {
        db.messages(chat, 1).unwrap().pop().map(|m| m.content).unwrap_or_default()
    }

    fn active(db: &Db) -> usize {
        db.entries("chat:0").unwrap().iter().filter(|e| e.status == "active").count()
    }

    #[tokio::test]
    async fn a_deny_or_a_tool_taken_away_since_the_ask_wins() {
        let db = fresh("deny");
        let id = db.store("chat:0", "knowledge", "Gym", "Mondays", "test", None).unwrap();
        let ctx = unattended(&db, 1, 0, None);
        // Deny set after the ask.
        assert!(call(&ctx, "memory_forget", &json!({"id": id})).await.unwrap().starts_with("Not done yet"));
        db.set_rule("memory_forget", "deny").unwrap();
        run_parked(db.clone(), approve(&db)).await;
        assert_eq!(active(&db), 1, "denied since: not run");
        assert!(last_line(&db, 0).starts_with("I didn't do what you approved") && last_line(&db, 0).contains("deny"), "{}", last_line(&db, 0));
        // The tool taken from the bot after the ask.
        db.set_rule("memory_forget", "default").unwrap();
        assert!(call(&ctx, "memory_forget", &json!({"id": id})).await.unwrap().starts_with("Not done yet"));
        let mut b = db.bot(1).unwrap();
        b.tools = "memory_search".into();
        db.bot_save(&b).unwrap();
        run_parked(db.clone(), approve(&db)).await;
        assert_eq!(active(&db), 1, "no longer the bot's tool: not run");
        assert!(last_line(&db, 0).contains("isn't enabled"), "{}", last_line(&db, 0));
        let calls = db.tool_calls_since(0, 0).unwrap();
        assert!(calls.iter().filter(|c| c.decision == "approved later").all(|c| !c.ok && c.result.starts_with("not run")), "logged as not run");
        // Nothing changed: it runs, as approved.
        b.tools = String::new();
        db.bot_save(&b).unwrap();
        assert!(call(&ctx, "memory_forget", &json!({"id": id})).await.unwrap().starts_with("Not done yet"));
        run_parked(db.clone(), approve(&db)).await;
        assert_eq!(active(&db), 0);
        assert!(last_line(&db, 0).starts_with("Done, as you approved"));
    }

    #[tokio::test]
    async fn a_deleted_routines_asks_go_but_a_finished_one_offs_stay() {
        let db = fresh("routine");
        let id = db.store("chat:0", "knowledge", "Gym", "Mondays", "test", None).unwrap();
        // Deleted: its ask is gone from the inbox (not listed as missed either) and can't be approved.
        let r = db.routine_create(1, 0, "0 8 * * *", "tidy memories", false).unwrap();
        let run = db.run_start(1, 0, "routine", Some(r.id), "test").unwrap();
        call(&unattended(&db, 1, 0, Some(run)), "memory_forget", &json!({"id": id})).await.unwrap();
        let ask = db.approvals_pending().unwrap().pop().unwrap();
        // A take-over card a routine left (kept without a run) goes too: approved, it would book the routine again.
        let takeover = db.approval_create(1, 0, "computer_handoff", "Sign in", PARKED_TTL_SECS, "takeover", None).unwrap();
        db.approval_park(takeover, &json!({"routine": r.id, "prompt": "tidy memories"}).to_string(), false).unwrap();
        assert!(db.routine_delete(0, r.id).unwrap());
        assert!(db.approvals_pending().unwrap().is_empty(), "a deleted routine's asks are gone");
        assert!(db.approval_decide(ask.id, true, None).unwrap().is_none() && db.approval_decide(takeover, true, None).unwrap().is_none());
        assert!(db.approvals_missed(0).unwrap().is_empty(), "not shown as missed");
        // A one-off that finished its run: what it asked still waits, and runs once approved.
        let o = db.routine_once(1, 0, crate::db::now() + 600, "forget the gym", false).unwrap();
        let run = db.run_start(1, 0, "routine", Some(o.id), "test").unwrap();
        call(&unattended(&db, 1, 0, Some(run)), "memory_forget", &json!({"id": id})).await.unwrap();
        db.routine_done(&o, true).unwrap();
        run_parked(db.clone(), approve(&db)).await;
        assert_eq!(active(&db), 0, "a finished one-off's ask still runs");
    }

    #[tokio::test]
    async fn a_paused_goals_asks_close_and_dont_run() {
        let db = fresh("goal");
        let id = db.store("chat:0", "knowledge", "Gym", "Mondays", "test", None).unwrap();
        db.goal_set(1, 0, "Tidy my memories", "none left", 0, false).unwrap();
        let run = db.run_start(1, 0, "message", None, "test").unwrap();
        let ctx = unattended(&db, 1, 0, Some(run));
        call(&ctx, "memory_forget", &json!({"id": id})).await.unwrap();
        db.goal_status(0, "paused", "").unwrap();
        assert!(db.approvals_pending().unwrap().is_empty(), "pausing closes the goal's waiting asks");
        // Approved just before the pause: still doesn't run while it's paused.
        db.goal_status(0, "active", "").unwrap();
        call(&ctx, "memory_forget", &json!({"id": id})).await.unwrap();
        let a = approve(&db);
        db.goal_status(0, "paused", "").unwrap();
        run_parked(db.clone(), a).await;
        assert_eq!(active(&db), 1);
        assert!(last_line(&db, 0).contains("goal is paused"), "{}", last_line(&db, 0));
        // Removing the goal closes them too.
        db.goal_status(0, "active", "").unwrap();
        call(&ctx, "memory_forget", &json!({"id": id})).await.unwrap();
        db.goal_delete(0).unwrap();
        assert!(db.approvals_pending().unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_helpers_ask_runs_as_the_helper_in_its_chat_while_it_may() {
        let db = fresh("helper");
        let scout = crate::db::Bot { id: 0, name: "Scout".into(), persona: String::new(), provider: "openai".into(), model: "m".into(), base_url: String::new(), tools: String::new(), look: String::new(), workdir: String::new(), file_write: String::new() };
        let scout = db.bot_save(&scout).unwrap();
        // Scout works in its own chat (77) on a task from bot 1, asked on Telegram (chat 300).
        let helper = |db: &Db| {
            let mut ctx = unattended(db, scout, 77, None);
            (ctx.ask_chat, ctx.via_bot, ctx.depth, ctx.own_chat) = (300, Some(1), 1, true);
            ctx
        };
        let r = db.routine_create(scout, 77, "0 8 * * *", "check prices", false).unwrap();
        let ctx = helper(&db);
        ctx.pre_sensitive("bank");
        call(&ctx, "routine_delete", &json!({"id": r.id})).await.unwrap();
        let a = approve(&db);
        let (_, tainted, who) = db.approval_args(a.id).unwrap().unwrap();
        let restored = parked_ctx(&db, &a, who.as_deref(), tainted).unwrap();
        assert_eq!(restored.sensitive().as_deref(), Some("bank"));
        assert!(parked_ctx(&db, &a, Some("{}"), tainted).is_err());
        assert_eq!((a.bot_id, a.chat_id), (1, 300), "the card is the asking bot's, where the person is");
        run_parked(db.clone(), a).await;
        assert!(db.routine(r.id).unwrap().is_none(), "ran in the helper's chat, as the helper");
        assert!(last_line(&db, 300).starts_with("Done, as you approved"), "said where it was approved");
        // The asking bot may no longer hand tasks over: what its helper asked doesn't run.
        let r = db.routine_create(scout, 77, "0 9 * * *", "check stock", false).unwrap();
        call(&helper(&db), "routine_delete", &json!({"id": r.id})).await.unwrap();
        let mut asker = db.bot(1).unwrap();
        asker.tools = "memory_search".into();
        db.bot_save(&asker).unwrap();
        run_parked(db.clone(), approve(&db)).await;
        assert!(db.routine(r.id).unwrap().is_some());
        assert!(last_line(&db, 300).contains("may no longer hand tasks"), "{}", last_line(&db, 300));
    }

    #[tokio::test]
    async fn waiting_emails_send_only_the_days_cap_and_erasing_history_keeps_the_count() {
        let db = fresh("cap");
        db.set_setting("email_accounts", r#"[{"host":"127.0.0.1","port":1143,"user":"me@example.com"}]"#).unwrap();
        let ctx = unattended(&db, 1, 9, None);
        let mail = json!({"to": "sam@example.com", "subject": "Invoice", "body": "Paid."});
        // 25 asks waiting, all approved at once (Allow all): only the cap's worth go.
        for _ in 0..25 {
            park(&ctx, "email_send", &mail, &describe(&ctx, "email_send", &mail), "send", None).unwrap();
        }
        let tasks: Vec<_> = (0..25)
            .map(|_| {
                let ctx = ctx.clone();
                tokio::spawn(async move { capped_send(&ctx, "email_send", async { Ok("Sent".to_string()) }).await })
            })
            .collect();
        let mut sent = 0;
        for t in tasks {
            sent += usize::from(t.await.unwrap().is_ok());
        }
        assert_eq!(sent, SENDS_A_DAY as usize);
        // From then on an approved one is refused before anything is sent, saying why.
        for a in db.approvals_pending().unwrap() {
            run_parked(db.clone(), db.approval_decide(a.id, true, None).unwrap().unwrap()).await;
            assert!(last_line(&db, 9).starts_with("I didn't do what you approved") && last_line(&db, 9).contains("20 emails"), "{}", last_line(&db, 9));
        }
        // Erasing the chat's history doesn't reset it.
        db.chat_history_clear(9).unwrap();
        assert_eq!(db.sent_today(9, "email_send").unwrap(), SENDS_A_DAY);
        assert!(precheck(&ctx, "email_send", &mail).is_err());
        // A send that fails gives its place back.
        let other = unattended(&db, 1, 10, None);
        assert!(capped_send(&other, "email_send", async { Err(anyhow::anyhow!("smtp down")) }).await.is_err());
        assert_eq!(db.sent_today(10, "email_send").unwrap(), 0);
    }

    #[test]
    fn sends_in_the_run_log_carry_over_on_upgrade() {
        let p = std::env::temp_dir().join(format!("mimir-parked-upgrade-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&p);
        let db = Db::open(&p).unwrap();
        for _ in 0..3 {
            db.tool_call_log(None, 9, "email_send", "Send an email", "ask", true, "Sent").unwrap();
        }
        db.tool_call_log(None, 9, "email_send", "Send an email", "ask", false, "failed").unwrap();
        drop(db);
        rusqlite::Connection::open(&p).unwrap().execute_batch("DROP TABLE sends; ALTER TABLE approvals DROP COLUMN parked_as; PRAGMA user_version = 19").unwrap();
        let db = Db::open(&p).unwrap();
        assert_eq!(db.sent_today(9, "email_send").unwrap(), 3);
    }
}
