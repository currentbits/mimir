//! Whether a routine's results are read (#301): one mark per run, and the routines whose results nobody opens, for Needs
//! you to ask about once. All of it stays on this computer: nothing about it goes to a bot, a model or a chat app.
use super::*;

/// Chat apps where Mimir can tell a result was seen: the person reacted, tapped a button under it, or wrote in that chat
/// within a day. Not Slack (its reactions need a permission the person would have to add) or iMessage (tapbacks aren't
/// read): results there stay unknown, never unread.
pub const READ_KNOWN: [&str; 4] = ["telegram", "discord", "whatsapp", "signal"];

/// How long after a result a sign of the person counts: in its chat, as reading it; anywhere, as having been around
/// to read it (someone away doesn't come back to a pile of "nobody reads this").
const WITHIN: i64 = 86_400;
/// Results nobody opened, while the person was around, before Mimir asks.
pub const UNREAD_MIN: usize = 5;
/// Nothing read for this long first.
const UNREAD_DAYS: i64 = 30;
/// After Keep, asked again no sooner than this.
const KEEP_DAYS: i64 = 60;
/// Asked about at most this many routines at a time.
const UNREAD_SHOWN: usize = 3;
/// How far back its results are looked at: by time, not count, so one that runs every hour is asked about too.
const LOOK_DAYS: i64 = UNREAD_DAYS + 15;

/// Needs you's last answer, per open database: (database, `unread_print`, when, the routines).
type Cached = (std::sync::Weak<Mutex<Connection>>, String, i64, Vec<Unread>);
static CACHE: Mutex<Vec<Cached>> = Mutex::new(Vec::new());
/// Worked out again at least this often (seconds): a result turns 30 days old without anything changing.
const CACHE_FOR: i64 = 600;

// Tests change runs behind its back: there it's on only where a test asks for it.
#[cfg(test)]
thread_local! { static CACHE_ON: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
#[cfg(test)]
fn cache_on() -> bool {
    CACHE_ON.with(|c| c.get())
}
#[cfg(not(test))]
fn cache_on() -> bool {
    true
}

/// A routine whose results nobody opens: Needs you asks Keep, Pause or Move to digest.
#[derive(Debug, Clone, Serialize)]
pub struct Unread {
    pub routine_id: i64,
    pub bot_id: i64,
    pub chat_id: i64,
    pub prompt: String,
    /// Its results in a row nobody opened.
    pub unread: usize,
    /// Where they went, so the card says only what Mimir knows: "app" (opened or not), "chat" (a chat app: only a
    /// reply, reaction or tap shows), or "mixed".
    pub seen: &'static str,
    /// Move to digest is offered (not for a briefing before calendar events, which would come after them).
    pub digest: bool,
}

/// Version 25: `runs.read_at`. NULL: unknown (from before the upgrade, or a result nobody could read: see
/// `run_await_read`); 0: delivered, not opened yet; otherwise when it was.
pub(super) fn migrate_read(c: &Connection) -> Result<()> {
    if !c.prepare("SELECT 1 FROM pragma_table_info('runs') WHERE name='read_at'")?.exists([])? {
        c.execute_batch("ALTER TABLE runs ADD COLUMN read_at INTEGER")?;
    }
    c.execute_batch(
        "CREATE INDEX IF NOT EXISTS runs_read ON runs(read_at) WHERE read_at > 0;
         CREATE INDEX IF NOT EXISTS runs_routine ON runs(routine_id, started_at);",
    )?;
    Ok(())
}

/// The person's own chats: the app's, and theirs in chat apps. Not a guest's or a family group, incognito, the
/// household's or a chat API token's.
const OWN: &str = "(chat_id = 0 OR chat_id IN (SELECT chat_id FROM chats WHERE guest = 0 AND chat_id NOT IN (-1, -2) AND coalesce(channel, '') != 'api'))";

/// A result that reached the person, as far as Mimir knows (one that couldn't be sent doesn't count).
fn reached() -> String {
    format!("read_at IS NOT NULL AND substr(coalesce(delivered, ''), 1, {}) != '{NOT_SENT}'", NOT_SENT.len())
}

fn keep_key(id: i64) -> String {
    format!("unread_keep:{id}")
}

/// When its words or schedule last changed: only results after that count (what came before was for another routine).
fn since_key(id: i64) -> String {
    format!("unread_since:{id}")
}

/// "app" if every one of `app` of `of` results went to the app, "chat" if none did, else "mixed".
fn seen(app: i64, of: i64) -> &'static str {
    if app == of {
        "app"
    } else if app == 0 {
        "chat"
    } else {
        "mixed"
    }
}

