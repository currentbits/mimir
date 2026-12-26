//! Group chats in the app (#341): two to five of your bots in one conversation of their own. Each is a chat like any
//! other of yours (its own id, memory, routines and Activity), with the bots that belong to it here. Who answers, and
//! the round's hard limit, are in `crate::group`.

use super::*;

/// The most bots a group can have, and the fewest it needs to have a round.
pub const GROUP_MAX: usize = 5;
pub const GROUP_MIN: usize = 2;

/// How often a round under way says it still is (`Db::group_round_take`); three missed and its hold has lapsed.
pub const ROUND_BEAT: u64 = 20;

/// A bot in a group. One that left (taken out, or deleted) is kept with its name, so its old messages still say who wrote
/// them.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Member {
    pub bot_id: i64,
    pub name: String,
    pub gone: bool,
}

/// Version 25: who is in each group chat.
pub(super) fn migrate_groups(c: &Connection) -> Result<()> {
    c.execute_batch(
        "CREATE TABLE IF NOT EXISTS group_bots(chat_id INTEGER NOT NULL, bot_id INTEGER NOT NULL, pos INTEGER NOT NULL,
           name TEXT NOT NULL DEFAULT '', gone INTEGER NOT NULL DEFAULT 0, PRIMARY KEY(chat_id, bot_id));",
    )?;
    Ok(())
}

/// The name given to a group, tidied: "" for none (it's called after its bots when shown, `Db::group_title`).
fn tidy_name(name: &str) -> Result<String> {
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.chars().count() > 60 {
        bail!("a group's name can be up to 60 characters");
    }
    Ok(name)
}

