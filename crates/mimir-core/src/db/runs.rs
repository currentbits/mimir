use super::*;

#[derive(Debug, Clone, Default, Serialize)]
pub struct Usage {
    pub model: Option<String>,
    pub tokens_in: i64,
    pub tokens_out: i64,
    /// API-list-price equivalent when the provider reports it (claude -p); subscriptions aren't billed per token.
    pub cost_usd: Option<f64>,
    /// Of tokens_in, how many were read back from the prompt cache (billed at about a tenth).
    #[serde(default)]
    pub cache_read: i64,
    /// Of tokens_in, how many were written to the prompt cache (billed at about 1.25×). Many writes and few reads on
    /// a resumed session mean its cached prefix keeps changing.
    #[serde(default)]
    pub cache_write: i64,
    /// The account didn't say what it used: worked out from the text's length.
    #[serde(default)]
    pub estimated: bool,
}

/// A run's tokens as they weigh on a plan (caps, "about N tokens each"): cache reads count a tenth, as they're billed.
pub const WEIGHED: &str = "(tokens_in + tokens_out - cache_read * 9 / 10)";

#[derive(Debug, Clone, Serialize)]
pub struct Run {
    pub id: i64,
    pub bot_id: i64,
    pub chat_id: i64,
    pub trigger: String,
    pub routine_id: Option<i64>,
    pub provider: String,
    pub model: Option<String>,
    pub status: String,
    pub error: Option<String>,
    pub started_at: i64,
    /// Cron uses the scheduler's wall clock, which can differ from the viewer's.
    pub server_hour: Option<u32>,
    pub ended_at: Option<i64>,
    pub tokens_in: i64,
    pub tokens_out: i64,
    pub cost_usd: Option<f64>,
    pub tool_calls: i64,
    /// What the run replied (empty for a quiet check that found nothing), for the run log.
    pub reply: Option<String>,
    /// A task handed over by another bot: the run that asked.
    pub parent_run: Option<i64>,
    /// Where a routine's result went: "sent to telegram", "in the digest", "not sent: …" (None: nothing to send).
    pub delivered: Option<String>,
    /// In Needs you: how many times this same failure happened (one item for all of them).
    pub repeats: i64,
    /// Most recent confirmed change before a failure, for the owner's Inbox.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_change: Option<String>,
    /// In Needs you, a routine's failure: its runs in a row that failed (see `Db::routine_failed`).
    pub streak: i64,
    /// With a streak: it pauses at FAILS_PAUSE in a row (not a goal's routine, which its goal looks after).
    pub pauses: bool,
    /// Of tokens_in, read back from the prompt cache.
    pub cache_read: i64,
    /// Of tokens_in, written to the prompt cache.
    pub cache_write: i64,
    /// Tokens worked out from the text, the account didn't report them.
    pub estimated: bool,
    /// What it was asked, as one plain line (`plain_ask`): the person's message, the task handed over, or the routine's
    /// prompt. None for housekeeping, and never an incognito chat's.
    pub asked: Option<String>,
    /// A task handed over: the bot whose run asked for it (often in another chat, so not in the same list).
    pub parent_bot: Option<i64>,
}

/// Runs Mimir does for itself rather than for a request (a memory tidy-up, naming a chat, an import, checking a
/// suggestion, getting to know you): Activity tucks them away, and gives them their own share of its list.
pub const HOUSEKEEPING: &str = "('tidy','catch_up','import','check','know_me')";

/// How long `Run::asked` may be: one line in a list.
const ASKED_LEN: usize = 160;

/// What a run was asked, as one plain line (`plain_text`), cut short.
pub(crate) fn plain_ask(text: &str) -> Option<String> {
    let line = plain_text(text);
    match line.char_indices().nth(ASKED_LEN) {
        _ if line.is_empty() => None,
        Some((i, _)) => Some(format!("{}…", line[..i].trim_end())),
        None => Some(line),
    }
}

/// A message as one plain line: the person's own words without what Mimir wrapped around them (a quoted reply,
/// "[Scheduled routine #3 …]", "[Task from Scout, …]", "[By email, …]", an attached file and its text).
pub(crate) fn plain_text(text: &str) -> String {
    let mut t = crate::own_part(text.trim_start());
    while let Some(rest) = ["[Scheduled ", "[Task from ", "[Report from ", "[By email", "[Sent while "]
        .iter()
        .find(|p| t.starts_with(**p))
        .and_then(|_| t.split_once(']'))
        .map(|(_, rest)| rest.trim_start())
    {
        t = crate::own_part(rest);
    }
    // A file: the words sent with it, or else its name.
    let mut file = None;
    if let Some((said, rest)) = t.split_once("\n\n[Attached: ") {
        file = [". Its text follows", ", a scanned document:", "\n"].iter().try_fold(rest, |n, end| n.split(end).next()).map(str::trim);
        t = said;
    }
    for cut in ["\n\n[The person attached ", "<document name="] {
        t = t.split(cut).next().unwrap_or(t);
    }
    let t = t.trim();
    match file {
        Some(name) if t.is_empty() || t == "(I sent you a file.)" => format!("Sent {name}"),
        _ => t.split_whitespace().collect::<Vec<_>>().join(" "),
    }
}

/// A run in progress, as Running now lists it (`Db::running_runs`).
#[derive(Debug, Clone)]
pub struct Running {
    pub id: i64,
    pub bot_id: i64,
    pub chat_id: i64,
    pub trigger: String,
    pub routine_id: Option<i64>,
    pub started_at: i64,
    pub parent_run: Option<i64>,
    /// The person's message it answers (replies only).
    pub asked: Option<String>,
    /// Steps done so far (ticking the checklist doesn't count).
    pub tool_calls: i64,
    /// The bot whose run handed this one over (`parent_run`'s).
    pub parent_bot: Option<i64>,
}