impl Db {
    /// A routine's result was sent where Mimir can tell whether it's read (the app, or a chat app in READ_KNOWN), in
    /// one of the person's own chats: it waits for a sign.
    pub fn run_await_read(&self, run: i64) -> Result<()> {
        self.c().execute(&format!("UPDATE runs SET read_at = 0 WHERE id=?1 AND read_at IS NULL AND {OWN}"), [run])?;
        Ok(())
    }

    /// The person opened this result: on screen in the app, its Activity entry, a button under it. True if it waited.
    pub fn run_read(&self, chat: i64, run: i64, now: i64) -> Result<bool> {
        Ok(self.c().execute("UPDATE runs SET read_at=?3 WHERE id=?1 AND chat_id=?2 AND read_at = 0", params![run, chat, now.max(1)])? > 0)
    }

    /// The person was in this chat with this bot (wrote, reacted, tapped): what it sent there in the last day counts as
    /// read. Not in the app's chat or a group chat there, where what's on screen says (a button under a result reads
    /// that one: `run_read`).
    pub fn runs_seen(&self, chat: i64, bot: i64, now: i64) -> Result<usize> {
        if chat == crate::host::LOCAL_CHAT || crate::host::is_group_chat(chat) {
            return Ok(0);
        }
        Ok(self.c().execute(
            "UPDATE runs SET read_at=?3 WHERE chat_id=?1 AND bot_id=?2 AND read_at = 0 AND coalesce(ended_at, started_at) >= ?3 - ?4",
            params![chat, bot, now.max(1), WITHIN],
        )?)
    }

    /// Is `who` the person who paired some chat on this channel?
    pub(crate) fn chat_paired_by(&self, channel: &str, who: &str) -> Result<bool> {
        Ok(!who.is_empty() && self.c().query_row("SELECT EXISTS(SELECT 1 FROM chats WHERE coalesce(channel, 'telegram')=?1 AND owner=?2)", params![channel, who], |r| r.get(0))?)
    }