impl Db {
    /// A new group chat with these bots (two to five of yours, in this order) and an optional name. Yours alone: only you
    /// and your bots are in it, so it's a private chat of yours (no guest, nothing to send to). Returns its id.
    pub fn group_create(&self, name: &str, bots: &[i64]) -> Result<i64> {
        let bots = self.group_check(bots)?;
        let title = tidy_name(name)?;
        let mut c = self.c();
        let tx = c.transaction()?;
        // Never a deleted group's id again: an allowance or a session that outlived it can't come back with it.
        let id: i64 = tx.query_row(
            "SELECT max(?1, coalesce((SELECT max(chat_id) + 1 FROM chats WHERE chat_id >= ?1 AND chat_id < ?2), ?1),
               coalesce((SELECT CAST(value AS INTEGER) + 1 FROM settings WHERE key='group_last_id'), ?1))",
            [crate::host::GROUP_CHATS, crate::host::API_CHATS],
            |r| r.get(0),
        )?;
        tx.execute("INSERT OR REPLACE INTO settings(key, value) VALUES ('group_last_id', ?1)", [id.to_string()])?;
        tx.execute("INSERT INTO chats(chat_id, title, channel, dm, guest) VALUES (?1, ?2, 'group', 1, 0)", params![id, title])?;
        for (pos, b) in bots.iter().enumerate() {
            tx.execute("INSERT INTO group_bots(chat_id, bot_id, pos) VALUES (?1, ?2, ?3)", params![id, b, pos as i64])?;
        }
        tx.commit()?;
        Ok(id)
    }

    /// Rename a group, and set who is in it (two to five bots, in this order). A bot taken out stays listed as gone, with
    /// its name, so what it said still shows who said it; put back, it's in again.
    pub fn group_update(&self, chat: i64, name: &str, bots: &[i64]) -> Result<()> {
        if !self.is_group(chat) {
            bail!("that isn't a group chat");
        }
        let bots = self.group_check(bots)?;
        let title = tidy_name(name)?;
        let names: Vec<(i64, String)> = self.bots()?.into_iter().map(|b| (b.id, b.name)).collect();
        let mut c = self.c();
        let tx = c.transaction()?;
        tx.execute("UPDATE chats SET title=?2 WHERE chat_id=?1", params![chat, title])?;
        let was: Vec<i64> = tx.prepare("SELECT bot_id FROM group_bots WHERE chat_id=?1 AND gone=0")?.query_map([chat], |r| r.get(0))?.collect::<Result<_, _>>()?;
        for b in was.iter().filter(|b| !bots.contains(b)) {
            let name = names.iter().find(|n| n.0 == *b).map(|n| n.1.clone()).unwrap_or_default();
            tx.execute("UPDATE group_bots SET gone=1, name=?3 WHERE chat_id=?1 AND bot_id=?2", params![chat, b, name])?;
        }
        for (pos, b) in bots.iter().enumerate() {
            tx.execute(
                "INSERT INTO group_bots(chat_id, bot_id, pos) VALUES (?1, ?2, ?3) ON CONFLICT(chat_id, bot_id) DO UPDATE SET pos=excluded.pos, gone=0",
                params![chat, b, pos as i64],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Two to five distinct bots that exist, in the order given.
    fn group_check(&self, bots: &[i64]) -> Result<Vec<i64>> {
        let mut seen = vec![];
        for b in bots {
            if !seen.contains(b) {
                self.bot(*b)?;
                seen.push(*b);
            }
        }
        if !(GROUP_MIN..=GROUP_MAX).contains(&seen.len()) {
            bail!("a group chat has two to five bots");
        }
        Ok(seen)
    }

    /// A group's name as shown: the one you gave it, else its bots' names now ("Scout, Nora and Ada"), so it never goes
    /// stale when one is renamed or taken out.
    pub fn group_title(&self, chat: i64) -> Result<String> {
        let name = self.c().query_row("SELECT title FROM chats WHERE chat_id=?1", [chat], |r| r.get::<_, Option<String>>(0)).optional()?.flatten().unwrap_or_default();
        if !name.is_empty() {
            return Ok(name);
        }
        let names: Vec<String> = self.group_present(chat)?.into_iter().map(|m| m.1).collect();
        Ok(match names.split_last() {
            Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
            _ => names.join(""),
        })
    }

    /// The name a group was given ("" for none: it's called after its bots).
    pub fn group_name(&self, chat: i64) -> Result<String> {
        Ok(self.c().query_row("SELECT coalesce(title, '') FROM chats WHERE chat_id=?1", [chat], |r| r.get(0)).optional()?.unwrap_or_default())
    }

    /// Start a round in a group, held in the database: false while another holds it (in this Mimir or another one on
    /// the same database, like the desktop app beside a server). A hold not kept fresh for three beats has lapsed (its
    /// Mimir stopped mid-round).
    pub fn group_round_take(&self, chat: i64) -> Result<bool> {
        let n = self.c().execute(
            "INSERT INTO settings(key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value
               WHERE CAST(settings.value AS INTEGER) < ?3",
            params![format!("group_round:{chat}"), now().to_string(), now() - 3 * ROUND_BEAT as i64],
        )?;
        Ok(n == 1)
    }

    pub fn group_round_beat(&self, chat: i64) -> Result<()> {
        self.c().execute("UPDATE settings SET value=?2 WHERE key=?1", params![format!("group_round:{chat}"), now().to_string()])?;
        Ok(())
    }

    /// Over: nor does who a failed or stopped reply asked to speak next (`group::next_key`) wait for a later one.
    pub fn group_round_end(&self, chat: i64) -> Result<()> {
        let c = self.c();
        c.execute("DELETE FROM settings WHERE key IN (SELECT 'group_next:' || id FROM runs WHERE chat_id=?1)", [chat])?;
        c.execute("DELETE FROM settings WHERE key=?1", [format!("group_round:{chat}")])?;
        Ok(())
    }

    /// Whether the bots are answering in a group now (a round holds it): a report back waits for them.
    pub fn group_round_on(&self, chat: i64) -> Result<bool> {
        Ok(self
            .c()
            .query_row("SELECT 1 FROM settings WHERE key=?1 AND CAST(value AS INTEGER) >= ?2", params![format!("group_round:{chat}"), now() - 3 * ROUND_BEAT as i64], |_| Ok(()))
            .optional()?
            .is_some())
    }

    /// A group chat of the app's (paired: one that was deleted is no longer one).
    pub fn is_group(&self, chat: i64) -> bool {
        crate::host::is_group_chat(chat) && self.is_paired(chat).unwrap_or(false)
    }

    /// Everyone who is or was in a group, in its order (those still in it first), with their current names.
    pub fn group_members(&self, chat: i64) -> Result<Vec<Member>> {
        let rows: Vec<(i64, String, bool)> = {
            let c = self.c();
            let mut st = c.prepare("SELECT bot_id, name, gone FROM group_bots WHERE chat_id=?1 ORDER BY gone, pos, bot_id")?;
            st.query_map([chat], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<Result<_, _>>()?
        };
        let bots = self.bots()?;
        Ok(rows
            .into_iter()
            .map(|(bot_id, name, gone)| {
                let now = bots.iter().find(|b| b.id == bot_id);
                Member { bot_id, name: now.filter(|_| !gone).map_or(name, |b| b.name.clone()), gone: gone || now.is_none() }
            })
            .collect())
    }

    /// The bots in a group now, in its order: (id, name).
    pub fn group_present(&self, chat: i64) -> Result<Vec<(i64, String)>> {
        Ok(self.group_members(chat)?.into_iter().filter(|m| !m.gone).map(|m| (m.bot_id, m.name)).collect())
    }

    /// All group chats and who is in them, for the app.
    pub fn groups(&self) -> Result<Vec<(i64, Vec<Member>)>> {
        let ids: Vec<i64> = {
            let c = self.c();
            let mut st = c.prepare("SELECT chat_id FROM chats WHERE channel='group' ORDER BY chat_id")?;
            st.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?
        };
        ids.into_iter().map(|id| Ok((id, self.group_members(id)?))).collect()
    }

    /// The bot that spoke last in a group and is still in it.
    pub fn group_last_speaker(&self, chat: i64) -> Result<Option<i64>> {
        let present: Vec<i64> = self.group_present(chat)?.into_iter().map(|m| m.0).collect();
        let c = self.c();
        let mut st = c.prepare("SELECT bot_id FROM messages WHERE chat_id=?1 AND role='assistant' ORDER BY id DESC LIMIT 50")?;
        let last: Vec<i64> = st.query_map([chat], |r| r.get(0))?.collect::<Result<_, _>>()?;
        Ok(last.into_iter().find(|b| present.contains(b)))
    }

    /// What was said in a group after `bot` last spoke there (all of it since its fresh start when `all`), oldest
    /// first: (who, text, outside). `who` is None for the person. `outside`: a bot's reply from a run that read outside
    /// content, or from a run no longer known (a deleted bot's, a stopped one); or a message with a file's text.
    /// What Mimir had a bot do there (a routine's prompt and events, a helper's report) is kept in the person's place, as
    /// in any chat, but isn't their words (`own_words`): it's that bot's here, and as outside as the reply it led to.
    pub fn group_since(&self, chat: i64, bot: i64, all: bool) -> Result<Vec<(Option<i64>, String, bool)>> {
        let c = self.c();
        let fresh: i64 = c
            .query_row("SELECT coalesce((SELECT CAST(value AS INTEGER) FROM settings WHERE key='fresh:' || ?1 || ':' || ?2), 0)", [bot, chat], |r| r.get(0))?;
        let mine: i64 = if all { 0 } else { c.query_row("SELECT coalesce(max(id), 0) FROM messages WHERE chat_id=?1 AND bot_id=?2 AND role='assistant'", [chat, bot], |r| r.get(0))? };
        let mut st = c.prepare(
            "SELECT CASE WHEN m.role='user' AND NOT m.given THEN NULL ELSE m.bot_id END, m.content,
               CASE WHEN m.given THEN coalesce((SELECT r.tainted FROM messages n JOIN runs r ON r.id = n.run_id
                      WHERE n.id = (SELECT min(id) FROM messages WHERE chat_id=m.chat_id AND bot_id=m.bot_id AND role='assistant' AND id > m.id)), 1)
                 WHEN m.role='user' THEN m.content LIKE '%<document name=%' ELSE coalesce(r.tainted, 1) END
             FROM (SELECT *, role='user' AND (content LIKE '[Scheduled %' OR content LIKE '[Task from %' OR content LIKE '[Report from %') AS given FROM messages) m
             LEFT JOIN runs r ON r.id = m.run_id WHERE m.chat_id=?1 AND m.id > ?2 ORDER BY m.id DESC LIMIT 60",
        )?;
        let mut v: Vec<(Option<i64>, String, bool)> = st.query_map(params![chat, fresh.max(mine)], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<Result<_, _>>()?;
        v.reverse();
        Ok(v)
    }

    /// Whether any bot's conversation in this group has read outside content: then every bot's turn there has too, until
    /// a fresh start.
    pub fn group_tainted(&self, chat: i64) -> Result<bool> {
        Ok(self.c().prepare("SELECT 1 FROM conv_taint WHERE chat_id=?1")?.exists([chat])?)
    }

    /// What each bot's conversation in this group kept of the private data it read (`tools::private_key`): the next bot
    /// to answer there counts as having read it too.
    pub fn group_private(&self, chat: i64) -> Result<Vec<String>> {
        let c = self.c();
        let mut st = c.prepare("SELECT value FROM settings WHERE key LIKE 'private:%:' || ?1")?;
        let v = st.query_map([chat], |r| r.get(0))?.collect::<Result<_, _>>()?;
        Ok(v)
    }

    /// Delete a group chat and what's kept for it alone: its conversation and run log, memories, routines and reminders,
    /// pinned cards, goal and its files' records. The bots stay.
    pub fn group_delete(&self, chat: i64) -> Result<()> {
        if !self.is_group(chat) {
            bail!("that isn't a group chat");
        }
        self.chat_history_clear(chat)?;
        self.routines_delete("chat_id", chat)?;
        let mut c = self.c();
        let tx = c.transaction()?;
        for sql in [
            "DELETE FROM entries WHERE scope='chat:' || ?1",
            "DELETE FROM suggestions WHERE scope='chat:' || ?1",
            // Nobody is left to tell what came of a handed-over task; one a helper is on ends untold.
            "DELETE FROM delegations WHERE chat_id=?1 AND status != 'running'",
            "UPDATE delegations SET status='stopped', task='', run_id=NULL WHERE chat_id=?1",
            "DELETE FROM cards WHERE chat_id=?1",
            "DELETE FROM goals WHERE chat_id=?1",
            "DELETE FROM files WHERE chat_id=?1",
            "DELETE FROM approvals WHERE chat_id=?1",
            "DELETE FROM group_bots WHERE chat_id=?1",
            "DELETE FROM chats WHERE chat_id=?1",
        ] {
            tx.execute(sql, [chat])?;
        }
        tx.commit()?;
        drop(c);
        self.wipe_free_space();
        Ok(())
    }

    /// A bot being deleted leaves its groups, keeping its name there (its messages in them stay).
    pub(super) fn group_leave_all(&self, bot: i64) -> Result<()> {
        self.c().execute("UPDATE group_bots SET gone=1, name=coalesce((SELECT name FROM bots WHERE id=?1), name) WHERE bot_id=?1", [bot])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> Db {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let p = std::env::temp_dir().join(format!("mimir-groups-{}-{n}.db", std::process::id()));
        let _ = std::fs::remove_file(&p);
        Db::open(&p).unwrap()
    }

    fn bot(d: &Db, name: &str) -> i64 {
        d.bot_save(&Bot { id: 0, name: name.into(), ..d.bot(1).unwrap() }).unwrap()
    }

    #[test]
    fn a_group_is_a_private_chat_of_yours_with_two_to_five_bots() {
        let d = db();
        let (a, b, c) = (bot(&d, "Scout"), bot(&d, "Nora"), bot(&d, "Ada"));
        assert!(d.group_create("", &[a]).unwrap_err().to_string().contains("two to five"));
        assert!(d.group_create("", &[a, a]).is_err(), "the same bot twice is one bot");
        assert!(d.group_create("", &[a, 999]).is_err(), "only bots that exist");
        let g = d.group_create("", &[a, b, c]).unwrap();
        assert!(crate::host::is_group_chat(g) && d.is_group(g) && !crate::host::is_api_chat(g));
        assert_eq!(d.chat_title(g).unwrap(), "Scout, Nora and Ada");
        // Yours alone: a private chat, no guest's, in the household, and nothing to send to.
        assert!(d.chat_private(g) && !d.chat_guest(g) && d.in_household(g));
        assert_eq!(d.chat_address(g).unwrap(), None, "a group has no messaging app to send to");
        assert!(!crate::runtime::decisions_ok(&d, g), "never the decisions chat: that's a messaging app's");
        assert_eq!(d.chats().unwrap().iter().find(|c| c.chat_id == g).map(|c| c.channel.as_str()), Some("group"));
        let g2 = d.group_create("Planning", &[b, a]).unwrap();
        assert_eq!((g2, d.chat_title(g2).unwrap().as_str()), (g + 1, "Planning"));
        assert_eq!(d.group_present(g2).unwrap(), vec![(b, "Nora".into()), (a, "Scout".into())], "in the order chosen");
    }

    #[test]
    fn who_leaves_keeps_their_name_and_their_messages() {
        let d = db();
        let (a, b, c) = (bot(&d, "Scout"), bot(&d, "Nora"), bot(&d, "Ada"));
        let g = d.group_create("Team", &[a, b, c]).unwrap();
        d.log(c, g, "assistant", "Ada here", None).unwrap();
        d.log(a, 0, "assistant", "Scout in its own chat", None).unwrap();
        d.log(c, 0, "assistant", "Ada in its own chat", None).unwrap();
        // Taken out: listed as gone, with its name; put back, it's in again.
        d.group_update(g, "Team", &[a, b]).unwrap();
        assert_eq!(d.group_members(g).unwrap().last().unwrap(), &Member { bot_id: c, name: "Ada".into(), gone: true });
        assert_eq!(d.group_present(g).unwrap().len(), 2);
        d.group_update(g, "Team", &[c, a, b]).unwrap();
        assert_eq!(d.group_present(g).unwrap()[0].0, c);
        // Deleted: it leaves every group, and what it said there stays readable, with its name.
        d.bot_delete(c).unwrap();
        assert_eq!(d.group_members(g).unwrap().last().unwrap(), &Member { bot_id: c, name: "Ada".into(), gone: true });
        assert_eq!(d.messages(g, 10).unwrap().iter().map(|m| m.content.as_str()).collect::<Vec<_>>(), vec!["Ada here"]);
        assert!(d.messages(0, 10).unwrap().iter().all(|m| m.bot_id != c), "its own chat goes with it, as before");
        // One bot left can't make a group: changing it needs two again.
        d.bot_delete(b).unwrap();
        assert_eq!(d.group_present(g).unwrap(), vec![(a, "Scout".into())]);
        assert!(d.group_update(g, "Team", &[a]).is_err());
    }

    #[test]
    fn last_speaker_and_what_was_said_since() {
        let d = db();
        let (a, b) = (bot(&d, "Scout"), bot(&d, "Nora"));
        let g = d.group_create("", &[a, b]).unwrap();
        assert_eq!(d.group_last_speaker(g).unwrap(), None);
        d.log(a, g, "user", "hi all", None).unwrap();
        d.log(a, g, "assistant", "Scout: hello", None).unwrap();
        let run = d.run_start(b, g, "message", None, "test").unwrap();
        d.run_taint(run).unwrap();
        d.log(b, g, "assistant", "Nora: read a page", Some(run)).unwrap();
        d.log(a, g, "user", "thanks", None).unwrap();
        assert_eq!(d.group_last_speaker(g).unwrap(), Some(b));
        let since = d.group_since(g, a, false).unwrap();
        assert_eq!(since, vec![(Some(b), "Nora: read a page".into(), true), (None, "thanks".into(), false)], "after Scout last spoke");
        assert_eq!(d.group_since(g, a, true).unwrap().len(), 4, "everything, for a bot without its own session");
        assert_eq!(d.group_since(g, b, false).unwrap(), vec![(None, "thanks".into(), false)]);
        // Scout's reply has no run: not known to be clean.
        assert!(d.group_since(g, b, true).unwrap()[1].2);
        // A fresh start for Nora: nothing from before it.
        d.set_session(b, g, None).unwrap();
        assert!(d.group_since(g, b, true).unwrap().is_empty());
    }

    #[test]
    fn deleting_a_group_takes_what_is_its_own_only() {
        let d = db();
        let (a, b) = (bot(&d, "Scout"), bot(&d, "Nora"));
        let g = d.group_create("", &[a, b]).unwrap();
        d.log(a, g, "assistant", "in the group", None).unwrap();
        d.log(a, 0, "assistant", "in Scout's own chat", None).unwrap();
        d.store(&format!("chat:{g}"), "knowledge", "Group", "x", "", None).unwrap();
        d.store("chat:0", "knowledge", "Mine", "y", "", None).unwrap();
        assert!(d.group_delete(0).is_err(), "only a group");
        d.group_delete(g).unwrap();
        assert!(!d.is_group(g) && d.messages(g, 5).unwrap().is_empty() && d.entries(&format!("chat:{g}")).unwrap().is_empty());
        assert_eq!(d.messages(0, 5).unwrap().len(), 1);
        assert_eq!(d.entries("chat:0").unwrap().len(), 1);
        assert_eq!(d.bots().unwrap().len(), 3, "the bots stay");
    }

    /// A later routine may get a deleted one's number: it must not get its web address or waiting events, whether the
    /// group or the bot went (safety review of phase 10). A deleted group's handed-over tasks are told nowhere.
    #[test]
    fn a_deleted_groups_or_bots_routines_leave_nothing_behind() {
        let d = db();
        let (a, b) = (bot(&d, "Scout"), bot(&d, "Nora"));
        let g = d.group_create("", &[a, b]).unwrap();
        for of_bot in [false, true] {
            let r = d.routine_create(a, if of_bot { 0 } else { g }, "0 8 * * *", "watch the calls", false).unwrap();
            crate::events::webhook_secret(&d, r.id).unwrap();
            d.routine_event_add(r.id, "someone called").unwrap();
            if of_bot {
                d.bot_delete(a).unwrap();
            } else {
                for status in ["pending", "running", "done"] {
                    let id = d.delegation_add(&crate::db::Delegation { bot_id: a, to_bot: b, chat_id: g, conv: g, task: status.into(), ..Default::default() }).unwrap();
                    d.delegation_status(id, status).unwrap();
                }
                let going = d.delegations(a, "running").unwrap()[0].id;
                d.group_delete(g).unwrap();
                d.delegation_done(going, "found it", false, false).unwrap();
                assert!(["pending", "running", "done"].iter().all(|s| d.delegations(a, s).unwrap().is_empty()));
            }
            let next = d.routine_create(b, 0, "0 8 * * *", "another", false).unwrap();
            assert_eq!(next.id, r.id, "the number is used again");
            assert!(d.routine_events(next.id).unwrap().is_empty() && d.setting(&format!("webhook:{}", next.id)).unwrap().is_none(), "of_bot: {of_bot}");
            d.routine_delete(0, next.id).unwrap();
        }
    }

    #[test]
    fn a_version_24_database_gets_groups() {
        let p = std::env::temp_dir().join(format!("mimir-groups-v24-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&p);
        let a = {
            let d = Db::open(&p).unwrap();
            let a = bot(&d, "Scout");
            d.log(a, 0, "user", "hello", None).unwrap();
            a
        };
        Connection::open(&p).unwrap().execute_batch("DROP TABLE group_bots; PRAGMA user_version = 24").unwrap();
        let d = Db::open(&p).unwrap();
        assert_eq!(user_version(&d.c()).unwrap(), VERSION);
        assert_eq!(d.messages(0, 5).unwrap().len(), 1, "old rows keep working");
        let b = bot(&d, "Nora");
        let g = d.group_create("", &[a, b]).unwrap();
        assert_eq!(d.group_present(g).unwrap().len(), 2);
        drop(d);
        // Safe to run again.
        migrate_groups(&Connection::open(&p).unwrap()).unwrap();
    }

    /// Review of #341: a group without a name of its own is called after its bots as they are now; the name you give
    /// stays; who is in it goes out with an export.
    #[test]
    fn a_groups_name_follows_its_bots() {
        let d = db();
        let (a, b, c) = (bot(&d, "Scout"), bot(&d, "Nora"), bot(&d, "Ada"));
        let g = d.group_create("", &[a, b, c]).unwrap();
        d.bot_save(&Bot { name: "Nora B".into(), ..d.bot(b).unwrap() }).unwrap();
        d.group_update(g, "  ", &[a, b]).unwrap();
        assert_eq!(d.chat_title(g).unwrap(), "Scout and Nora B");
        assert_eq!(d.chats().unwrap().iter().find(|x| x.chat_id == g).unwrap().title, "Scout and Nora B");
        assert_eq!(d.group_name(g).unwrap(), "", "nothing stored to go stale");
        d.group_update(g, "Trip", &[a, b]).unwrap();
        assert_eq!((d.chat_title(g).unwrap().as_str(), d.group_name(g).unwrap().as_str()), ("Trip", "Trip"));
        let all = d.export_all().unwrap();
        assert_eq!(all["group_bots"].as_array().unwrap().iter().filter(|r| r["chat_id"] == g).count(), 3, "Ada too, as one who left");
    }

    /// Review of #341: neither a deleted bot's id (its words in a group stay) nor a deleted group's (an allowance in it
    /// could outlive it) comes back.
    #[test]
    fn ids_are_never_reused() {
        let d = db();
        let (a, b, c) = (bot(&d, "Scout"), bot(&d, "Nora"), bot(&d, "Ada"));
        let g = d.group_create("", &[a, b, c]).unwrap();
        d.log(c, g, "assistant", "Ada: I booked the venue", None).unwrap();
        d.bot_delete(c).unwrap();
        assert_ne!(bot(&d, "Eve"), c, "a new bot would take the deleted one's words");
        let g2 = d.group_create("", &[a, b]).unwrap();
        d.grant_add(a, g2, "web_fetch", None, None, 3600, None).unwrap();
        d.group_delete(g2).unwrap();
        let g3 = d.group_create("Other", &[a, b]).unwrap();
        assert!(g3 > g2 && d.grant_live(a, g3, "web_fetch", None, None).unwrap().is_none());
    }

    /// Review of #341: a restart in the middle of a round's second reply says so in the group, without the person's
    /// message again (the first reply saved it).
    #[test]
    fn a_restart_during_a_later_reply_says_so() {
        let p = std::env::temp_dir().join(format!("mimir-groups-restart-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&p);
        let (a, b, g) = {
            let d = Db::open(&p).unwrap();
            let (a, b) = (bot(&d, "Scout"), bot(&d, "Nora"));
            let g = d.group_create("", &[a, b]).unwrap();
            let r1 = d.run_start_message(a, g, g, "test", Some("hello both"), None).unwrap();
            d.log(a, g, "user", "hello both", None).unwrap();
            d.log(a, g, "assistant", "Scout here, asking Nora", Some(r1)).unwrap();
            d.run_start_message(b, g, g, "test", None, None).unwrap();
            (a, b, g)
        };
        let d = Db::open(&p).unwrap();
        d.close_interrupted().unwrap();
        let said: Vec<(i64, String)> = d.messages(g, 10).unwrap().into_iter().map(|m| (m.bot_id, m.role)).collect();
        assert_eq!(said, vec![(a, "user".into()), (a, "assistant".into()), (b, "assistant".into())]);
        let note = d.messages(g, 10).unwrap().pop().unwrap();
        assert!(note.content.contains("Mimir restarted before I finished") && note.retry.is_none(), "{note:?}");
    }

    /// Review of #341: the bots answering in a group hold it in the database (another Mimir on it can't start there
    /// meanwhile); a hold not kept fresh lapses.
    #[test]
    fn a_round_holds_its_group() {
        let d = db();
        let g = d.group_create("", &[bot(&d, "Scout"), bot(&d, "Nora")]).unwrap();
        assert!(!d.group_round_on(g).unwrap() && d.group_round_take(g).unwrap());
        // A reply that failed after asking another bot in leaves nothing for a later run given its number.
        let next = crate::group::next_key(d.run_start(1, g, "message", None, "test").unwrap());
        d.set_setting(&next, "{}").unwrap();
        d.group_round_end(g).unwrap();
        assert!(d.setting(&next).unwrap().is_none() && d.group_round_take(g).unwrap());
        assert!(d.group_round_on(g).unwrap() && !d.group_round_take(g).unwrap(), "held");
        d.set_setting(&format!("group_round:{g}"), &(now() - 200).to_string()).unwrap();
        assert!(!d.group_round_on(g).unwrap() && d.group_round_take(g).unwrap(), "lapsed: its Mimir stopped mid-round");
        d.group_round_end(g).unwrap();
        assert!(!d.group_round_on(g).unwrap());
    }
}
