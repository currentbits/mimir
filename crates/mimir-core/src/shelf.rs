//! The Library: what the bots made for you, from every bot, in one place. Files in the workspaces of your own chats and
//! in each bot's own folder (in a folder you chose for a bot, only what Mimir wrote there), cards pinned in your chats,
//! files bots sent (kept 60 days), and replies you kept as files; with their earlier versions, to look at and bring
//! back. Only for you in the app (host commands): nothing from a guest's chat, a family group, incognito, guest mode or
//! a chat API token. Looking never counts as recall and never touches a chat's session.

use crate::db::Db;
use crate::files;
use anyhow::{Context, Result, bail};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::Path;

/// Sent files are pruned with the photos (host.rs) after this many days.
pub const SENT_DAYS: i64 = 60;
/// Replies you keep go in this folder of the bot's workspace.
pub const KEPT: &str = "Kept";

/// An item as the app names it (`ItemRef` in ui/src/items.ts).
#[derive(Debug, Clone, PartialEq)]
pub enum Ref {
    File { ws: i64, path: String },
    Card { chat: i64, id: i64 },
    Sent { chat: i64, name: String },
}

impl Ref {
    pub fn from_json(v: &Value) -> Result<Ref> {
        let num = |k: &str| v[k].as_i64().with_context(|| format!("no {k}"));
        let text = |k: &str| v[k].as_str().map(String::from).with_context(|| format!("no {k}"));
        Ok(match v["kind"].as_str() {
            Some("file") => Ref::File { ws: num("ws")?, path: text("path")? },
            Some("card") => Ref::Card { chat: num("chat")?, id: num("id")? },
            Some("sent") => Ref::Sent { chat: num("chat")?, name: text("name")? },
            _ => bail!("not something the Library holds"),
        })
    }

    fn json(&self) -> Value {
        match self {
            Ref::File { ws, path } => json!({"kind": "file", "ws": ws, "path": path}),
            Ref::Card { chat, id } => json!({"kind": "card", "chat": chat, "id": id}),
            Ref::Sent { chat, name } => json!({"kind": "sent", "chat": chat, "name": name}),
        }
    }

    /// `itemKey` in items.ts.
    pub fn key(&self) -> String {
        match self {
            Ref::File { ws, path } => format!("file:{ws}:{path}"),
            Ref::Card { chat, id } => format!("card:{chat}:{id}"),
            Ref::Sent { chat, name } => format!("sent:{chat}:{name}"),
        }
    }
}

/// One thing in the Library.
#[derive(Debug, Clone, Serialize)]
pub struct Item {
    pub item: Value,
    pub key: String,
    /// A file's path, a card's title, a sent file's name as it was sent.
    pub name: String,
    /// file | card | kept | sent
    pub section: &'static str,
    /// The bot that made it, when that's known; else `chat_id` names where it is.
    pub bot_id: Option<i64>,
    /// The chat it's in or came from (none for a bot's own folder).
    pub chat_id: Option<i64>,
    pub size: u64,
    /// When it last changed, in seconds.
    pub at: i64,
    pub versions: usize,
    /// Holds outside content (bots treat it as someone else's words).
    pub outside: bool,
    /// A sent file: when it goes.
    pub expires: Option<i64>,
    /// In a folder the person chose for a bot (their own files around it).
    pub chosen: bool,
}

/// The chats whose things are yours: the app's, and your own in messaging apps. Not a guest's chat or a family group
/// (`guest`), not incognito, and not a chat API token's (whoever holds the token isn't necessarily you).
pub fn own_chats(db: &Db) -> Result<Vec<i64>> {
    let c = db.c();
    let mut st = c.prepare(&format!("SELECT chat_id FROM chats WHERE {} UNION SELECT 0 ORDER BY 1", crate::db::MY_CHATS))?;
    let v = st.query_map([crate::INCOGNITO_CHAT], |r| r.get(0))?.collect::<Result<_, _>>()?;
    Ok(v)
}

/// The workspaces the Library looks in: each own chat's, and each bot's own folder, with the bot it is.
fn workspaces(db: &Db) -> Result<Vec<(i64, Option<i64>)>> {
    let mut v: Vec<(i64, Option<i64>)> = own_chats(db)?.into_iter().map(|c| (c, None)).collect();
    v.extend(db.bots()?.into_iter().map(|b| (files::bot_ws(b.id), Some(b.id))));
    Ok(v)
}

/// The kept replies: (workspace, path in lower case) → (bot, chat it was kept from).
fn kept_rows(db: &Db) -> Result<HashMap<(i64, String), (i64, i64)>> {
    let c = db.c();
    let mut st = c.prepare("SELECT ws, path, bot_id, chat_id FROM kept")?;
    let v = st.query_map([], |r| Ok(((r.get(0)?, r.get::<_, String>(1)?.to_lowercase()), (r.get(2)?, r.get(3)?))))?.collect::<Result<_, _>>()?;
    Ok(v)
}

/// Who wrote a chat workspace's files, from the bots' logged file_write calls: (chat, file key) → the bots that did.
/// A task another bot handed over is left out (it writes in that bot's own folder, logged under the chat).
fn writers(db: &Db) -> Result<HashMap<(i64, String), Vec<i64>>> {
    let c = db.c();
    let mut st = c.prepare(
        "SELECT t.chat_id, t.summary, r.bot_id FROM tool_calls t JOIN runs r ON r.id = t.run_id
         WHERE t.tool = 'file_write' AND t.ok = 1 AND r.trigger != 'delegated' AND r.parent_run IS NULL ORDER BY t.id",
    )?;
    let mut out: HashMap<(i64, String), Vec<i64>> = HashMap::new();
    for row in st.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?)))? {
        let (chat, summary, bot) = row?;
        // "Create notes/a.md: …", "Rewrite …", "Add to …" (gate.rs).
        let Some(rest) = ["Create ", "Rewrite ", "Add to "].iter().find_map(|p| summary.strip_prefix(p)) else { continue };
        let path = rest.split_once(": ").map_or(rest, |x| x.0);
        let bots = out.entry((chat, files::key(path))).or_default();
        if !bots.contains(&bot) {
            bots.push(bot);
        }
    }
    Ok(out)
}

