use super::*;

/// A card pinned in a chat: Markdown text, checklists, tables and links (never HTML), replaced whole by its bot.
#[derive(Debug, Clone, Serialize)]
pub struct Card {
    pub id: i64,
    pub bot_id: i64,
    pub chat_id: i64,
    /// The routine whose results it shows (delivery "card"), if any.
    pub routine_id: Option<i64>,
    pub title: String,
    pub body: String,
    /// The last change was yours (a ticked item), not the bot's.
    pub by_you: bool,
    /// Last written by a run that had read outside content: reading it counts as reading that.
    pub tainted: bool,
    pub updated_at: i64,
    /// When the bot's version before this one was written (0 = there wasn't one): what `changes` compares against.
    pub prev_at: i64,
    /// What the bot's last rewrite changed: a row's value, a row or item added or gone. At most 8; empty if nothing.
    pub changes: Vec<String>,
}

/// A chat holds at most this many cards a bot made.
pub const CARDS_PER_CHAT: i64 = 20;

/// Earlier versions kept per card (the newest).
pub const CARD_VERSIONS: i64 = 20;

/// One of a card's earlier versions: the text before a bot's rewrite (or a restore) changed it.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct CardVersion {
    pub id: i64,
    pub body: String,
    pub tainted: bool,
    /// When this version was written.
    pub at: i64,
}

/// Version 24: earlier versions of cards (the Library), the bot's last one carried over (whether it was clean isn't
/// known, so it counts as outside content), gone with their card; and the replies you kept as files. A message changed
/// after it was saved (a note added to a reply) is searched as it is now: the index follows, and is built anew once.
pub(super) fn migrate_library(c: &Connection) -> Result<()> {
    c.execute_batch(
        "CREATE TABLE IF NOT EXISTS card_versions(id INTEGER PRIMARY KEY, card_id INTEGER NOT NULL, body TEXT NOT NULL,
           tainted INTEGER NOT NULL, at INTEGER NOT NULL);
         CREATE INDEX IF NOT EXISTS card_versions_card ON card_versions(card_id, id);
         CREATE TRIGGER IF NOT EXISTS card_versions_gone AFTER DELETE ON cards BEGIN DELETE FROM card_versions WHERE card_id = old.id; END;
         INSERT INTO card_versions(card_id, body, tainted, at) SELECT id, prev, 1, prev_at FROM cards
           WHERE prev != '' AND NOT EXISTS (SELECT 1 FROM card_versions v WHERE v.card_id = cards.id);
         CREATE TABLE IF NOT EXISTS kept(message_id INTEGER PRIMARY KEY, ts INTEGER NOT NULL, chat_id INTEGER NOT NULL,
           bot_id INTEGER NOT NULL, ws INTEGER NOT NULL, path TEXT NOT NULL, at INTEGER NOT NULL);
         CREATE TRIGGER IF NOT EXISTS messages_au AFTER UPDATE OF content ON messages BEGIN
           INSERT INTO messages_fts(messages_fts, rowid, content) VALUES ('delete', old.id, old.content);
           INSERT INTO messages_fts(rowid, content) VALUES (new.id, new.content);
         END;
         INSERT INTO messages_fts(messages_fts) VALUES('rebuild');",
    )?;
    Ok(())
}

/// A card's title and body, trimmed, or why not: never HTML (the app shows text, checklists, tables and links).
pub(crate) fn card_check<'a>(title: &'a str, body: &'a str) -> Result<(&'a str, &'a str)> {
    let (title, body) = (title.trim(), body.trim());
    if title.is_empty() || title.chars().count() > 80 {
        bail!("a card needs a title of up to 80 characters");
    }
    if body.chars().count() > 6000 {
        bail!("a card holds up to 6,000 characters; keep it to what matters now");
    }
    // ponytail: a tag-shaped `<x` or `</` is refused outright; Markdown never needs one
    if body.as_bytes().windows(2).any(|w| w[0] == b'<' && (w[1].is_ascii_alphabetic() || w[1] == b'/' || w[1] == b'!')) {
        bail!("cards hold text, checklists (- [ ] item), tables and links, not HTML");
    }
    Ok((title, body))
}