    /// Of a routine's last 10 results whose reading Mimir can tell (since its last edit), how many were read, and
    /// where they went (see `Unread::seen`): (read, of, seen). None when unknown.
    pub(crate) fn routine_reads(&self, id: i64, chat: i64) -> Result<Option<(i64, i64, &'static str)>> {
        let since = self.unread_since(id)?;
        let (read, of, app): (i64, i64, i64) = self.c().query_row(
            &format!("SELECT coalesce(sum(read_at > 0), 0), count(*), coalesce(sum(delivered = 'in the app'), 0) FROM (SELECT read_at, delivered FROM runs WHERE routine_id=?1 AND chat_id=?2 AND trigger='routine' AND started_at >= ?3 AND {} ORDER BY started_at DESC, id DESC LIMIT 10)", reached()),
            params![id, chat, since],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        Ok((of > 0).then_some((read, of, seen(app, of))))
    }

    fn unread_since(&self, id: i64) -> Result<i64> {
        Ok(self.setting(&since_key(id))?.and_then(|v| v.parse().ok()).unwrap_or(0))
    }

    /// Kept within KEEP_DAYS: not asked about, and no other "move it to the digest" suggestion either.
    pub(crate) fn unread_kept(&self, id: i64, now: i64) -> Result<bool> {
        Ok(self.setting(&keep_key(id))?.and_then(|v| v.parse::<i64>().ok()).is_some_and(|t| now - t < KEEP_DAYS * 86_400))
    }

    /// Routines whose results nobody has opened in UNREAD_DAYS, with at least UNREAD_MIN of them sent while the person
    /// was around (they showed a sign somewhere within a day after), most unread first. Only repeating routines that
    /// message the person right away, in their own chats; none while they're away, and none within KEEP_DAYS of Keep.
    /// Needs you asks for it on every poll (every 2 s): it's worked out again only when something it rests on changed
    /// (a run or a read, a routine, Keep, an edit, a failure count, away) or CACHE_FOR has passed. A button still checks
    /// afresh (`unread_answer`).
    pub fn routines_unread(&self, now: i64) -> Result<Vec<Unread>> {
        let print = self.unread_print()?;
        let me = Arc::downgrade(&self.0);
        if cache_on() {
            let mut cache = CACHE.lock().unwrap();
            cache.retain(|(w, ..)| w.strong_count() > 0);
            if let Some((.., v)) = cache.iter().find(|(w, p, at, _)| w.ptr_eq(&me) && *p == print && (now - at).abs() < CACHE_FOR) {
                return Ok(v.clone());
            }
        }
        let v: Vec<Unread> = self.unread_all(now)?.into_iter().take(UNREAD_SHOWN).collect();
        let mut cache = CACHE.lock().unwrap();
        cache.retain(|(w, ..)| w.strong_count() > 0 && !w.ptr_eq(&me));
        cache.push((me, print, now, v.clone()));
        Ok(v)
    }

    /// What `unread_all` rests on, in a few cheap lookups (indexes, the routines, a few settings).
    fn unread_print(&self) -> Result<String> {
        let c = self.c();
        let (run, read): (i64, i64) = c.query_row("SELECT (SELECT coalesce(max(id), 0) FROM runs), (SELECT coalesce(max(read_at), 0) FROM runs WHERE read_at > 0)", [], |r| Ok((r.get(0)?, r.get(1)?)))?;
        let routines: String = c.query_row("SELECT coalesce(group_concat(id || '/' || chat_id || '/' || paused || '/' || delivery || '/' || cron || '/' || length(prompt), ','), '') FROM routines", [], |r| r.get(0))?;
        let settings: String = c.query_row(
            "SELECT coalesce(group_concat(key || '=' || value, ','), '') FROM settings WHERE key GLOB 'unread_*' OR key GLOB 'routine-fails:*' OR key IN ('away_since', ?1)",
            [SEEN_KEY],
            |r| r.get(0),
        )?;
        Ok(format!("{run}|{read}|{routines}|{settings}"))
    }

    fn unread_all(&self, now: i64) -> Result<Vec<Unread>> {
        if self.away().is_some() {
            return Ok(vec![]);
        }
        let routines = self.routines_where(&format!("paused = 0 AND once = 0 AND followup = 0 AND goal_id IS NULL AND delivery = 'now' AND {OWN}"), [])?;
        // Any of their results opened lately (an old one in Activity, too): one look, in the index of reads.
        let read_lately: std::collections::HashSet<i64> = {
            let c = self.c();
            let mut st = c.prepare("SELECT DISTINCT routine_id FROM runs WHERE read_at > ?1 AND routine_id IS NOT NULL")?;
            st.query_map([now - UNREAD_DAYS * 86_400], |x| x.get(0))?.collect::<Result<_, _>>()?
        };
        let mut streaks = vec![];
        // One that's failing lately says so first (Needs you, its suggestions): whether it's read can wait.
        for r in routines.into_iter().filter(|r| r.fails == 0 && !read_lately.contains(&r.id)) {
            if self.unread_kept(r.id, now)? {
                continue;
            }
            let from = (now - LOOK_DAYS * 86_400).max(self.unread_since(r.id)?);
            let c = self.c();
            // Newest first, up to the newest one read.
            let mut st = c.prepare(&format!("SELECT coalesce(ended_at, started_at), read_at, delivered = 'in the app' FROM runs WHERE routine_id=?1 AND chat_id=?2 AND trigger='routine' AND started_at >= ?3 AND {} ORDER BY started_at DESC, id DESC", reached()))?;
            let rows: Vec<(i64, i64, bool)> = st.query_map(params![r.id, r.chat_id, from], |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)))?.collect::<Result<_, _>>()?;
            let streak: Vec<(i64, bool)> = rows.iter().take_while(|&&(_, read, _)| read == 0).map(|&(at, _, app)| (at, app)).collect();
            if streak.len() < UNREAD_MIN || streak.last().is_none_or(|&(first, _)| now - first < UNREAD_DAYS * 86_400) {
                continue;
            }
            streaks.push((r, streak));
        }
        if streaks.is_empty() {
            return Ok(vec![]);
        }
        let signs = self.signs(streaks.iter().filter_map(|(_, s)| s.last().map(|&(at, _)| at)).min().unwrap_or(now))?;
        let around = |at: i64| {
            let i = signs.partition_point(|&s| s <= at);
            signs.get(i).is_some_and(|&s| s <= at + WITHIN)
        };
        let mut out: Vec<Unread> = streaks
            .into_iter()
            .filter(|(_, streak)| streak.iter().filter(|&&(at, _)| around(at)).count() >= UNREAD_MIN)
            .map(|(r, streak)| {
                let digest = crate::calendar::trigger(&r.cron).ok().flatten().is_none();
                let seen = seen(streak.iter().filter(|&&(_, app)| app).count() as i64, streak.len() as i64);
                Unread { routine_id: r.id, bot_id: r.bot_id, chat_id: r.chat_id, prompt: crate::tools::truncate(&r.prompt, 80), unread: streak.len(), seen, digest }
            })
            .collect();
        out.sort_by_key(|u| std::cmp::Reverse(u.unread));
        Ok(out)
    }

    /// When the person showed a sign anywhere since `since`, in order: wrote to a bot in one of their own chats (not a
    /// guest), opened a result, pressed Resume.
    fn signs(&self, since: i64) -> Result<Vec<i64>> {
        let c = self.c();
        let mut st = c.prepare(&format!(
            "SELECT started_at FROM runs WHERE trigger = 'message' AND person IS NULL AND started_at >= ?1 AND {OWN}
             UNION ALL SELECT read_at FROM runs WHERE read_at > 0 AND read_at >= ?1"
        ))?;
        let mut v: Vec<i64> = st.query_map([since], |r| r.get(0))?.collect::<Result<_, _>>()?;
        drop(st);
        drop(c);
        v.extend(self.setting(SEEN_KEY)?.and_then(|t| t.parse::<i64>().ok()));
        v.sort_unstable();
        Ok(v)
    }

    /// The person's answer on a routine nobody reads (keep, pause or digest), only while Needs you would still ask
    /// about it: otherwise nothing changes, and the error says why. Returns what was done, in a few words.
    pub fn unread_answer(&self, id: i64, answer: &str, now: i64) -> Result<&'static str> {
        let Some(r) = self.routine(id)? else { bail!("That routine is gone, so nothing changed.") };
        let Some(u) = self.unread_all(now)?.into_iter().find(|u| u.routine_id == id) else {
            // Pressed twice, or on another device.
            if self.unread_kept(id, now)? {
                return Ok("Already answered: it's kept, so nothing changed.");
            }
            if r.paused {
                return Ok("Already answered: it's paused, so nothing changed.");
            }
            if r.delivery == "digest" {
                return Ok("Already answered: it's in your daily digest, so nothing changed.");
            }
            bail!("Nothing changed: one of its results was opened since, or the routine was changed.");
        };
        match answer {
            "keep" => {
                self.set_setting(&keep_key(id), &now.to_string())?;
                Ok("Kept. Mimir won't ask about it again for 60 days.")
            }
            "pause" => {
                self.routine_update(r.chat_id, id, &r.cron, &r.prompt, r.quiet, true, None)?;
                Ok("Paused. It stays in the list; turn it back on any time.")
            }
            "digest" if u.digest => {
                self.routine_edit(r.chat_id, id, &r.cron, &r.prompt, r.quiet, r.paused, RoutineOptions { delivery: Some("digest".into()), ..Default::default() })?;
                Ok("Moved to your daily digest.")
            }
            "digest" => bail!("A briefing before calendar events can't wait for the digest."),
            _ => bail!("no such answer: {answer}"),
        }
    }

    /// A routine's Keep goes with it.
    pub(super) fn unread_forget(tx: &rusqlite::Connection, id: i64) -> Result<()> {
        tx.execute("DELETE FROM settings WHERE key IN (?1, ?2)", [keep_key(id), since_key(id)])?;
        Ok(())
    }

    /// Its words or schedule changed: the question ends, and counting starts over from now.
    pub(super) fn unread_restart(tx: &rusqlite::Connection, id: i64) -> Result<()> {
        tx.execute("DELETE FROM settings WHERE key=?1", [keep_key(id)])?;
        tx.execute("INSERT OR REPLACE INTO settings(key, value) VALUES (?1, ?2)", params![since_key(id), now().to_string()])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open(name: &str) -> Db {
        let p = std::env::temp_dir().join(format!("mimir-unread-{name}-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&p);
        let db = Db::open(&p).unwrap();
        // Chat 5: the person's own, in a chat app (where `wrote` writes).
        db.c().execute("INSERT INTO chats(chat_id, title, dm) VALUES (5, 'me', 1)", []).unwrap();
        db
    }

    const DAY: i64 = 86_400;

    /// A result of routine `r` in `chat`, `days` ago, sent as `delivered`, waiting to be read if it could be.
    fn result(db: &Db, r: i64, chat: i64, days: i64, delivered: &str) -> i64 {
        let t = now() - days * DAY;
        let c = db.c();
        c.execute(
            "INSERT INTO runs(bot_id, chat_id, trigger, routine_id, provider, status, started_at, ended_at, reply, delivered) VALUES (1,?1,'routine',?2,'x','ok',?3,?3,'news',?4)",
            params![chat, r, t, delivered],
        )
        .unwrap();
        let id = c.last_insert_rowid();
        drop(c);
        db.run_await_read(id).unwrap();
        id
    }

    /// The person wrote to a bot `days` ago (in another chat).
    fn wrote(db: &Db, days: f64) {
        db.c().execute("INSERT INTO runs(bot_id, chat_id, trigger, provider, status, started_at) VALUES (1, 5, 'message', 'x', 'ok', ?1)", [now() - (days * DAY as f64) as i64]).unwrap();
    }

    /// A daily routine in the app's chat, its results unread for `days` days, the person writing elsewhere each day.
    fn ignored(db: &Db, days: i64) -> i64 {
        let r = db.routine_create(1, 0, "0 9 * * *", "Morning news", false).unwrap().id;
        for d in (1..=days).rev() {
            result(db, r, 0, d, "in the app");
            wrote(db, d as f64 - 0.5);
        }
        r
    }

    #[test]
    fn a_routine_nobody_reads_is_asked_about_once_and_goes_when_one_is_read() {
        let db = open("ask");
        let r = ignored(&db, 35);
        let u = db.routines_unread(now()).unwrap();
        assert_eq!(u.len(), 1, "{u:?}");
        assert_eq!((u[0].routine_id, u[0].unread, u[0].digest, u[0].seen), (r, 35, true, "app"));
        // Reading one, even its oldest (opened in Activity), and it's gone by itself.
        let first = db.c().query_row("SELECT min(id) FROM runs WHERE routine_id=?1", [r], |x| x.get::<_, i64>(0)).unwrap();
        assert!(!db.run_read(7, first, now()).unwrap(), "another chat's id can't mark it");
        assert!(db.run_read(0, first, now()).unwrap() && !db.run_read(0, first, now()).unwrap(), "once");
        assert!(db.routines_unread(now()).unwrap().is_empty());
        assert_eq!(db.routine_reads(r, 0).unwrap(), Some((0, 10, "app")));
        let last = db.c().query_row("SELECT max(id) FROM runs WHERE routine_id=?1", [r], |x| x.get::<_, i64>(0)).unwrap();
        db.run_read(0, last, now()).unwrap();
        assert_eq!(db.routine_reads(r, 0).unwrap(), Some((1, 10, "app")));
    }

    #[test]
    fn only_results_that_could_be_read_count() {
        let db = open("count");
        // 29 days isn't 30; 4 results aren't 5.
        let young = ignored(&db, 29);
        assert!(db.routines_unread(now()).unwrap().is_empty());
        db.c().execute("DELETE FROM runs WHERE routine_id=?1", [young]).unwrap();
        // Results that weren't sent, went to the digest, the log or a card, or to Slack, never wait to be read.
        let r = db.routine_create(1, 0, "0 9 * * *", "Prices", false).unwrap().id;
        for d in 1..=40 {
            let id = result(&db, r, 0, d, "in the app");
            if d % 5 != 0 {
                db.c().execute("UPDATE runs SET read_at = NULL WHERE id=?1", [id]).unwrap();
            }
            wrote(&db, d as f64 - 0.5);
        }
        assert_eq!(db.routines_unread(now()).unwrap().len(), 1, "8 known, over 40 days");
        db.c().execute("UPDATE runs SET delivered = 'not sent to telegram: blocked' WHERE routine_id=?1 AND started_at < ?2", params![r, now() - 27 * DAY]).unwrap();
        assert!(db.routines_unread(now()).unwrap().is_empty(), "5 known, but the older ones weren't sent: not 30 days");
        assert_eq!(db.routine_reads(r, 0).unwrap(), Some((0, 5, "app")));
    }

    #[test]
    fn nothing_waits_to_be_read_in_a_guests_chat() {
        let db = open("guest");
        db.c().execute("INSERT INTO chats(chat_id, title, guest) VALUES (77, 'Ben', 1)", []).unwrap();
        let g = db.routine_create(1, 77, "0 9 * * *", "Ben's news", false).unwrap().id;
        result(&db, g, 77, 1, "sent to telegram");
        assert_eq!(db.routine_reads(g, 77).unwrap(), None, "unknown, so nothing shown");
    }

    #[test]
    fn someone_away_doesnt_come_back_to_a_pile_of_cards() {
        let db = open("away");
        let r = db.routine_create(1, 0, "0 9 * * *", "Morning news", false).unwrap().id;
        for d in 1..=40 {
            result(&db, r, 0, d, "in the app");
        }
        // No sign of them anywhere for 40 days, then one message today: the last result had its day, the rest didn't.
        wrote(&db, 0.1);
        assert!(db.routines_unread(now()).unwrap().is_empty());
        // Around every day after each of them: then it is asked about.
        for d in 1..=40 {
            wrote(&db, d as f64 - 0.5);
        }
        assert_eq!(db.routines_unread(now()).unwrap().len(), 1);
    }

    #[test]
    fn no_cards_while_routines_are_paused_as_away() {
        let db = open("away-paused");
        ignored(&db, 35);
        assert_eq!(db.routines_unread(now()).unwrap().len(), 1);
        db.set_setting("away_since", &now().to_string()).unwrap();
        assert!(db.routines_unread(now()).unwrap().is_empty());
    }

    #[test]
    fn a_failing_routine_isnt_asked_about() {
        let db = open("failing");
        let r = ignored(&db, 35);
        assert_eq!(db.routines_unread(now()).unwrap().len(), 1);
        db.set_setting(&format!("routine-fails:{r}"), "2").unwrap();
        assert!(db.routines_unread(now()).unwrap().is_empty(), "failing");
    }

    #[test]
    fn a_sign_in_the_chat_within_a_day_reads_it() {
        let db = open("seen");
        let r = db.routine_create(1, 9, "0 9 * * *", "Weather", false).unwrap().id;
        db.c().execute("INSERT INTO chats(chat_id, title, dm) VALUES (9, 'me', 1)", []).unwrap();
        let old = result(&db, r, 9, 2, "sent to telegram");
        let new = result(&db, r, 9, 0, "sent to telegram");
        // Another bot's result in the same chat isn't read by writing to this one.
        let other = result(&db, r, 9, 0, "sent to telegram");
        db.c().execute("UPDATE runs SET bot_id = 2 WHERE id=?1", [other]).unwrap();
        assert_eq!(db.runs_seen(9, 1, now()).unwrap(), 1, "only the one within a day, from this bot");
        let read = |id: i64| db.c().query_row("SELECT read_at FROM runs WHERE id=?1", [id], |x| x.get::<_, i64>(0)).unwrap();
        assert!(read(new) > 0 && read(old) == 0 && read(other) == 0);
        assert_eq!(db.runs_seen(10, 1, now()).unwrap(), 0, "another chat");
        // In the app's chat what's on screen says, not a message written there.
        let app = db.routine_create(1, 0, "0 9 * * *", "News", false).unwrap().id;
        let shown = result(&db, app, 0, 0, "in the app");
        assert_eq!(db.runs_seen(0, 1, now()).unwrap(), 0);
        assert!(read(shown) == 0);
        // Nor in a group chat of the app's.
        let two = db.bot_save(&crate::db::Bot { id: 0, name: "Scout".into(), ..db.bot(1).unwrap() }).unwrap();
        let g = db.group_create("", &[1, two]).unwrap();
        let there = result(&db, app, g, 0, "in the app");
        assert_eq!(db.runs_seen(g, 1, now()).unwrap(), 0);
        assert!(read(there) == 0);
    }

    #[test]
    fn keep_asks_again_no_sooner_than_60_days_on() {
        let db = open("keep");
        let r = ignored(&db, 35);
        assert!(db.unread_answer(r, "keep", now()).is_ok());
        assert!(db.routines_unread(now()).unwrap().is_empty(), "kept");
        db.set_setting(&keep_key(r), &(now() - 59 * DAY).to_string()).unwrap();
        assert_eq!(db.routines_unread(now()).unwrap().len(), 0, "kept 59 days ago");
        db.set_setting(&keep_key(r), &(now() - 61 * DAY).to_string()).unwrap();
        assert_eq!(db.routines_unread(now()).unwrap().len(), 1, "asked again after 60 days");
    }

    #[test]
    fn a_button_acts_once_and_only_while_it_would_ask() {
        let db = open("answer");
        let r = ignored(&db, 35);
        let last = db.c().query_row("SELECT max(id) FROM runs WHERE routine_id=?1", [r], |x| x.get::<_, i64>(0)).unwrap();
        db.run_read(0, last, now()).unwrap();
        assert!(db.unread_answer(r, "pause", now()).unwrap_err().to_string().starts_with("Nothing changed"), "read since");
        assert!(!db.routine(r).unwrap().unwrap().paused);
        db.c().execute("UPDATE runs SET read_at = 0 WHERE id=?1", [last]).unwrap();
        assert!(db.unread_answer(r, "digest", now()).is_ok());
        assert_eq!(db.routine(r).unwrap().unwrap().delivery, "digest");
        assert!(db.unread_answer(r, "pause", now()).unwrap().starts_with("Already answered"), "pressed again, or on another device");
        assert!(!db.routine(r).unwrap().unwrap().paused);
        let p = ignored(&db, 35);
        assert!(db.unread_answer(p, "pause", now()).is_ok() && db.routine(p).unwrap().unwrap().paused);
        // A briefing before calendar events isn't offered the digest.
        let cal = ignored(&db, 35);
        db.c().execute("UPDATE routines SET cron='calendar:60' WHERE id=?1", [cal]).unwrap();
        assert!(!db.routines_unread(now()).unwrap()[0].digest);
        assert!(db.unread_answer(cal, "digest", now()).is_err() && db.routine(cal).unwrap().unwrap().delivery == "now");
        assert!(db.routine_delete(0, cal).unwrap());
        assert!(db.unread_answer(cal, "keep", now()).unwrap_err().to_string().contains("gone"));
    }

    #[test]
    fn a_routine_that_runs_every_hour_is_asked_about_too() {
        let db = open("hourly");
        let r = db.routine_create(1, 0, "0 * * * *", "Hourly prices", false).unwrap().id;
        for h in (1..=35 * 24).rev() {
            let id = result(&db, r, 0, 0, "in the app");
            db.c().execute("UPDATE runs SET started_at = started_at - ?2, ended_at = ended_at - ?2 WHERE id=?1", params![id, h * 3600]).unwrap();
        }
        for d in 0..35 {
            wrote(&db, d as f64 + 0.5);
        }
        let u = db.routines_unread(now()).unwrap();
        assert_eq!(u.len(), 1, "{u:?}");
        assert!(u[0].unread >= 30 * 24, "{}", u[0].unread);
    }

    #[test]
    fn the_card_says_only_what_mimir_can_know() {
        let db = open("seen-where");
        db.c().execute("INSERT INTO chats(chat_id, title, dm, channel) VALUES (9, 'me', 1, 'telegram')", []).unwrap();
        let r = db.routine_create(1, 9, "0 9 * * *", "Weather", false).unwrap().id;
        for d in (1..=35).rev() {
            result(&db, r, 9, d, "sent to telegram");
            wrote(&db, d as f64 - 0.5);
        }
        assert_eq!(db.routines_unread(now()).unwrap()[0].seen, "chat", "only a reply, reaction or tap shows there");
        assert_eq!(db.routine_reads(r, 9).unwrap(), Some((0, 10, "chat")));
        // Some fell back to the app.
        db.c().execute("UPDATE runs SET delivered = 'in the app' WHERE routine_id=?1 AND started_at > ?2", params![r, now() - 3 * DAY]).unwrap();
        assert_eq!(db.routines_unread(now()).unwrap()[0].seen, "mixed");
        assert_eq!(db.routine_reads(r, 9).unwrap(), Some((0, 10, "mixed")));
    }

    #[test]
    fn a_guests_messages_dont_say_the_person_was_around() {
        let db = open("guest-signs");
        db.c().execute("INSERT INTO chats(chat_id, title, guest) VALUES (77, 'Ben', 1)", []).unwrap();
        let r = db.routine_create(1, 0, "0 9 * * *", "Morning news", false).unwrap().id;
        for d in 1..=35 {
            result(&db, r, 0, d, "in the app");
            db.c().execute("INSERT INTO runs(bot_id, chat_id, trigger, provider, status, started_at) VALUES (1, 77, 'message', 'x', 'ok', ?1)", [now() - d * DAY + DAY / 2]).unwrap();
        }
        assert!(db.routines_unread(now()).unwrap().is_empty(), "only a guest was there");
    }

    #[test]
    fn editing_its_words_or_schedule_ends_the_question_and_counts_from_there() {
        let db = open("edited");
        let r = ignored(&db, 35);
        let x = db.routine(r).unwrap().unwrap();
        // A pause and resume isn't an edit of what it does.
        db.routine_update(0, r, &x.cron, &x.prompt, x.quiet, true, None).unwrap();
        db.routine_update(0, r, &x.cron, &x.prompt, x.quiet, false, None).unwrap();
        assert_eq!(db.routines_unread(now()).unwrap().len(), 1);
        db.routine_update(0, r, &x.cron, "Morning news, shorter", x.quiet, false, None).unwrap();
        assert!(db.routines_unread(now()).unwrap().is_empty(), "new words");
        assert_eq!(db.routine_reads(r, 0).unwrap(), None, "counted from the edit");
        assert!(db.unread_answer(r, "keep", now()).unwrap_err().to_string().starts_with("Nothing changed"));
        // 35 days of new results nobody reads: asked again.
        let later = now() + 36 * DAY;
        for d in (1..=35).rev() {
            let id = result(&db, r, 0, 0, "in the app");
            db.c().execute("UPDATE runs SET started_at = ?2, ended_at = ?2 WHERE id=?1", params![id, later - d * DAY]).unwrap();
            db.c().execute("INSERT INTO runs(bot_id, chat_id, trigger, provider, status, started_at) VALUES (1, 5, 'message', 'x', 'ok', ?1)", [later - d * DAY + DAY / 2]).unwrap();
        }
        let u = db.routines_unread(later).unwrap();
        assert_eq!(u.len(), 1);
        assert_eq!(u[0].unread, 35, "only results since the edit");
        // The schedule, too.
        let s = ignored(&db, 35);
        assert!(db.routines_unread(now()).unwrap().iter().any(|u| u.routine_id == s));
        db.routine_update(0, s, "0 10 * * *", &x.prompt, x.quiet, false, None).unwrap();
        assert!(!db.routines_unread(now()).unwrap().iter().any(|u| u.routine_id == s), "new schedule");
    }

    #[test]
    fn kept_its_routine_doesnt_suggest_the_digest_either() {
        let db = open("kept-asked");
        let r = ignored(&db, 35);
        let asked = |db: &Db| db.routine_stats(0, now()).unwrap().into_iter().find(|s| s.id == r).unwrap().asked;
        assert!(asked(&db), "Needs you asks");
        db.unread_answer(r, "keep", now()).unwrap();
        assert!(asked(&db), "kept");
        assert_eq!(db.unread_answer(r, "digest", now()).unwrap(), "Already answered: it's kept, so nothing changed.");
        assert_eq!(db.routine(r).unwrap().unwrap().delivery, "now");
    }

    #[test]
    fn only_the_person_who_paired_a_chat_counts_for_a_reaction() {
        let db = open("paired-by");
        db.c().execute("INSERT INTO chats(chat_id, title, channel, owner) VALUES (12, 'me', 'discord', 'u1')", []).unwrap();
        assert!(db.chat_paired_by("discord", "u1").unwrap());
        assert!(!db.chat_paired_by("discord", "u2").unwrap() && !db.chat_paired_by("telegram", "u1").unwrap() && !db.chat_paired_by("discord", "").unwrap());
    }

    #[test]
    fn needs_you_polling_works_it_out_again_only_when_something_changed() {
        let db = open("cache");
        CACHE_ON.with(|c| c.set(true));
        let r = ignored(&db, 35);
        let t = now();
        assert_eq!(db.routines_unread(t).unwrap().len(), 1);
        // Nothing it rests on changed: the same answer, not worked out again.
        db.c().execute("UPDATE runs SET read_at = NULL WHERE routine_id=?1", [r]).unwrap();
        assert_eq!(db.routines_unread(t).unwrap().len(), 1, "kept");
        assert!(db.routines_unread(t + CACHE_FOR).unwrap().is_empty(), "worked out again after a while");
        db.c().execute("UPDATE runs SET read_at = 0 WHERE routine_id=?1", [r]).unwrap();
        assert!(db.routines_unread(t + CACHE_FOR).unwrap().is_empty(), "kept again");
        // A read, a Keep, an edit, a failure count or away: at once.
        let last = db.c().query_row("SELECT max(id) FROM runs WHERE routine_id=?1", [r], |x| x.get::<_, i64>(0)).unwrap();
        db.run_read(0, last, t).unwrap();
        assert!(db.routines_unread(t).unwrap().is_empty(), "read");
        db.c().execute("UPDATE runs SET read_at = 0 WHERE id=?1", [last]).unwrap();
        assert_eq!(db.routines_unread(t).unwrap().len(), 1);
        db.set_setting(&format!("routine-fails:{r}"), "2").unwrap();
        assert!(db.routines_unread(t).unwrap().is_empty(), "failing");
        db.c().execute("DELETE FROM settings WHERE key=?1", [format!("routine-fails:{r}")]).unwrap();
        let x = db.routine(r).unwrap().unwrap();
        db.routine_update(0, r, &x.cron, &x.prompt, x.quiet, true, None).unwrap();
        assert!(db.routines_unread(t).unwrap().is_empty(), "paused");
        db.routine_update(0, r, &x.cron, &x.prompt, x.quiet, false, None).unwrap();
        assert_eq!(db.routines_unread(t).unwrap().len(), 1);
        db.set_setting("away_since", &t.to_string()).unwrap();
        assert!(db.routines_unread(t).unwrap().is_empty(), "away");
        CACHE_ON.with(|c| c.set(false));
    }

    #[test]
    fn a_version_24_file_keeps_its_runs_as_unknown_never_unread() {
        let p = std::env::temp_dir().join(format!("mimir-unread-v24-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&p);
        let r = {
            let db = Db::open(&p).unwrap();
            let r = ignored(&db, 40);
            db.c().execute_batch("DROP INDEX runs_read; ALTER TABLE runs DROP COLUMN read_at; PRAGMA user_version = 24").unwrap();
            r
        };
        let db = Db::open(&p).unwrap();
        assert_eq!(super::super::user_version(&db.c()).unwrap(), super::super::VERSION);
        assert_eq!(db.c().query_row("SELECT count(*) FROM runs WHERE routine_id=?1 AND read_at IS NULL", [r], |x| x.get::<_, i64>(0)).unwrap(), 40, "kept, unknown");
        assert!(db.routines_unread(now()).unwrap().is_empty() && db.routine_reads(r, 0).unwrap().is_none());
        // New results wait to be read; safe to run again.
        result(&db, r, 0, 0, "in the app");
        assert_eq!(db.routine_reads(r, 0).unwrap(), Some((0, 1, "app")));
        let plan: String = db.c().query_row("EXPLAIN QUERY PLAN SELECT started_at FROM runs WHERE routine_id=1 AND started_at >= 5 ORDER BY started_at DESC", [], |x| x.get(3)).unwrap();
        assert!(plan.contains("runs_routine"), "{plan}");
        migrate_read(&db.c()).unwrap();
        let _ = std::fs::remove_file(&p);
    }
}