/// The files of one workspace.
fn files_of(db: &Db, ws: i64, own: Option<i64>, kept: &HashMap<(i64, String), (i64, i64)>, writers: &HashMap<(i64, String), Vec<i64>>) -> Vec<Item> {
    let chosen = files::is_users(db, ws);
    let listed = files::library(db, ws);
    let known: Vec<String> = listed.iter().map(|f| f.0.clone()).collect();
    let hist = files::history_of(db, ws);
    // A bot with a folder of its own writes there, not in the chat's, but its calls are logged under the chat.
    let own_folder: Vec<i64> = db.bots().unwrap_or_default().into_iter().filter(|b| !b.workdir.trim().is_empty()).map(|b| b.id).collect();
    listed
        .into_iter()
        .map(|(rel, outside, at, size, marked)| {
            let k = kept.get(&(ws, rel.to_lowercase()));
            let wrote = writers.get(&(ws, files::key(&rel))).map(|b| b.iter().copied().filter(|b| !own_folder.contains(b)).collect::<Vec<_>>());
            // Only when it's known: the folder's own bot, the bot whose reply was kept, or the one bot that wrote it.
            let bot = own.or(k.map(|k| k.0)).or_else(|| wrote.filter(|w| marked && w.len() == 1).map(|w| w[0]));
            let r = Ref::File { ws, path: rel.clone() };
            Item {
                item: r.json(),
                key: r.key(),
                section: if k.is_some() || rel.starts_with(&format!("{KEPT}/")) { "kept" } else { "file" },
                bot_id: bot,
                chat_id: if own.is_some() { k.map(|k| k.1) } else { Some(ws) },
                versions: hist.of(&rel, &known).len(),
                name: rel,
                size,
                at,
                outside,
                expires: None,
                chosen,
            }
        })
        .collect()
}

fn cards_of(db: &Db, chat: i64, counts: &HashMap<i64, usize>) -> Result<Vec<Item>> {
    Ok(db
        .cards(chat)?
        .into_iter()
        .map(|k| {
            let r = Ref::Card { chat, id: k.id };
            Item {
                item: r.json(),
                key: r.key(),
                name: k.title,
                section: "card",
                bot_id: Some(k.bot_id),
                chat_id: Some(chat),
                size: k.body.len() as u64,
                at: k.updated_at,
                versions: counts.get(&k.id).copied().unwrap_or(0),
                outside: k.tainted,
                expires: None,
                chosen: false,
            }
        })
        .collect())
}

/// The chat a sent file's saved name says it went to (`sent-<chat>-<random>-<name>`, files::send).
pub(crate) fn sent_chat(name: &str) -> Option<i64> {
    let rest = name.strip_prefix("sent-")?;
    let (neg, rest) = rest.strip_prefix('-').map_or((false, rest), |r| (true, r));
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    let n: i64 = digits.parse().ok()?;
    Some(if neg { -n } else { n })
}

/// The reply each sent file went with, by the file's saved name: (bot, run). One search for them all (the mark's words are
/// in the messages' index), so a long history costs little. The first reply that names it: the one it was sent with.
fn sent_with(db: &Db) -> Result<HashMap<String, (i64, Option<i64>)>> {
    let c = db.c();
    let mut st = c.prepare(
        "SELECT m.content, m.bot_id, m.run_id FROM messages_fts JOIN messages m ON m.id = messages_fts.rowid
         WHERE messages_fts MATCH '\"file sent\"' AND m.role = 'assistant' ORDER BY m.id",
    )?;
    let mut out = HashMap::new();
    for row in st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get(1)?, r.get(2)?)))? {
        let (content, bot, run) = row?;
        for name in content.split(files::SENT_MARK).skip(1).filter_map(|s| s.split_once("]]")).map(|x| x.0) {
            out.entry(name.to_string()).or_insert((bot, run));
        }
    }
    Ok(out)
}

/// Files bots sent to these chats, still kept.
fn sent_of(db: &Db, home: &Path, chats: &[i64]) -> Vec<Item> {
    let mut out = vec![];
    let with = sent_with(db).unwrap_or_default();
    for e in std::fs::read_dir(home.join("media")).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        let Some(chat) = sent_chat(&name).filter(|c| chats.contains(c)) else { continue };
        let Some((path, shown)) = files::sent_path(home, chat, &name) else { continue };
        let Ok(meta) = std::fs::symlink_metadata(&path) else { continue };
        if !meta.is_file() {
            continue;
        }
        let at = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs() as i64);
        // Which bot sent it, and whether that run had read outside content (not known: it had).
        let from = with.get(&name).copied();
        let r = Ref::Sent { chat, name: name.clone() };
        out.push(Item {
            item: r.json(),
            key: r.key(),
            name: shown,
            section: "sent",
            bot_id: from.map(|f| f.0),
            chat_id: Some(chat),
            size: meta.len(),
            at,
            versions: 0,
            outside: from.and_then(|f| f.1).is_none_or(|run| run_outside(db, Some(run))),
            expires: Some(at + SENT_DAYS * 86_400),
            chosen: false,
        });
    }
    out
}

/// Whether a run read outside content; a reply without a known run counts as having read some.
fn run_outside(db: &Db, run: Option<i64>) -> bool {
    run.and_then(|r| db.c().query_row("SELECT tainted FROM runs WHERE id=?1", [r], |x| x.get::<_, bool>(0)).ok()).unwrap_or(true)
}