/// "- [ ] milk" ⇄ "- [x] milk" (any bullet, any indent); None for a line that isn't a checklist item.
pub(super) fn toggle_box(line: &str) -> Option<String> {
    let rest = line.trim_start();
    let indent = &line[..line.len() - rest.len()];
    let (bullet, rest) = rest.split_once(' ')?;
    if !["-", "*", "•"].contains(&bullet) {
        return None;
    }
    let (mark, item) = (rest.get(..3)?, &rest[3..]);
    let flip = match mark {
        "[ ]" => "[x]",
        "[x]" | "[X]" => "[ ]",
        _ => return None,
    };
    Some(format!("{indent}{bullet} {flip}{item}"))
}

/// A checklist item's words, for matching it across rewrites (tick, case and spacing aside).
fn item_key(line: &str) -> Option<String> {
    toggle_box(line)?;
    let rest = line.trim_start().split_once(' ')?.1;
    Some(rest.get(3..)?.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase())
}

fn ticked(line: &str) -> bool {
    item_key(line).is_some() && line.trim_start().split_once(' ').is_some_and(|(_, r)| r.starts_with("[x]") || r.starts_with("[X]"))
}

/// The bot's new body, with the items you ticked ticked again (it may have written them out fresh, unticked).
/// Returns the body and the ticks still on it (an item the bot took out is forgotten).
pub(crate) fn keep_ticks(body: &str, ticks: &[String]) -> (String, Vec<String>) {
    let mut kept = vec![];
    let lines: Vec<String> = body
        .lines()
        .map(|l| match item_key(l) {
            Some(k) if ticks.contains(&k) => {
                kept.push(k);
                if ticked(l) { l.to_string() } else { toggle_box(l).unwrap_or_else(|| l.to_string()) }
            }
            _ => l.to_string(),
        })
        .collect();
    (lines.join("\n"), kept)
}

fn cells(line: &str) -> Option<Vec<String>> {
    let t = line.trim();
    (t.starts_with('|') && t.len() > 1).then(|| t.trim_matches('|').split('|').map(|c| c.trim().replace("**", "")).collect())
}

/// One row of a tracker: (key, label, values by column).
type Row = (String, String, Vec<(String, String)>);

/// What a tracker holds, keyed so a row is the same row from one version to the next: table rows by their first
/// cell, "- label: value" lines by their label, checklist items by their words.
fn rows(body: &str) -> Vec<Row> {
    let (mut out, mut header): (Vec<Row>, Option<Vec<String>>) = (vec![], None);
    let lines: Vec<&str> = body.lines().collect();
    for (i, l) in lines.iter().enumerate() {
        if let Some(c) = cells(l) {
            if c.iter().all(|x| !x.is_empty() && x.chars().all(|ch| matches!(ch, '-' | ':' | ' '))) {
                continue; // the |---| line
            }
            if header.is_none() && lines.get(i + 1).and_then(|n| cells(n)).is_some_and(|n| n.iter().all(|x| x.chars().all(|ch| matches!(ch, '-' | ':' | ' ')))) {
                header = Some(c);
                continue;
            }
            let Some(first) = c.first().filter(|f| !f.is_empty()) else { continue };
            let h = header.clone().unwrap_or_default();
            let vals = c.iter().enumerate().skip(1).map(|(j, v)| (h.get(j).cloned().unwrap_or_default(), v.clone())).collect();
            out.push((format!("t:{}", first.to_lowercase()), first.clone(), vals));
            continue;
        }
        header = None;
        if let Some(k) = item_key(l) {
            let words = l.trim_start().split_once(' ').map_or("", |x| x.1).get(3..).unwrap_or("").trim().to_string();
            out.push((format!("i:{k}"), words, vec![]));
        } else if let Some(rest) = ["- ", "* ", "• "].iter().find_map(|p| l.trim_start().strip_prefix(p))
            && let Some((label, value)) = rest.split_once(": ")
            && label.chars().count() <= 40
        {
            let label = label.replace("**", "").trim().to_string();
            out.push((format!("l:{}", label.to_lowercase()), label, vec![(String::new(), value.trim().to_string())]));
        }
    }
    out
}

