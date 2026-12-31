use super::*;

/// How late a routine may run before it counts as missed: the scheduler checks every 30 s, and a run before it can
/// take minutes.
pub const MISSED_AFTER: i64 = 15 * 60;

/// Routine results that may come through right away on the person's own rule, a day, all bots together: the rule is
/// theirs, but whether it holds is the AI's call on what it read, so a page can't flood them.
pub const URGENT_PER_DAY: i64 = 3;

#[derive(Debug, Clone, Serialize)]
pub struct RunMark {
    pub status: String,
    pub at: i64,
    pub tokens: i64,
}

/// A routine's last 30 days (runs it did, their tokens and cost, how many failed, slots it missed) and its last runs.
#[derive(Debug, Clone, Serialize)]
pub struct RoutineStats {
    pub id: i64,
    pub runs: i64,
    pub tokens: i64,
    pub cost_usd: Option<f64>,
    pub failed: i64,
    pub missed: i64,
    /// Watched quiet checks that found nothing changed (no AI run; not in `runs`).
    pub unchanged: i64,
    /// Kinds of line on the watched page left out because they change on every load (e.g. "Views: #").
    pub ignored: Vec<String>,
    pub last: Vec<RunMark>,
    /// Of its last 10 results whose reading Mimir can tell, how many were read, and where they went ("app", "chat"
    /// or "mixed": the app can say read, a chat app only answered): (read, of, seen); None when unknown.
    pub read: Option<(i64, i64, &'static str)>,
    /// Needs you is asking whether to keep it (nobody reads it), or it was kept: the routine's own suggestions don't
    /// ask to move it to the digest too.
    pub asked: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Routine {
    pub revision: String,
    pub id: i64,
    pub bot_id: i64,
    pub chat_id: i64,
    pub cron: String,
    pub prompt: String,
    pub next_fire: i64,
    /// A heartbeat check: read-only, and silent unless something needs the user's attention.
    pub quiet: bool,
    /// Kept but not run.
    pub paused: bool,
    /// now (message right away) | digest (in the daily digest) | log (only in the run log).
    pub delivery: String,
    /// Made by a bot in a conversation that had read outside content: every run of it counts as having read it.
    pub tainted: bool,
    /// Runs once, at next_fire, then is deleted (no cron).
    #[serde(default)]
    pub once: bool,
    /// A quiet check's page or feed address, or "mail": Mimir looks first and runs the AI only when it changed.
    #[serde(default)]
    pub watch: String,
    /// Tries since the last run that worked, after failures that may pass (the network, the setup).
    #[serde(default)]
    pub retries: i64,
    /// The person's own rule for coming through right away when it would otherwise wait ("" = never). Only set from
    /// the app, never by a bot, so nothing the bot read can widen it.
    #[serde(default)]
    pub urgent: String,
    /// A repeating routine's end (0 = none): its last run is the last slot before it, then it's gone.
    #[serde(default)]
    pub ends: i64,
    /// A one-off the bot booked on its own ("I'll check back Friday"), not one the person asked for.
    #[serde(default)]
    pub followup: bool,
    /// Its goal is paused (or done): it waits with it.
    #[serde(default)]
    pub goal_held: bool,
    /// Booked for the chat's goal: it goes when the goal is done or removed.
    #[serde(default)]
    pub for_goal: bool,
    /// The person's "only tell me when …" ("" = whenever there's something): otherwise the run stays silent.
    #[serde(default)]
    pub only_when: String,
    /// Runs in a row that failed for good (see `Db::routine_failed`); 0 once one works or it's resumed.
    #[serde(default)]
    pub fails: i64,
    /// Paused by Mimir after FAILS_PAUSE failures in a row, not by the person (`paused` is set too).
    #[serde(default)]
    pub failing: bool,
    /// Whether its finishes and failures reach your phone: "always", "never", or "" (as each phone is set). Only the
    /// person sets it, in the app, like `urgent`.
    #[serde(default)]
    pub phone: String,
}

/// Failures in a row after which a repeating routine pauses until the person resumes it.
pub const FAILS_PAUSE: i64 = 10;
/// Failures in a row at which Needs you and the chat suggest a fix.
pub const FAILS_FIX: i64 = 3;

/// Routines waiting: until a usage limit resets, or a daily cap's day is over, or (until IDLE) for the person to say
/// run a one-off again. `why` finishes "Missed 3 runs, …: ".
#[derive(Debug, Clone, Serialize, serde::Deserialize)]
pub struct Hold {
    pub until: i64,
    pub why: String,
    /// A daily cap's hold: the setting that lets it go on today anyway when the person says so (None: a usage limit).
    #[serde(default)]
    pub waive: Option<String>,
}

/// Daily token caps (none when unset): each routine, each bot, all bots together, and each person other than you (their
/// replies, see `Db::allowance_person`).
pub const CAPS: [&str; 4] = ["cap_routine", "cap_bot", "cap_day", "cap_person"];

fn k(n: i64) -> String {
    if n >= 10_000 { format!("{}k", n / 1000) } else { n.to_string() }
}

/// When today ends: a daily cap's hold lasts until then.
pub(super) fn midnight() -> i64 {
    (Local::now().date_naive() + chrono::Duration::days(1)).and_hms_opt(0, 0, 0).and_then(|t| Local.from_local_datetime(&t).earliest()).map_or(now() + 86400, |t| t.timestamp())
}

/// A calendar routine's next_fire while no matching event is coming up (2100-01-01): the scheduler sets the real one.
pub const IDLE: i64 = 4_102_444_800;

/// Accepts standard 5-field cron ("0 8 * * Mon-Fri") or the cron crate's 6/7-field form. A calendar trigger
/// ("calendar:60:outside") waits (IDLE) until the scheduler reads the calendar.
pub fn next_fire(expr: &str, after: i64) -> Result<i64> {
    next_fire_in(expr, after, &Local)
}

/// `next_fire` on the wall clock of `tz`, always after `after`. The schedule is read on the wall clock and each time
/// it names is placed in `tz`: on the night the clocks go back a time that comes twice is the first one still ahead
/// (so a 02:15 run happens once, and a run in the repeated hour never lands before the one it follows); on the night
/// they go forward a time that doesn't exist runs at the first minute that does, instead of being skipped.
// ponytail: an every-15-minutes check runs through the first pass of the repeated hour, not again through the second
pub fn next_fire_in<Z: TimeZone>(expr: &str, after: i64, tz: &Z) -> Result<i64> {
    if crate::calendar::trigger(expr)?.is_some() || crate::events::on(expr)?.is_some() {
        return Ok(IDLE);
    }
    let schedule = schedule_of(expr)?;
    let after = tz.timestamp_opt(after, 0).single().map_or_else(now, |d| d.timestamp());
    let wall = tz.timestamp_opt(after, 0).single().map(|d| d.naive_local()).context("time out of range")?;
    // The wall clock, with UTC standing in for "no zone": cron then steps through wall times only.
    for t in schedule.after(&chrono::Utc.from_utc_datetime(&wall)) {
        let wall = t.naive_utc();
        let at = match tz.from_local_datetime(&wall) {
            chrono::LocalResult::Single(d) => Some(d.timestamp()),
            chrono::LocalResult::Ambiguous(a, b) => [a.timestamp(), b.timestamp()].into_iter().find(|&x| x > after),
            chrono::LocalResult::None => (1..=24 * 60).find_map(|m| tz.from_local_datetime(&(wall + chrono::Duration::minutes(m))).earliest()).map(|d| d.timestamp()),
        };
        if let Some(at) = at.filter(|&x| x > after) {
            return Ok(at);
        }
    }
    bail!("cron '{expr}' never fires")
}

fn schedule_of(expr: &str) -> Result<cron::Schedule> {
    let expr = expr.trim();
    let full = if expr.split_whitespace().count() == 5 { format!("0 {expr}") } else { expr.to_string() };
    cron::Schedule::from_str(&full).map_err(|e| anyhow::anyhow!("bad cron '{expr}': {e}"))
}

/// How many times a schedule fires after `from` up to `until`, at most `most`: read once, on the wall clock (a clock
/// change moves a run, it doesn't add or drop one). 0 for an event or calendar trigger.
pub fn fires_between(expr: &str, from: i64, until: i64, most: usize) -> Result<usize> {
    if crate::calendar::trigger(expr)?.is_some() || crate::events::on(expr)?.is_some() {
        return Ok(0);
    }
    let schedule = schedule_of(expr)?;
    let wall = |t: i64| Local.timestamp_opt(t, 0).earliest().map(|d| d.naive_local()).context("time out of range");
    let (from, until) = (wall(from)?, wall(until)?);
    Ok(schedule.after(&chrono::Utc.from_utc_datetime(&from)).take_while(|t| t.naive_utc() <= until).take(most).count())
}

/// Two schedules start a routine the same way: the same event rule or calendar trigger (however it's spaced), or the
/// same cron.
fn same_trigger(a: &str, b: &str) -> Result<bool> {
    let (ea, eb) = (crate::events::on(a).unwrap_or(None), crate::events::on(b)?);
    let (ca, cb) = (crate::calendar::trigger(a).unwrap_or(None), crate::calendar::trigger(b)?);
    Ok(if ea.is_some() || eb.is_some() { ea == eb } else if ca.is_some() || cb.is_some() { ca == cb } else { a.trim() == b.trim() })
}

/// The next clock times, as the scheduler sees them. Event triggers have no predictable times.
pub fn routine_preview(cron: &str, after: i64, ends: i64) -> Result<Vec<i64>> {
    let mut times = Vec::new();
    let mut at = after;
    for _ in 0..3 {
        at = match next_fire(cron, at) {
            Ok(IDLE) => break,
            Ok(t) => t,
            Err(_) if !times.is_empty() => break, // A cron with a final year can run out of dates.
            Err(e) => return Err(e),
        };
        if ends != 0 && at > ends {
            if times.is_empty() {
                bail!("on that schedule it wouldn't run again before it ends; move or clear its end too");
            }
            break;
        }
        times.push(at);
    }
    Ok(times)
}

/// The shortest gap between two runs of a schedule over the next couple of days, in minutes.
pub fn min_gap_minutes(expr: &str) -> Result<i64> {
    // ponytail: a calendar or event trigger runs as often as its events come; not counted
    if crate::calendar::trigger(expr)?.is_some() || crate::events::on(expr)?.is_some() {
        return Ok(i64::MAX);
    }
    let expr = expr.trim();
    let full = if expr.split_whitespace().count() == 5 { format!("0 {expr}") } else { expr.to_string() };
    let schedule = cron::Schedule::from_str(&full).map_err(|e| anyhow::anyhow!("bad cron '{expr}': {e}"))?;
    let times: Vec<i64> = schedule.upcoming(chrono::Utc).take(200).map(|t| t.timestamp()).collect();
    Ok(times.windows(2).map(|w| (w[1] - w[0]) / 60).min().unwrap_or(i64::MAX))
}

/// How a routine result that couldn't be sent is marked (`runs.delivered`).
pub const NOT_SENT: &str = "not sent";
/// Why a routine ran late, for its run log line.
pub const AWAY: &str = "Mimir wasn't running then";
pub const ASLEEP: &str = "the computer was asleep, or a long run held it up";

/// A run's status when a watched quiet check found nothing changed, so no AI ran.
pub const UNCHANGED: &str = "unchanged";

/// (id, chat, routine, text) of an unsent digest item.
/// (id, chat, routine, text, from a run that read outside content)
/// A hold that hasn't ended: (its key, the bot, the routine if it's one routine's, the hold).
pub type HoldRow = (String, i64, Option<i64>, Hold);

/// Whether a hold keeps this routine waiting: its own, its bot's, or all bots' monthly budget (a person's allowance
/// holds only their replies).
pub(crate) fn hold_covers((key, bot, routine, _): &HoldRow, r: &Routine) -> bool {
    !key.starts_with("hold:person:") && (key == "hold:budget:all" || (*bot == r.bot_id && routine.is_none_or(|id| id == r.id)))
}
pub type DigestItem = (i64, i64, Option<i64>, String, bool);

/// A new routine's id: past any the run log still names, so a deleted routine's results (in another chat, maybe)
/// never read as a new one's. SQLite alone would hand the newest deleted id out again.
/// ponytail: max(routine_id) scans the run log (no index); fine for how rarely routines are made.
/// A new routine starts with nothing from a deleted one that had its id (one that never ran gives its id out again):
/// no sensitive mark, whichever way that one went (a one-off done, its bot deleted).
fn fresh_id(c: &rusqlite::Connection, id: i64) -> Result<()> {
    c.execute("DELETE FROM settings WHERE key IN (?1, ?2, ?3, ?4)", [crate::tools::routine_private_key(id), crate::tools::drift_key(id), running_key(id), slot_key(id)])?;
    // A routine deleted along with its bot leaves these behind: a new routine on its id starts with no budget of its
    // own, no "let it go on today" and no hold.
    c.execute("DELETE FROM settings WHERE key IN (?1, ?2, ?3, ?4)", [routine_cap_key(id), format!("cap_waived:own:{id}"), format!("cap_waived:routine:{id}"), format!("hold:routine:{id}")])?;
    c.execute("DELETE FROM settings WHERE key IN (?1, ?2, ?3, ?4, ?5)", Scope::Routine(id).keys())?;
    // Nor the old one's web address, waiting events, failures, phone setting or "keep it".
    c.execute("DELETE FROM settings WHERE key IN (?1, ?2, ?3, ?4, ?5)", [format!("webhook:{id}"), format!("webhook-seen:{id}"), fails_key(id), failing_key(id), phone_key(id)])?;
    c.execute("DELETE FROM routine_events WHERE routine_id=?1", [id])?;
    Db::unread_forget(c, id)
}

/// One routine's own daily cap in tokens (Settings → Limits, Usage forecast): it can only be tighter than "Each routine".
pub(crate) fn routine_cap_key(id: i64) -> String {
    format!("routine_cap:{id}")
}

/// Most a routine's own cap may be: a trillion tokens, far past any plan.
const ROUTINE_CAP_MAX: i64 = 1_000_000_000_000;

/// A routine's run that has started its AI turn and isn't over: what it was told of what came (the newest event's id,
/// 0 for none). Still there on a later pass, the run was cut off (a crash, or the bot restarted mid-run).
fn running_key(id: i64) -> String {
    format!("routine-running:{id}")
}

/// The calendar event (its start) a calendar routine's run is for, kept while it's tried again.
fn slot_key(id: i64) -> String {
    format!("routine-slot:{id}")
}

/// A routine's failures in a row.
fn fails_key(id: i64) -> String {
    format!("routine-fails:{id}")
}

/// A routine's phone setting (`Routine::phone`). It goes with the routine, and isn't copied with it (an exported bot,
/// a routine made from a suggestion or workflow): a new one starts as the phones are set.
fn phone_key(id: i64) -> String {
    format!("push_routine:{id}")
}

/// The hold (until IDLE) that says, in Needs you, that Mimir paused a routine for failing; Resume clears it.
pub fn failing_key(id: i64) -> String {
    format!("hold:failing:{id}")
}
const NEW_ID: &str = "(SELECT max(coalesce((SELECT max(id) FROM routines), 0), coalesce((SELECT max(routine_id) FROM runs), 0), coalesce((SELECT max(routine_id) FROM spent_kept), 0)) + 1)";

impl Routine {
    /// Not a stored routine: what a rehearsal runs as (a one-off, results only in the run log).
    pub fn rehearsal(bot: i64, chat: i64) -> Self {
        Routine { revision: String::new(), id: 0, bot_id: bot, chat_id: chat, cron: String::new(), prompt: String::new(), next_fire: 0, quiet: false, paused: false, delivery: String::new(), tainted: false, once: true, watch: String::new(), retries: 0, urgent: String::new(), ends: 0, followup: false, goal_held: false, for_goal: false, only_when: String::new(), fails: 0, failing: false, phone: String::new() }
    }
}

/// Optional form fields. Omitted values keep their current settings on an edit.
#[derive(Default, serde::Deserialize)]
pub(crate) struct RoutineOptions {
    pub expected_revision: Option<String>,
    pub ends: Option<i64>,
    pub delivery: Option<String>,
    pub watch: Option<String>,
    pub urgent: Option<String>,
    pub only_when: Option<String>,
    /// `Routine::phone`: only from the app's form (a bot's routine tools never pass it).
    pub phone: Option<String>,
}

fn phone_ok(value: &str) -> Result<()> {
    if !["", "always", "never"].contains(&value) {
        bail!("on your phone is always, never or as the phone is set");
    }
    Ok(())
}

fn delivery_ok(value: &str) -> Result<()> {
    if !["now", "digest", "log", "card"].contains(&value) {
        bail!("delivery is now, digest, log or card");
    }
    Ok(())
}

fn alert_rule(rule: &str, only_when: bool) -> Result<String> {
    // Keep comparisons meaningful in the prompt without allowing angle brackets.
    let rule = if only_when {
        rule.replace("<=", " at most ").replace(">=", " at least ").replace('<', " below ").replace('>', " above ")
    } else {
        rule.to_string()
    };
    let mut rule = rule.split_whitespace().collect::<Vec<_>>().join(" ").replace(['<', '>'], "");
    if only_when {
        rule = rule.replace('"', "");
    }
    if rule.chars().count() > 200 {
        bail!("keep it under 200 characters");
    }
    Ok(rule)
}

impl RoutineOptions {
    fn validate(&mut self, once: bool) -> Result<()> {
        if let Some(end) = self.ends.filter(|e| *e != 0) {
            if once {
                bail!("a one-off has no end: it runs once");
            }
            if end <= now() {
                bail!("that end has already passed");
            }
        }
        if let Some(d) = &self.delivery {
            delivery_ok(d)?;
        }
        if let Some(p) = &self.phone {
            phone_ok(p)?;
        }
        if let Some(w) = &mut self.watch {
            crate::watch::valid(w)?;
            *w = w.trim().to_string();
        }
        self.urgent = self.urgent.as_deref().map(|r| alert_rule(r, false)).transpose()?;
        self.only_when = self.only_when.as_deref().map(|r| alert_rule(r, true)).transpose()?;
        Ok(())
    }
}

impl Db {
    // ---------- routines ----------

    pub fn routine_create(&self, bot: i64, chat: i64, cron: &str, prompt: &str, quiet: bool) -> Result<Routine> {
        self.routine_add(bot, chat, cron, prompt, quiet, None, false, RoutineOptions::default())
    }

    /// A one-off at `at` (unix seconds): a reminder, or a task for later. It's deleted once it has run.
    pub fn routine_once(&self, bot: i64, chat: i64, at: i64, prompt: &str, quiet: bool) -> Result<Routine> {
        self.routine_add(bot, chat, "", prompt, quiet, Some(at), false, RoutineOptions::default())
    }

    /// Validate the whole form before making the routine visible to the scheduler.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn routine_add(&self, bot: i64, chat: i64, cron: &str, prompt: &str, quiet: bool, at: Option<i64>, first_only: bool, mut options: RoutineOptions) -> Result<Routine> {
        if prompt.trim().is_empty() {
            bail!("a routine needs a prompt");
        }
        let cron = cron.trim();
        let next = if let Some(at) = at {
            if !cron.is_empty() {
                bail!("choose either a one-off time or a schedule");
            }
            if at <= now() || at >= IDLE {
                bail!("choose a future time before 2100");
            }
            at
        } else {
            let next = next_fire(cron, now())?;
            self.check_trigger_chat(chat, cron)?;
            next
        };
        let once = at.is_some() || (first_only && crate::events::on(cron)?.is_some());
        options.validate(once)?;
        if let Some(w) = &options.watch {
            crate::watch::allowed(self, chat, w)?;
            crate::watch::fits(cron, w)?;
        }
        let ends = options.ends.unwrap_or(0);
        if ends > 0 && next < IDLE && next > ends {
            bail!("on that schedule it wouldn't run again before it ends; move or clear its end too");
        }
        let mut r = Routine {
            cron: cron.into(), prompt: prompt.trim().into(), quiet, once, next_fire: next, ends,
            delivery: options.delivery.unwrap_or_else(|| "now".into()), watch: options.watch.unwrap_or_default(),
            urgent: options.urgent.unwrap_or_default(), only_when: options.only_when.unwrap_or_default(),
            ..Routine::rehearsal(bot, chat)
        };
        let mut c = self.c();
        let tx = c.transaction()?;
        Self::insert_routine(&tx, &mut r)?;
        if let Some(p) = options.phone.filter(|p| !p.is_empty()) {
            tx.execute("INSERT OR REPLACE INTO settings(key, value) VALUES (?1, ?2)", params![phone_key(r.id), p])?;
            r.phone = p;
        }
        tx.commit()?;
        Ok(r)
    }

    pub(super) fn insert_routine(tx: &Connection, r: &mut Routine) -> Result<()> {
        tx.execute(
            &format!("INSERT INTO routines(id, bot_id, chat_id, cron, prompt, next_fire, quiet, once, ends, delivery, watch, urgent, only_when)
                      VALUES ({NEW_ID},?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)"),
            params![r.bot_id, r.chat_id, r.cron, r.prompt, r.next_fire, r.quiet, r.once, r.ends, r.delivery, r.watch, r.urgent, r.only_when],
        )?;
        r.id = tx.last_insert_rowid();
        r.revision = tx.query_row("SELECT revision FROM routines WHERE id=?1", [r.id], |row| row.get(0))?;
        fresh_id(tx, r.id)
    }

    /// A routine a bot made after reading outside content: its prompt may carry someone else's words.
    pub fn routine_taint(&self, id: i64) -> Result<()> {
        self.c().execute("UPDATE routines SET tainted=1 WHERE id=?1", [id])?;
        Ok(())
    }

    pub(super) fn routines_where(&self, sql: &str, p: impl rusqlite::Params) -> Result<Vec<Routine>> {
        let c = self.c();
        let mut st = c.prepare(&format!("SELECT id, chat_id, cron, prompt, next_fire, bot_id, quiet, paused, delivery, tainted, once, watch, retries, urgent, ends, followup,
                goal_id IS NOT NULL AND goal_id NOT IN (SELECT id FROM goals WHERE status IN ('active','blocked','review')), goal_id IS NOT NULL, only_when,
                coalesce((SELECT CAST(value AS INTEGER) FROM settings WHERE key = 'routine-fails:' || routines.id), 0),
                EXISTS (SELECT 1 FROM settings WHERE key = 'hold:failing:' || routines.id),
                coalesce((SELECT value FROM settings WHERE key = 'push_routine:' || routines.id), ''), revision FROM routines WHERE {sql} ORDER BY id"))?;
        let v = st
            .query_map(p, |r| {
                Ok(Routine {
                    id: r.get(0)?,
                    chat_id: r.get(1)?,
                    cron: r.get(2)?,
                    prompt: r.get(3)?,
                    next_fire: r.get(4)?,
                    bot_id: r.get(5)?,
                    quiet: r.get(6)?,
                    paused: r.get(7)?,
                    delivery: r.get(8)?,
                    tainted: r.get(9)?,
                    once: r.get(10)?,
                    watch: r.get(11)?,
                    retries: r.get(12)?,
                    urgent: r.get(13)?,
                    ends: r.get(14)?,
                    followup: r.get(15)?,
                    goal_held: r.get(16)?,
                    for_goal: r.get(17)?,
                    only_when: r.get(18)?,
                    fails: r.get(19)?,
                    failing: r.get(20)?,
                    phone: r.get(21)?,
                    revision: r.get(22)?,
                })
            })?
            .collect::<Result<_, _>>()?;
        Ok(v)
    }

    pub fn routines(&self, chat: i64) -> Result<Vec<Routine>> {
        self.routines_where("chat_id = ?1", [chat])
    }

    /// A bot's repeating routines, in every chat (one-offs are reminders, not part of what it does).
    pub fn routines_of(&self, bot: i64) -> Result<Vec<Routine>> {
        self.routines_where("bot_id = ?1 AND once = 0", [bot])
    }

    /// A bot's routines that are due. Ones past their end (by more than a late run's grace) are removed first: they
    /// don't run late after it. The grace is for a slot before the end; an event (mail, webhook) after it doesn't run.
    pub fn due(&self, bot: i64, t: i64) -> Result<Vec<Routine>> {
        for r in self.routines_where("bot_id = ?1 AND ends > 0 AND ends + ?3 <= ?2", params![bot, t, MISSED_AFTER])? {
            self.routine_delete(r.chat_id, r.id)?;
        }
        self.cut_off(bot)?;
        // A paused or finished goal's routines wait with it. An event routine waiting (IDLE) with something queued is due
        // too: what came while it was paused, or before an edit, isn't left until the next event.
        self.routines_where(
            "bot_id = ?1 AND (next_fire <= ?2 OR (next_fire >= ?3 AND EXISTS (SELECT 1 FROM routine_events e WHERE e.routine_id = routines.id)))
             AND paused = 0 AND (ends = 0 OR (next_fire < ?3 AND next_fire <= ends) OR (next_fire >= ?3 AND ?2 <= ends)) AND (goal_id IS NULL OR goal_id IN (SELECT id FROM goals WHERE status IN ('active','blocked','review')))",
            [bot, t, IDLE],
        )
    }

    /// Runs of this bot's routines that were cut off mid-run (a crash, or the bot restarted): they may have done part of
    /// it already (sent an email), so none is run again on its own on what it was told. A one-off or a first-match event
    /// routine waits in Needs you with what came, until the person says run it again; a repeating event routine lets go of
    /// what that run saw (the run log has it, as interrupted) and goes on with what comes next.
    fn cut_off(&self, bot: i64) -> Result<()> {
        let cut: Vec<(String, i64, i64)> = {
            let c = self.c();
            let mut st = c.prepare(
                "SELECT s.key, coalesce(r.id, 0), coalesce(r.bot_id, ?1) FROM settings s LEFT JOIN routines r ON s.key = 'routine-running:' || r.id
                 WHERE s.key LIKE 'routine-running:%'",
            )?;
            st.query_map([bot], |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)))?.collect::<Result<_, _>>()?
        };
        for (key, id, _) in cut.into_iter().filter(|c| c.2 == bot) {
            let upto: i64 = self.setting(&key)?.and_then(|v| v.parse().ok()).unwrap_or(0);
            if let Some(r) = self.routine(id)? {
                let hold = format!("hold:routine:{id}");
                if r.once {
                    self.c().execute("UPDATE routines SET next_fire=?2 WHERE id=?1", params![id, IDLE])?;
                    if self.hold(&hold)?.is_none() {
                        self.hold_set(&hold, &Hold { until: IDLE, why: "it was interrupted, and may have done part of this already".into(), waive: None })?;
                    }
                } else {
                    self.routine_events_clear(id, upto)?;
                    self.c().execute("UPDATE routines SET retries=0 WHERE id=?1", [id])?;
                }
            }
            self.c().execute("DELETE FROM settings WHERE key=?1", [&key])?;
        }
        Ok(())
    }

    /// A run is about to start its AI turn, told what came up to event `upto` (0: none). Cleared when the run is over,
    /// done or to be tried again (routine_done, routine_retry); still there later, the run was cut off (`cut_off`).
    pub fn routine_running(&self, r: &Routine, upto: i64) -> Result<()> {
        self.set_setting(&running_key(r.id), &upto.to_string())
    }

    /// The start of the calendar event a run of calendar routine `r` is for: its slot on a first try (the event it was
    /// timed off), and on a try again the one its first try was for, not one that happens to be on the calendar a lead
    /// time after the retry. Read only: the rehearsal can ask too.
    pub fn routine_slot(&self, r: &Routine, before: i64) -> Result<i64> {
        if r.retries > 0
            && let Some(start) = self.setting(&slot_key(r.id))?.and_then(|v| v.parse().ok())
        {
            return Ok(start);
        }
        Ok(r.next_fire + before)
    }

    /// Keep which event a calendar routine's run is for, while it's tried again.
    pub fn routine_set_slot(&self, id: i64, start: i64) -> Result<()> {
        self.set_setting(&slot_key(id), &start.to_string())
    }

    /// A calendar routine's brief that can't happen any more (its meeting has started, or the calendar couldn't be read
    /// in time): a `missed` row in the run log, so its history and Needs you show it.
    pub fn routine_missed_brief(&self, r: &Routine, now: i64, what: &str) -> Result<i64> {
        let c = self.c();
        c.execute(
            "INSERT INTO runs(bot_id, chat_id, trigger, routine_id, provider, status, error, started_at, ended_at)
             VALUES (?1, ?2, 'routine', ?3, '', 'missed', ?4, ?5, ?5)",
            params![r.bot_id, r.chat_id, r.id, what, now],
        )?;
        Ok(c.last_insert_rowid())
    }

    /// Edit, pause or resume. The next run is worked out from now, so resuming doesn't fire missed slots.
    /// `ends`: a new end (0 clears it), checked with the new schedule and written with it, so a change that's
    /// refused leaves both as they were. `None` keeps the end.
    #[allow(clippy::too_many_arguments)]
    pub fn routine_update(&self, chat: i64, id: i64, cron: &str, prompt: &str, quiet: bool, paused: bool, ends: Option<i64>) -> Result<bool> {
        self.routine_edit(chat, id, cron, prompt, quiet, paused, RoutineOptions { ends, ..Default::default() })
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn routine_edit(&self, chat: i64, id: i64, cron: &str, prompt: &str, quiet: bool, paused: bool, mut options: RoutineOptions) -> Result<bool> {
        if prompt.trim().is_empty() {
            bail!("a routine needs a prompt");
        }
        let Some(r) = self.routine(id)?.filter(|r| r.chat_id == chat) else { return Ok(false) };
        options.validate(r.once)?;
        if let Some(w) = &options.watch {
            crate::watch::allowed(self, chat, w)?;
        }
        // A one-off keeps its time, including a failed one waiting for an explicit retry.
        let (cron, next) = if r.once {
            (r.cron.as_str(), None)
        } else {
            self.check_trigger_chat(chat, cron)?;
            (cron.trim(), Some(next_fire(cron, now())?))
        };
        // A watch set, or a new trigger: not both a mail trigger and a watch. (One from before keeps pausing and resuming.)
        if options.watch.is_some() || cron != r.cron {
            crate::watch::fits(cron, options.watch.as_deref().unwrap_or(&r.watch))?;
        }
        // The same trigger: an event or calendar routine keeps what came and a try again's time (a prompt edit, a pause
        // or resume). Another trigger starts over: what came was for the old one, and its tries don't count.
        let same = same_trigger(&r.cron, cron)?;
        let waits = crate::events::on(cron)?.is_some() || crate::calendar::trigger(cron)?.is_some();
        // A prompt edit or pause/resume must not bring back a deliberately skipped run.
        let next = next.filter(|_| !(same && waits && r.retries > 0)).map(|at| {
            if same && !waits && r.retries == 0 && r.next_fire < IDLE { at.max(r.next_fire) } else { at }
        });
        let ends = options.ends.unwrap_or(r.ends);
        if !paused && ends > 0 && next.is_some_and(|t| t < IDLE && t > ends) {
            bail!("on that schedule it wouldn't run again before it ends; move or clear its end too");
        }
        let mut c = self.c();
        let tx = c.transaction()?;
        let done = tx.execute(
            "UPDATE routines SET cron=?3, prompt=?4, quiet=?5, paused=?6, next_fire=coalesce(?7,next_fire), ends=?8,
             delivery=coalesce(?9,delivery), watch=coalesce(?10,watch), urgent=coalesce(?11,urgent), only_when=coalesce(?12,only_when),
             watch_seen=CASE WHEN watch != ?10 THEN NULL ELSE watch_seen END,
             watch_noise=CASE WHEN watch != ?10 THEN '' ELSE watch_noise END WHERE id=?1 AND chat_id=?2 AND next_fire=?13 AND revision=?14",
            params![id, chat, cron, prompt.trim(), quiet, paused, next, ends, options.delivery, options.watch, options.urgent, options.only_when, r.next_fire, options.expected_revision.as_ref().unwrap_or(&r.revision)],
        )? > 0;
        match options.phone.as_deref().filter(|_| done) {
            Some("") => { tx.execute("DELETE FROM settings WHERE key=?1", [phone_key(id)])?; }
            Some(p) => { tx.execute("INSERT OR REPLACE INTO settings(key, value) VALUES (?1, ?2)", params![phone_key(id), p])?; }
            None => {}
        }
        // New words or a new schedule: whether the old one was read says nothing about this one (db/unread.rs).
        if done && (r.cron != cron || r.prompt != prompt.trim()) {
            Self::unread_restart(&tx, id)?;
        }
        if done && !same {
            tx.execute("DELETE FROM routine_events WHERE routine_id=?1", [id])?;
            tx.execute("UPDATE routines SET retries=0 WHERE id=?1", [id])?;
        }
        // Turned back on: its failures in a row start over, and Mimir's pause for them (if that's why) is over.
        if done && r.paused && !paused {
            tx.execute("DELETE FROM settings WHERE key IN (?1, ?2)", [fails_key(id), failing_key(id)])?;
        }
        tx.commit()?;
        Ok(done)
    }

    /// Your calendar is private: a routine timed off it (each run is told the event) only in a chat with you alone.
    /// So is your mail, for a routine started by it.
    /// Pairing or guest status can change after an event was queued. Check before reading it, too.
    pub(crate) fn check_trigger_chat(&self, chat: i64, cron: &str) -> Result<()> {
        let source = if crate::calendar::trigger(cron)?.is_some() {
            "calendar events"
        } else {
            match crate::events::on(cron)? {
                Some(crate::events::On::Mail(_)) => "your email",
                Some(crate::events::On::Slack(_)) => "Slack messages",
                _ => return Ok(()),
            }
        };
        if !self.chat_private(chat) || self.chat_guest(chat) {
            bail!("a routine started by {source} can only be in your own private chat");
        }
        Ok(())
    }

    /// Stop a private trigger in a chat that changed hands, without writing any of the event there.
    pub(crate) fn pause_private_trigger(&self, r: &Routine) -> Result<()> {
        self.c().execute("UPDATE routines SET paused=1 WHERE id=?1 AND chat_id=?2 AND cron=?3", params![r.id, r.chat_id, r.cron])?;
        Ok(())
    }

    /// A bot's routines started by an event of this kind ("mail:%"), not paused.
    pub fn routines_on(&self, bot: i64, like: &str) -> Result<Vec<Routine>> {
        let mut routines = self.routines_where("bot_id = ?1 AND cron LIKE ?2 AND paused = 0", params![bot, like])?;
        routines.retain(|r| self.check_trigger_chat(r.chat_id, &r.cron).is_ok());
        Ok(routines)
    }

    /// An event routine ends after its first run that worked ("tell me when X arrives"), like a one-off.
    pub fn routine_set_once(&self, id: i64) -> Result<()> {
        self.c().execute("UPDATE routines SET once=1 WHERE id=?1", [id])?;
        Ok(())
    }

    /// Something came for an event routine (a matching email, a webhook call): kept for its run, which is due now.
    pub fn routine_event_add(&self, id: i64, text: &str) -> Result<()> {
        let c = self.c();
        c.execute("INSERT INTO routine_events(routine_id, text, ts) VALUES (?1,?2,?3)", params![id, text, now()])?;
        // ponytail: the 20 newest; a flood of calls isn't worth more than that to one run
        c.execute("DELETE FROM routine_events WHERE routine_id=?1 AND id NOT IN (SELECT id FROM routine_events WHERE routine_id=?1 ORDER BY id DESC LIMIT 20)", [id])?;
        c.execute("UPDATE routines SET next_fire=min(next_fire, ?2) WHERE id=?1", [id, now()])?;
        Ok(())
    }

    /// What came for an event routine that no run has seen yet, oldest first: (id, text).
    pub fn routine_events(&self, id: i64) -> Result<Vec<(i64, String)>> {
        let c = self.c();
        let mut st = c.prepare("SELECT id, text FROM routine_events WHERE routine_id=?1 ORDER BY id")?;
        let v = st.query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
        Ok(v)
    }

    /// A run has seen these (up to `upto`); anything that came during it waits for the next.
    pub fn routine_events_clear(&self, id: i64, upto: i64) -> Result<()> {
        self.c().execute("DELETE FROM routine_events WHERE routine_id=?1 AND id<=?2", [id, upto])?;
        Ok(())
    }

    /// A bot's calendar routines whose next run the scheduler may move: not due, paused, or being tried again.
    pub fn calendar_routines(&self, bot: i64, t: i64) -> Result<Vec<Routine>> {
        self.routines_where("bot_id = ?1 AND cron LIKE 'calendar:%' AND next_fire > ?2 AND paused = 0 AND retries = 0", [bot, t])
    }

    pub fn routine_set_next(&self, id: i64, t: i64) -> Result<()> {
        self.c().execute("UPDATE routines SET next_fire=?2 WHERE id=?1", [id, t])?;
        Ok(())
    }

    pub fn routine_set_delivery(&self, chat: i64, id: i64, delivery: &str) -> Result<bool> {
        delivery_ok(delivery)?;
        Ok(self.c().execute("UPDATE routines SET delivery=?3 WHERE id=?1 AND chat_id=?2", params![id, chat, delivery])? > 0)
    }

    /// When a repeating routine ends (unix seconds; 0 = never). It must still run at least once before then.
    pub fn routine_set_ends(&self, chat: i64, id: i64, ends: i64) -> Result<bool> {
        let Some(r) = self.routine(id)?.filter(|r| r.chat_id == chat) else { return Ok(false) };
        if ends != 0 {
            if r.once {
                bail!("a one-off has no end: it runs once");
            }
            if ends <= now() || (r.next_fire < IDLE && r.next_fire > ends) {
                bail!("it wouldn't run again before that end");
            }
        }
        Ok(self.c().execute("UPDATE routines SET ends=?3 WHERE id=?1 AND chat_id=?2", params![id, chat, ends])? > 0)
    }

    /// A one-off the bot booked on its own, to check back.
    pub fn routine_set_followup(&self, id: i64) -> Result<()> {
        self.c().execute("UPDATE routines SET followup=1 WHERE id=?1", [id])?;
        Ok(())
    }

    /// Every routine set to "always" or "never" on your phone (`Routine::phone`).
    pub fn routine_phones(&self) -> Result<Vec<(i64, String)>> {
        let c = self.c();
        let mut st = c.prepare("SELECT CAST(substr(key, 14) AS INTEGER), value FROM settings WHERE key LIKE 'push_routine:%'")?;
        Ok(st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?)
    }

    /// The person's "come through right away if …" ("" = never): one line, no angle brackets (it goes into the prompt).
    pub fn routine_set_urgent(&self, chat: i64, id: i64, rule: &str) -> Result<bool> {
        let rule = alert_rule(rule, false)?;
        Ok(self.c().execute("UPDATE routines SET urgent=?3 WHERE id=?1 AND chat_id=?2", params![id, chat, rule])? > 0)
    }

    /// The person's "only tell me when …" ("" = whenever there's something to say). One line, no angle brackets (it
    /// goes into the prompt). A run it doesn't hold for stays silent, like a quiet check that found nothing.
    pub fn routine_set_only_when(&self, chat: i64, id: i64, rule: &str) -> Result<bool> {
        let rule = alert_rule(rule, true)?;
        Ok(self.c().execute("UPDATE routines SET only_when=?3 WHERE id=?1 AND chat_id=?2", params![id, chat, rule])? > 0)
    }

    /// What a quiet check watches ("" for nothing, a page's address, or "mail": only in your own private chat). A new
    /// target starts from a fresh look.
    pub fn routine_set_watch(&self, chat: i64, id: i64, watch: &str) -> Result<bool> {
        crate::watch::allowed(self, chat, watch)?;
        let watch = watch.trim();
        if let Some(r) = self.routine(id)?.filter(|r| r.chat_id == chat) {
            crate::watch::fits(&r.cron, watch)?;
        }
        Ok(self.c().execute("UPDATE routines SET watch=?3, watch_seen=NULL, watch_noise='' WHERE id=?1 AND chat_id=?2 AND watch != ?3", params![id, chat, watch])? > 0)
    }

    /// How the watched page or mailbox looked at the last check that ran.
    pub fn routine_seen(&self, id: i64) -> Result<Option<String>> {
        Ok(self.c().query_row("SELECT watch_seen FROM routines WHERE id=?1", [id], |r| r.get(0)).optional()?.flatten())
    }

    /// Start noticing every line of the watched page again.
    pub fn routine_reset_noise(&self, chat: i64, id: i64) -> Result<bool> {
        Ok(self.c().execute("UPDATE routines SET watch_noise='' WHERE id=?1 AND chat_id=?2", [id, chat])? > 0)
    }

    /// Line shapes of the watched page that churn on their own.
    pub fn routine_noise(&self, id: i64) -> Result<Vec<String>> {
        let v: Option<String> = self.c().query_row("SELECT watch_noise FROM routines WHERE id=?1", [id], |r| r.get(0)).optional()?;
        Ok(v.unwrap_or_default().lines().filter(|l| !l.is_empty()).map(String::from).collect())
    }

    /// ponytail: the 100 newest shapes; a page with more churn than that is mostly noise anyway
    pub fn routine_add_noise(&self, id: i64, shapes: &[String]) -> Result<()> {
        let mut all = self.routine_noise(id)?;
        all.extend(shapes.iter().map(|s| s.replace('\n', " ")).filter(|s| !s.is_empty()));
        let keep = all.len().saturating_sub(100);
        self.c().execute("UPDATE routines SET watch_noise=?2 WHERE id=?1", params![id, all[keep..].join("\n")])?;
        Ok(())
    }

    pub fn routine_set_seen(&self, id: i64, seen: &str) -> Result<()> {
        self.c().execute("UPDATE routines SET watch_seen=?2 WHERE id=?1", params![id, seen])?;
        Ok(())
    }

    /// A watched quiet check that found nothing changed: a run log row with no AI run (and no tokens).
    pub fn run_unchanged(&self, r: &Routine) -> Result<()> {
        let t = now();
        self.c().execute(
            "INSERT INTO runs(bot_id, chat_id, trigger, routine_id, provider, status, started_at, ended_at, reply) VALUES (?1,?2,'routine',?3,'',?4,?5,?5,'')",
            params![r.bot_id, r.chat_id, r.id, UNCHANGED, t],
        )?;
        Ok(())
    }

    /// After a failure that may pass: run again at `at` (or at the next slot, if that's sooner).
    pub fn routine_retry(&self, r: &Routine, at: i64) -> Result<()> {
        self.c().execute("UPDATE routines SET next_fire=min(next_fire, ?2), retries=retries+1 WHERE id=?1", params![r.id, at])?;
        self.c().execute("DELETE FROM settings WHERE key=?1", [running_key(r.id)])?;
        Ok(())
    }

    /// After a usage limit: run again at `at`, like `routine_retry`, but it isn't a try. Waiting for the plan doesn't use
    /// up the tries a network error gets (5, 15 and 30 minutes).
    pub fn routine_wait(&self, r: &Routine, at: i64) -> Result<()> {
        self.c().execute("UPDATE routines SET next_fire=min(next_fire, ?2) WHERE id=?1", params![r.id, at])?;
        self.c().execute("DELETE FROM settings WHERE key=?1", [running_key(r.id)])?;
        Ok(())
    }

    /// A routine's run is over and won't be tried again: a one-off is gone, and so is one whose next slot is past its
    /// end. When it worked, its earlier failures leave Needs you (it healed), and the count of tries starts over.
    /// A one-off (a reminder) that failed isn't lost: it waits in Needs you until the person says run it again. Nor is
    /// a first-match event routine ("tell me when the invoice comes"): it waits there with what came.
    pub fn routine_done(&self, r: &Routine, worked: bool) -> Result<()> {
        self.routine_over(r, worked, worked)
    }

    /// A watched quiet check that found nothing changed: over like a run that worked (the tries start over, a one-off
    /// is gone), but no AI ran, so it proves nothing: earlier failures stay in Needs you and still count in a row.
    pub fn routine_unchanged(&self, r: &Routine) -> Result<()> {
        self.routine_over(r, true, false)
    }

    fn routine_over(&self, r: &Routine, worked: bool, healed: bool) -> Result<()> {
        self.c().execute("DELETE FROM settings WHERE key=?1", [running_key(r.id)])?;
        if r.once && !worked {
            return self.hold_set(&format!("hold:routine:{}", r.id), &Hold { until: IDLE, why: "its run failed".into(), waive: None });
        }
        let c = self.c();
        // routine_advance already moved it on; a calendar or event routine waiting (IDLE) goes when its end is past.
        let ended = c.query_row("SELECT ends > 0 AND next_fire > ends AND next_fire < ?2 FROM routines WHERE id=?1", [r.id, IDLE], |x| x.get(0)).optional()?.unwrap_or(false);
        if r.once || ended {
            c.execute("DELETE FROM routines WHERE id=?1", [r.id])?;
            c.execute("DELETE FROM routine_events WHERE routine_id=?1", [r.id])?;
            c.execute("DELETE FROM settings WHERE key IN (?1, ?2, ?3, ?4)", [format!("webhook:{}", r.id), crate::tools::routine_private_key(r.id), crate::tools::drift_key(r.id), slot_key(r.id)])?;
            c.execute("DELETE FROM settings WHERE key IN (?1, ?2, ?3)", [routine_cap_key(r.id), format!("cap_waived:own:{}", r.id), format!("cap_waived:routine:{}", r.id)])?;
            c.execute("DELETE FROM settings WHERE key IN (?1, ?2, ?3)", [fails_key(r.id), failing_key(r.id), phone_key(r.id)])?;
        } else {
            c.execute("UPDATE routines SET retries=0 WHERE id=?1", [r.id])?;
            c.execute("DELETE FROM settings WHERE key=?1", [slot_key(r.id)])?;
        }
        if healed {
            c.execute("INSERT OR IGNORE INTO inbox_dismissed(kind, ref) SELECT 'run', id FROM runs WHERE routine_id=?1 AND status='error'", [r.id])?;
            c.execute("DELETE FROM settings WHERE key=?1", [fails_key(r.id)])?;
        }
        Ok(())
    }

    /// A run that failed for good (after `routine_done(r, false)`): not a usage-limit wait, a try again, a missed slot,
    /// an interrupted run or one you stopped (none of those come here or count). Returns the failures in a row, counted
    /// until a run works or the person resumes it. At FAILS_PAUSE a repeating routine pauses, so it stops spending, and
    /// Needs you says so with Resume (the hold, kept in the database, is what tells this pause from one you chose).
    /// Not counted for a one-off: one failure already makes it wait for you. A goal's routine counts but doesn't pause:
    /// its goal's budget and review govern it, and pausing one routine would stall the goal without the goal saying so.
    pub fn routine_failed(&self, r: &Routine, run: Option<i64>, error: &str) -> Result<i64> {
        let stopped = match run {
            Some(id) => self.c().query_row("SELECT coalesce(error, '') = 'Stopped by you' FROM runs WHERE id=?1", [id], |x| x.get(0)).optional()?.unwrap_or(false),
            None => false,
        };
        // Gone already (a one-off, or past its end).
        let goal: Option<bool> = self.c().query_row("SELECT goal_id IS NOT NULL FROM routines WHERE id=?1", [r.id], |x| x.get(0)).optional()?;
        let Some(goal) = goal.filter(|_| !r.once && !stopped) else { return Ok(0) };
        let n = self.setting(&fails_key(r.id))?.and_then(|v| v.parse::<i64>().ok()).unwrap_or(0) + 1;
        self.set_setting(&fails_key(r.id), &n.to_string())?;
        if n >= FAILS_PAUSE && !goal {
            self.c().execute("UPDATE routines SET paused=1 WHERE id=?1", [r.id])?;
            let why = format!("it failed {n} times in a row (latest: {})", crate::tools::truncate(error.lines().next().unwrap_or(""), 160));
            self.hold_set(&failing_key(r.id), &Hold { until: IDLE, why, waive: None })?;
        }
        Ok(n)
    }

    /// Resume a routine Mimir paused for failing: it goes on from its next time (no catch-up runs, nothing shown as
    /// missed), and its failures in a row start over.
    fn routine_resume_failing(&self, id: i64) -> Result<()> {
        if let Some(r) = self.routine(id)? {
            let next = if r.once { r.next_fire } else { next_fire(&r.cron, now())? };
            self.c().execute("UPDATE routines SET paused=0, retries=0, next_fire=?2 WHERE id=?1", params![id, next])?;
        }
        self.c().execute("DELETE FROM settings WHERE key IN (?1, ?2)", [fails_key(id), failing_key(id)])?;
        Ok(())
    }

    /// How many times a routine has run and said something: its first few ask what to trim.
    pub fn routine_replies(&self, routine: i64) -> Result<i64> {
        Ok(self.c().query_row("SELECT count(*) FROM runs WHERE routine_id=?1 AND trigger='routine' AND status='ok' AND coalesce(reply, '') != ''", [routine], |r| r.get(0))?)
    }

    /// A routine's last `n` results that said something, newest first: (when it ran, what it said, read outside content).
    pub fn routine_results(&self, routine: i64, n: usize) -> Result<Vec<(i64, String, bool)>> {
        let c = self.c();
        let mut st = c.prepare(
            // Same bot and chat too: a database from before NEW_ID may have given a deleted routine's id out again.
            "SELECT u.started_at, u.reply, u.tainted FROM runs u JOIN routines r ON r.id = u.routine_id AND r.bot_id = u.bot_id AND r.chat_id = u.chat_id
             WHERE u.routine_id=?1 AND u.trigger='routine' AND u.status='ok' AND coalesce(u.reply, '') != '' ORDER BY u.id DESC LIMIT ?2",
        )?;
        let v = st.query_map(params![routine, n as i64], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<Result<_, _>>()?;
        Ok(v)
    }

    pub fn routine(&self, id: i64) -> Result<Option<Routine>> {
        Ok(self.routines_where("id = ?1", [id])?.pop())
    }

    /// Move only a pending timed one-off. Check its displayed slot in the write itself so another
    /// edit, a due run or an interrupted run waiting for a retry can't be overwritten.
    pub(crate) fn move_reminder(&self, chat: i64, id: i64, bot: i64, prompt: &str, expected: i64, at: i64) -> Result<bool> {
        if at <= now() || at >= IDLE {
            bail!("choose a future time before 2100");
        }
        // An id can be reused after deletion. Match the bot and the reminder the person saw too.
        let changed = self.c().execute(
            "UPDATE routines SET next_fire=?4
             WHERE chat_id=?1 AND id=?2 AND bot_id=?7 AND prompt=?8 AND once=1 AND cron='' AND retries=0
               AND next_fire=?3 AND next_fire > unixepoch() AND next_fire < ?5 AND ?4 > unixepoch()
               AND NOT EXISTS (SELECT 1 FROM settings WHERE key=?6)",
            params![chat, id, expected, at, IDLE, running_key(id), bot, prompt],
        )?;
        Ok(changed == 1)
    }

    /// Skip exactly one reviewed clock occurrence, never an event, retry or the final run.
    /// Recompute both times on the scheduler's clock and guard against another edit in the write.
    pub(crate) fn skip_routine(&self, r: &Routine, resume: i64) -> Result<bool> {
        let at = r.next_fire;
        if r.once || r.paused || r.retries != 0 || at <= now() || resume <= at || resume >= IDLE
            || (r.ends != 0 && resume > r.ends) || next_fire(&r.cron, at - 1)? != at || next_fire(&r.cron, at)? != resume {
            return Ok(false);
        }
        let changed = self.c().execute(
            "UPDATE routines SET next_fire=?1 WHERE id=?2 AND chat_id=?3 AND bot_id=?4 AND prompt=?5 AND cron=?6
             AND next_fire=?7 AND next_fire > unixepoch() AND once=0 AND paused=0 AND retries=0 AND (ends=0 OR ends>=?1)
             AND NOT EXISTS (SELECT 1 FROM settings WHERE key=?8)
             AND (goal_id IS NULL OR goal_id IN (SELECT id FROM goals WHERE status IN ('active','blocked','review')))",
            params![resume, r.id, r.chat_id, r.bot_id, r.prompt, r.cron, at, running_key(r.id)],
        )?;
        Ok(changed == 1)
    }

    /// Run a routine at the scheduler's next pass (within half a minute).
    pub fn routine_run_soon(&self, id: i64) -> Result<()> {
        self.c().execute("UPDATE routines SET next_fire=?2 WHERE id=?1", params![id, now()])?;
        Ok(())
    }

    /// The routine a run was for.
    pub fn run_routine_id(&self, run: i64) -> Result<Option<i64>> {
        Ok(self.c().query_row("SELECT routine_id FROM runs WHERE id=?1", [run], |r| r.get(0)).optional()?.flatten())
    }

    pub fn routine_prompt(&self, id: i64) -> Result<Option<String>> {
        Ok(self.c().query_row("SELECT prompt FROM routines WHERE id=?1", [id], |r| r.get(0)).optional()?)
    }

    /// A routine's newest run.
    pub fn routine_last_run(&self, routine: i64) -> Result<Option<i64>> {
        Ok(self.c().query_row("SELECT max(id) FROM runs WHERE routine_id=?1 AND trigger='routine'", [routine], |r| r.get(0))?)
    }

    /// Where a routine's result went.
    pub fn run_delivered(&self, run: i64, how: &str) -> Result<()> {
        self.c().execute("UPDATE runs SET delivered=?2 WHERE id=?1", params![run, how])?;
        Ok(())
    }

    /// Let this run come through right away, unless URGENT_PER_DAY runs (all bots together) already did since
    /// `day_start`. One statement, so two bots finishing at once can't both take the last one.
    pub fn run_take_urgent(&self, run: i64, day_start: i64) -> Result<bool> {
        Ok(self.c().execute(
            "UPDATE runs SET urgent=1 WHERE id=?1 AND (SELECT count(*) FROM runs WHERE urgent=1 AND started_at >= ?2) < ?3",
            params![run, day_start, URGENT_PER_DAY],
        )? > 0)
    }

    pub fn run_urgent(&self, run: i64) -> Result<bool> {
        Ok(self.c().query_row("SELECT urgent FROM runs WHERE id=?1", [run], |r| r.get(0))?)
    }

    /// What happens next, after a failed run's error ("Trying again at 10:35.").
    pub fn run_note(&self, run: i64, note: &str) -> Result<()> {
        self.c().execute("UPDATE runs SET error = coalesce(error, '') || ' ' || ?2 WHERE id=?1", params![run, note])?;
        Ok(())
    }

    /// A routine that couldn't start (its AI account isn't set up): a failed run, with nothing spent.
    pub fn run_not_started(&self, r: &Routine, provider: &str, error: &str) -> Result<i64> {
        let id = self.run_start(r.bot_id, r.chat_id, "routine", Some(r.id), provider)?;
        self.run_finish(id, Err(error))?;
        Ok(id)
    }

    /// A bot's routines on hold ("hold:3"), or one routine's ("hold:routine:12"). An expired hold too, so a late run
    /// can say why; hold_clear removes it.
    pub fn hold(&self, key: &str) -> Result<Option<Hold>> {
        Ok(self.setting(key)?.and_then(|v| serde_json::from_str(&v).ok()))
    }

    pub fn hold_set(&self, key: &str, h: &Hold) -> Result<()> {
        self.set_setting(key, &serde_json::to_string(h)?)
    }

    /// A usage limit: this bot's routines wait, and so do those of every bot signed in to the same AI (a Claude,
    /// ChatGPT or Grok login is one for all bots). Bots on an API key may be limited per model, so only this one.
    /// Returns the bots held.
    pub fn hold_account(&self, bot: i64, kind: &str, h: &Hold) -> Result<Vec<i64>> {
        let mut held = vec![bot];
        if ["claude", "codex", "grok"].contains(&kind) {
            held.extend(self.bots()?.into_iter().filter(|b| b.provider == kind && b.id != bot).map(|b| b.id));
        }
        for b in &held {
            self.hold_set(&format!("hold:{b}"), h)?;
        }
        Ok(held)
    }

    /// End a hold. `go_on`: the person said to run anyway, so a daily cap's lets the rest of today go over it, and the
    /// hold is left ended rather than gone (the scheduler removes it, and says why the routine ran late).
    pub fn hold_clear(&self, key: &str, go_on: bool) -> Result<()> {
        // Needs you's Resume on a routine Mimir paused for failing.
        if let Some(id) = key.strip_prefix("hold:failing:").and_then(|i| i.parse().ok()) {
            return self.routine_resume_failing(id);
        }
        match self.hold(key)? {
            Some(mut h) if go_on => {
                // A one-off waiting for the person (cut off, or failed): Run again runs it at the next pass.
                if h.until >= IDLE
                    && let Some(id) = key.strip_prefix("hold:routine:").and_then(|i| i.parse().ok())
                {
                    self.routine_run_soon(id)?;
                }
                if let Some(w) = &h.waive {
                    self.set_setting(w, &Local::now().format("%Y-%m-%d").to_string())?;
                }
                h.until = now() - 1;
                self.hold_set(key, &h)
            }
            _ => {
                self.c().execute("DELETE FROM settings WHERE key=?1", [key])?;
                Ok(())
            }
        }
    }

    /// Every hold that hasn't ended, for Needs you: (its key, the bot, the routine if it's one routine's, the hold).
    pub fn holds(&self, now: i64) -> Result<Vec<HoldRow>> {
        let v: Vec<(String, String)> = {
            let c = self.c();
            let mut st = c.prepare("SELECT key, value FROM settings WHERE key LIKE 'hold:%'")?;
            st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?
        };
        let mut out = vec![];
        for (k, v) in v {
            let Ok(h) = serde_json::from_str::<Hold>(&v) else { continue };
            if h.until <= now {
                continue;
            }
            let rest = k.strip_prefix("hold:").unwrap_or_default();
            // A monthly budget's (budget.rs): all bots' shows as bot 0.
            let rest = match rest.strip_prefix("budget:") {
                Some("all") => {
                    out.push((k, 0, None, h));
                    continue;
                }
                Some(b) => b.strip_prefix("bot:").unwrap_or(b),
                None => rest,
            };
            if let Some(id) = rest.strip_prefix("routine:").or_else(|| rest.strip_prefix("failing:")).and_then(|i| i.parse().ok()) {
                let bot: Option<i64> = self.c().query_row("SELECT bot_id FROM routines WHERE id=?1", [id], |r| r.get(0)).optional()?;
                if let Some(bot) = bot {
                    out.push((k, bot, Some(id), h));
                }
            } else if let Some(person) = rest.strip_prefix("person:").and_then(|i| i.parse::<i64>().ok()) {
                // A person over their allowance: shown with the bot they last talked to.
                let bot: Option<i64> = self.c().query_row("SELECT bot_id FROM runs WHERE person=?1 ORDER BY id DESC LIMIT 1", [person], |r| r.get(0)).optional()?;
                out.push((k, bot.unwrap_or(0), None, h));
            } else if let Ok(bot) = rest.parse() {
                out.push((k, bot, None, h));
            }
        }
        Ok(out)
    }

    /// The daily caps in tokens: each routine, each bot, all bots, each person (None: no cap).
    pub fn caps(&self) -> Result<[Option<i64>; 4]> {
        let get = |k: &str| -> Result<Option<i64>> { Ok(self.setting(k)?.and_then(|v| v.parse().ok()).filter(|n: &i64| *n > 0)) };
        Ok([get(CAPS[0])?, get(CAPS[1])?, get(CAPS[2])?, get(CAPS[3])?])
    }

    /// A routine's own daily cap (None: it only has "Each routine"). One left by a routine that's gone doesn't count.
    pub fn routine_cap(&self, id: i64) -> Result<Option<i64>> {
        let own = self.setting(&routine_cap_key(id))?.and_then(|v| v.parse::<i64>().ok()).filter(|n| *n > 0);
        Ok(match own {
            Some(n) if self.c().query_row("SELECT 1 FROM routines WHERE id=?1", [id], |_| Ok(())).optional()?.is_some() => Some(n),
            _ => None,
        })
    }

    /// Give a routine a daily cap of its own, tighter than "Each routine" (None or 0: take it off). Only for your own
    /// chats' routines. A higher budget can release its own hold, never another limit or a failed one-off.
    pub fn routine_cap_set(&self, id: i64, cap: Option<i64>) -> Result<Option<i64>> {
        let mut c = self.c();
        let tx = c.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        if !tx.prepare(&format!("SELECT 1 FROM routines WHERE {} AND id=?2", today::OWN_CHATS))?.exists([crate::INCOGNITO_CHAT, id])? {
            bail!("choose an existing routine in one of your own chats");
        }
        let cap = cap.filter(|n| *n != 0);
        match cap {
            None => {
                tx.execute("DELETE FROM settings WHERE key=?1", [routine_cap_key(id)])?;
            }
            Some(n) if n < 0 => bail!("a routine's cap is a number of tokens above 0"),
            Some(n) if n > ROUTINE_CAP_MAX => bail!("that cap is too large"),
            Some(n) => {
                let global = tx.query_row("SELECT CAST(value AS INTEGER) FROM settings WHERE key=?1", [CAPS[0]], |r| r.get::<_, i64>(0)).optional()?;
                if let Some(global) = global.filter(|g| *g > 0 && n > *g) {
                    bail!("a routine's own cap can only be tighter than Each routine ({} tokens a day)", k(global));
                }
                tx.execute("INSERT INTO settings(key,value) VALUES (?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
                    params![routine_cap_key(id), n.to_string()])?;
            }
        }
        let hold_key = format!("hold:routine:{id}");
        let held = tx.query_row("SELECT value FROM settings WHERE key=?1", [&hold_key], |r| r.get::<_, String>(0)).optional()?;
        if let Some(h) = held.and_then(|s| serde_json::from_str::<Hold>(&s).ok())
            && h.waive == Some(format!("cap_waived:own:{id}"))
        {
            let used: i64 = tx.query_row(&format!("SELECT coalesce(sum({WEIGHED}), 0) FROM runs WHERE routine_id=?1 AND started_at>=?2"),
                [id, crate::day_start()], |r| r.get(0))?;
            if cap.is_none_or(|n| n > used) {
                tx.execute("DELETE FROM settings WHERE key=?1", [hold_key])?;
            }
        }
        tx.commit()?;
        Ok(cap)
    }

    /// A person's replies today went over their daily allowance (#171): the hold for Needs you ("hold:person:<their
    /// chat>"), whose Allow more today lets them go over it for the rest of the day. None: under it, no cap, or allowed.
    pub fn over_allowance(&self, person: i64, day_start: i64) -> Result<Option<(String, Hold)>> {
        let Some(cap) = self.caps()?[3] else { return Ok(None) };
        let waive = format!("cap_waived:person:{person}");
        if self.setting(&waive)? == Some(Local::now().format("%Y-%m-%d").to_string()) {
            return Ok(None);
        }
        let used: i64 = self.c().query_row(&format!("SELECT coalesce(sum({WEIGHED}), 0) FROM runs WHERE started_at >= ?1 AND person = ?2"), params![day_start, person], |r| r.get(0))?;
        if used < cap {
            return Ok(None);
        }
        let why = format!("{} reached the daily allowance of {} tokens ({} used today)", self.chat_title(person)?, k(cap), k(used));
        Ok(Some((format!("hold:person:{person}"), Hold { until: midnight(), why, waive: Some(waive) })))
    }

    /// The first daily cap a run of this routine would go over, counting tokens since `day_start`: (the hold's key, the
    /// hold). None when it's under all of them, or the person let it go over today.
    pub fn over_cap(&self, r: &Routine, day_start: i64) -> Result<Option<(String, Hold)>> {
        let today = Local::now().format("%Y-%m-%d").to_string();
        let tokens = |sql: &str, p: i64| -> Result<i64> {
            Ok(self.c().query_row(&format!("SELECT coalesce(sum({WEIGHED}), 0) FROM runs WHERE started_at >= ?1 AND {sql}"), params![day_start, p], |r| r.get(0))?)
        };
        let [per_routine, per_bot, per_day, _] = self.caps()?;
        // Permission to exceed a small personal budget does not waive the shared ceiling.
        let used = tokens("routine_id = ?2", r.id)?;
        let own = self.routine_cap(r.id)?.filter(|n| per_routine.is_none_or(|g| *n < g));
        let checks = [
            (own, format!("cap_waived:own:{}", r.id), format!("hold:routine:{}", r.id), used, "this routine's own budget"),
            (per_routine, format!("cap_waived:routine:{}", r.id), format!("hold:routine:{}", r.id), used, "this routine"),
            (per_bot, format!("cap_waived:bot:{}", r.bot_id), format!("hold:{}", r.bot_id), tokens("bot_id = ?2", r.bot_id)?, "this bot"),
            (per_day, "cap_waived:day".to_string(), format!("hold:{}", r.bot_id), tokens("?2 = ?2", 0)?, "all your bots together"),
        ];
        for (cap, waive, key, used, who) in checks {
            let Some(cap) = cap else { continue };
            if used < cap || self.setting(&waive)?.as_deref() == Some(today.as_str()) {
                continue;
            }
            let why = format!("{who} reached the daily cap of {} tokens ({} used today)", k(cap), k(used));
            return Ok(Some((key, Hold { until: midnight(), why, waive: Some(waive) })));
        }
        Ok(None)
    }

    // ---------- daily digest ----------

    pub fn digest_add(&self, bot: i64, chat: i64, routine: i64, text: &str, tainted: bool) -> Result<()> {
        self.c().execute(
            "INSERT INTO digest_items(bot_id, chat_id, routine_id, text, ts, tainted) VALUES (?1,?2,?3,?4,?5,?6)",
            params![bot, chat, routine, text, now(), tainted],
        )?;
        Ok(())
    }

    /// Mimir's own line in the next digest (a monthly budget's alert): no routine, never outside content.
    pub fn digest_note(&self, bot: i64, chat: i64, text: &str) -> Result<()> {
        self.c().execute("INSERT INTO digest_items(bot_id, chat_id, routine_id, text, ts, tainted) VALUES (?1,?2,NULL,?3,?4,0)", params![bot, chat, text, now()])?;
        Ok(())
    }

    /// A bot's unsent digest items, oldest first.
    pub fn digest_pending(&self, bot: i64) -> Result<Vec<DigestItem>> {
        let c = self.c();
        let mut st = c.prepare("SELECT id, chat_id, routine_id, text, tainted FROM digest_items WHERE bot_id=?1 AND sent_at IS NULL ORDER BY id")?;
        let v = st.query_map([bot], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))?.collect::<Result<_, _>>()?;
        Ok(v)
    }

    pub fn digest_mark_sent(&self, ids: &[i64]) -> Result<()> {
        let c = self.c();
        for id in ids {
            c.execute("UPDATE digest_items SET sent_at=?2 WHERE id=?1", params![id, now()])?;
        }
        Ok(())
    }

    /// Quiet checks in the digest lane that ran since `since` and found nothing.
    pub fn quiet_nothing_since(&self, bot: i64, chat: i64, since: i64) -> Result<i64> {
        Ok(self.c().query_row(
            "SELECT count(*) FROM runs r JOIN routines o ON o.id = r.routine_id
              WHERE r.bot_id=?1 AND r.chat_id=?2 AND r.trigger='routine' AND r.started_at > ?3 AND r.status IN ('ok','unchanged') AND coalesce(r.reply,'') = ''
                AND o.quiet = 1 AND o.delivery = 'digest'",
            params![bot, chat, since],
            |r| r.get(0),
        )?)
    }

    /// A routine that came due late gets one `missed` row in the run log, for the slots it didn't run at, so its history
    /// and Needs you show it. Then it runs once, now (the scheduler goes on as before). `away`: Mimir wasn't running at
    /// the time (it started after); otherwise the computer slept or a long run held the scheduler up.
    pub fn routine_missed(&self, r: &Routine, now: i64, why: &str) -> Result<Option<i64>> {
        if now - r.next_fire < MISSED_AFTER {
            return Ok(None);
        }
        let (mut slots, mut last) = (1, r.next_fire);
        // ponytail: walks the skipped slots one by one, capped; a 15-minute check off for a week is 672.
        while !r.once && slots < 1000 {
            match next_fire(&r.cron, last) {
                Ok(n) if n <= now - MISSED_AFTER => (slots, last) = (slots + 1, n),
                _ => break,
            }
        }
        let day = |t: i64| Local.timestamp_opt(t, 0).single().map(|d| d.date_naive());
        let at = |t: i64| match Local.timestamp_opt(t, 0).single() {
            Some(d) if day(t) == day(now) => d.format("%H:%M").to_string(),
            Some(d) => d.format("%a %-d %b %H:%M").to_string(),
            None => String::new(),
        };
        let what = if slots == 1 { format!("Didn't run at {}", at(r.next_fire)) } else { format!("Missed {slots} runs, {} to {}", at(r.next_fire), at(last)) };
        let c = self.c();
        c.execute(
            "INSERT INTO runs(bot_id, chat_id, trigger, routine_id, provider, status, error, started_at, ended_at)
             VALUES (?1, ?2, 'routine', ?3, '', 'missed', ?4, ?5, ?6)",
            params![r.bot_id, r.chat_id, r.id, format!("{what}: {why}. It ran at {} instead.", at(now)), r.next_fire, now],
        )?;
        Ok(Some(c.last_insert_rowid()))
    }

    /// Per routine in a chat: its last runs (newest first: ok | error | missed | running, and when) and its use over
    /// 30 days, so a routine that keeps failing, or quietly costs a lot, shows on the routine itself.
    pub fn routine_stats(&self, chat: i64, now: i64) -> Result<Vec<RoutineStats>> {
        let c = self.c();
        let mut st = c.prepare(
            &format!("SELECT routine_id, coalesce(sum(status NOT IN ('missed','unchanged')), 0), coalesce(sum({WEIGHED}), 0), sum(cost_usd), coalesce(sum(status='error'), 0), coalesce(sum(status='missed'), 0), coalesce(sum(status='unchanged'), 0)
               FROM runs WHERE chat_id=?1 AND routine_id IS NOT NULL AND trigger='routine' AND started_at >= ?2 GROUP BY routine_id"),
        )?;
        let mut v: Vec<RoutineStats> = st
            .query_map(params![chat, now - 30 * 86400], |r| {
                Ok(RoutineStats { id: r.get(0)?, runs: r.get(1)?, tokens: r.get(2)?, cost_usd: r.get(3)?, failed: r.get(4)?, missed: r.get(5)?, unchanged: r.get(6)?, ignored: vec![], last: vec![], read: None, asked: false })
            })?
            .collect::<Result<_, _>>()?;
        let mut last = c.prepare(&format!("SELECT status, started_at, {WEIGHED} FROM runs WHERE routine_id=?1 AND chat_id=?2 AND trigger='routine' ORDER BY started_at DESC, id DESC LIMIT 8"))?;
        for s in &mut v {
            s.last = last.query_map(params![s.id, chat], |r| Ok(RunMark { status: r.get(0)?, at: r.get(1)?, tokens: r.get(2)? }))?.collect::<Result<_, _>>()?;
        }
        // After the connection is let go (routine_noise takes it again).
        drop(last);
        drop(st);
        drop(c);
        let unread = if v.is_empty() { vec![] } else { self.routines_unread(now)? };
        for s in &mut v {
            s.ignored = self.routine_noise(s.id)?;
            s.read = self.routine_reads(s.id, chat)?;
            s.asked = unread.iter().any(|u| u.routine_id == s.id) || self.unread_kept(s.id, now)?;
        }
        Ok(v)
    }

    /// Every routine of a chat or bot being deleted (`of`: the column), each with all that's kept for it: a later routine
    /// may get its number, and must not get its web address or the events waiting for it.
    pub(super) fn routines_delete(&self, of: &str, id: i64) -> Result<()> {
        let all: Vec<(i64, i64)> = self.c().prepare(&format!("SELECT chat_id, id FROM routines WHERE {of}=?1"))?.query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
        for (chat, routine) in all {
            self.routine_delete(chat, routine)?;
        }
        Ok(())
    }

    pub fn routine_delete(&self, chat: i64, id: i64) -> Result<bool> {
        self.routine_delete_checked(chat, id, None)
    }

    pub(crate) fn routine_delete_checked(&self, chat: i64, id: i64, revision: Option<&str>) -> Result<bool> {
        let mut c = self.c();
        let tx = c.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let gone = tx.execute(
            "DELETE FROM routines WHERE id=?1 AND chat_id=?2 AND (?3 IS NULL OR revision=?3)",
            params![id, chat, revision],
        )? > 0;
        if gone {
            // An answer cannot slip between removing the routine and closing its cards.
            Self::approvals_drop_for_routine(&tx, id)?;
            tx.execute("DELETE FROM settings WHERE key IN (?1, ?2, ?3, ?4, ?5, ?6, ?7)", [
                format!("hold:routine:{id}"), format!("webhook:{id}"), format!("webhook-seen:{id}"),
                crate::tools::routine_private_key(id), crate::tools::drift_key(id), running_key(id), slot_key(id),
            ])?;
            tx.execute("DELETE FROM settings WHERE key IN (?1, ?2, ?3)", [routine_cap_key(id), format!("cap_waived:own:{}", id), format!("cap_waived:routine:{id}")])?;
            tx.execute("DELETE FROM settings WHERE key IN (?1, ?2, ?3)", [fails_key(id), failing_key(id), phone_key(id)])?;
            tx.execute("DELETE FROM settings WHERE key IN (?1, ?2, ?3, ?4, ?5)", Scope::Routine(id).keys())?;
            tx.execute("DELETE FROM routine_events WHERE routine_id=?1", [id])?;
            Self::unread_forget(&tx, id)?;
        }
        tx.commit()?;
        Ok(gone)
    }

    /// Advance before running so a crash mid-run can't fire the same slot twice. A one-off stays until its run is done
    /// (routine_done), parked at IDLE meanwhile: one Mimir stopped in the middle of waits for the person
    /// (close_interrupted), as it may have done part of it already.
    pub fn routine_advance(&self, r: &Routine) -> Result<()> {
        // One that ends after its first event has no time to try again at: it waits for its events, like any other.
        if r.once && r.cron.is_empty() {
            self.c().execute("UPDATE routines SET next_fire=?2 WHERE id=?1", params![r.id, IDLE])?;
            return Ok(());
        }
        let next = next_fire(&r.cron, now().max(r.next_fire))?;
        self.c().execute("UPDATE routines SET next_fire=?2 WHERE id=?1", params![r.id, next])?;
        Ok(())
    }

    // ---------- pause ----------

    /// The person paused all bots (None) or one, until a time or (0) until they resume. While paused nothing runs on
    /// its own, and messaging apps are told so.
    pub fn pause_set(&self, bot: Option<i64>, until: i64) -> Result<()> {
        self.set_setting(&pause_key(bot), &until.to_string())
    }

    /// End a pause (resumed, or its time came). Routines that came due meanwhile move on to their next time, as if
    /// they'd run: no rush of catch-up runs, and nothing shows as missed. A one-off (a reminder) still runs once.
    // ponytail: a slot due after a timed pause ended, while the computer slept, is skipped too, not run late
    pub fn pause_end(&self, bot: Option<i64>) -> Result<()> {
        self.skip_missed(bot)?;
        // Moved on first, then unpaused: a scheduler pass in between still sees the pause.
        self.c().execute("DELETE FROM settings WHERE key=?1", [pause_key(bot)])?;
        Ok(())
    }

    /// Repeating routines that came due while they couldn't run move on to their next time, as if they'd run.
    /// A one-off that came due meanwhile is due now: it still runs once, and isn't logged as missed (it was paused).
    fn skip_missed(&self, bot: Option<i64>) -> Result<()> {
        let t = now();
        for r in self.routines_where("(?1 IS NULL OR bot_id = ?1) AND next_fire <= ?2 AND once = 0", params![bot, t])? {
            self.c().execute("UPDATE routines SET next_fire=?2, retries=0 WHERE id=?1", params![r.id, next_fire(&r.cron, t)?])?;
        }
        self.c().execute("UPDATE routines SET next_fire=?2 WHERE (?1 IS NULL OR bot_id = ?1) AND next_fire < ?2 AND once = 1", params![bot, t])?;
        Ok(())
    }

    // ---------- away ----------

    /// When the person last wrote to any bot themselves (not a guest, a routine or another bot), or pressed Resume.
    /// None: never yet.
    pub fn last_seen(&self) -> Result<Option<i64>> {
        let wrote: Option<i64> = self.c().query_row("SELECT max(started_at) FROM runs WHERE trigger = 'message' AND person IS NULL", [], |r| r.get(0))?;
        let resumed = self.setting(SEEN_KEY)?.and_then(|v| v.parse::<i64>().ok());
        Ok(wrote.max(resumed))
    }

    /// Days without a word from the person before routines pause (setting away_days; 0: never). Default a week.
    pub fn away_days(&self) -> i64 {
        self.setting("away_days").ok().flatten().and_then(|v| v.parse().ok()).unwrap_or(AWAY_DAYS)
    }

    /// Since when routines are paused because the person has been away, if they are. Unlike a pause, bots still answer.
    pub fn away(&self) -> Option<i64> {
        self.setting(AWAY_KEY).ok().flatten().and_then(|v| v.parse().ok())
    }

    /// Pause routines if the person has been away longer than away_days. True only for the call that paused them (one
    /// bot's scheduler of several), so the person is told once.
    pub fn away_check(&self, now: i64) -> Result<bool> {
        let days = self.away_days();
        if days <= 0 || self.away().is_some() || self.last_seen()?.is_none_or(|t| now - t <= days * 86400) {
            return Ok(false);
        }
        Ok(self.c().execute("INSERT OR IGNORE INTO settings(key, value) VALUES (?1, ?2)", params![AWAY_KEY, now.to_string()])? == 1)
    }

    /// They're back (they wrote, or pressed Resume): routines go on from their next time, without a rush of catch-ups.
    /// True if they were paused.
    pub fn away_end(&self) -> Result<bool> {
        if self.away().is_none() {
            return Ok(false);
        }
        self.skip_missed(None)?;
        // Being back starts the wait over, also when they pressed Resume without writing (else the next pass pauses again).
        self.set_setting(SEEN_KEY, &now().to_string())?;
        self.c().execute("DELETE FROM settings WHERE key=?1", [AWAY_KEY])?;
        Ok(true)
    }

    /// Pauses that haven't ended: (the bot, or None for all; until, 0 for until resumed).
    pub fn pauses(&self, now: i64) -> Result<Vec<(Option<i64>, i64)>> {
        let c = self.c();
        let mut st = c.prepare("SELECT key, value FROM settings WHERE key LIKE 'pause:%'")?;
        let v: Vec<(String, String)> = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
        Ok(v.into_iter()
            .filter_map(|(k, v)| Some((k.strip_prefix("pause:")?.parse().ok(), v.parse::<i64>().ok()?)))
            .filter(|&(_, until)| until == 0 || until > now)
            .collect())
    }

    /// Whether this bot is paused (its own pause or everyone's): Some(until), 0 for until resumed; the later end wins.
    /// A pause whose time has come is ended here.
    pub fn paused(&self, bot: i64, now: i64) -> Result<Option<i64>> {
        let mut out: Option<i64> = None;
        for who in [None, Some(bot)] {
            let Some(until) = self.setting(&pause_key(who))?.and_then(|v| v.parse::<i64>().ok()) else { continue };
            if until != 0 && until <= now {
                self.pause_end(who)?;
            } else {
                out = Some(match out {
                    Some(0) => 0,
                    Some(o) if until != 0 => o.max(until),
                    _ => until,
                });
            }
        }
        Ok(out)
    }
}


const AWAY_KEY: &str = "away_since";
pub(super) const SEEN_KEY: &str = "away_resumed";
const AWAY_DAYS: i64 = 7;

fn pause_key(bot: Option<i64>) -> String {
    bot.map_or("pause:all".into(), |b| format!("pause:{b}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono_tz::Europe::Amsterdam;

    fn at(s: &str) -> i64 {
        chrono::DateTime::parse_from_rfc3339(s).unwrap().timestamp()
    }

    fn open(name: &str) -> Db {
        let p = std::env::temp_dir().join(format!("mimir-{name}-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&p);
        Db::open(&p).unwrap()
    }

    #[test]
    fn old_routine_controls_cannot_overwrite_a_new_edit_or_delete_a_replacement() -> Result<()> {
        let db = open("stale-routine-controls");
        let old = db.routine_create(1, 0, "0 19 * * *", "travel brief", false)?;
        assert!(!old.revision.is_empty());
        assert!(db.routine_update(0, old.id, "0 13 * * Mon", "trains", true, false, None)?);
        let options = RoutineOptions { expected_revision: Some(old.revision.clone()), ..Default::default() };
        assert!(!db.routine_edit(0, old.id, &old.cron, &old.prompt, false, true, options)?);
        let latest = db.routine(old.id)?.unwrap();
        assert_eq!((latest.prompt.as_str(), latest.cron.as_str(), latest.quiet, latest.paused), ("trains", "0 13 * * Mon", true, false));
        assert!(!db.routine_delete_checked(0, old.id, Some(&old.revision))?);
        assert!(db.routine_delete_checked(0, old.id, Some(&latest.revision))?);
        let replacement = db.routine_create(1, 0, &latest.cron, &latest.prompt, true)?;
        assert_eq!(replacement.id, old.id);
        assert!(!db.routine_delete_checked(0, old.id, Some(&latest.revision))?);
        assert!(db.routine_delete_checked(0, old.id, Some(&replacement.revision))?);
        Ok(())
    }

    #[test]
    fn the_clock_only_goes_forward_across_daylight_saving() {
        // Every minute of both nights the clocks change in Amsterdam, for schedules in and around the odd hour.
        for (from, to) in [("2026-10-24T22:00:00Z", "2026-10-25T04:00:00Z"), ("2026-03-28T22:00:00Z", "2026-03-29T04:00:00Z")] {
            for cron in ["*/15 * * * *", "30 2 * * *", "0 * * * *", "*/5 2 * * *", "0 3 * * *"] {
                let mut t = at(from);
                while t < at(to) {
                    let n = next_fire_in(cron, t, &Amsterdam).unwrap();
                    assert!(n > t && n - t <= 86_400 + 3600, "{cron} after {t}: {n}");
                    t += 60;
                }
            }
        }
        // Clocks back (03:00 summer time is 02:00 again, at 01:00 UTC). Woken at 02:10 the second time: the next
        // quarter is 02:15 that same second time, not the summer one 55 minutes ago.
        assert_eq!(next_fire_in("*/15 * * * *", at("2026-10-25T01:10:00Z"), &Amsterdam).unwrap(), at("2026-10-25T01:15:00Z"));
        // A run at 02:30 happens once that night, at the first 02:30.
        let first = next_fire_in("30 2 * * *", at("2026-10-24T12:00:00Z"), &Amsterdam).unwrap();
        assert_eq!(first, at("2026-10-25T00:30:00Z"));
        assert_eq!(next_fire_in("30 2 * * *", first, &Amsterdam).unwrap(), at("2026-10-26T01:30:00Z"));
        // Clocks forward (02:00 is 03:00, at 01:00 UTC): a 02:30 run that day runs at 03:00, not skipped; then as usual.
        let sprung = next_fire_in("30 2 * * *", at("2026-03-28T12:00:00Z"), &Amsterdam).unwrap();
        assert_eq!(sprung, at("2026-03-29T01:00:00Z"));
        assert_eq!(next_fire_in("30 2 * * *", sprung, &Amsterdam).unwrap(), at("2026-03-30T00:30:00Z"));
        // An every-15-minutes check runs once for the missing hour, at 03:00, then on.
        let q = next_fire_in("*/15 * * * *", at("2026-03-29T00:50:00Z"), &Amsterdam).unwrap();
        assert_eq!(q, at("2026-03-29T01:00:00Z"));
        assert_eq!(next_fire_in("*/15 * * * *", q, &Amsterdam).unwrap(), at("2026-03-29T01:15:00Z"));
    }

    #[test]
    fn what_came_waits_through_a_pause_and_an_edit() {
        let db = open("event-queue");
        let r = db.routine_create(1, 0, "slack:#deploys failed", "tell me", false).unwrap();
        let due = |db: &Db| db.due(1, now()).unwrap().iter().any(|x| x.id == r.id);
        assert!(!due(&db), "nothing came");
        // Paused: a deploy fails meanwhile; resumed, it runs on it, not at the next matching message.
        db.pause_set(Some(1), 0).unwrap();
        db.routine_event_add(r.id, "#deploys · ci: build failed").unwrap();
        db.pause_end(Some(1)).unwrap();
        assert_eq!(db.routine(r.id).unwrap().unwrap().next_fire, IDLE, "pause_end moved it on");
        assert!(due(&db), "but what came is still due");
        // A prompt edit, a pause and a resume of the routine itself keep it.
        assert!(db.routine_update(0, r.id, "slack:#deploys  failed", "tell me, briefly", false, true, None).unwrap());
        assert!(!due(&db), "paused");
        assert!(db.routine_update(0, r.id, "slack:#deploys failed", "tell me, briefly", false, false, None).unwrap());
        assert!(due(&db) && db.routine_events(r.id).unwrap().len() == 1);
        // A try again's time is kept through an edit too (a usage limit, say).
        db.routine_retry(&db.routine(r.id).unwrap().unwrap(), now() + 3600).unwrap();
        assert!(db.routine_update(0, r.id, "slack:#deploys failed", "tell me", false, false, None).unwrap());
        let kept = db.routine(r.id).unwrap().unwrap();
        assert!(kept.retries == 1 && kept.next_fire > now() + 3000 && !due(&db), "{kept:?}");
        // Another trigger: what came was for the old one, so it isn't run on it.
        assert!(db.routine_update(0, r.id, "slack:#alerts", "tell me", false, false, None).unwrap());
        let moved = db.routine(r.id).unwrap().unwrap();
        assert!(db.routine_events(r.id).unwrap().is_empty() && moved.retries == 0 && moved.next_fire == IDLE && !due(&db), "{moved:?}");
        // Past its end, an event doesn't run it.
        db.routine_event_add(r.id, "#alerts · late").unwrap();
        db.c().execute("UPDATE routines SET ends=?2, next_fire=?3 WHERE id=?1", params![r.id, now() - 60, IDLE]).unwrap();
        assert!(!due(&db));
    }

    #[test]
    fn a_run_cut_off_isnt_run_again_on_what_it_saw() {
        let db = open("event-cutoff");
        // A repeating webhook routine cut off mid-run: what it saw is let go; what came since still runs.
        let r = db.routine_create(1, 0, "webhook", "say what the build did", false).unwrap();
        db.routine_event_add(r.id, "red").unwrap();
        let upto = db.routine_events(r.id).unwrap()[0].0;
        db.routine_advance(&db.routine(r.id).unwrap().unwrap()).unwrap();
        db.routine_running(&db.routine(r.id).unwrap().unwrap(), upto).unwrap();
        db.routine_event_add(r.id, "green").unwrap();
        assert!(db.due(1, now()).unwrap().iter().any(|x| x.id == r.id), "the new call");
        assert_eq!(db.routine_events(r.id).unwrap().into_iter().map(|e| e.1).collect::<Vec<_>>(), vec!["green"]);
        // "Tell me when the invoice comes", cut off: it waits in Needs you with the invoice, and Run again runs it.
        let once = db.routine_create(1, 0, "webhook", "file the invoice", false).unwrap();
        db.routine_set_once(once.id).unwrap();
        db.routine_event_add(once.id, "invoice").unwrap();
        let once = db.routine(once.id).unwrap().unwrap();
        db.routine_advance(&once).unwrap();
        db.routine_running(&once, db.routine_events(once.id).unwrap()[0].0).unwrap();
        db.due(1, now()).unwrap();
        let key = format!("hold:routine:{}", once.id);
        assert!(db.hold(&key).unwrap().is_some_and(|h| h.until == IDLE && h.why.contains("interrupted")));
        assert_eq!(db.routine_events(once.id).unwrap().len(), 1, "kept");
        db.due(1, now()).unwrap();
        assert!(db.setting(&running_key(once.id)).unwrap().is_none(), "dealt with once");
        db.hold_clear(&key, true).unwrap();
        assert!(db.due(1, now()).unwrap().iter().any(|x| x.id == once.id));
        // A run that finished, worked or not, leaves no mark.
        let fine = db.routine(r.id).unwrap().unwrap();
        db.routine_running(&fine, 0).unwrap();
        db.routine_done(&fine, true).unwrap();
        db.routine_running(&fine, 0).unwrap();
        db.routine_retry(&fine, now() + 300).unwrap();
        assert!(db.setting(&running_key(r.id)).unwrap().is_none());
    }

    #[test]
    fn an_unchanged_check_keeps_real_failures() {
        let db = open("unchanged-fails");
        let r = db.routine_create(1, 0, "*/15 * * * *", "watch the page", true).unwrap();
        let run = db.run_start(1, 0, "routine", Some(r.id), "claude -p").unwrap();
        db.run_finish(run, Err("Not logged in · Please run /login")).unwrap();
        db.routine_retry(&r, now() + 300).unwrap();
        db.routine_done(&r, false).unwrap();
        assert_eq!(db.routine_failed(&r, Some(run), "Not logged in").unwrap(), 1);
        // The page hasn't changed, so no AI ran: the tries start over, but the account is still signed out.
        db.routine_retry(&r, now() + 300).unwrap();
        db.routine_unchanged(&db.routine(r.id).unwrap().unwrap()).unwrap();
        let x = db.routine(r.id).unwrap().unwrap();
        assert_eq!((x.retries, x.fails), (0, 1));
        assert!(db.runs_failed(0).unwrap().iter().any(|f| f.id == run), "still in Needs you");
        // A run that works heals it.
        db.routine_done(&x, true).unwrap();
        assert!(db.runs_failed(0).unwrap().is_empty() && db.routine(r.id).unwrap().unwrap().fails == 0);
    }

    #[test]
    fn a_one_off_due_in_a_pause_runs_after_it_without_showing_as_missed() {
        let db = open("pause-one-off");
        let once = db.routine_once(1, 0, now() + 60, "call mum", false).unwrap();
        let every = db.routine_create(1, 0, "0 * * * *", "check", false).unwrap();
        // Both came due two hours ago, in the pause.
        db.c().execute("UPDATE routines SET next_fire=?1 WHERE id IN (?2, ?3)", params![now() - 7200, once.id, every.id]).unwrap();
        db.pause_set(None, 0).unwrap();
        db.pause_end(None).unwrap();
        let o = db.routine(once.id).unwrap().unwrap();
        assert!(o.next_fire >= now() - 2 && o.next_fire <= now(), "due now, still once: {o:?}");
        assert_eq!(db.routine_missed(&o, now(), ASLEEP).unwrap(), None, "paused, not missed");
        assert!(db.due(1, now()).unwrap().iter().any(|x| x.id == once.id));
        assert!(db.routine(every.id).unwrap().unwrap().next_fire > now(), "a repeating one moves on to its next time");
    }

    #[tokio::test]
    async fn the_phone_setting_is_the_persons_and_goes_with_the_routine() {
        let db = open("phone");
        let opts = |p: &str| RoutineOptions { phone: Some(p.into()), ..Default::default() };
        let r = db.routine_add(1, 0, "0 9 * * *", "weather", false, None, false, opts("always")).unwrap();
        assert_eq!(db.routine(r.id).unwrap().unwrap().phone, "always");
        assert!(db.routine_add(1, 0, "0 9 * * *", "x", false, None, false, opts("loud")).is_err());
        // An edit without it keeps it; "" is back to the phone's own settings.
        assert!(db.routine_edit(0, r.id, "0 9 * * *", "weather", false, false, RoutineOptions::default()).unwrap());
        assert_eq!(db.routine(r.id).unwrap().unwrap().phone, "always");
        assert!(db.routine_edit(0, r.id, "0 9 * * *", "weather", false, false, opts("never")).unwrap());
        assert_eq!(db.setting(&phone_key(r.id)).unwrap().as_deref(), Some("never"));
        assert!(db.routine_edit(0, r.id, "0 9 * * *", "weather", false, false, opts("")).unwrap());
        assert_eq!(db.setting(&phone_key(r.id)).unwrap(), None);
        // A bot's routine tools can't set it, whatever they pass.
        let ctx = crate::tools::ToolCtx::new(db.clone(), 1, 0);
        crate::tools::call(&ctx, "routine_update", &serde_json::json!({"id": r.id, "prompt": "weather", "phone": "always"})).await.unwrap();
        crate::tools::call(&ctx, "routine_create", &serde_json::json!({"cron": "0 7 * * *", "prompt": "news", "phone": "always"})).await.unwrap();
        assert_eq!(db.routines(0).unwrap().len(), 2);
        assert!(db.routines(0).unwrap().iter().all(|x| x.phone.is_empty()));
        // Deleted with the routine.
        assert!(db.routine_edit(0, r.id, "0 9 * * *", "weather", false, false, opts("never")).unwrap());
        assert!(db.routine_delete(0, r.id).unwrap());
        assert_eq!(db.setting(&phone_key(r.id)).unwrap(), None);
    }
}