/// Everything in the Library, newest first.
pub fn list(db: &Db, home: &Path) -> Result<Vec<Item>> {
    let (kept, writers, counts) = (kept_rows(db)?, writers(db)?, db.card_version_counts()?);
    let chats = own_chats(db)?;
    let mut out = vec![];
    for (ws, own) in workspaces(db)? {
        out.extend(files_of(db, ws, own, &kept, &writers));
    }
    for &chat in &chats {
        out.extend(cards_of(db, chat, &counts)?);
    }
    out.extend(sent_of(db, home, &chats));
    out.sort_by_key(|i| std::cmp::Reverse(i.at));
    Ok(out)
}

/// One item, by the same rules as the list (None: gone, or never the Library's).
pub fn find(db: &Db, home: &Path, r: &Ref) -> Result<Option<Item>> {
    let key = r.key();
    let items = match r {
        Ref::File { ws, .. } => match workspaces(db)?.into_iter().find(|w| w.0 == *ws) {
            Some((ws, own)) => files_of(db, ws, own, &kept_rows(db)?, &writers(db)?),
            None => vec![],
        },
        Ref::Card { chat, .. } if own_chats(db)?.contains(chat) => cards_of(db, *chat, &db.card_version_counts()?)?,
        Ref::Sent { chat, .. } if own_chats(db)?.contains(chat) => sent_of(db, home, &[*chat]),
        _ => vec![],
    };
    Ok(items.into_iter().find(|i| i.key == key))
}

fn found(db: &Db, home: &Path, r: &Ref) -> Result<Item> {
    find(db, home, r)?.context("that's no longer in the Library")
}

/// Files up to this size are shown or offered as a download.
const SHOW_MAX: u64 = 20_000_000;

/// An item with what it holds: `text` when it's text (a card, or a file up to 1 MB), else `data` (base64), and for a
/// file the folder it's in.
pub fn open(db: &Db, home: &Path, r: &Ref) -> Result<Option<Value>> {
    use base64::Engine;
    let Some(item) = find(db, home, r)? else { return Ok(None) };
    let (bytes, folder) = match r {
        Ref::Card { chat, id } => {
            let body = db.cards(*chat)?.into_iter().find(|k| k.id == *id).context("card gone")?.body;
            return Ok(Some(json!({"item": item, "text": body})));
        }
        Ref::File { ws, path } => {
            let p = files::path_of(db, *ws, path)?;
            (p, Some(files::root(db, *ws)))
        }
        Ref::Sent { chat, name } => (files::sent_path(home, *chat, name).context("that file is gone (sent files are kept 60 days)")?.0, None),
    };
    if std::fs::metadata(&bytes)?.len() > SHOW_MAX {
        bail!("this file is too big to show here; open its folder instead");
    }
    let bytes = std::fs::read(&bytes)?;
    let text = (bytes.len() <= 1_000_000).then(|| String::from_utf8(bytes.clone()).ok()).flatten();
    let data = text.is_none().then(|| base64::engine::general_purpose::STANDARD.encode(&bytes));
    Ok(Some(json!({"item": item, "text": text, "data": data, "folder": folder.map(|f| files::whereabouts(&f))})))
}

/// An earlier version, as the app lists it.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Version {
    pub id: String,
    pub at: i64,
    pub outside: bool,
    pub size: u64,
}

/// An item's earlier versions, newest first.
pub fn versions(db: &Db, home: &Path, r: &Ref) -> Result<Vec<Version>> {
    found(db, home, r)?;
    Ok(match r {
        Ref::File { ws, path } => files::versions(db, *ws, path)?.into_iter().map(|v| Version { id: v.id, at: v.at, outside: v.outside, size: v.size }).collect(),
        Ref::Card { chat, id } => db
            .card_versions(*chat, *id)?
            .into_iter()
            .map(|v| Version { id: v.id.to_string(), at: v.at, outside: v.tainted, size: v.body.len() as u64 })
            .collect(),
        Ref::Sent { .. } => vec![],
    })
}

/// One earlier version's text, and whether it's outside content.
pub fn version(db: &Db, home: &Path, r: &Ref, id: &str) -> Result<Value> {
    found(db, home, r)?;
    let (text, outside) = match r {
        Ref::File { ws, path } => files::version_text(db, *ws, path, id)?,
        Ref::Card { chat, id: card } => {
            let v = db.card_versions(*chat, *card)?.into_iter().find(|v| v.id.to_string() == id).context("that version is gone")?;
            (v.body, v.tainted)
        }
        Ref::Sent { .. } => bail!("sent files have no earlier versions"),
    };
    Ok(json!({"text": text, "outside": outside}))
}

/// Bring an earlier version back as the newest. Returns the id of the version it replaced: bringing that one back
/// undoes this.
pub fn restore(db: &Db, home: &Path, r: &Ref, id: &str) -> Result<String> {
    found(db, home, r)?;
    match r {
        Ref::File { ws, path } => files::restore(db, *ws, path, id),
        Ref::Card { chat, id: card } => Ok(db.card_restore(*chat, *card, id.parse().context("no such version")?)?.1.to_string()),
        Ref::Sent { .. } => bail!("sent files have no earlier versions"),
    }
}

/// Delete an item: a file with its earlier versions, a card with its versions, a sent file (its reply then says it's
/// gone).
pub fn delete(db: &Db, home: &Path, r: &Ref) -> Result<()> {
    found(db, home, r)?;
    match r {
        Ref::File { ws, path } => {
            files::delete(db, *ws, path)?;
        }
        Ref::Card { chat, id } => {
            db.card_delete(*chat, *id)?;
        }
        Ref::Sent { chat, name } => std::fs::remove_file(files::sent_path(home, *chat, name).context("already gone")?.0)?,
    }
    Ok(())
}