/// A task handed to another bot that reports back later (ask_bot's `later`): pending → running → done → told.
#[derive(Debug, Clone, Default)]
pub struct Delegation {
    pub id: i64,
    /// The bot that asked, and the bot doing it.
    pub bot_id: i64,
    pub to_bot: i64,
    pub chat_id: i64,
    pub conv: i64,
    /// The asking run: the helper's run and the report-back run are linked to it.
    pub run_id: Option<i64>,
    pub task: String,
    pub unattended: bool,
    /// The asker had read outside content, or the helper did: the report-back turn starts tainted.
    pub tainted: bool,
    /// The helper's reply, or why it didn't finish (`failed`).
    pub reply: Option<String>,
    pub failed: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ToolCall {
    pub id: i64,
    pub tool: String,
    pub summary: String,
    pub decision: String,
    pub ok: bool,
    pub result: String,
    pub ts: i64,
}

/// One week of how a chat went, from the run log (no model calls): the learning trend metrics.
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct Week {
    pub start: i64,
    /// Messages the person sent.
    pub turns: i64,
    pub corrections: i64,
    pub stops: i64,
    pub denials: i64,
    pub tool_calls: i64,
    pub tool_errors: i64,
    pub accepted: i64,
    pub dismissed: i64,
    /// Corrections on a request like one corrected before: the same mistake twice, what learning should prevent.
    pub repeats: i64,
    /// "I told you…" corrections: something the bot should have remembered.
    pub forgot: i64,
    /// Memories learned without the person typing them (a bot, a tidy-up, an import) that were taken back with Undo.
    pub undone: i64,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Totals {
    pub runs: i64,
    pub errors: i64,
    pub tokens_in: i64,
    pub tokens_out: i64,
    pub cost_usd: f64,
}

/// How a run the person stopped is logged (Activity says "You stopped it").
pub const STOPPED_BY_YOU: &str = "Stopped by you";
/// The longest a run may take (a reply given every Wait, and some): one still open after this is left over from a crash.
pub const LONGEST: i64 = 3600 + 300;

/// A new run; a reply's (`trigger` 'message') counts toward the chat's goal.
const RUN_START: &str = "INSERT INTO runs(bot_id, chat_id, trigger, routine_id, provider, started_at, goal_id)
     VALUES (?1,?2,?3,?4,?5,?6,CASE WHEN ?3='message' THEN
       (SELECT id FROM goals WHERE chat_id=?2 AND status IN ('active','blocked','review')) END)";

pub(super) fn start_message(tx: &Connection, bot: i64, chat: i64, conv: i64, provider: &str, said: Option<&str>) -> Result<i64> {
    tx.execute(RUN_START, params![bot, chat, "message", None::<i64>, provider, now()])?;
    let id = tx.last_insert_rowid();
    tx.execute("UPDATE runs SET said=?2, conv=?3 WHERE id=?1", params![id, said, conv])?;
    Ok(id)
}

/// Version 22 (#243): a reply's run keeps the message it answers, as sent, and its conversation, but only while it runs
/// (once it ends the message is in the history), so a reply cut off by a restart can be owned up to where it was asked.
pub(super) fn migrate_interrupted(c: &Connection) -> Result<()> {
    for (col, ty) in [("said", "TEXT"), ("conv", "INTEGER")] {
        if !c.prepare("SELECT 1 FROM pragma_table_info('runs') WHERE name=?1")?.exists([col])? {
            c.execute_batch(&format!("ALTER TABLE runs ADD COLUMN {col} {ty}"))?;
        }
    }
    c.execute_batch(
        "CREATE TRIGGER IF NOT EXISTS runs_said_ends AFTER UPDATE OF status ON runs WHEN new.status != 'running' AND new.said IS NOT NULL
         BEGIN UPDATE runs SET said = NULL WHERE id = new.id; END;",
    )?;
    Ok(())
}

/// Version 23: the task a handed-over run does or reports back on, for Activity (`Db::run_task`).
pub(super) fn migrate_task(c: &Connection) -> Result<()> {
    if !c.prepare("SELECT 1 FROM pragma_table_info('runs') WHERE name='task'")?.exists([])? {
        c.execute_batch("ALTER TABLE runs ADD COLUMN task TEXT")?;
    }
    Ok(())
}

/// The note for a reply cut off by a restart: about when it stopped, what it was answering (in a chat app, which can't
/// offer Try again), and what it had done already, so the person can judge whether to ask again.
fn interrupted_note(said: &str, done: &[String], chat_app: bool, at: i64, now: i64) -> String {
    use crate::say::trf;
    let first = crate::own_part(said).lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("");
    let asked: String = if first.chars().count() > 80 { format!("{}…", first.chars().take(80).collect::<String>().trim_end()) } else { first.to_string() };
    let at = about(at, now);
    let note = if chat_app {
        trf("_Mimir restarted before I finished answering “{asked}”. I stopped at about {at}, so some steps may already have happened. Send it again if you still need it._", &[("at", &at), ("asked", &asked)])
    } else {
        trf("_Mimir restarted before I finished answering this. I stopped at about {at}, so some steps may already have happened._", &[("at", &at)])
    };
    format!("{note}{}", already_done(done))
}

/// "Already done:" and what a reply had done before it was cut off, five at most; nothing when it had done nothing.
pub(crate) fn already_done(done: &[String]) -> String {
    use crate::say::{tr, trf};
    if done.is_empty() {
        return String::new();
    }
    let mut lines: Vec<String> = done.iter().take(5).map(|d| format!("• {d}")).collect();
    if done.len() > 5 {
        lines.push(format!("• {}", trf("and {n} more", &[("n", &(done.len() - 5).to_string())])));
    }
    format!("\n\n{}\n{}", tr("Already done:"), lines.join("\n"))
}

/// A time on the clock, with the date when it wasn't today ("14:32", "2026-11-03 14:32": the same in every language).
fn about(t: i64, now: i64) -> String {
    use chrono::TimeZone;
    let (Some(t), Some(n)) = (chrono::Local.timestamp_opt(t, 0).single(), chrono::Local.timestamp_opt(now, 0).single()) else { return String::new() };
    t.format(if t.date_naive() == n.date_naive() { "%H:%M" } else { "%Y-%m-%d %H:%M" }).to_string()
}

/// When replies a crash or restart cut off stopped, about: the last time a reply's watch noted (`live::ALIVE_AT`),
/// never before the run started nor after now.
pub(super) fn cut_off_at(alive: Option<i64>, started: i64, now: i64) -> i64 {
    alive.unwrap_or(started).clamp(started, now.max(started))
}

/// A reply's own run cut off by Mimir, not the person, as its run log says it (`Run::error`).
pub fn cut_error(why: crate::live::Cut) -> String {
    match why {
        crate::live::Cut::Idle(s) => format!("Stopped: nothing happened for {}", minutes(s)),
        crate::live::Cut::Limit(s) => format!("Stopped at the time limit ({})", minutes(s)),
    }
}

/// A run (?1) and the helper runs under it, in SQL.
pub(super) const RUN_TREE: &str = "WITH RECURSIVE tree(id) AS (SELECT ?1 UNION SELECT r.id FROM runs r JOIN tree ON r.parent_run = tree.id)";

/// Whether a run's `error` is one of those (`cut_error`), in SQL.
pub(super) const CUT_BY_MIMIR: &str = "(error LIKE 'Stopped: nothing happened for %' OR error LIKE 'Stopped at the time limit (%')";

/// "5 min", "1 min", "40 s" (seconds below a minute: the tests' limits). Whole minutes gone by, never rounded up: at
/// 2:59 it has been 2 min, as the app's line says too.
pub fn minutes(secs: u64) -> String {
    if secs < 60 { format!("{secs} s") } else { format!("{} min", secs / 60) }
}

/// What a reply cut off before it finished says in its chat: what it had written so far (secrets hidden: redact.rs),
/// that it stopped and, when Mimir cut it off (`why`), why and what its run had already done.
pub fn cut_note(db: &Db, partial: &str, why: Option<crate::live::Cut>, run: Option<i64>) -> String {
    use crate::say::{tr, trf};
    let so_far = if partial.trim().is_empty() { String::new() } else { format!("{}\n\n", partial.trim_end()) };
    let said = match why {
        None if so_far.is_empty() => return tr("_Stopped before replying._").into(),
        None => return format!("{so_far}{}", tr("_Stopped._")),
        Some(crate::live::Cut::Idle(s)) => trf("_I stopped because nothing happened for {time}._", &[("time", &minutes(s))]),
        Some(crate::live::Cut::Limit(s)) => trf("_I stopped after {time}, the time limit for a reply._", &[("time", &minutes(s))]),
    };
    let done = run.and_then(|r| crate::receipts::changed(db, r).ok()).unwrap_or_default();
    format!("{so_far}{said}{}", already_done(&done))
}

/// What a reply's facts say about whether it's still at work (`Db::run_life`).
#[derive(Debug, Default)]
pub struct Life {
    /// The latest a tool finished, or a helper bot started, in the run or a helper's (unix seconds).
    pub last: Option<i64>,
    /// It (or a helper on its part) waits for your OK.
    pub waiting: bool,
    /// Helper bots' runs under it that are still running.
    pub helpers: Vec<i64>,
}

impl Db {
    // ---------- run log ----------

    pub fn run_start(&self, bot: i64, chat: i64, trigger: &str, routine_id: Option<i64>, provider: &str) -> Result<i64> {
        let c = self.c();
        c.execute(RUN_START, params![bot, chat, trigger, routine_id, provider, now()])?;
        Ok(c.last_insert_rowid())
    }

    /// A reply's run, keeping the message it answers as sent (`said`; None for an incognito chat, which keeps nothing)
    /// and its conversation until it ends, so a restart in between can own up to it (`note_interrupted`). `held`: the
    /// Telegram message it answers (`Core::tg_hold`), let go of in the same step: a restart before this answers it
    /// after all, and one after doesn't answer it again (it may have sent an email by then).
    pub fn run_start_message(&self, bot: i64, chat: i64, conv: i64, provider: &str, said: Option<&str>, held: Option<&str>) -> Result<i64> {
        let mut c = self.c();
        let tx = c.transaction()?;
        let id = start_message(&tx, bot, chat, conv, provider, said)?;
        if let Some(key) = held {
            tx.execute("DELETE FROM settings WHERE key=?1", [key])?;
        }
        tx.commit()?;
        Ok(id)
    }

    /// Replies Mimir stopped in the middle of (a crash, a quit, an update, a flat battery), just before
    /// `close_interrupted` closes their runs: what was asked goes into the history, and one note after it says the reply
    /// was cut off and what it had done already, so the person can judge whether to ask again. Never run again on its
    /// own: it may have sent an email or booked something. A chat app gets the note through the outbox; the message a
    /// streamed draft was posted as isn't kept, so a half-written draft stays above it. Not a reply that was saved
    /// already (the process died while sending it: the outbox has it, and its run closes as done), a guest-mode one
    /// (posted in someone else's chat), an incognito chat's (nothing is kept there), nor a bot's part of another's reply,
    /// a routine or a rehearsal (they have their own way of saying so). One transaction: a second restart finds nothing
    /// to say again.
    pub(super) fn note_interrupted(&self) -> Result<()> {
        let cut: Vec<(i64, i64, i64, i64, String, i64)> = {
            let c = self.c();
            let mut st = c.prepare(
                // A group chat's later replies in a round keep no message of their own (the first reply saved it).
                "SELECT id, bot_id, chat_id, coalesce(conv, chat_id), coalesce(said, ''), started_at FROM runs r WHERE status='running' AND trigger='message'
                   AND parent_run IS NULL AND (said IS NOT NULL OR (chat_id >= ?2 AND chat_id < ?3)) AND chat_id != ?1
                   AND NOT EXISTS(SELECT 1 FROM messages WHERE run_id = r.id)",
            )?;
            st.query_map([crate::INCOGNITO_CHAT, crate::host::GROUP_CHATS, crate::host::API_CHATS], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)))?.collect::<Result<_, _>>()?
        };
        let mut notes = vec![];
        let alive = self.setting(crate::live::ALIVE_AT)?.and_then(|v| v.parse().ok());
        for (run, bot, chat, conv, said, started) in cut {
            if self.is_guest_mode(conv) {
                continue;
            }
            // Where it was said: a Telegram topic is its chat's address and the topic's own number.
            let address = match self.chat_address(chat)? {
                Some((kind, ext)) if kind == "telegram" && conv != chat => {
                    let topic: Option<String> = self
                        .c()
                        .query_row("SELECT substr(key, length(?1) + 1) FROM settings WHERE substr(key, 1, length(?1)) = ?1 AND CAST(value AS INTEGER)=?2", params![format!("topic:{chat}:"), conv], |r| r.get(0))
                        .optional()?;
                    Some((kind, topic.map_or(ext.clone(), |t| format!("{ext}:{t}"))))
                }
                a => a,
            };
            // A comment on part of a file or card (comment.rs) was asked in the app, so it's said there only, and without
            // Try again: its rule holds for what you say next, not for the same words sent as a new message.
            let part = said.starts_with("<about_part>");
            let address = address.filter(|_| !part);
            // Masked like a reply (it goes straight to the outbox): what it quotes first, so a key isn't cut short of its shape.
            let asked = crate::redact::mask(self, &said).text;
            let at = cut_off_at(alive, started, now());
            let text = crate::redact::mask(self, &interrupted_note(&asked, &crate::receipts::changed(self, run)?, address.is_some() || part, at, now())).text;
            notes.push((run, bot, chat, conv, said, started, text, address, at));
        }
        let mut c = self.c();
        let tx = c.transaction()?;
        // A reply saved just before Mimir stopped did answer: its run is done, not cut off (the outbox has it, if it got
        // that far).
        tx.execute(
            "UPDATE runs SET status='ok', ended_at=(SELECT max(ts) FROM messages WHERE run_id=runs.id) WHERE status='running' AND trigger='message'
               AND EXISTS(SELECT 1 FROM messages WHERE run_id=runs.id)",
            [],
        )?;
        for (run, bot, chat, conv, said, started, text, address, at) in notes {
            // Saved already when it stopped, just before its reply: not twice.
            let last: Option<(String, String)> =
                tx.query_row("SELECT role, content FROM messages WHERE bot_id=?1 AND chat_id=?2 ORDER BY id DESC LIMIT 1", [bot, conv], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
            if !said.is_empty() && last.is_none_or(|(role, content)| role != "user" || content != said) {
                tx.execute("INSERT INTO messages(bot_id, chat_id, role, content, ts) VALUES (?1,?2,'user',?3,?4)", params![bot, conv, said, started])?;
            }
            // Tied to its run: the app shows what it did under the note, and offers to try again.
            tx.execute("INSERT INTO messages(bot_id, chat_id, role, content, ts, run_id) VALUES (?1,?2,'assistant',?3,?4,?5)", params![bot, conv, text, now(), run])?;
            // Not claimed by anyone: the outbox's first pass sends it (`outbox_take`).
            if let Some((kind, ext)) = address {
                tx.execute("INSERT INTO outbox(bot_id, chat_id, kind, ext, text, created_at) VALUES (?1,?2,?3,?4,?5,?6)", params![bot, chat, kind, ext, text, now()])?;
            }
            tx.execute("UPDATE runs SET status='error', error='interrupted', ended_at=?2 WHERE id=?1", [run, at])?;
        }
        tx.commit()?;
        Ok(())
    }

    /// A reply to someone other than you: it counts against their daily allowance (`Db::over_allowance`).
    pub fn run_person(&self, run: i64, person: i64) -> Result<()> {
        self.c().execute("UPDATE runs SET person=?2 WHERE id=?1", params![run, person])?;
        Ok(())
    }

    /// Everything being worked on right now, newest first: (bot, chat, trigger: message | routine | delegated | tidy …).
    /// Not runs older than the longest a turn may take: one a crash left open isn't work (it's closed at the next start).
    pub fn busy(&self) -> Result<Vec<(i64, i64, String)>> {
        let c = self.c();
        let mut st = c.prepare("SELECT bot_id, chat_id, trigger FROM runs WHERE status='running' AND started_at > ?1 ORDER BY id DESC")?;
        let v = st.query_map([now() - LONGEST], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<Result<_, _>>()?;
        Ok(v)
    }

    /// A bot's usual reply time in seconds: the middle one of its last 20 replies that ended by themselves (not a
    /// helper's part, nor one stopped, cut off or failed). None with fewer than 5 to go by.
    pub fn usual_secs(&self, bot: i64) -> Result<Option<i64>> {
        let c = self.c();
        let mut st = c.prepare(
            "SELECT ended_at - started_at FROM runs WHERE bot_id=?1 AND trigger='message' AND parent_run IS NULL AND status='ok'
               AND ended_at IS NOT NULL ORDER BY id DESC LIMIT 20",
        )?;
        let mut v: Vec<i64> = st.query_map([bot], |r| r.get(0))?.collect::<Result<_, _>>()?;
        if v.len() < 5 {
            return Ok(None);
        }
        v.sort_unstable();
        Ok(Some(v[v.len() / 2]))
    }

    /// Whether a reply is still at work, from what the run log has (`live::guard`): its tools and its helpers', which
    /// may run in another process, and what waits for your OK. `run` None (incognito): only asks with no run noted.
    pub fn run_life(&self, run: Option<i64>, bot: i64, chat: i64) -> Result<Life> {
        let c = self.c();
        let tree = RUN_TREE;
        let run = run.unwrap_or(-1);
        let last: Option<i64> = c.query_row(
            &format!("{tree} SELECT max(t) FROM (SELECT max(ts) t FROM tool_calls WHERE run_id IN tree UNION ALL SELECT max(started_at) FROM runs WHERE id IN tree AND id != ?1)"),
            [run],
            |r| r.get(0),
        )?;
        let waiting = Self::asks_until(&c, run, bot, chat)?.is_some();
        let mut st = c.prepare(&format!("{tree} SELECT id FROM runs WHERE id IN tree AND id != ?1 AND status='running'"))?;
        let helpers = st.query_map([run], |r| r.get(0))?.collect::<Result<_, _>>()?;
        Ok(Life { last, waiting, helpers })
    }

    /// When what a reply (or a helper in it) waits for your OK on runs out; None when it waits for none.
    pub fn run_asks_until(&self, run: Option<i64>, bot: i64, chat: i64) -> Result<Option<i64>> {
        Self::asks_until(&self.c(), run.unwrap_or(-1), bot, chat)
    }

    fn asks_until(c: &Connection, run: i64, bot: i64, chat: i64) -> Result<Option<i64>> {
        Ok(c.query_row(
            &format!(
                "{RUN_TREE} SELECT max(expires_at) FROM approvals WHERE status='pending' AND parked_args IS NULL AND kind != 'signing' AND expires_at > ?4
                   AND (run_id IN tree OR (run_id IS NULL AND bot_id=?2 AND chat_id=?3))"
            ),
            params![run, bot, chat, now()],
            |r| r.get(0),
        )?)
    }

    /// What started a run: message, routine, rehearsal, delegated…
    pub fn run_trigger(&self, run: i64) -> Result<Option<String>> {
        Ok(self.c().query_row("SELECT trigger FROM runs WHERE id=?1", [run], |r| r.get(0)).optional()?)
    }

    /// The routine a run is a run of.
    pub fn run_routine(&self, run: i64) -> Result<Option<i64>> {
        Ok(self.c().query_row("SELECT routine_id FROM runs WHERE id=?1", [run], |r| r.get(0)).optional()?.flatten())
    }

    /// What a rehearsal would have done (the steps it only described) and what it looked at.
    pub fn rehearsal_steps(&self, run: i64) -> Result<(Vec<String>, Vec<String>)> {
        let c = self.c();
        let mut st = c.prepare("SELECT summary, decision FROM tool_calls WHERE run_id=?1 ORDER BY id")?;
        let v: Vec<(String, String)> = st.query_map([run], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
        let (would, looked): (Vec<_>, Vec<_>) = v.into_iter().partition(|(_, d)| d == "rehearsal");
        Ok((would.into_iter().map(|w| w.0).collect(), looked.into_iter().map(|l| l.0).collect()))
    }

    /// Rehearsal history is evidence of past calls, never a list of permissions.
    pub(crate) fn last_rehearsal(&self, r: &Routine) -> Result<Option<(i64, Vec<String>)>> {
        let c = self.c();
        let Some((id, at)) = c.query_row(
            "SELECT id, started_at FROM runs WHERE trigger='rehearsal' AND routine_id=?1 AND bot_id=?2 AND chat_id=?3 AND status='ok' ORDER BY id DESC LIMIT 1",
            params![r.id, r.bot_id, r.chat_id], |row| Ok((row.get::<_, i64>(0)?, row.get(1)?)),
        ).optional()? else { return Ok(None) };
        let mut st = c.prepare("SELECT DISTINCT tool FROM tool_calls WHERE run_id=?1 ORDER BY tool")?;
        let tools = st.query_map([id], |row| row.get(0))?.collect::<Result<_, _>>()?;
        Ok(Some((at, tools)))
    }

    /// The run in progress for (bot, chat), if any.
    /// A run's (bot, chat), while it's still running.
    pub fn run_where(&self, run: i64) -> Result<Option<(i64, i64)>> {
        Ok(self.c().query_row("SELECT bot_id, chat_id FROM runs WHERE id=?1 AND status='running'", [run], |r| Ok((r.get(0)?, r.get(1)?))).optional()?)
    }

    pub fn running_run(&self, bot: i64, chat: i64) -> Result<Option<i64>> {
        Ok(self.c().query_row("SELECT id FROM runs WHERE bot_id=?1 AND chat_id=?2 AND status='running' ORDER BY id DESC LIMIT 1", [bot, chat], |r| r.get(0)).optional()?)
    }

    /// The user stopped a reply: close its run, and deny anything it was still waiting on.
    /// Stop the reply in progress (`asked`: what it was answering; recorded as a signal for the tidy-up).
    pub fn run_stop(&self, bot: i64, chat: i64, asked: &str) -> Result<()> {
        self.signal_add(bot, chat, "stopped", asked)?;
        let c = self.c();
        c.execute("UPDATE runs SET status='error', error='Stopped by you', ended_at=?3 WHERE bot_id=?1 AND chat_id=?2 AND status='running'", params![bot, chat, now()])?;
        c.execute("UPDATE approvals SET status='denied' WHERE bot_id=?1 AND chat_id=?2 AND status='pending' AND parked_args IS NULL", [bot, chat])?;
        Ok(())
    }

    /// Close the runs a stopped reply left unfinished and deny their pending requests.
    /// When you stop it, approvals with no run noted (older tool processes) still go by chat. `why`: Mimir cut it off
    /// (its time limit, nothing happening), so it's logged as that, isn't a sign for the tidy-up that you stop such
    /// replies, and turns down only what its own runs asked: a card in the chat from something else (a routine, a
    /// sign-in) is yours to answer.
    pub fn run_stop_runs(&self, bot: i64, chat: i64, asked: &str, runs: &[i64], why: Option<crate::live::Cut>) -> Result<()> {
        let error = why.map_or_else(|| STOPPED_BY_YOU.to_string(), cut_error);
        if why.is_none() {
            self.signal_add(bot, chat, "stopped", asked)?;
        }
        let mut conn = self.c();
        let c = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        // A CLI's MCP subprocess can't record its helpers in the host's ReplyEnd. Follow their parent
        // links across chats. The reply task has already exited, so any still-live host task is an
        // independent hand-off (ask_bot with later=true), and its entire branch should keep going.
        let mut stopped = runs.to_vec();
        {
            let mut helpers = c.prepare("SELECT id FROM runs WHERE parent_run=?1 AND trigger='delegated' AND status='running'")?;
            let mut next = 0;
            while next < stopped.len() {
                for id in helpers.query_map([stopped[next]], |row| row.get::<_, i64>(0))? {
                    let id = id?;
                    if !stopped.contains(&id) && crate::live::run_task(id).is_none() {
                        stopped.push(id);
                    }
                }
                next += 1;
            }
        }
        let at = now();
        for r in stopped {
            c.execute("UPDATE runs SET status='error', error=?3, ended_at=?2 WHERE id=?1 AND status='running'", params![r, at, error])?;
            c.execute("UPDATE approvals SET status='denied' WHERE run_id=?1 AND status='pending' AND parked_args IS NULL", [r])?;
        }
        if why.is_none() {
            c.execute("UPDATE approvals SET status='denied' WHERE bot_id=?1 AND chat_id=?2 AND run_id IS NULL AND status='pending' AND parked_args IS NULL", [bot, chat])?;
        }
        c.commit()?;
        Ok(())
    }

    /// Runs in progress started since `since`, oldest first, for Running now. Never an incognito chat's.
    pub fn running_runs(&self, since: i64) -> Result<Vec<Running>> {
        let c = self.c();
        let mut st = c.prepare(&format!(
            "SELECT r.id, r.bot_id, r.chat_id, r.trigger, r.routine_id, r.started_at, r.parent_run, r.asked,
                    (SELECT count(*) FROM tool_calls t WHERE t.run_id = r.id AND t.tool != 'progress_set'),
                    (SELECT p.bot_id FROM runs p WHERE p.id = r.parent_run)
             FROM runs r WHERE r.status='running' AND r.person IS NULL AND {} AND r.started_at > ?2 ORDER BY r.id",
            super::today::OWN_CHATS,
        ))?;
        let v = st
            .query_map(params![crate::INCOGNITO_CHAT, since], |r| {
                Ok(Running {
                    id: r.get(0)?,
                    bot_id: r.get(1)?,
                    chat_id: r.get(2)?,
                    trigger: r.get(3)?,
                    routine_id: r.get(4)?,
                    started_at: r.get(5)?,
                    parent_run: r.get(6)?,
                    asked: r.get(7)?,
                    tool_calls: r.get(8)?,
                    parent_bot: r.get(9)?,
                })
            })?
            .collect::<Result<_, _>>()?;
        Ok(v)
    }

    /// The small preview on Today never needs tool outputs or the whole history.
    pub(crate) fn run_recent_steps(&self, run: i64) -> Result<Vec<(i64, String, bool, String)>> {
        let c = self.c();
        let mut st = c.prepare(
            "SELECT id, summary, ok, decision FROM tool_calls WHERE run_id=?1 AND tool != 'progress_set' ORDER BY id DESC LIMIT 3",
        )?;
        let mut out = st.query_map([run], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?.collect::<Result<Vec<_>, _>>()?;
        out.reverse();
        Ok(out)
    }

    /// A run's asking run, if another bot's run handed it over.
    pub fn run_parent(&self, run: i64) -> Result<Option<i64>> {
        Ok(self.c().query_row("SELECT parent_run FROM runs WHERE id=?1", [run], |r| r.get(0)).optional()?.flatten())
    }

    /// What a run in progress is waiting for you to decide: (approval id, tool, summary, kind), oldest first. Not
    /// a parked one (a routine's ask that waits in Needs you after it ends) or a sign-in being signed.
    pub fn run_waiting(&self, run: i64) -> Result<Vec<(i64, String, String, String)>> {
        let c = self.c();
        let mut st = c.prepare(
            "SELECT id, tool, summary, kind FROM approvals WHERE run_id=?1 AND status='pending' AND parked_args IS NULL
               AND kind != 'signing' AND expires_at > ?2 ORDER BY id",
        )?;
        let v = st.query_map(params![run, now()], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?.collect::<Result<_, _>>()?;
        Ok(v)
    }

    /// Tasks a run handed to other bots to report back later, still to do or being done: (to bot, task, status).
    pub fn run_handed(&self, run: i64) -> Result<Vec<(i64, String, String)>> {
        let c = self.c();
        let mut st = c.prepare("SELECT to_bot, task, status FROM delegations WHERE run_id=?1 AND status IN ('pending','running') ORDER BY id")?;
        let v = st.query_map([run], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<Result<_, _>>()?;
        Ok(v)
    }

    /// A handed-over task under `parent` was cut off (its goal was paused or removed): its run ends, stopped.
    pub fn run_stopped_under(&self, parent: i64) -> Result<()> {
        self.c().execute("UPDATE runs SET status='error', error='Stopped by you', ended_at=?2 WHERE parent_run=?1 AND status='running'", params![parent, now()])?;
        Ok(())
    }

    /// The task a handed-over run does, or reports back on: what Activity shows it was asked. Not `asked`, which is only
    /// ever the person's own words (a tool trusts it as theirs).
    pub fn run_task(&self, run: i64, task: &str) -> Result<()> {
        self.c().execute("UPDATE runs SET task=?2 WHERE id=?1", params![run, task])?;
        Ok(())
    }

    pub fn run_asked(&self, run: i64, text: &str) -> Result<()> {
        self.c().execute("UPDATE runs SET asked=?2 WHERE id=?1", params![run, text])?;
        Ok(())
    }

    /// The person's message a run answers; None for routines and tasks from other bots.
    pub fn asked(&self, run: i64) -> Result<Option<String>> {
        Ok(self.c().query_row("SELECT asked FROM runs WHERE id=?1", [run], |r| r.get(0)).optional()?.flatten())
    }

    /// What a run was asked to do: the person's message, or the routine's prompt.
    pub fn brief(&self, run: i64) -> Result<Option<String>> {
        let sql = "SELECT COALESCE(r.asked, (SELECT prompt FROM routines WHERE id=r.routine_id)) FROM runs r WHERE r.id=?1";
        Ok(self.c().query_row(sql, [run], |r| r.get(0)).optional()?.flatten())
    }

    pub fn run_recalled(&self, run: i64, ids: &[i64]) -> Result<()> {
        let list = ids.iter().map(i64::to_string).collect::<Vec<_>>().join(",");
        self.c().execute("UPDATE runs SET recalled=?2 WHERE id=?1", params![run, list])?;
        Ok(())
    }

    /// What a run drew on (under each reply in the app, and `/why` in the messaging apps).
    pub fn run_used(&self, run: i64) -> Result<Used> {
        let c = self.c();
        let (chat, recalled): (i64, Option<String>) = c.query_row("SELECT chat_id, recalled FROM runs WHERE id=?1", [run], |r| Ok((r.get(0)?, r.get(1)?))).optional()?.unwrap_or((0, None));
        let mut memories = vec![];
        // Only the run's own chat's (as when blaming a reply).
        let mut st = c.prepare("SELECT id, type, title, body, superseded_by IS NOT NULL, invalid, created_at, origin, for_bot, tainted FROM entries WHERE id=?1 AND scope=?2")?;
        for id in recalled.unwrap_or_default().split(',').filter_map(|s| s.parse::<i64>().ok()) {
            if let Some(m) = st
                .query_row(params![id, format!("chat:{chat}")], |r| {
                    let status = if r.get::<_, bool>(5)? { "forgotten" } else if r.get::<_, bool>(4)? { "superseded" } else { "active" };
                    Ok(UsedMemory {
                        id: r.get(0)?, kind: r.get(1)?, title: r.get(2)?, body: r.get(3)?, status,
                        created_at: r.get(6)?, origin: r.get(7)?, for_bot: r.get(8)?, tainted: r.get(9)?,
                    })
                })
                .optional()?
            {
                memories.push(m);
            }
        }
        let skills = c
            .prepare("SELECT DISTINCT s.id, s.name FROM skill_uses u JOIN skills s ON s.id = u.skill_id WHERE u.run_id=?1 ORDER BY s.id")?
            .query_map([run], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_, _>>()?;
        let pages = c
            .prepare("SELECT summary FROM tool_calls WHERE run_id=?1 AND ok=1 AND tool IN ('web_fetch', 'browser__browser_navigate', 'computer_open') ORDER BY id")?
            .query_map([run], |r| r.get(0))?
            .collect::<Result<_, _>>()?;
        Ok(Used { memories, skills, pages })
    }

    /// `/why`: what this bot's last reply in the chat drew on.
    pub fn last_reply_used(&self, bot: i64, chat: i64) -> Result<Option<Used>> {
        let run: Option<i64> = self
            .c()
            .query_row("SELECT run_id FROM messages WHERE bot_id=?1 AND chat_id=?2 AND role='assistant' ORDER BY id DESC LIMIT 1", [bot, chat], |r| r.get(0))
            .optional()?
            .flatten();
        run.map(|r| self.run_used(r)).transpose()
    }

    /// The person corrected the bot's last reply here: count it against the memories that reply recalled.
    /// `said`: the correction itself. Besides the memories recalled for the reply, preferences in the standing
    /// instructions that it's about (they shape every reply, so they never show up as "recalled") get a misstep too.
    /// `conv`: the conversation the reply was in (`ToolCtx::conv`).
    pub fn blame_last_reply(&self, bot: i64, chat: i64, conv: i64, said: &str) -> Result<usize> {
        let c = self.c();
        let recalled: Option<String> = c
            .query_row(
                "SELECT r.recalled FROM messages m JOIN runs r ON r.id = m.run_id
                 WHERE m.bot_id=?1 AND m.chat_id=?2 AND m.role='assistant' ORDER BY m.id DESC LIMIT 1",
                [bot, conv],
                |r| r.get(0),
            )
            .optional()?
            .flatten();
        let mut n = 0;
        let mut blamed: Vec<i64> = recalled.unwrap_or_default().split(',').filter_map(|s| s.parse::<i64>().ok()).collect();
        for id in &blamed {
            n += c.execute("UPDATE entries SET missteps = missteps + 1 WHERE id=?1 AND scope=?2", params![id, format!("chat:{chat}")])?;
        }
        // Words that say what the correction is about (not "please", "that", "your"…).
        // ponytail: word overlap; a wrong match only adds a misstep the tidy-up weighs, and you accept any change
        let words = |s: &str| -> std::collections::HashSet<String> {
            const FILLER: [&str; 24] = [
                "that", "this", "with", "from", "your", "please", "don't", "dont", "just", "like", "what", "when", "then", "than",
                "they", "them", "have", "about", "always", "never", "instead", "should", "would", "said",
            ];
            s.split(|ch: char| !ch.is_alphanumeric() && ch != '\'').map(str::to_lowercase).filter(|w| w.chars().count() > 3 && !FILLER.contains(&w.as_str())).collect()
        };
        let about = words(said);
        let mut st = c.prepare(
            "SELECT id, title, body FROM entries WHERE scope=?1 AND type='convention' AND superseded_by IS NULL AND invalid=0 AND background=0 AND tainted=0",
        )?;
        let hits: Vec<i64> = st
            .query_map([format!("chat:{chat}")], |r| Ok((r.get::<_, i64>(0)?, format!("{} {}", r.get::<_, String>(1)?, r.get::<_, String>(2)?))))?
            .filter_map(|r| r.ok())
            .filter(|(id, text)| !blamed.contains(id) && !words(text).is_disjoint(&about))
            .map(|(id, _)| id)
            .take(3)
            .collect();
        for id in hits {
            n += c.execute("UPDATE entries SET missteps = missteps + 1 WHERE id=?1", [id])?;
            blamed.push(id);
        }
        Ok(n)
    }

    pub fn signal_add(&self, bot: i64, chat: i64, kind: &str, detail: &str) -> Result<()> {
        self.c().execute(
            "INSERT INTO signals(bot_id, chat_id, kind, detail, ts) VALUES (?1,?2,?3,?4,?5)",
            params![bot, chat, kind, crate::tools::truncate(detail, 600), now()],
        )?;
        Ok(())
    }

    /// (kind, detail) of a chat's signals since `since`, oldest first.
    pub fn signals_since(&self, chat: i64, since: i64) -> Result<Vec<(String, String)>> {
        let c = self.c();
        let mut st = c.prepare("SELECT kind, detail FROM signals WHERE chat_id=?1 AND ts > ?2 ORDER BY id LIMIT 30")?;
        let v = st.query_map([chat, since], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
        Ok(v)
    }

    /// Corrections, stops and denials since `since`: how much new evidence a tidy-up would have.
    pub fn signal_count(&self, chat: i64, since: i64) -> Result<i64> {
        Ok(self.c().query_row("SELECT count(*) FROM signals WHERE chat_id=?1 AND ts > ?2", [chat, since], |r| r.get(0))?)
    }

    pub fn run_reply(&self, id: i64, text: &str) -> Result<()> {
        // Each chart as its one line: the run log is cut to a length, and read short (a phone, Today, the briefing).
        self.c().execute("UPDATE runs SET reply=?2 WHERE id=?1", params![id, crate::tools::truncate(&crate::chart::words(text), 4000)])?;
        Ok(())
    }

    pub fn run_finish(&self, id: i64, outcome: Result<&Usage, &str>) -> Result<()> {
        let c = self.c();
        // A subprocess waking up on a denied request mustn't overwrite the host's Stop.
        match outcome {
            Ok(u) => c.execute(
                "UPDATE runs SET status='ok', ended_at=?2, model=?3, tokens_in=?4, tokens_out=?5, cost_usd=?6, cache_read=?7, estimated=?8, cache_write=?9 WHERE id=?1 AND status='running'",
                params![id, now(), u.model, u.tokens_in, u.tokens_out, u.cost_usd, u.cache_read, u.estimated, u.cache_write],
            )?,
            Err(e) => c.execute("UPDATE runs SET status='error', ended_at=?2, error=?3 WHERE id=?1 AND status='running'", params![id, now(), e])?,
        };
        // An approved plan only lasts for its run, and so does its hold on the computer and its files and charts to send.
        c.execute("DELETE FROM settings WHERE key IN (?1, ?2, ?3)", [format!("plan:{id}"), format!("outbox:{id}"), crate::chart::key(id)])?;
        c.execute("DELETE FROM settings WHERE key = 'computer_lease' AND json_extract(value, '$.who') = ?1", [format!("run:{id}")])?;
        Ok(())
    }

    /// Newest first. chat = None for all chats.
    pub fn runs(&self, chat: Option<i64>, limit: usize) -> Result<Vec<Run>> {
        self.runs_where(chat, None, limit)
    }

    /// The runs another bot did for this one (tasks it handed over), oldest first.
    pub fn child_runs(&self, parent: i64) -> Result<Vec<Run>> {
        let mut v = self.runs_where(None, Some(parent), 20)?;
        v.reverse();
        Ok(v)
    }

    pub fn run_set_parent(&self, run: i64, parent: i64) -> Result<()> {
        self.c().execute("UPDATE runs SET parent_run=?2 WHERE id=?1", [run, parent])?;
        Ok(())
    }

    pub fn delegation_add(&self, d: &Delegation) -> Result<i64> {
        let c = self.c();
        c.execute(
            "INSERT INTO delegations(bot_id, to_bot, chat_id, conv, run_id, task, unattended, tainted, created_at) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)",
            params![d.bot_id, d.to_bot, d.chat_id, d.conv, d.run_id, d.task, d.unattended, d.tainted, now()],
        )?;
        Ok(c.last_insert_rowid())
    }

    /// The tasks this bot handed over that are at `status`, oldest first.
    pub fn delegations(&self, bot: i64, status: &str) -> Result<Vec<Delegation>> {
        let c = self.c();
        let mut st = c.prepare("SELECT id, bot_id, to_bot, chat_id, conv, run_id, task, unattended, tainted, reply, failed FROM delegations WHERE bot_id=?1 AND status=?2 ORDER BY id")?;
        let v = st
            .query_map(params![bot, status], |r| {
                Ok(Delegation {
                    id: r.get(0)?,
                    bot_id: r.get(1)?,
                    to_bot: r.get(2)?,
                    chat_id: r.get(3)?,
                    conv: r.get(4)?,
                    run_id: r.get(5)?,
                    task: r.get(6)?,
                    unattended: r.get(7)?,
                    tainted: r.get(8)?,
                    reply: r.get(9)?,
                    failed: r.get(10)?,
                })
            })?
            .collect::<Result<_, _>>()?;
        Ok(v)
    }

    pub fn delegation_status(&self, id: i64, status: &str) -> Result<()> {
        self.c().execute("UPDATE delegations SET status=?2 WHERE id=?1", params![id, status])?;
        Ok(())
    }

    /// The helper finished (or failed): what it said waits for the bot that asked to tell the person. Not one its
    /// goal stopped meanwhile.
    pub fn delegation_done(&self, id: i64, reply: &str, failed: bool, tainted: bool) -> Result<()> {
        self.c().execute(
            "UPDATE delegations SET status='done', reply=?2, failed=?3, tainted = tainted OR ?4 WHERE id=?1 AND status='running'",
            params![id, crate::tools::truncate(&crate::chart::for_bot(reply), 8000), failed, tainted],
        )?;
        Ok(())
    }

    fn runs_where(&self, chat: Option<i64>, parent: Option<i64>, limit: usize) -> Result<Vec<Run>> {
        self.query_runs("(?1 IS NULL OR r.chat_id = ?1) AND (?3 IS NULL OR r.parent_run = ?3) ORDER BY r.id DESC LIMIT ?2", params![chat, limit as i64, parent])
    }

    /// A chat's Activity, newest first: its last 200 runs for a request and, apart, its last 50 housekeeping runs, so
    /// a chat that tidies often still shows what was asked. Keep a link to a particular run useful even after a busy
    /// chat has pushed it off the first page.
    pub(crate) fn activity(&self, chat: i64, target: Option<i64>) -> Result<Vec<Run>> {
        let mut rows = self.query_runs(&format!("r.chat_id = ?1 AND r.trigger NOT IN {HOUSEKEEPING} ORDER BY r.id DESC LIMIT 200"), [chat])?;
        rows.extend(self.query_runs(&format!("r.chat_id = ?1 AND r.trigger IN {HOUSEKEEPING} ORDER BY r.id DESC LIMIT 50"), [chat])?);
        if let Some(id) = target && !rows.iter().any(|r| r.id == id) {
            rows.extend(self.query_runs("r.chat_id = ?1 AND r.id = ?2", [chat, id])?);
        }
        rows.sort_by_key(|r| std::cmp::Reverse(r.id));
        Ok(rows)
    }

    pub(super) fn query_runs(&self, filter: &str, args: impl rusqlite::Params) -> Result<Vec<Run>> {
        let c = self.c();
        let mut st = c.prepare(&format!(
            "SELECT r.id, r.chat_id, r.trigger, r.routine_id, r.provider, r.model, r.status, r.error, r.started_at, r.ended_at,
                    r.tokens_in, r.tokens_out, r.cost_usd, (SELECT count(*) FROM tool_calls t WHERE t.run_id = r.id), r.bot_id, r.reply, r.parent_run, r.delivered, r.cache_read, r.estimated, r.cache_write,
                    CASE WHEN r.chat_id != {incognito} THEN substr(COALESCE(r.asked, r.task, (SELECT prompt FROM routines WHERE id = r.routine_id)), 1, 20000) END,
                    (SELECT p.bot_id FROM runs p WHERE p.id = r.parent_run)
             FROM runs r WHERE {filter}",
            incognito = crate::INCOGNITO_CHAT,
        ))?;
        let v = st
            .query_map(args, |r| {
                Ok(Run {
                    id: r.get(0)?,
                    chat_id: r.get(1)?,
                    trigger: r.get(2)?,
                    routine_id: r.get(3)?,
                    provider: r.get(4)?,
                    model: r.get(5)?,
                    status: r.get(6)?,
                    error: r.get(7)?,
                    started_at: r.get(8)?,
                    server_hour: Local.timestamp_opt(r.get(8)?, 0).single().map(|t| chrono::Timelike::hour(&t)),
                    ended_at: r.get(9)?,
                    tokens_in: r.get(10)?,
                    tokens_out: r.get(11)?,
                    cost_usd: r.get(12)?,
                    tool_calls: r.get(13)?,
                    bot_id: r.get(14)?,
                    reply: r.get(15)?,
                    parent_run: r.get(16)?,
                    delivered: r.get(17)?,
                    repeats: 1,
                    last_change: None,
                    streak: 0,
                    pauses: false,
                    cache_read: r.get(18)?,
                    estimated: r.get(19)?,
                    cache_write: r.get(20)?,
                    asked: r.get::<_, Option<String>>(21)?.as_deref().and_then(plain_ask),
                    parent_bot: r.get(22)?,
                })
            })?
            .collect::<Result<_, _>>()?;
        Ok(v)
    }

    pub fn run_totals(&self, chat: Option<i64>, since: i64) -> Result<Totals> {
        Ok(self.c().query_row(
            "SELECT count(*), coalesce(sum(status='error'),0), coalesce(sum(tokens_in),0), coalesce(sum(tokens_out),0), coalesce(sum(cost_usd),0)
             FROM runs WHERE (?1 IS NULL OR chat_id = ?1) AND started_at >= ?2 AND status NOT IN ('missed','unchanged')",
            params![chat, since],
            |r| Ok(Totals { runs: r.get(0)?, errors: r.get(1)?, tokens_in: r.get(2)?, tokens_out: r.get(3)?, cost_usd: r.get(4)? }),
        )?)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn tool_call_log(&self, run: Option<i64>, chat: i64, tool: &str, summary: &str, decision: &str, ok: bool, result: &str) -> Result<()> {
        self.c().execute(
            "INSERT INTO tool_calls(run_id, chat_id, tool, summary, decision, ok, result, ts, goal_id)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,CASE WHEN ?1 IS NULL THEN
               (SELECT id FROM goals WHERE chat_id=?2 AND status IN ('active','blocked','review'))
               ELSE (SELECT goal_id FROM runs WHERE id=?1) END)",
            params![run, chat, tool, summary, decision, ok, result, now()],
        )?;
        Ok(())
    }

    /// The chat can move on while a parked call waits. Keep its original run and goal, including no goal.
    pub(crate) fn log_parked_result(&self, a: &Approval, ok: bool, result: &str) -> Result<()> {
        self.c().execute(
            "INSERT INTO tool_calls(run_id, chat_id, tool, summary, decision, ok, result, ts, goal_id)
             SELECT run_id, chat_id, tool, summary, 'approved later', ?2, ?3, ?4, goal_id FROM approvals WHERE id=?1",
            params![a.id, ok, result, now()],
        )?;
        Ok(())
    }

    /// Failed or refused tool calls for a chat since `since` (tidy-up evidence).
    pub fn failed_tool_calls(&self, chat: i64, since: i64) -> Result<Vec<ToolCall>> {
        let c = self.c();
        let mut st = c.prepare(
            "SELECT id, tool, summary, decision, ok, result, ts FROM tool_calls WHERE chat_id=?1 AND ts > ?2 AND ok = 0 ORDER BY id DESC LIMIT 30",
        )?;
        let v = st
            .query_map([chat, since], |r| {
                Ok(ToolCall { id: r.get(0)?, tool: r.get(1)?, summary: r.get(2)?, decision: r.get(3)?, ok: r.get(4)?, result: r.get(5)?, ts: r.get(6)? })
            })?
            .collect::<Result<_, _>>()?;
        Ok(v)
    }

    /// Every tool call in a chat since `ts` (any run, a handed-over task's too), oldest first.
    pub fn tool_calls_since(&self, chat: i64, ts: i64) -> Result<Vec<ToolCall>> {
        let c = self.c();
        let mut st = c.prepare("SELECT id, tool, summary, decision, ok, result, ts FROM tool_calls WHERE chat_id=?1 AND ts >= ?2 ORDER BY id")?;
        let v = st
            .query_map(params![chat, ts], |r| {
                Ok(ToolCall { id: r.get(0)?, tool: r.get(1)?, summary: r.get(2)?, decision: r.get(3)?, ok: r.get(4)?, result: r.get(5)?, ts: r.get(6)? })
            })?
            .collect::<Result<_, _>>()?;
        Ok(v)
    }

    pub fn tool_calls(&self, run: i64) -> Result<Vec<ToolCall>> {
        self.calls_for_run(run, None)
    }

    pub(super) fn calls_for_run(&self, run: i64, goal: Option<i64>) -> Result<Vec<ToolCall>> {
        let c = self.c();
        let mut st = c.prepare("SELECT id, tool, summary, decision, ok, result, ts FROM tool_calls WHERE run_id=?1 AND (?2 IS NULL OR goal_id=?2) ORDER BY id")?;
        let v = st
            .query_map(params![run, goal], |r| {
                Ok(ToolCall { id: r.get(0)?, tool: r.get(1)?, summary: r.get(2)?, decision: r.get(3)?, ok: r.get(4)?, result: r.get(5)?, ts: r.get(6)? })
            })?
            .collect::<Result<_, _>>()?;
        Ok(v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::live::Cut;

    fn db() -> Db {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let p = std::env::temp_dir().join(format!("mimir-runs-{}-{n}.db", std::process::id()));
        let _ = std::fs::remove_file(&p);
        Db::open(&p).unwrap()
    }

    #[test]
    fn clearing_history_releases_comment_bindings_before_reusing_run_ids() -> Result<()> {
        let d = db();
        let old = d.start_local(1, "test", "change this part", crate::LocalStart::Direct)?;
        let key = format!("comment_run:{old}");
        d.set_setting(&key, "123")?;
        d.chat_history_clear(0)?;
        assert!(d.setting(&key)?.is_some(), "an active run still obeys its restriction");
        d.run_finish(old, Ok(&Usage::default()))?;
        d.chat_history_clear(0)?;
        let new = d.start_local(1, "test", "unrelated request", crate::LocalStart::Direct)?;
        assert_eq!(old, new);
        assert!(d.setting(&key)?.is_none());
        Ok(())
    }

    #[test]
    fn recovery_shows_only_confirmed_changes_in_the_private_app_chat() -> Result<()> {
        let d = db();
        for chat in [0, 123] {
            let r = d.run_start(1, chat, "message", None, "test")?;
            d.tool_call_log(Some(r), chat, "email_send", "Send an email to Ada", "allow", true, "sent")?;
            d.tool_call_log(Some(r), chat, "email_send", "Send an email to Bea", "deny", false, "refused")?;
            d.run_finish(r, Err("later step failed"))?;
        }
        let failed = d.runs_failed(0)?;
        assert_eq!(failed.len(), 2);
        assert!(failed[0].last_change.is_none());
        assert_eq!(failed[1].last_change.as_deref(), Some("Sent an email to Ada"));
        Ok(())
    }

    #[test]
    fn followups_are_scoped_editable_and_claimed_with_the_next_turn() -> Result<()> {
        use crate::LocalStart::{Direct, Queued};
        let d = db();
        let r = d.start_local(1, "test", "compare", Direct)?;
        let slot = d.followup(1)?.unwrap();
        assert_eq!(slot.run_id, r);
        assert!(d.update_followup(2, &slot.revision, "wrong bot", false).is_err());
        d.update_followup(1, &slot.revision, "first", false)?;
        assert!(d.update_followup(1, &slot.revision, "replay", false).is_err());
        let edit = d.followup(1)?.unwrap();
        d.update_followup(1, &edit.revision, "edited", true)?;
        let held = d.followup(1)?.unwrap();
        let claim = |revision: &str, automatic_after| d.start_local(1, "test", "edited", Queued { revision: revision.into(), automatic_after });
        assert!(claim(&held.revision, None).is_err(), "still running");
        d.run_reply(r, "result")?;
        d.log(1, 0, "assistant", "result", Some(r))?;
        d.run_finish(r, Ok(&Usage::default()))?;
        assert!(claim(&held.revision, Some(r)).is_err(), "editing");
        d.update_followup(1, &held.revision, "edited", false)?;
        let ready = d.followup(1)?.unwrap();
        assert!(claim(&ready.revision, Some(r + 1)).is_err(), "another worker");
        let next = claim(&ready.revision, Some(r))?;
        assert_ne!(next, r);
        d.run_finish(next, Ok(&Usage::default()))?;
        assert!(claim(&ready.revision, None).is_err(), "already sent");
        assert!(d.followup(1)?.is_none());
        Ok(())
    }

    #[test]
    fn followups_check_delegated_actions_even_when_the_helper_answers() -> Result<()> {
        use crate::LocalStart::{Direct, Queued};
        for (depth, ok) in [(1, false), (2, false), (2, true)] {
            let d = db();
            let root = d.start_local(1, "test", "ask a helper", Direct)?;
            d.update_followup(1, &d.followup(1)?.unwrap().revision, "next", false)?;
            let mut runs = vec![root];
            let mut parent = root;
            for i in 0..depth {
                let child = d.run_start(2 + i, 0, "delegated", None, "test")?;
                d.run_set_parent(child, parent)?;
                d.tool_call_log(Some(parent), 0, "ask_bot", "Ask a helper", "allow", true, "answered")?;
                runs.push(child);
                parent = child;
            }
            d.tool_call_log(Some(parent), 0, "email_send", "Send email", "allow", ok, if ok { "sent" } else { "uncertain" })?;
            // A failed call in a separate conversation must not hold up a successful delegation.
            let unrelated = d.run_start(2, 8, "message", None, "test")?;
            d.tool_call_log(Some(unrelated), 8, "email_send", "Send email", "allow", false, "uncertain")?;
            d.run_finish(unrelated, Ok(&Usage::default()))?;
            for run in runs.into_iter().rev() {
                d.run_reply(run, "result")?;
                d.run_finish(run, Ok(&Usage::default()))?;
            }
            d.log(1, 0, "assistant", "result", Some(root))?;
            let slot = d.followup(1)?.unwrap();
            let claim = |automatic_after| d.start_local(1, "test", "next", Queued { revision: slot.revision.clone(), automatic_after });
            if ok {
                claim(Some(root))?;
            } else {
                assert!(claim(Some(root)).is_err(), "failed action at depth {depth}");
                assert_eq!(d.followup(1)?.unwrap().text, "next");
                claim(None)?;
            }
        }
        Ok(())
    }

    #[test]
    fn uncertain_or_interrupted_followups_require_a_person_and_never_cross_a_reset() -> Result<()> {
        use crate::LocalStart::{Direct, Queued};
        let d = db();
        let r = d.start_local(1, "test", "first", Direct)?;
        d.update_followup(1, &d.followup(1)?.unwrap().revision, "second", false)?;
        let token = d.followup(1)?.unwrap().revision;
        let send = |automatic_after| d.start_local(1, "test", "second", Queued { revision: token.clone(), automatic_after });
        d.run_finish(r, Ok(&Usage::default()))?;
        assert!(send(Some(r)).is_err(), "no saved result");
        let approval = d.approval_create(1, 0, "email_send", "send?", 300, "rule", None)?;
        assert!(send(None).is_err(), "pending decision");
        d.approval_decide(approval, false, None)?;
        let next = send(None)?;
        d.update_followup(1, &d.followup(1)?.unwrap().revision, "third", false)?;
        d.run_finish(next, Err("Stopped by you"))?;
        let pending = d.followup(1)?.unwrap();
        assert!(!pending.running);
        let resume = |automatic_after| d.start_local(1, "test", "third", Queued { revision: pending.revision.clone(), automatic_after });
        assert!(resume(Some(next)).is_err());
        d.set_session(1, 0, None)?;
        assert!(resume(None).is_err());
        assert!(d.followup(1)?.is_none());
        d.start_local(1, "test", "fourth", Direct)?;
        d.update_followup(1, &d.followup(1)?.unwrap().revision, "remove me", false)?;
        d.chat_history_clear(0)?;
        assert!(d.followup(1)?.is_none());
        Ok(())
    }

    #[test]
    fn a_bots_usual_reply_time_is_the_middle_of_its_own_finished_replies() {
        let d = db();
        let took = |bot: i64, trigger: &str, secs: i64, status: &str| {
            let r = d.run_start(bot, 0, trigger, None, "test").unwrap();
            d.c().execute("UPDATE runs SET started_at=started_at-?2, ended_at=started_at, status=?3 WHERE id=?1", params![r, secs, status]).unwrap();
            r
        };
        for s in [10, 20, 30, 40] {
            took(1, "message", s, "ok");
        }
        assert_eq!(d.usual_secs(1).unwrap(), None, "four aren't enough to tell");
        // None of these count: a stopped or failed reply, a routine, a helper's part, one still running.
        took(1, "message", 900, "error");
        took(1, "routine", 900, "ok");
        let part = took(1, "message", 900, "ok");
        d.c().execute("UPDATE runs SET parent_run=1 WHERE id=?1", [part]).unwrap();
        d.run_start(1, 0, "message", None, "test").unwrap();
        took(2, "message", 900, "ok");
        assert_eq!(d.usual_secs(1).unwrap(), None);
        took(1, "message", 50, "ok");
        assert_eq!(d.usual_secs(1).unwrap(), Some(30));
    }

    #[test]
    fn mimir_cutting_a_reply_off_says_why_and_isnt_taken_for_you_stopping_it() {
        let d = db();
        let since = now() - 1;
        let (by_you, idle, limit) = (d.run_start(1, 5, "message", None, "test").unwrap(), d.run_start(1, 6, "message", None, "test").unwrap(), d.run_start(1, 7, "message", None, "test").unwrap());
        let ask = d.approval_for_run(1, 6, "email_send", "Send it?", 600, "tool", None, Some(idle)).unwrap();
        // Cards with no run noted: what you stop takes its chat's along; what Mimir stops leaves them for you.
        let (yours, not_its) = (d.approval_create(1, 5, "email_send", "Send it?", 600, "tool", None).unwrap(), d.approval_create(1, 7, "browser_signin", "Sign in", 600, "signin", None).unwrap());
        d.run_stop_runs(1, 5, "book padel", &[by_you], None).unwrap();
        d.run_stop_runs(1, 6, "book padel", &[idle], Some(Cut::Idle(300))).unwrap();
        d.run_stop_runs(1, 7, "book padel", &[limit], Some(Cut::Limit(1200))).unwrap();
        let error = |id: i64| d.runs(None, 10).unwrap().into_iter().find(|r| r.id == id).unwrap().error;
        assert_eq!(error(by_you).as_deref(), Some(STOPPED_BY_YOU));
        assert_eq!(error(idle).as_deref(), Some("Stopped: nothing happened for 5 min"));
        assert_eq!(error(limit).as_deref(), Some("Stopped at the time limit (20 min)"));
        assert_eq!(d.approval_status(ask).unwrap(), "denied", "what it waited on is turned down as before");
        assert_eq!((d.approval_status(yours).unwrap().as_str(), d.approval_status(not_its).unwrap().as_str()), ("denied", "pending"));
        assert_eq!((minutes(119), minutes(120), minutes(179), minutes(45)), ("1 min".into(), "2 min".into(), "2 min".into(), "45 s".into()), "time gone by, rounded down");
        assert_eq!(d.signals_since(5, since).unwrap(), [("stopped".to_string(), "book padel".to_string())]);
        assert!(d.signals_since(6, since).unwrap().is_empty() && d.signals_since(7, since).unwrap().is_empty(), "no sign you stop such replies");
        // What the chat says: what was written, why it stopped, what was done.
        let done = d.run_start(1, 8, "message", None, "test").unwrap();
        d.tool_call_log(Some(done), 8, "email_send", "Send an email to ana@example.com: \"Padel\"", "allow", true, "sent").unwrap();
        let note = cut_note(&d, "Checking courts", Some(Cut::Idle(300)), Some(done));
        assert!(note.starts_with("Checking courts\n\n_I stopped because nothing happened for 5 min._\n\nAlready done:\n• Sent an email"), "{note}");
        assert_eq!(cut_note(&d, "", Some(Cut::Limit(40)), None), "_I stopped after 40 s, the time limit for a reply._");
        assert_eq!(cut_note(&d, "Checking", None, Some(done)), "Checking\n\n_Stopped._", "the person knows what they stopped");
    }

    #[test]
    fn a_restart_says_about_when_it_cut_a_reply_off() {
        assert_eq!(cut_off_at(Some(150), 100, 200), 150);
        assert_eq!(cut_off_at(Some(50), 100, 200), 100, "noted before this reply started: it stopped after it did");
        assert_eq!(cut_off_at(Some(500), 100, 200), 200, "never later than now");
        assert_eq!(cut_off_at(None, 100, 200), 100);
        let d = db();
        let t = now();
        let run = d.run_start_message(1, 0, 0, "test", Some("book padel"), None).unwrap();
        let helper = d.run_start(2, 0, "routine", None, "test").unwrap();
        d.c().execute("UPDATE runs SET started_at=?1 WHERE id IN (?2, ?3)", params![t - 3600, run, helper]).unwrap();
        d.set_setting(crate::live::ALIVE_AT, &(t - 1800).to_string()).unwrap();
        d.close_interrupted().unwrap();
        let ended: Vec<i64> = d.c().prepare("SELECT ended_at FROM runs ORDER BY id").unwrap().query_map([], |r| r.get(0)).unwrap().collect::<Result<_, _>>().unwrap();
        assert_eq!(ended, [t - 1800, t - 1800], "ended when Mimir last noted it was alive, not at the restart");
        let note = d.messages(0, 5).unwrap().pop().unwrap().content;
        assert!(note.contains(&format!("I stopped at about {}", about(t - 1800, now()))), "{note}");
        assert_eq!(about(t, t).len(), 5, "today: the time only");
        assert_eq!(about(t - 3 * 86_400, t).len(), 16, "another day: with its date");
    }
}