/// What changed from the bot's last version to this one, in a few short lines.
pub fn card_changes(prev: &str, body: &str) -> Vec<String> {
    if prev.is_empty() {
        return vec![];
    }
    let (old, new) = (rows(prev), rows(body));
    let mut out = vec![];
    for (key, label, vals) in &new {
        match old.iter().find(|(k, ..)| k == key) {
            None => out.push(format!("New: {label}")),
            Some((_, _, was)) => {
                for (col, v) in vals {
                    if let Some((_, w)) = was.iter().find(|(c, _)| c == col).filter(|(_, w)| w != v) {
                        out.push(if col.is_empty() { format!("{label}: {w} → {v}") } else { format!("{label}, {col}: {w} → {v}") });
                    }
                }
            }
        }
    }
    for (key, label, _) in &old {
        if !new.iter().any(|(k, ..)| k == key) {
            out.push(format!("Gone: {label}"));
        }
    }
    let n = out.len();
    out.truncate(8);
    if n > 8 {
        out.push(format!("and {} more", n - 8));
    }
    out
}

/// Keep a card's text as its newest earlier version, and only the last CARD_VERSIONS.
pub(crate) fn keep_card_version(c: &Connection, id: i64, body: &str, tainted: bool, at: i64) -> Result<i64> {
    c.execute("INSERT INTO card_versions(card_id, body, tainted, at) VALUES (?1,?2,?3,?4)", params![id, body, tainted, at])?;
    let v = c.last_insert_rowid();
    c.execute(
        "DELETE FROM card_versions WHERE card_id=?1 AND id NOT IN (SELECT id FROM card_versions WHERE card_id=?1 ORDER BY id DESC LIMIT ?2)",
        params![id, CARD_VERSIONS],
    )?;
    Ok(v)
}

impl Db {
    fn cards_where(&self, sql: &str, p: impl rusqlite::Params) -> Result<Vec<Card>> {
        let c = self.c();
        let mut st = c.prepare(&format!("SELECT id, bot_id, chat_id, routine_id, title, body, by_you, tainted, updated_at, prev, prev_at FROM cards WHERE {sql} ORDER BY id"))?;
        let v = st
            .query_map(p, |r| {
                let (body, prev): (String, String) = (r.get(5)?, r.get(9)?);
                Ok(Card {
                    id: r.get(0)?,
                    bot_id: r.get(1)?,
                    chat_id: r.get(2)?,
                    routine_id: r.get(3)?,
                    title: r.get(4)?,
                    changes: card_changes(&prev, &body),
                    body,
                    by_you: r.get(6)?,
                    tainted: r.get(7)?,
                    updated_at: r.get(8)?,
                    prev_at: r.get(10)?,
                })
            })?
            .collect::<Result<_, _>>()?;
        Ok(v)
    }

    /// A chat's cards, oldest first.
    pub fn cards(&self, chat: i64) -> Result<Vec<Card>> {
        self.cards_where("chat_id=?1", [chat])
    }

    /// A bot writes a card whole: the one with this title in this chat, or a new one. The items you ticked stay ticked
    /// unless `reset` (you asked to clear them).
    pub fn card_write(&self, bot: i64, chat: i64, title: &str, body: &str, tainted: bool, reset: bool) -> Result<Card> {
        let (title, body) = card_check(title, body)?;
        let had = self.cards_where("chat_id=?1 AND bot_id=?2 AND lower(title)=lower(?3)", params![chat, bot, title])?.into_iter().next();
        let id = match had {
            Some(k) => k.id,
            None => {
                let n: i64 = self.c().query_row("SELECT COUNT(*) FROM cards WHERE chat_id=?1", [chat], |r| r.get(0))?;
                if n >= CARDS_PER_CHAT {
                    bail!("this chat already has {CARDS_PER_CHAT} cards; update or ask the person to remove one");
                }
                self.c().execute("INSERT INTO cards(bot_id, chat_id, title, body, updated_at) VALUES (?1,?2,?3,'',0)", params![bot, chat, title])?;
                self.c().last_insert_rowid()
            }
        };
        if reset {
            self.c().execute("UPDATE cards SET ticks='[]' WHERE id=?1", [id])?;
        }
        self.card_rewrite(id, title, body, tainted)
    }