/// A file name from a reply's first heading (or else its first line): letters, digits and a few signs, up to 60
/// characters, never one a system keeps for itself.
fn kept_name(text: &str) -> String {
    let lines = || text.lines().map(str::trim).filter(|l| !l.is_empty());
    let line = lines().find(|l| l.starts_with('#')).or_else(|| lines().next()).unwrap_or("");
    let plain: String = line.chars().map(|c| if c.is_alphanumeric() || matches!(c, ' ' | '-' | ',' | '\'' | '&' | '+') { c } else { ' ' }).collect();
    let mut name = String::new();
    for w in plain.split_whitespace() {
        if name.chars().count() + w.chars().count() + 1 > 60 {
            break;
        }
        if !name.is_empty() {
            name.push(' ');
        }
        name.push_str(w);
    }
    if name.is_empty() {
        name = plain.split_whitespace().next().unwrap_or("").chars().take(60).collect();
    }
    let name = name.trim_matches(|c: char| matches!(c, '-' | ',' | ' ' | '\'' | '&' | '+')).to_string();
    let reserved = ["con", "prn", "aux", "nul"].contains(&name.to_lowercase().as_str())
        || (name.len() == 4 && name.get(..3).is_some_and(|p| ["com", "lpt"].contains(&p.to_lowercase().as_str())) && name.as_bytes()[3].is_ascii_digit());
    if name.is_empty() {
        "Reply".into()
    } else if reserved {
        format!("{name} reply")
    } else {
        name
    }
}

/// What a kept reply holds: the text you saw (no `[[file:…]]` lines, hidden characters out, secrets masked).
fn kept_text(db: &Db, content: &str) -> String {
    let (text, _) = files::split_sent(content);
    crate::redact::mask(db, &crate::chart::plain(&crate::visible(&text))).text
}

