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

/// A routine whose results nobody opens: Needs you asks Keep, Pause or Move to digest.
#[derive(Debug, Clone, Serialize)]
pub struct Unread {
    pub routine_id: i64,
    pub bot_id: i64,
    pub chat_id: i64,
    pub prompt: String,
    /// Its results in a row nobody opened.
    pub unread: usize,
    /// Move to digest is offered (not for a briefing before calendar events, which would come after them).
    pub digest: bool,
}

/// Version 25: `runs.read_at`. NULL: unknown (from before the upgrade, or a result nobody could read: see
/// `run_await_read`); 0: delivered, not opened yet; otherwise when it was.
pub(super) fn migrate_read(c: &Connection) -> Result<()> {
    if !c.prepare("SELECT 1 FROM pragma_table_info('runs') WHERE name='read_at'")?.exists([])? {
        c.execute_batch("ALTER TABLE runs ADD COLUMN read_at INTEGER")?;
    }
    c.execute_batch("CREATE INDEX IF NOT EXISTS runs_read ON runs(read_at) WHERE read_at > 0")?;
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

    /// The person was in this chat (wrote, reacted, tapped): what came there in the last day counts as read.
    pub fn runs_seen(&self, chat: i64, now: i64) -> Result<usize> {
        Ok(self.c().execute(
            "UPDATE runs SET read_at=?2 WHERE chat_id=?1 AND read_at = 0 AND coalesce(ended_at, started_at) >= ?2 - ?3",
            params![chat, now.max(1), WITHIN],
        )?)
    }

    /// Of a routine's last 10 results whose reading Mimir can tell, how many were read: (read, of). None when unknown.
    pub(crate) fn routine_reads(&self, id: i64, chat: i64) -> Result<Option<(i64, i64)>> {
        let (read, of): (i64, i64) = self.c().query_row(
            &format!("SELECT coalesce(sum(read_at > 0), 0), count(*) FROM (SELECT read_at FROM runs WHERE routine_id=?1 AND chat_id=?2 AND trigger='routine' AND {} ORDER BY started_at DESC, id DESC LIMIT 10)", reached()),
            params![id, chat],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        Ok((of > 0).then_some((read, of)))
    }

    /// Routines whose results nobody has opened in UNREAD_DAYS, with at least UNREAD_MIN of them sent while the person
    /// was around (they showed a sign somewhere within a day after), most unread first. Only repeating routines that
    /// message the person right away, in their own chats; none while they're away, and none within KEEP_DAYS of Keep.
    pub fn routines_unread(&self, now: i64) -> Result<Vec<Unread>> {
        Ok(self.unread_all(now)?.into_iter().take(UNREAD_SHOWN).collect())
    }

    fn unread_all(&self, now: i64) -> Result<Vec<Unread>> {
        if self.away().is_some() {
            return Ok(vec![]);
        }
        let routines = self.routines_where(&format!("paused = 0 AND once = 0 AND followup = 0 AND goal_id IS NULL AND delivery = 'now' AND {OWN}"), [])?;
        let mut streaks = vec![];
        // One that's failing lately says so first (Needs you, its suggestions): whether it's read can wait.
        for r in routines.into_iter().filter(|r| r.fails == 0) {
            if self.setting(&keep_key(r.id))?.and_then(|v| v.parse::<i64>().ok()).is_some_and(|t| now - t < KEEP_DAYS * 86_400) {
                continue;
            }
            // Newest first, up to the newest one read.
            let c = self.c();
            let mut st = c.prepare(&format!("SELECT coalesce(ended_at, started_at), read_at FROM runs WHERE routine_id=?1 AND chat_id=?2 AND trigger='routine' AND {} ORDER BY started_at DESC, id DESC LIMIT 200", reached()))?;
            let rows: Vec<(i64, i64)> = st.query_map(params![r.id, r.chat_id], |x| Ok((x.get(0)?, x.get(1)?)))?.collect::<Result<_, _>>()?;
            let read_lately = rows.iter().any(|&(_, read)| read > now - UNREAD_DAYS * 86_400);
            let streak: Vec<i64> = rows.iter().take_while(|&&(_, read)| read == 0).map(|&(at, _)| at).collect();
            if read_lately || streak.len() < UNREAD_MIN || streak.last().is_none_or(|&first| now - first < UNREAD_DAYS * 86_400) {
                continue;
            }
            streaks.push((r, streak));
        }
        if streaks.is_empty() {
            return Ok(vec![]);
        }
        let signs = self.signs(streaks.iter().filter_map(|(_, s)| s.last()).min().copied().unwrap_or(now))?;
        let around = |at: i64| {
            let i = signs.partition_point(|&s| s <= at);
            signs.get(i).is_some_and(|&s| s <= at + WITHIN)
        };
        let mut out: Vec<Unread> = streaks
            .into_iter()
            .filter(|(_, streak)| streak.iter().filter(|&&at| around(at)).count() >= UNREAD_MIN)
            .map(|(r, streak)| {
                let digest = crate::calendar::trigger(&r.cron).ok().flatten().is_none();
                Unread { routine_id: r.id, bot_id: r.bot_id, chat_id: r.chat_id, prompt: crate::tools::truncate(&r.prompt, 80), unread: streak.len(), digest }
            })
            .collect();
        out.sort_by_key(|u| std::cmp::Reverse(u.unread));
        Ok(out)
    }

    /// When the person showed a sign anywhere since `since`, in order: wrote to a bot, opened a result, pressed Resume.
    fn signs(&self, since: i64) -> Result<Vec<i64>> {
        let c = self.c();
        let mut st = c.prepare(
            "SELECT started_at FROM runs WHERE trigger = 'message' AND person IS NULL AND started_at >= ?1
             UNION ALL SELECT read_at FROM runs WHERE read_at > 0 AND read_at >= ?1",
        )?;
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
        let Some(u) = self.unread_all(now)?.into_iter().find(|u| u.routine_id == id) else {
            if self.routine(id)?.is_none() {
                bail!("That routine is gone, so nothing changed.");
            }
            bail!("Nothing changed: one of its results was opened since, or the routine was changed or paused.");
        };
        let Some(r) = self.routine(id)? else { bail!("That routine is gone, so nothing changed.") };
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
        tx.execute("DELETE FROM settings WHERE key=?1", [keep_key(id)])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open(name: &str) -> Db {
        let p = std::env::temp_dir().join(format!("mimir-unread-{name}-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&p);
        Db::open(&p).unwrap()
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
        assert_eq!((u[0].routine_id, u[0].unread, u[0].digest), (r, 35, true));
        // Reading one, even its oldest (opened in Activity), and it's gone by itself.
        let first = db.c().query_row("SELECT min(id) FROM runs WHERE routine_id=?1", [r], |x| x.get::<_, i64>(0)).unwrap();
        assert!(!db.run_read(7, first, now()).unwrap(), "another chat's id can't mark it");
        assert!(db.run_read(0, first, now()).unwrap() && !db.run_read(0, first, now()).unwrap(), "once");
        assert!(db.routines_unread(now()).unwrap().is_empty());
        assert_eq!(db.routine_reads(r, 0).unwrap(), Some((0, 10)));
        let last = db.c().query_row("SELECT max(id) FROM runs WHERE routine_id=?1", [r], |x| x.get::<_, i64>(0)).unwrap();
        db.run_read(0, last, now()).unwrap();
        assert_eq!(db.routine_reads(r, 0).unwrap(), Some((1, 10)));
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
        assert_eq!(db.routine_reads(r, 0).unwrap(), Some((0, 5)));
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
        assert_eq!(db.runs_seen(9, now()).unwrap(), 1, "only the one within a day");
        let read = |id: i64| db.c().query_row("SELECT read_at FROM runs WHERE id=?1", [id], |x| x.get::<_, i64>(0)).unwrap();
        assert!(read(new) > 0 && read(old) == 0);
        assert_eq!(db.runs_seen(10, now()).unwrap(), 0, "another chat");
    }

    #[test]
    fn keep_asks_again_no_sooner_than_60_days_on() {
        let db = open("keep");
        let r = ignored(&db, 35);
        assert!(db.unread_answer(r, "keep", now()).is_ok());
        assert!(db.routines_unread(now()).unwrap().is_empty(), "kept");
        assert_eq!(db.routines_unread(now() + 59 * DAY).unwrap().len(), 0);
        assert_eq!(db.routines_unread(now() + 61 * DAY).unwrap().len(), 1, "asked again after 60 days");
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
        assert!(db.unread_answer(r, "pause", now()).is_err(), "not asked about any more");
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
        assert_eq!(db.routine_reads(r, 0).unwrap(), Some((0, 1)));
        migrate_read(&db.c()).unwrap();
        let _ = std::fs::remove_file(&p);
    }
}