    /// The bot's new version: your ticks kept, the one before kept aside (for what changed).
    fn card_rewrite(&self, id: i64, title: &str, body: &str, tainted: bool) -> Result<Card> {
        let c = self.c();
        let (old, at, ticks): (String, i64, String) = c.query_row("SELECT body, updated_at, ticks FROM cards WHERE id=?1", [id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        let (body, kept) = keep_ticks(body, &serde_json::from_str::<Vec<String>>(&ticks).unwrap_or_default());
        // A rewrite that only re-ticks (or changes nothing) keeps the comparison it had.
        let strip = |b: &str| b.lines().map(|l| if ticked(l) { toggle_box(l).unwrap_or_default() } else { l.to_string() }).collect::<Vec<_>>().join("\n");
        let moved = !old.is_empty() && strip(&old) != strip(&body);
        if moved {
            let was: bool = c.query_row("SELECT tainted FROM cards WHERE id=?1", [id], |r| r.get(0))?;
            keep_card_version(&c, id, &old, was, at)?;
        }
        c.execute(
            "UPDATE cards SET title=?2, body=?3, by_you=0, tainted=?4, updated_at=?5, ticks=?6,
               prev = CASE WHEN ?7 THEN body ELSE prev END, prev_at = CASE WHEN ?7 THEN ?8 ELSE prev_at END WHERE id=?1",
            params![id, title, body, tainted, now(), serde_json::to_string(&kept)?, moved, at],
        )?;
        drop(c);
        self.cards_where("id=?1", [id])?.pop().context("card gone")
    }

    /// The card a routine delivers to.
    pub fn routine_card(&self, routine: i64) -> Result<Option<Card>> {
        Ok(self.cards_where("routine_id=?1", [routine])?.pop())
    }

    /// A routine's result replaces its card. A first line "# Title" names it; otherwise it keeps its name, or a new
    /// one is named after the routine's prompt.
    pub fn card_from_routine(&self, r: &Routine, reply: &str, tainted: bool) -> Result<Card> {
        let (title, body) = match reply.trim_start().split_once('\n') {
            Some((first, rest)) if first.starts_with("# ") => (first[2..].trim().to_string(), rest),
            _ => (String::new(), reply),
        };
        let had = self.routine_card(r.id)?;
        let title = if !title.is_empty() { title } else if let Some(k) = &had { k.title.clone() } else { crate::tools::truncate(r.prompt.lines().next().unwrap_or("Routine"), 60) };
        // A run's result isn't lost to a stray "<": it shows as a look-alike instead of being refused.
        let body = body.replace('<', "‹");
        let (title, body) = card_check(&title, &body)?;
        match had {
            Some(k) => self.card_rewrite(k.id, title, body, tainted),
            None => {
                self.c().execute(
                    "INSERT INTO cards(bot_id, chat_id, routine_id, title, body, tainted, updated_at) VALUES (?1,?2,?3,?4,?5,?6,?7)",
                    params![r.bot_id, r.chat_id, r.id, title, body, tainted, now()],
                )?;
                let id = self.c().last_insert_rowid();
                self.cards_where("id=?1", [id])?.pop().context("card gone")
            }
        }
    }

    /// You tick (or untick) a checklist item: line `line` (0-based) of the body, which must still read `was`, so a
    /// tick never lands on a different item after the bot rewrote the card. Your edit, not the bot's.
    pub fn card_tick(&self, chat: i64, id: i64, line: usize, was: &str) -> Result<Card> {
        let k = self.cards_where("id=?1 AND chat_id=?2", [id, chat])?.pop().context("no such card")?;
        let mut lines: Vec<String> = k.body.lines().map(String::from).collect();
        let l = lines.get_mut(line).filter(|l| l.as_str() == was).context("the card changed; look again")?;
        *l = toggle_box(l).context("that line isn't a checklist item")?;
        // Remembered by its words, so the bot writing the list out again doesn't untick it.
        let (key, on) = (item_key(l).unwrap_or_default(), ticked(l));
        let mut ticks: Vec<String> = serde_json::from_str(&self.c().query_row("SELECT ticks FROM cards WHERE id=?1", [id], |r| r.get::<_, String>(0))?).unwrap_or_default();
        ticks.retain(|t| *t != key);
        if on {
            ticks.push(key);
        }
        self.c().execute("UPDATE cards SET body=?2, by_you=1, updated_at=?3, ticks=?4 WHERE id=?1", params![id, lines.join("\n"), now(), serde_json::to_string(&ticks)?])?;
        self.cards_where("id=?1", [id])?.pop().context("card gone")
    }

    /// A card's earlier versions, newest first.
    pub fn card_versions(&self, chat: i64, id: i64) -> Result<Vec<CardVersion>> {
        let c = self.c();
        let mut st = c.prepare(
            "SELECT v.id, v.body, v.tainted, v.at FROM card_versions v JOIN cards k ON k.id = v.card_id WHERE v.card_id=?1 AND k.chat_id=?2 ORDER BY v.id DESC",
        )?;
        let v = st.query_map([id, chat], |r| Ok(CardVersion { id: r.get(0)?, body: r.get(1)?, tainted: r.get(2)?, at: r.get(3)? }))?.collect::<Result<_, _>>()?;
        Ok(v)
    }

    /// How many earlier versions each card has.
    pub fn card_version_counts(&self) -> Result<std::collections::HashMap<i64, usize>> {
        let c = self.c();
        let mut st = c.prepare("SELECT card_id, count(*) FROM card_versions GROUP BY card_id")?;
        let v = st.query_map([], |r| Ok((r.get(0)?, r.get::<_, i64>(1)? as usize)))?.collect::<Result<_, _>>()?;
        Ok(v)
    }

    /// Bring an earlier version back as the newest: the text it replaces becomes a version (so this can be undone),
    /// the card takes the version's outside-content mark, and the items you ticked stay ticked. Your change, not the
    /// bot's. Returns the card and the id of the version it replaced.
    pub fn card_restore(&self, chat: i64, id: i64, version: i64) -> Result<(Card, i64)> {
        let v = self.card_versions(chat, id)?.into_iter().find(|v| v.id == version).context("that version is gone")?;
        let c = self.c();
        let (old, at, ticks, was): (String, i64, String, bool) =
            c.query_row("SELECT body, updated_at, ticks, tainted FROM cards WHERE id=?1", [id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?;
        let (body, kept) = keep_ticks(&v.body, &serde_json::from_str::<Vec<String>>(&ticks).unwrap_or_default());
        let replaced = keep_card_version(&c, id, &old, was, at)?;
        c.execute(
            "UPDATE cards SET body=?2, by_you=1, tainted=?3, updated_at=?4, ticks=?5, prev=?6, prev_at=?7 WHERE id=?1",
            params![id, body, v.tainted, now(), serde_json::to_string(&kept)?, old, at],
        )?;
        drop(c);
        Ok((self.cards_where("id=?1", [id])?.pop().context("card gone")?, replaced))
    }

    pub fn card_delete(&self, chat: i64, id: i64) -> Result<bool> {
        let gone = self.c().execute("DELETE FROM cards WHERE id=?1 AND chat_id=?2", [id, chat])? > 0;
        if gone {
            crate::comment::forget(self, |c| c.item == crate::comment::Item::Card { chat, id })?;
        }
        Ok(gone)
    }
}