/// Keep a bot's reply as a Markdown file in the workspace that bot uses in that chat, under Kept/. Keeping the same
/// reply again gives the file it was kept as (while it's there). Returns the item and whether it was kept already.
pub fn keep(db: &Db, chat: i64, message: i64) -> Result<Value> {
    if chat == crate::INCOGNITO_CHAT || !own_chats(db)?.contains(&chat) {
        bail!("only replies in your own chats can be kept in the Library");
    }
    let (bot, content, ts, run): (i64, String, i64, Option<i64>) = db
        .c()
        .query_row("SELECT bot_id, content, ts, run_id FROM messages WHERE id=?1 AND chat_id=?2 AND role='assistant'", [message, chat], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })
        .map_err(|_| anyhow::anyhow!("that reply is gone"))?;
    let had: Option<(i64, String)> = db
        .c()
        .query_row("SELECT ws, path FROM kept WHERE message_id=?1 AND ts=?2 AND chat_id=?3", rusqlite::params![message, ts, chat], |r| Ok((r.get(0)?, r.get(1)?)))
        .ok();
    if let Some((ws, path)) = had
        && files::path_of(db, ws, &path).is_ok()
    {
        let r = Ref::File { ws, path: path.clone() };
        return Ok(json!({"item": r.json(), "key": r.key(), "path": path, "existed": true}));
    }
    db.bot(bot).map_err(|_| anyhow::anyhow!("the bot that wrote it is gone"))?;
    let text = kept_text(db, &content);
    if text.trim().is_empty() {
        bail!("there's no text in that reply to keep");
    }
    // The workspace that bot's file tools use in this chat (its own folder only in a chat of yours alone).
    let mine = chat == crate::host::LOCAL_CHAT || crate::runtime::decisions_ok(db, chat);
    let ws = files::workspace(db, bot, chat, false, mine)?;
    let base = kept_name(&text);
    let taken: Vec<String> = files::list(db, ws, "").unwrap_or_default().into_iter().map(|(p, _)| p.to_lowercase()).collect();
    let root = files::root(db, ws);
    let path = (1..1000)
        .map(|n| if n == 1 { format!("{KEPT}/{base}.md") } else { format!("{KEPT}/{base} {n}.md") })
        .find(|p| !taken.contains(&p.to_lowercase()) && root.join(p).symlink_metadata().is_err())
        .context("too many kept replies with that name")?;
    // From a run that read outside content (or one not known), it's an outside file: never your own clean words.
    files::write(db, ws, &path, &format!("{}\n", text.trim_end()), "create", run_outside(db, run))?;
    db.c().execute(
        "INSERT OR REPLACE INTO kept(message_id, ts, chat_id, bot_id, ws, path, at) VALUES (?1,?2,?3,?4,?5,?6,?7)",
        rusqlite::params![message, ts, chat, bot, ws, path, crate::db::now()],
    )?;
    let r = Ref::File { ws, path: path.clone() };
    Ok(json!({"item": r.json(), "key": r.key(), "path": path, "existed": false}))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Home(std::path::PathBuf);
    impl Home {
        fn new(name: &str) -> (Home, Db) {
            let p = std::env::temp_dir().join(format!("mimir-shelf-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&p);
            std::fs::create_dir_all(&p).unwrap();
            let db = Db::open(&p.join("mimir.db")).unwrap();
            db.pair(0, "This computer").unwrap();
            (Home(p), db)
        }
    }
    impl Drop for Home {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn bot(db: &Db, name: &str) -> i64 {
        db.c().execute("INSERT INTO bots(name, created_at) VALUES (?1, 0)", [name]).unwrap();
        db.c().last_insert_rowid()
    }

    fn names(items: &[Item]) -> Vec<String> {
        let mut v: Vec<String> = items.iter().map(|i| i.key.clone()).collect();
        v.sort();
        v
    }

    fn reply(db: &Db, bot: i64, chat: i64, text: &str, tainted: bool) -> i64 {
        let run = db.run_start(bot, chat, "message", None, "test").unwrap();
        if tainted {
            db.run_taint(run).unwrap();
        }
        db.log(bot, chat, "assistant", text, Some(run)).unwrap();
        db.c().last_insert_rowid()
    }

    #[test]
    fn the_library_holds_your_things_and_nobody_elses() {
        let (h, db) = Home::new("list");
        let scout = bot(&db, "Scout");
        db.pair(5, "My Telegram").unwrap();
        db.pair(-77, "A group of mine").unwrap();
        db.pair(6, "Guest").unwrap();
        db.chat_set_guest(6, true).unwrap();
        let api = 7_000_000_000_000_001;
        assert!(crate::host::is_api_chat(api));
        db.pair_api(api, "abc", "Chat API: speaker").unwrap();
        for (ws, f) in [(0, "notes/a.md"), (5, "b.md"), (-77, "group.md"), (6, "guest.md"), (api, "api.md"), (crate::INCOGNITO_CHAT, "inc.md"), (files::bot_ws(scout), "task.md")] {
            files::write(&db, ws, f, "x", "create", false).unwrap();
        }
        db.card_write(scout, 0, "Groceries", "- [ ] milk", false, false).unwrap();
        let guest_card = db.card_write(scout, 6, "Their list", "- [ ] tea", false, false).unwrap();
        // A sent file in yours and in a guest's chat; a name that only looks like one.
        files::send(&db, 5, 900, "plan.pdf", b"%PDF").unwrap();
        files::send(&db, 6, 901, "theirs.pdf", b"%PDF").unwrap();
        std::fs::write(h.0.join("media").join("photo-5.jpg"), b"x").unwrap();
        let items = list(&db, &h.0).unwrap();
        let keys = names(&items);
        assert!(keys.contains(&"file:0:notes/a.md".to_string()) && keys.contains(&"file:5:b.md".into()) && keys.contains(&"file:-77:group.md".into()));
        assert!(keys.contains(&format!("file:{}:task.md", files::bot_ws(scout))), "a bot's own folder");
        assert!(keys.contains(&"card:0:1".to_string()) || keys.iter().any(|k| k.starts_with("card:0:")));
        assert!(keys.iter().any(|k| k.starts_with("sent:5:sent-5-")));
        for k in &keys {
            assert!(!k.contains("guest.md") && !k.contains("api.md") && !k.contains("inc.md") && !k.contains("theirs"), "{k}");
        }
        assert!(!keys.contains(&format!("card:6:{}", guest_card.id)), "a guest's card");
        // Found one at a time by the same rules: never a guest's, whatever is asked for.
        assert!(find(&db, &h.0, &Ref::File { ws: 6, path: "guest.md".into() }).unwrap().is_none());
        assert!(find(&db, &h.0, &Ref::Card { chat: 6, id: guest_card.id }).unwrap().is_none());
        assert!(open(&db, &h.0, &Ref::File { ws: 6, path: "guest.md".into() }).unwrap().is_none());
        assert!(delete(&db, &h.0, &Ref::File { ws: 6, path: "guest.md".into() }).is_err());
        assert!(files::read(&db, 6, "guest.md").is_ok(), "still there");
        let sent = items.iter().find(|i| i.section == "sent").unwrap();
        assert_eq!((sent.name.as_str(), sent.expires), ("plan.pdf", Some(sent.at + SENT_DAYS * 86_400)));
        assert!(sent.outside, "no reply known to have sent it: it counts as outside content");
        // Newest first.
        assert!(items.windows(2).all(|w| w[0].at >= w[1].at));
        // A chat that becomes a guest's leaves the Library with everything in it.
        db.chat_set_guest(5, true).unwrap();
        let keys = names(&list(&db, &h.0).unwrap());
        assert!(!keys.iter().any(|k| k.starts_with("file:5:") || k.starts_with("sent:5:")));
    }

    #[test]
    fn a_folder_you_chose_shows_only_what_mimir_wrote() {
        let (h, db) = Home::new("chosen");
        let dev = bot(&db, "Dev");
        let folder = h.0.join("projects");
        std::fs::create_dir_all(folder.join("src")).unwrap();
        for i in 0..50 {
            std::fs::write(folder.join("src").join(format!("f{i}.rs")), "mine").unwrap();
        }
        db.c().execute("UPDATE bots SET workdir=?2 WHERE id=?1", rusqlite::params![dev, folder.display().to_string()]).unwrap();
        let ws = files::bot_ws(dev);
        files::write(&db, ws, "Docs/Plan.md", "# Plan", "create", false).unwrap();
        files::write(&db, ws, "Docs/Plan.md", "# Plan v2", "replace", false).unwrap();
        let items: Vec<Item> = list(&db, &h.0).unwrap().into_iter().filter(|i| i.item["ws"] == ws).collect();
        assert_eq!(names(&items), [format!("file:{ws}:Docs/Plan.md")], "only what Mimir wrote, as the disk names it");
        assert!(items[0].chosen && items[0].bot_id == Some(dev) && items[0].versions == 1);
        // Its history is in Mimir's data, not in the person's folder.
        assert!(!folder.join(".history").exists() && h.0.join("files").join(format!("bot-{dev}-history-{}", files::folder_tag(&folder.display().to_string()))).is_dir());
        // A file of theirs is never the Library's, even asked for by name.
        assert!(find(&db, &h.0, &Ref::File { ws, path: "src/f1.rs".into() }).unwrap().is_none());
        assert!(delete(&db, &h.0, &Ref::File { ws, path: "src/f1.rs".into() }).is_err());
        assert!(folder.join("src/f1.rs").exists());
    }

    #[test]
    fn another_folder_never_gets_the_old_ones_versions() {
        let (h, db) = Home::new("moved");
        let dev = bot(&db, "Dev");
        let ws = files::bot_ws(dev);
        let to = |name: &str| {
            let dir = if name.is_empty() { String::new() } else { h.0.join(name).display().to_string() };
            if !name.is_empty() {
                std::fs::create_dir_all(&dir).unwrap();
            }
            db.bot_save(&crate::db::Bot { workdir: dir, ..db.bot(dev).unwrap() }).unwrap();
        };
        let mine = || names(&list(&db, &h.0).unwrap()).into_iter().filter(|k| k.contains("notes.md")).count();
        to("a");
        files::write(&db, ws, "notes.md", "A secret v1", "create", false).unwrap();
        files::write(&db, ws, "notes.md", "A v2", "replace", false).unwrap();
        // A file of the person's own in the next folder, with the same name: not Mimir's.
        std::fs::create_dir_all(h.0.join("b")).unwrap();
        std::fs::write(h.0.join("b/notes.md"), "theirs").unwrap();
        to("b");
        assert_eq!(mine(), 0, "Mimir didn't write that one");
        assert!(files::versions(&db, ws, "notes.md").unwrap().is_empty());
        files::write(&db, ws, "notes.md", "B v1", "replace", false).unwrap();
        assert_eq!(files::versions(&db, ws, "notes.md").unwrap().len(), 1, "only its own");
        files::delete(&db, ws, "notes.md").unwrap();
        // Back in the first folder (by way of none): its versions and marks are there again.
        to("");
        to("a");
        let v = files::versions(&db, ws, "notes.md").unwrap();
        assert_eq!(files::version_text(&db, ws, "notes.md", &v[0].id).unwrap(), ("A secret v1".into(), false));
        assert_eq!((v.len(), mine()), (1, 1));
        assert!(!files::read(&db, ws, "notes.md").unwrap().1, "still Mimir's own clean words");
        // An older Mimir's one history per bot is the folder's it has now.
        let (dir, tag) = (h.0.join("files"), files::folder_tag(&h.0.join("a").display().to_string()));
        std::fs::rename(dir.join(format!("bot-{dev}-history-{tag}")), dir.join(format!("bot-{dev}-history"))).unwrap();
        assert!(files::versions(&db, ws, "notes.md").unwrap().is_empty());
        files::adopt_history(&db);
        assert_eq!(files::versions(&db, ws, "notes.md").unwrap(), v);
    }

    #[test]
    fn a_long_path_can_be_rewritten_and_brought_back() {
        let (_h, db) = Home::new("long");
        let path = format!("research/{}.md", "a".repeat(188));
        assert_eq!(path.len(), 200, "the longest a path may be");
        files::write(&db, 0, &path, "one", "create", false).unwrap();
        files::write(&db, 0, &path, "two", "replace", false).unwrap();
        let v = files::versions(&db, 0, &path).unwrap();
        files::restore(&db, 0, &path, &v[0].id).unwrap();
        assert_eq!(files::read(&db, 0, &path).unwrap().0, "one");
        assert!(files::write(&db, 0, &format!("{path}x"), "one", "create", false).is_err());
    }

    #[test]
    fn a_sent_file_is_its_first_replys() {
        let (h, db) = Home::new("sent");
        let (scout, other) = (bot(&db, "Scout"), bot(&db, "Other"));
        db.pair(5, "My Telegram").unwrap();
        files::send(&db, 5, 900, "plan.pdf", b"%PDF").unwrap();
        let name = list(&db, &h.0).unwrap()[0].item["name"].as_str().unwrap().to_string();
        // Said in a topic of that chat (logged under the topic's own number), and named again later by another bot.
        let clean = reply(&db, scout, 77, &format!("Here it is.\n[[file:{name}]]"), false);
        reply(&db, other, 5, &format!("As before: [[file:{name}]]"), true);
        assert!(clean > 0);
        let i = list(&db, &h.0).unwrap().remove(0);
        assert_eq!((i.bot_id, i.outside, i.chat_id), (Some(scout), false, Some(5)));
    }

    #[test]
    fn whose_file_it_is_is_only_said_when_known() {
        let (h, db) = Home::new("whose");
        let (scout, ada, dev) = (bot(&db, "Scout"), bot(&db, "Ada"), bot(&db, "Dev"));
        let log = |b: i64, path: &str, trigger: &str| {
            let run = db.run_start(b, 0, trigger, None, "test").unwrap();
            db.tool_call_log(Some(run), 0, "file_write", &format!("Create {path}: text"), "allow", true, "ok").unwrap();
        };
        for f in ["one.md", "two.md", "dropped.md", "task.md", "far.md"] {
            files::write(&db, 0, f, "x", "create", false).unwrap();
        }
        log(scout, "one.md", "message");
        log(scout, "two.md", "message");
        log(ada, "two.md", "routine");
        log(ada, "task.md", "delegated");
        // Dev has a folder of its own: its writes land there, though they're logged under the chat.
        db.c().execute("UPDATE bots SET workdir='/somewhere' WHERE id=?1", [dev]).unwrap();
        log(dev, "far.md", "message");
        // Dropped in by hand (no mark), though a bot once wrote a file of that name.
        std::fs::write(files::root(&db, 0).join("dropped.md"), "by hand").unwrap();
        db.file_forget(0, "dropped.md").unwrap();
        log(scout, "dropped.md", "message");
        let items = list(&db, &h.0).unwrap();
        let who = |p: &str| items.iter().find(|i| i.name == p).map(|i| (i.bot_id, i.chat_id)).unwrap();
        assert_eq!(who("one.md"), (Some(scout), Some(0)));
        assert_eq!(who("two.md"), (None, Some(0)), "two bots wrote it: the chat is named");
        assert_eq!(who("dropped.md"), (None, Some(0)));
        assert_eq!(who("task.md"), (None, Some(0)), "a handed-over task writes elsewhere");
        assert_eq!(who("far.md"), (None, Some(0)));
    }

    #[test]
    fn versions_are_their_own_files_and_come_back_with_their_marks() {
        let (h, db) = Home::new("versions");
        // Two files an older Mimir would have kept under one name, and versions several to a second.
        files::write(&db, 0, "a/b.md", "b1", "create", false).unwrap();
        files::write(&db, 0, "a__b.md", "flat1", "create", false).unwrap();
        for t in ["b2", "b3", "b4"] {
            files::write(&db, 0, "a/b.md", t, "replace", false).unwrap();
        }
        files::write(&db, 0, "a__b.md", "flat2", "replace", true).unwrap();
        // A file whose name looks like a version of another.
        files::write(&db, 0, "x", "x1", "create", false).unwrap();
        files::write(&db, 0, "x@1-c", "y1", "create", false).unwrap();
        files::write(&db, 0, "x@1-c", "y2", "replace", false).unwrap();
        let r = Ref::File { ws: 0, path: "a/b.md".into() };
        let v = versions(&db, &h.0, &r).unwrap();
        let texts: Vec<String> = v.iter().map(|x| version(&db, &h.0, &r, &x.id).unwrap()["text"].as_str().unwrap().to_string()).collect();
        assert_eq!(texts, ["b3", "b2", "b1"], "newest first, each its own");
        assert!(v.iter().all(|x| !x.outside));
        let flat = Ref::File { ws: 0, path: "a__b.md".into() };
        assert_eq!(versions(&db, &h.0, &flat).unwrap().len(), 1);
        assert!(versions(&db, &h.0, &Ref::File { ws: 0, path: "x".into() }).unwrap().is_empty(), "x@1-c's versions aren't x's");
        // An id names a version among its own file's only: through another file it's that file's version or nothing.
        let other = versions(&db, &h.0, &flat).unwrap()[0].id.clone();
        assert!(version(&db, &h.0, &r, &other).map_or(true, |v| v["text"].as_str().unwrap().starts_with('b')));
        assert!(version(&db, &h.0, &r, "../../mimir.db").is_err() && version(&db, &h.0, &r, "1-c/../../x").is_err());
        // An older Mimir's version: shown for its own file only when no other file has its flattened name.
        let hist = files::root(&db, 0).join(".history");
        std::fs::write(hist.join("solo.md.1700000000"), "old solo").unwrap();
        std::fs::write(hist.join("a__b.md.1700000000"), "whose?").unwrap();
        files::write(&db, 0, "solo.md", "now", "create", false).unwrap();
        let solo = Ref::File { ws: 0, path: "solo.md".into() };
        let sv = versions(&db, &h.0, &solo).unwrap();
        assert_eq!((sv.len(), sv[0].id.as_str(), sv[0].outside), (1, "L1700000000", true), "its mark wasn't kept: outside content");
        assert!(!versions(&db, &h.0, &r).unwrap().iter().any(|x| x.id.starts_with('L')) && !versions(&db, &h.0, &flat).unwrap().iter().any(|x| x.id.starts_with('L')));

        // Bring b2 back: b4 is kept as the newest version, and bringing that back undoes it.
        let b2 = v[1].id.clone();
        let undo = restore(&db, &h.0, &r, &b2).unwrap();
        assert_eq!(files::read(&db, 0, "a/b.md").unwrap(), ("b2".to_string(), false));
        assert_eq!(version(&db, &h.0, &r, &undo).unwrap()["text"], "b4");
        restore(&db, &h.0, &r, &undo).unwrap();
        assert_eq!(files::read(&db, 0, "a/b.md").unwrap().0, "b4");
        // An outside version comes back as outside content; the clean text it replaced stays clean as a version.
        let flat_v = versions(&db, &h.0, &flat).unwrap();
        let clean_undo = restore(&db, &h.0, &flat, &flat_v[0].id).unwrap();
        assert_eq!(files::read(&db, 0, "a__b.md").unwrap(), ("flat1".to_string(), false));
        let back = restore(&db, &h.0, &flat, &clean_undo).unwrap();
        assert_eq!(files::read(&db, 0, "a__b.md").unwrap(), ("flat2".to_string(), true), "outside content stays marked");
        assert!(!versions(&db, &h.0, &flat).unwrap().iter().find(|x| x.id == back).unwrap().outside);
        // A version of unknown cleanliness comes back as outside content.
        restore(&db, &h.0, &solo, "L1700000000").unwrap();
        assert_eq!(files::read(&db, 0, "solo.md").unwrap(), ("old solo".to_string(), true));
        // Deleting a file takes its versions with it.
        delete(&db, &h.0, &r).unwrap();
        files::write(&db, 0, "a/b.md", "new", "create", false).unwrap();
        assert!(versions(&db, &h.0, &r).unwrap().is_empty());
    }

    #[test]
    fn a_file_keeps_its_last_twenty_versions() {
        let (h, db) = Home::new("limit");
        files::write(&db, 0, "log.md", "0", "create", false).unwrap();
        for i in 1..=25 {
            files::write(&db, 0, "log.md", &i.to_string(), "replace", false).unwrap();
        }
        let r = Ref::File { ws: 0, path: "log.md".into() };
        let v = versions(&db, &h.0, &r).unwrap();
        assert_eq!(v.len(), files::KEEP_VERSIONS);
        assert_eq!(version(&db, &h.0, &r, &v[0].id).unwrap()["text"], "24", "the newest are kept");
        assert_eq!(version(&db, &h.0, &r, &v[19].id).unwrap()["text"], "5");
    }

    #[test]
    fn cards_keep_their_versions_and_your_ticks() {
        let (h, db) = Home::new("cards");
        let scout = bot(&db, "Scout");
        let k = db.card_write(scout, 0, "Groceries", "- [ ] milk\n- [ ] eggs", false, false).unwrap();
        let r = Ref::Card { chat: 0, id: k.id };
        db.card_tick(0, k.id, 0, "- [ ] milk").unwrap();
        assert!(versions(&db, &h.0, &r).unwrap().is_empty(), "a tick isn't a version");
        db.card_write(scout, 0, "Groceries", "- [ ] milk\n- [ ] eggs", false, false).unwrap();
        assert!(versions(&db, &h.0, &r).unwrap().is_empty(), "nor a rewrite that changes nothing");
        db.card_write(scout, 0, "Groceries", "- [ ] milk\n- [ ] bread", true, false).unwrap();
        let v = versions(&db, &h.0, &r).unwrap();
        assert_eq!(v.len(), 1);
        assert_eq!(version(&db, &h.0, &r, &v[0].id).unwrap()["text"], "- [x] milk\n- [ ] eggs");
        // "Changed since" still compares with the bot's last version.
        let now = db.cards(0).unwrap().pop().unwrap();
        assert_eq!(now.changes, ["New: bread", "Gone: eggs"]);
        // Brought back: clean again (the version was), milk still ticked, and the outside text kept as a version.
        let undo = restore(&db, &h.0, &r, &v[0].id).unwrap();
        let back = db.cards(0).unwrap().pop().unwrap();
        assert_eq!((back.body.as_str(), back.tainted, back.by_you), ("- [x] milk\n- [ ] eggs", false, true));
        assert_eq!(back.changes, ["New: eggs", "Gone: bread"]);
        let undone = versions(&db, &h.0, &r).unwrap();
        assert!(undone[0].outside && undone[0].id == undo);
        restore(&db, &h.0, &r, &undo).unwrap();
        let again = db.cards(0).unwrap().pop().unwrap();
        assert_eq!((again.body.as_str(), again.tainted), ("- [x] milk\n- [ ] bread", true), "outside content stays marked");
        // The last 20 only; removing the card removes them.
        for i in 0..30 {
            db.card_write(scout, 0, "Groceries", &format!("- [ ] item {i}"), false, false).unwrap();
        }
        assert_eq!(versions(&db, &h.0, &r).unwrap().len(), crate::db::CARD_VERSIONS as usize);
        delete(&db, &h.0, &r).unwrap();
        assert_eq!(db.c().query_row("SELECT count(*) FROM card_versions", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
    }

    #[test]
    fn a_kept_reply_is_a_file_with_the_runs_mark() {
        let (h, db) = Home::new("keep");
        let scout = bot(&db, "Scout");
        let m = reply(&db, scout, 0, "# Trip to Lisbon: the plan!\n\n- fly *Friday*\n[[file:sent-0-ab-x.pdf]]", false);
        let k = keep(&db, 0, m).unwrap();
        assert_eq!((k["path"].as_str(), k["existed"].as_bool()), (Some("Kept/Trip to Lisbon the plan.md"), Some(false)));
        assert_eq!(files::read(&db, 0, "Kept/Trip to Lisbon the plan.md").unwrap(), ("# Trip to Lisbon: the plan!\n\n- fly *Friday*\n".to_string(), false));
        // Again: the same file, opened.
        let again = keep(&db, 0, m).unwrap();
        assert_eq!((again["path"].clone(), again["existed"].as_bool()), (k["path"].clone(), Some(true)));
        // Another reply with the same first line gets a name of its own.
        let m2 = reply(&db, scout, 0, "# Trip to Lisbon: the plan!\nv2", true);
        let k2 = keep(&db, 0, m2).unwrap();
        assert_eq!(k2["path"], "Kept/Trip to Lisbon the plan 2.md");
        assert!(files::read(&db, 0, "Kept/Trip to Lisbon the plan 2.md").unwrap().1, "from a run that read outside content");
        // Shown as kept, from Scout.
        let item = find(&db, &h.0, &Ref::File { ws: 0, path: "Kept/Trip to Lisbon the plan 2.md".into() }).unwrap().unwrap();
        assert_eq!((item.section, item.bot_id, item.outside), ("kept", Some(scout), true));
        // Deleted, then kept again: a fresh file.
        delete(&db, &h.0, &Ref::File { ws: 0, path: "Kept/Trip to Lisbon the plan.md".into() }).unwrap();
        assert_eq!(keep(&db, 0, m).unwrap()["existed"], false);
        // A reply with no run known counts as outside content; a secret it showed masked stays masked.
        db.log(scout, 0, "assistant", "CON", None).unwrap();
        let con = db.c().last_insert_rowid();
        let k3 = keep(&db, 0, con).unwrap();
        assert_eq!(k3["path"], "Kept/CON reply.md");
        assert!(files::read(&db, 0, "Kept/CON reply.md").unwrap().1);
        let m4 = reply(&db, scout, 0, "Your key is ghp_1234567890abcdefghijABCDEFGHIJ ok", false); // gitleaks:allow (a made-up key)
        let k4 = keep(&db, 0, m4).unwrap();
        assert!(!files::read(&db, 0, k4["path"].as_str().unwrap()).unwrap().0.contains("ghp_1234567890"));
        // Not from incognito, a guest's chat or a chat API token's; not your own message; not another chat's.
        db.pair(6, "Guest").unwrap();
        db.chat_set_guest(6, true).unwrap();
        let g = reply(&db, scout, 6, "theirs", false);
        assert!(keep(&db, 6, g).is_err());
        assert!(keep(&db, crate::INCOGNITO_CHAT, m).is_err());
        assert!(keep(&db, 6, m).is_err() && keep(&db, 0, g).is_err());
        db.log(scout, 0, "user", "my words", None).unwrap();
        let mine = db.c().last_insert_rowid();
        assert!(keep(&db, 0, mine).is_err());
        assert!(files::list(&db, 6, "").unwrap().is_empty());
    }

    #[test]
    fn a_kept_name_is_readable_and_safe() {
        // Four bytes with a letter of two or three among them: not sliced through.
        for t in ["Olá!", "Até", "1万", "Olá", "abcé", "éa1", "Com1", "com¹"] {
            assert!(!kept_name(t).is_empty(), "{t}");
        }
        assert_eq!((kept_name("Olá!").as_str(), kept_name("Com1").as_str()), ("Olá", "Com1 reply"));
        assert_eq!(kept_name("Sure! Here's what I found.\n## Flights to Rome\n"), "Flights to Rome");
        assert_eq!(kept_name("../../etc/passwd"), "etc passwd");
        assert_eq!(kept_name(".hidden"), "hidden");
        assert_eq!(kept_name("```\n"), "Reply");
        assert_eq!(kept_name("nul"), "nul reply");
        assert!(kept_name(&"word ".repeat(40)).chars().count() <= 60);
        assert_eq!(kept_name(&"x".repeat(100)).chars().count(), 60);
    }
}
