//! Usage forecast and budgets (Settings → Limits): weighed token history, where today is heading against the daily
//! caps, and each routine against its cap. Plain arithmetic on the run log and the schedule, never an AI call. A read
//! like Today: it never does the scheduler's maintenance (no due(), no paused()).
//!
//! Privacy: totals count every run (the caps do), but only your own chats' routines are named. A guest's chat or the
//! incognito chat shows up as one anonymous "other chats" number, with no prompt or title.
use super::routines::{IDLE, hold_covers, next_fire, routine_cap_key};
use super::today::OWN_CHATS;
use super::*;
use super::budget::{Budget, BudgetUse, Scope, Spent, month_end, month_key, month_start, spent_rows};

/// Days of history shown, today included.
const HISTORY_DAYS: usize = 14;
/// Days a routine's per-run average and the replies' daily average are taken over.
const AVERAGE_DAYS: i64 = 14;
/// Slots counted for one routine in what's left of a day (an every-minute check has 1,440).
const MAX_SLOTS: i64 = 1_500;
/// Share of a cap at which a forecast starts to warn.
const NEAR: f64 = 0.8;

#[derive(Debug, Serialize)]
pub struct DayUse {
    /// The local date, YYYY-MM-DD.
    pub day: String,
    pub start: i64,
    pub routines: i64,
    /// Replies, rehearsals and everything else that isn't a scheduled routine run.
    pub other: i64,
    pub total: i64,
}

#[derive(Debug, Serialize)]
pub struct TodayUse {
    pub used: i64,
    pub routines: i64,
    pub other: i64,
    /// What today should end at: used so far, plus each routine's runs still to come at its average, plus the
    /// replies' daily average for the part of the day that's left.
    pub projected: i64,
    pub projected_routines: i64,
    pub projected_other: i64,
    /// Of the day, how much is left (0..1).
    pub left: f64,
}

#[derive(Debug, Serialize)]
pub struct CapUse {
    pub cap: Option<i64>,
    pub used: i64,
    pub projected: i64,
    /// Someone let it go over today (Needs you → Let it go on today).
    pub waived: bool,
    /// ok | near | will_reach | over | waived | none (no cap)
    pub status: String,
}

#[derive(Debug, Serialize)]
pub struct BotUse {
    pub bot_id: i64,
    #[serde(flatten)]
    pub usage: CapUse,
    pub held: bool,
}

#[derive(Debug, Serialize)]
pub struct RoutineUse {
    pub id: i64,
    pub bot_id: i64,
    pub chat_id: i64,
    /// The prompt's first line, shortened.
    pub title: String,
    pub cron: String,
    pub paused: bool,
    /// On hold now (its own, its bot's, or a usage limit), until `held_until`.
    pub held: bool,
    pub held_until: Option<i64>,
    /// Runs in the last 14 days (quiet checks that found nothing count, at 0 tokens).
    pub runs: i64,
    /// Average weighed tokens a run. None: no runs yet; `per_run_guess` then stands in.
    pub per_run: Option<i64>,
    pub per_run_guess: bool,
    /// Runs left today that the schedule says will happen.
    pub runs_left: i64,
    /// "Each routine" (None: no cap).
    pub global_cap: Option<i64>,
    /// Its own cap, if set (it can only be tighter).
    pub own_cap: Option<i64>,
    #[serde(flatten)]
    pub usage: CapUse,
}

#[derive(Debug, Serialize)]
pub struct Warning {
    /// info | warn | over
    pub level: String,
    /// day | bot | routine | trend | estimated | nocaps | idle_cap
    pub kind: String,
    pub text: String,
    pub routine_id: Option<i64>,
    pub bot_id: Option<i64>,
}

#[derive(Debug, Serialize)]
pub struct Caps {
    pub routine: Option<i64>,
    pub bot: Option<i64>,
    pub day: Option<i64>,
    pub person: Option<i64>,
}

#[derive(Debug, Serialize)]
pub struct Forecast {
    pub now: i64,
    pub day_start: i64,
    pub day_end: i64,
    pub caps: Caps,
    pub today: TodayUse,
    /// Oldest first, today last.
    pub history: Vec<DayUse>,
    /// Daily average over the last 7 full days, and the 7 before.
    pub avg_7d: i64,
    pub avg_prev_7d: i64,
    /// This calendar month: spent so far, against its budgets.
    pub month: MonthUse,
    /// All bots together against "All bots together".
    pub all: CapUse,
    pub bots: Vec<BotUse>,
    pub routines: Vec<RoutineUse>,
    /// Routines in a guest's chat or the incognito chat, today: counted, never named.
    pub other_chats_today: i64,
    /// Runs of the last 14 days whose tokens were worked out from the text (the account didn't say).
    pub estimated_runs: i64,
    pub warnings: Vec<Warning>,
}

/// One part of the month's spending (a bot, a routine, an account, a channel).
#[derive(Debug, Serialize)]
pub struct MonthPart {
    /// bot:<id>, routine:<id>, or the account's or channel's name.
    pub key: String,
    pub bot_id: Option<i64>,
    pub routine_id: Option<i64>,
    /// A routine's first line; an account's or channel's name.
    pub label: String,
    #[serde(flatten)]
    pub spent: Spent,
    /// Its monthly budget, if it has one (bots and routines).
    pub budget: Option<BudgetUse>,
    /// Its account reports prices, so a budget in money can work.
    pub priced: bool,
    /// Those prices are Claude's list prices, not a bill on a Claude plan.
    pub list_price: bool,
}

#[derive(Debug, Serialize)]
pub struct MonthUse {
    /// YYYY-MM.
    pub month: String,
    pub start: i64,
    pub end: i64,
    pub total: Spent,
    /// At this pace, by the end of the month (None in its first day).
    pub projected_tokens: Option<i64>,
    pub projected_usd: Option<f64>,
    /// All bots together's budget, and whether some bot reports prices.
    pub all: Option<BudgetUse>,
    pub priced: bool,
    pub bots: Vec<MonthPart>,
    /// Your own chats' routines; a guest's or the incognito chat's are in `other_chats`, never named.
    pub routines: Vec<MonthPart>,
    pub other_chats: Spent,
    pub accounts: Vec<MonthPart>,
    pub channels: Vec<MonthPart>,
    /// What cleared history or a deleted bot took with it this month: still counted, in the total and its bot.
    pub kept: Spent,
    /// A bot uses Claude, whose money figures are list prices, not a bill on a Claude plan (OpenRouter's are real costs).
    pub list_price: bool,
}

/// The account a run used, by its provider as the run log names it (`Provider::name`).
fn account_of(p: &str) -> String {
    let named = [("claude -p", "Claude"), ("codex exec", "ChatGPT (Codex)"), ("grok -p", "Grok"), ("ChatGPT plan", "ChatGPT plan")];
    if let Some((_, n)) = named.iter().find(|(k, _)| p.starts_with(k)) {
        return (*n).into();
    }
    if p.ends_with(" on your Grok plan") {
        return "Grok plan".into();
    }
    let host = p.rsplit_once(" @ ").and_then(|(_, base)| url::Url::parse(base).ok()).and_then(|u| u.host_str().map(str::to_lowercase));
    match host.as_deref() {
        Some("openrouter.ai") => "OpenRouter".into(),
        Some("api.openai.com") => "OpenAI".into(),
        Some("api.x.ai") => "xAI".into(),
        Some(h) if h == "localhost" || h.starts_with("127.") || h == "[::1]" => "Local model".into(),
        Some(h) => h.into(),
        None => "Other".into(),
    }
}

/// The app a chat is in: local (the app, and its incognito chat), telegram, slack… or api.
fn channel_of(chat: i64, known: &std::collections::HashMap<i64, String>) -> String {
    match chat {
        0 | crate::INCOGNITO_CHAT => "local".into(),
        c => known.get(&c).cloned().unwrap_or_else(|| if (8_000_000_000_000_000..9_000_000_000_000_000).contains(&c) { "telegram".into() } else { "other".into() }),
    }
}

/// Local midnight starting `d`.
fn midnight_of(d: chrono::NaiveDate) -> i64 {
    d.and_hms_opt(0, 0, 0).and_then(|t| Local.from_local_datetime(&t).earliest()).map_or(0, |t| t.timestamp())
}

fn short(n: i64) -> String {
    match n {
        n if n >= 1_000_000 => format!("{:.1}M", n as f64 / 1e6),
        n if n >= 10_000 => format!("{}k", n / 1000),
        n if n >= 1_000 => format!("{:.1}k", n as f64 / 1e3),
        n => n.to_string(),
    }
}

fn title_of(prompt: &str) -> String {
    let line = prompt.lines().find(|l| !l.trim().is_empty()).unwrap_or("").trim();
    if line.chars().count() > 60 { format!("{}…", line.chars().take(59).collect::<String>()) } else { line.to_string() }
}

fn cap_use(cap: Option<i64>, used: i64, projected: i64, waived: bool) -> CapUse {
    let status = match cap {
        None => "none",
        Some(_) if waived => "waived",
        Some(c) if used >= c => "over",
        Some(c) if projected >= c => "will_reach",
        Some(c) if projected as f64 >= c as f64 * NEAR => "near",
        Some(_) => "ok",
    };
    CapUse { cap, used, projected, waived, status: status.into() }
}

fn warn(level: &str, kind: &str, text: String, routine_id: Option<i64>, bot_id: Option<i64>) -> Warning {
    Warning { level: level.into(), kind: kind.into(), text, routine_id, bot_id }
}

impl Db {
    /// Settings → Limits' forecast. With `routine_id` (and `cap`: tokens, 0 or null to take it off) it first sets that
    /// routine's own daily cap.
    pub fn forecast(&self, a: &serde_json::Value) -> Result<Forecast> {
        // A monthly budget: {scope: all | bot:<id> | routine:<id>, unit: usd | tokens, amount} (amount null: none).
        if let Some(b) = a.get("budget").filter(|v| !v.is_null()) {
            let scope = b["scope"].as_str().and_then(Scope::parse).context("a budget is for all, bot:<id> or routine:<id>")?;
            let budget = match b.get("amount").filter(|v| !v.is_null()) {
                None => None,
                Some(v) => Some(Budget { unit: serde_json::from_value(b["unit"].clone()).context("a budget's unit is usd or tokens")?, amount: v.as_f64().context("a budget is a number")? }),
            };
            self.budget_set(&scope, budget)?;
        }
        if let Some(id) = a.get("routine_id").filter(|v| !v.is_null()) {
            let id = id.as_i64().context("routine_id is a number")?;
            let cap = match a.get("cap") {
                None => bail!("include cap to change a routine budget"),
                Some(serde_json::Value::Null) => None,
                Some(v) => Some(v.as_i64().context("a cap is a whole number of tokens")?),
            };
            self.routine_cap_set(id, cap)?;
        }
        self.forecast_at(now())
    }

    pub(crate) fn forecast_at(&self, t: i64) -> Result<Forecast> {
        let today = Local.timestamp_opt(t, 0).single().map_or_else(|| Local::now().date_naive(), |d| d.date_naive());
        let day_start = midnight_of(today);
        let day_end = midnight_of(today + chrono::Duration::days(1)).max(day_start + 3600);
        let left = ((day_end - t) as f64 / (day_end - day_start) as f64).clamp(0.0, 1.0);
        let today_key = today.format("%Y-%m-%d").to_string();
        let [cap_routine, cap_bot, cap_day, cap_person] = self.caps()?;
        let waived = |k: &str| -> Result<bool> { Ok(self.setting(k)?.as_deref() == Some(today_key.as_str())) };

        // ---- history: every run, weighed as the caps weigh it ----
        // Read two full weeks plus the current partial day in one scan. Only display the latest 14 bars.
        let since = midnight_of(today - chrono::Duration::days(AVERAGE_DAYS));
        let totals = {
            let c = self.c();
            let mut st = c.prepare(&format!(
                "SELECT date(started_at,'unixepoch','localtime'), sum(CASE WHEN trigger='routine' AND routine_id IS NOT NULL THEN {WEIGHED} ELSE 0 END),
                        sum(CASE WHEN trigger='routine' AND routine_id IS NOT NULL THEN 0 ELSE {WEIGHED} END),
                        count(*) FILTER (WHERE NOT (trigger='routine' AND routine_id IS NOT NULL))
                 FROM runs WHERE started_at >= ?1 AND started_at < ?2 GROUP BY 1"
            ))?;
            st.query_map(params![since, day_end], |r| Ok((r.get::<_, String>(0)?, (r.get::<_, i64>(1)?, r.get::<_, i64>(2)?, r.get::<_, i64>(3)?))))?
                .collect::<Result<std::collections::HashMap<_, _>, _>>()?
        };
        let mut history = Vec::with_capacity(HISTORY_DAYS);
        let (mut other_sum, mut other_days) = (0, 0);
        let mut weeks = [0, 0];
        for back in (0..=AVERAGE_DAYS).rev() {
            let d = today - chrono::Duration::days(back);
            let day = d.to_string();
            let (routines, other, count) = totals.get(&day).copied().unwrap_or_default();
            if back > 0 {
                weeks[usize::from(back > 7)] += routines + other;
                other_sum += other;
                other_days += i64::from(count > 0);
            }
            if back < HISTORY_DAYS as i64 {
                history.push(DayUse { day, start: midnight_of(d), routines, other, total: routines + other });
            }
        }
        let (avg_7d, avg_prev_7d) = (weeks[0] / 7, weeks[1] / 7);
        let other_daily = if other_days > 0 { other_sum / other_days } else { 0 };
        let estimated_runs: i64 = self.c().query_row("SELECT count(*) FROM runs WHERE started_at >= ?1 AND estimated = 1", [since], |r| r.get(0))?;

        let (today_routines, today_other) = history.last().map_or((0, 0), |d| (d.routines, d.other));
        let today_used = today_routines + today_other;

        // ---- each routine: average a run, runs still to come today ----
        let all_routines = self.routines_where("1 = 1", [])?;
        let own: std::collections::HashSet<i64> =
            self.routines_where(OWN_CHATS, [crate::INCOGNITO_CHAT])?.into_iter().map(|r| r.id).collect();
        let per_run: std::collections::HashMap<i64, (i64, i64)> = {
            let c = self.c();
            let mut st = c.prepare(&format!(
                "SELECT routine_id, count(*), coalesce(sum({WEIGHED}), 0) FROM runs
                  WHERE trigger='routine' AND routine_id IS NOT NULL AND started_at >= ?1 AND status NOT IN ('missed','running')
                  GROUP BY routine_id"
            ))?;
            st.query_map([since], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?))))?.collect::<Result<_, _>>()?
        };
        let used_today: std::collections::HashMap<i64, i64> = {
            let c = self.c();
            let mut st = c.prepare(&format!("SELECT routine_id, coalesce(sum({WEIGHED}), 0) FROM runs WHERE routine_id IS NOT NULL AND started_at >= ?1 GROUP BY routine_id"))?;
            st.query_map([day_start], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?
        };
        let (all_runs, all_tokens) = per_run.values().fold((0, 0), |(n, s), (rn, rs)| (n + rn, s + rs));
        let guess = if all_runs > 0 { all_tokens / all_runs } else { 0 };
        let holds = self.holds(t)?;
        let paused_all = self.setting("pause:all")?.and_then(|v| v.parse::<i64>().ok());
        let away = self.away().is_some();

        struct Planned {
            r: Routine,
            runs: i64,
            per_run: Option<i64>,
            runs_left: i64,
            hold: Option<i64>,
            used: i64,
        }
        let mut planned = vec![];
        for r in all_routines {
            let (runs, tokens) = per_run.get(&r.id).copied().unwrap_or((0, 0));
            let per = (runs > 0).then(|| tokens / runs);
            let hold = holds.iter().filter(|h| hold_covers(h, &r)).map(|(_, _, _, h)| h.until).max();
            let paused_bot = self.setting(&format!("pause:{}", r.bot_id))?.and_then(|v| v.parse::<i64>().ok());
            // Paused until (0: until resumed) — nothing runs before then.
            let resume = [paused_all, paused_bot].into_iter().flatten().map(|u| if u == 0 { i64::MAX } else { u }).max();
            let mut runs_left = 0;
            let from = [Some(t), hold, resume].into_iter().flatten().max().unwrap_or(t);
            if from < day_end && !r.paused && !r.goal_held && !away && r.next_fire < IDLE && (r.ends == 0 || r.next_fire <= r.ends) {
                let repeats = !(r.once || r.cron.is_empty());
                // Resuming a user pause skips missed repeats. A usage hold leaves the next
                // occurrence due, so the first pass after the hold runs it once, even if late.
                let mut slot = match resume {
                    Some(end) if repeats && r.next_fire <= end => next_fire(&r.cron, end).ok(),
                    _ => Some(r.next_fire),
                };
                if let Some(late) = slot.filter(|s| *s < from) {
                    if r.ends == 0 || (late <= r.ends && from < r.ends.saturating_add(MISSED_AFTER)) {
                        runs_left += 1;
                    }
                    slot = if repeats { next_fire(&r.cron, from).ok() } else { None };
                }
                while let Some(s) = slot.filter(|s| *s < day_end && runs_left < MAX_SLOTS) {
                    if r.ends > 0 && s > r.ends {
                        break;
                    }
                    runs_left += 1;
                    slot = if repeats { next_fire(&r.cron, s).ok().filter(|n| *n > s) } else { None };
                }
            }
            let used = used_today.get(&r.id).copied().unwrap_or(0);
            planned.push(Planned { r, runs, per_run: per, runs_left, hold, used });
        }

        // ---- caps ----
        let mut routines = vec![];
        let mut other_chats_today = 0;
        let mut projected_routines = today_routines;
        let mut per_bot_extra: std::collections::BTreeMap<i64, i64> = Default::default();
        let mut warnings = vec![];
        for p in &planned {
            let per = p.per_run.unwrap_or(guess);
            // A routine stops at its cap (unless let go on): what it can add today ends there.
            let own_cap = if own.contains(&p.r.id) { self.routine_cap(p.r.id)? } else { None };
            let tighter = own_cap.filter(|n| cap_routine.is_none_or(|g| *n < g));
            let own_active = tighter.is_some() && !waived(&format!("cap_waived:own:{}", p.r.id))?;
            let shared_active = cap_routine.is_some() && !waived(&format!("cap_waived:routine:{}", p.r.id))?;
            let cap = if own_active { tighter } else { cap_routine.or(tighter) };
            let routine_waived = cap.is_some() && !own_active && !shared_active;
            let mut extra = p.runs_left * per;
            if let Some(c) = cap.filter(|_| !routine_waived) {
                // The run that crosses the cap still happens; none after it.
                let mut room = 0;
                let mut used = p.used;
                for _ in 0..p.runs_left {
                    if used >= c {
                        break;
                    }
                    used += per;
                    room += per;
                }
                extra = room;
            }
            projected_routines += extra;
            *per_bot_extra.entry(p.r.bot_id).or_default() += extra;
            if !own.contains(&p.r.id) {
                other_chats_today += p.used;
                continue;
            }
            let usage = cap_use(cap, p.used, p.used + p.runs_left * per, routine_waived);
            let title = title_of(&p.r.prompt);
            match usage.status.as_str() {
                "over" => warnings.push(warn(
                    "over",
                    "routine",
                    format!(
                        "“{title}” reached its daily cap of {}: {} until midnight. Needs you can let it go on today.",
                        short(cap.unwrap_or(0)),
                        if p.hold.is_some() { "it waits" } else { "its next run will wait" }
                    ),
                    Some(p.r.id),
                    Some(p.r.bot_id),
                )),
                "will_reach" => warnings.push(warn(
                    "warn",
                    "routine",
                    format!(
                        "“{title}” is on course for about {} of its {} daily cap and would pause before midnight. Run it less often, give routines a lighter model, or tighten its budget.",
                        short(usage.projected),
                        short(cap.unwrap_or(0))
                    ),
                    Some(p.r.id),
                    Some(p.r.bot_id),
                )),
                _ => {}
            }
            if let (Some(o), Some(g)) = (self.setting(&routine_cap_key(p.r.id))?.and_then(|v| v.parse::<i64>().ok()).filter(|n| *n > 0), cap_routine)
                && o > g
            {
                warnings.push(warn("info", "idle_cap", format!("“{title}” has its own cap of {}, above Each routine ({}): the tighter default applies.", short(o), short(g)), Some(p.r.id), Some(p.r.bot_id)));
            }
            routines.push(RoutineUse {
                id: p.r.id,
                bot_id: p.r.bot_id,
                chat_id: p.r.chat_id,
                title,
                cron: p.r.cron.clone(),
                paused: p.r.paused,
                held: p.hold.is_some(),
                held_until: p.hold,
                runs: p.runs,
                per_run: p.per_run,
                per_run_guess: p.per_run.is_none() && p.runs_left > 0,
                runs_left: p.runs_left,
                global_cap: cap_routine,
                own_cap,
                usage,
            });
        }
        // Biggest expected spend today first.
        routines.sort_by_key(|r| (std::cmp::Reverse(r.usage.projected), r.id));

        let projected_other = today_other + (other_daily as f64 * left).round() as i64;
        let projected = projected_routines + projected_other;
        let today = TodayUse { used: today_used, routines: today_routines, other: today_other, projected, projected_routines, projected_other, left };

        let all = cap_use(cap_day, today_used, projected, waived("cap_waived:day")?);
        match all.status.as_str() {
            "over" => warnings.push(warn("over", "day", format!("All bots together reached today's cap of {}: routines wait until midnight. Replies to you still go through.", short(cap_day.unwrap_or(0))), None, None)),
            "will_reach" => warnings.push(warn("warn", "day", format!("All bots together are on course for about {} of the {} daily cap: routines would pause before midnight.", short(projected), short(cap_day.unwrap_or(0))), None, None)),
            "near" => warnings.push(warn("info", "day", format!("Today should end near {}% of the all-bots cap.", (projected as f64 * 100.0 / cap_day.unwrap_or(1) as f64).round()), None, None)),
            _ => {}
        }

        // Each bot: everything it ran today (replies too), and its routines still to come.
        let bot_used: std::collections::BTreeMap<i64, i64> = {
            let c = self.c();
            let mut st = c.prepare(&format!("SELECT bot_id, coalesce(sum({WEIGHED}), 0) FROM runs WHERE started_at >= ?1 GROUP BY bot_id"))?;
            st.query_map([day_start], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?
        };
        let mut bot_ids: Vec<i64> = self.bots()?.into_iter().map(|b| b.id).collect();
        bot_ids.extend(bot_used.keys().chain(per_bot_extra.keys()).copied());
        bot_ids.sort_unstable();
        bot_ids.dedup();
        let mut bots = vec![];
        for id in bot_ids {
            let used = bot_used.get(&id).copied().unwrap_or(0);
            let extra = per_bot_extra.get(&id).copied().unwrap_or(0);
            if used == 0 && extra == 0 {
                continue;
            }
            let usage = cap_use(cap_bot, used, used + extra, waived(&format!("cap_waived:bot:{id}"))?);
            match usage.status.as_str() {
                "over" => warnings.push(warn("over", "bot", format!("A bot reached its daily cap of {}: its routines wait until midnight.", short(cap_bot.unwrap_or(0))), None, Some(id))),
                "will_reach" => warnings.push(warn("warn", "bot", format!("A bot is on course for about {} of its {} daily cap: its routines would pause before midnight.", short(usage.projected), short(cap_bot.unwrap_or(0))), None, Some(id))),
                _ => {}
            }
            let held = holds.iter().any(|(key, bot, routine, _)| key == "hold:budget:all" || (*bot == id && routine.is_none() && !key.starts_with("hold:person:")));
            bots.push(BotUse { bot_id: id, usage, held });
        }

        if avg_prev_7d > 0 && avg_7d >= 10_000 && avg_7d as f64 >= avg_prev_7d as f64 * 1.5 {
            warnings.push(warn("info", "trend", format!("The last 7 days averaged {} a day, {}× the week before.", short(avg_7d), ((avg_7d as f64 / avg_prev_7d as f64) * 10.0).round() / 10.0), None, None));
        }
        if cap_routine.is_none() && cap_bot.is_none() && cap_day.is_none() && !routines.is_empty() && routines.iter().all(|r| r.own_cap.is_none()) && (avg_7d > 0 || projected > 0) {
            warnings.push(warn("info", "nocaps", "No daily caps are set: nothing stops a routine that suddenly costs a lot. Set one below, or give a routine its own budget.".into(), None, None));
        }
        if estimated_runs > 0 {
            warnings.push(warn("info", "estimated", format!("{estimated_runs} recent run{} didn't report tokens; they're estimated from the text's length.", if estimated_runs == 1 { "" } else { "s" }), None, None));
        }
        let rank = |l: &str| match l {
            "over" => 0,
            "warn" => 1,
            _ => 2,
        };
        warnings.sort_by_key(|w| rank(&w.level));

        Ok(Forecast {
            now: t,
            day_start,
            day_end,
            caps: Caps { routine: cap_routine, bot: cap_bot, day: cap_day, person: cap_person },
            today,
            history,
            avg_7d,
            avg_prev_7d,
            month: self.month_use(t, &own)?,
            all,
            bots,
            routines,
            other_chats_today,
            estimated_runs,
            warnings,
        })
    }
}

impl Db {
    /// This month's spending: in total, by bot, routine, account and channel, each against its budget. A guest's or the
    /// incognito chat's routines are counted, never named.
    fn month_use(&self, t: i64, own: &std::collections::HashSet<i64>) -> Result<MonthUse> {
        let rows: Vec<(i64, i64, Option<i64>, String, Spent)> = {
            let (c, rows) = (self.c(), spent_rows("1 = 1"));
            let mut st = c.prepare(&format!(
                "SELECT s.bot_id, s.chat_id, s.routine_id, s.provider, sum(s.tokens), sum(s.usd), sum(s.runs), sum(s.unpriced) FROM ({rows}) s
                  GROUP BY 1, 2, 3, 4 HAVING sum(s.tokens) > 0 OR sum(s.usd) > 0"
            ))?;
            st.query_map(params![month_start(t), month_end(t), month_key(t)], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, Spent { tokens: r.get(4)?, usd: r.get(5)?, runs: r.get(6)?, unpriced: r.get(7)? }))
            })?
            .collect::<Result<_, _>>()?
        };
        let kept = self.c().query_row(
            "SELECT coalesce(sum(tokens), 0), coalesce(sum(usd), 0), coalesce(sum(runs), 0), coalesce(sum(unpriced), 0) FROM spent_kept WHERE month=?1",
            [month_key(t)],
            |r| Ok(Spent { tokens: r.get(0)?, usd: r.get(1)?, runs: r.get(2)?, unpriced: r.get(3)? }),
        )?;
        let channels_known: std::collections::HashMap<i64, String> = {
            let c = self.c();
            let mut st = c.prepare("SELECT chat_id, coalesce(channel, 'telegram') FROM chats")?;
            st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?
        };
        let bots = self.bots()?;
        let add = |m: &mut std::collections::BTreeMap<String, Spent>, k: String, s: &Spent| m.entry(k).or_default().add(s);
        let (mut total, mut other_chats) = (Spent::default(), Spent::default());
        let (mut by_bot, mut by_routine, mut by_account, mut by_channel) = Default::default();
        for (bot, chat, routine, provider, sp) in &rows {
            total.add(sp);
            add(&mut by_bot, bot.to_string(), sp);
            add(&mut by_account, account_of(provider), sp);
            add(&mut by_channel, channel_of(*chat, &channels_known), sp);
            match routine {
                Some(r) if own.contains(r) => add(&mut by_routine, r.to_string(), sp),
                Some(r) if self.routine(*r)?.is_some() => other_chats.add(sp),
                _ => {}
            }
        }
        let priced_bot = |id: i64| bots.iter().any(|b| b.id == id && super::budget::PRICED.contains(&b.provider.as_str()));
        let claude_bot = |id: i64| bots.iter().any(|b| b.id == id && b.provider == "claude");
        // Every bot is listed (a budget can be set before it spends), biggest first; a deleted one's spending as one.
        let mut bot_parts: Vec<MonthPart> = bots
            .iter()
            .map(|b| -> Result<MonthPart> {
                Ok(MonthPart {
                    key: format!("bot:{}", b.id),
                    bot_id: Some(b.id),
                    routine_id: None,
                    label: b.name.clone(),
                    spent: by_bot.get(&b.id.to_string()).copied().unwrap_or_default(),
                    budget: self.budget_use(&Scope::Bot(b.id), t)?,
                    priced: priced_bot(b.id),
                    list_price: claude_bot(b.id),
                })
            })
            .collect::<Result<_>>()?;
        let mut gone = Spent::default();
        for (k, sp) in &by_bot {
            if !bots.iter().any(|b| b.id.to_string() == *k) {
                gone.add(sp);
            }
        }
        if gone.tokens > 0 || gone.usd > 0.0 {
            bot_parts.push(MonthPart { key: "deleted".into(), bot_id: None, routine_id: None, label: "Deleted bots".into(), spent: gone, budget: None, priced: false, list_price: false });
        }
        bot_parts.sort_by_key(|p| std::cmp::Reverse(p.spent.tokens));
        // Your routines: those that spent this month, and those with a budget.
        let mut routine_parts = vec![];
        for r in self.routines_where(today::OWN_CHATS, [crate::INCOGNITO_CHAT])? {
            let spent = by_routine.get(&r.id.to_string()).copied().unwrap_or_default();
            let budget = self.budget_use(&Scope::Routine(r.id), t)?;
            if spent.tokens == 0 && spent.usd == 0.0 && budget.is_none() {
                continue;
            }
            routine_parts.push(MonthPart {
                key: format!("routine:{}", r.id),
                bot_id: Some(r.bot_id),
                routine_id: Some(r.id),
                label: title_of(&r.prompt),
                spent,
                budget,
                priced: priced_bot(r.bot_id),
                list_price: claude_bot(r.bot_id),
            });
        }
        routine_parts.sort_by_key(|p| std::cmp::Reverse(p.spent.tokens));
        let named = |m: std::collections::BTreeMap<String, Spent>| -> Vec<MonthPart> {
            let mut v: Vec<MonthPart> = m.into_iter().map(|(k, spent)| MonthPart { list_price: k == "Claude" && spent.usd > 0.0, label: k.clone(), key: k, bot_id: None, routine_id: None, spent, budget: None, priced: spent.usd > 0.0 }).collect();
            v.sort_by_key(|p| std::cmp::Reverse(p.spent.tokens));
            v
        };
        let (start, end) = (month_start(t), month_end(t));
        let gone_by = (t - start) as f64 / (end - start).max(1) as f64;
        let pace = (t - start >= 86_400).then_some(1.0 / gone_by.max(1e-6));
        Ok(MonthUse {
            month: month_key(t),
            start,
            end,
            total,
            projected_tokens: pace.map(|p| (total.tokens as f64 * p).round() as i64),
            projected_usd: pace.filter(|_| total.usd > 0.0).map(|p| total.usd * p),
            all: self.budget_use(&Scope::All, t)?,
            priced: self.budget_priced(&Scope::All)?,
            bots: bot_parts,
            routines: routine_parts,
            other_chats,
            list_price: self.budget_list_price(&Scope::All)?,
            accounts: named(by_account),
            channels: named(by_channel),
            kept,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn open(name: &str) -> Db {
        let p = std::env::temp_dir().join(format!("mimir-forecast-{name}-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&p);
        Db::open(&p).unwrap()
    }

    /// A finished run of `tokens`, started at `at`.
    fn run(db: &Db, bot: i64, chat: i64, trigger: &str, routine: Option<i64>, tokens: i64, at: i64) {
        let id = db.run_start(bot, chat, trigger, routine, "claude -p").unwrap();
        db.run_finish(id, Ok(&Usage { tokens_in: tokens, ..Default::default() })).unwrap();
        db.c().execute("UPDATE runs SET started_at=?2, ended_at=?2 WHERE id=?1", params![id, at]).unwrap();
    }

    #[test]
    fn history_projection_and_per_routine_budgets() {
        let db = open("main");
        db.pair(12, "Mine").unwrap();
        db.pair(13, "Guest").unwrap();
        db.chat_set_guest(13, true).unwrap();
        let t = now();
        let day_start = crate::day_start();
        // Every minute, so it has runs left today whatever time the test runs.
        let busy = db.routine_create(1, 12, "* * * * *", "Check the build\nand tell me", false).unwrap();
        let guest = db.routine_create(1, 13, "0 9 * * *", "guest's secret plans", false).unwrap();
        run(&db, 1, 12, "routine", Some(busy.id), 1_000, day_start + 1);
        run(&db, 1, 12, "routine", Some(busy.id), 3_000, day_start - 86_400 + 60);
        run(&db, 1, 13, "routine", Some(guest.id), 700, day_start + 2);
        run(&db, 1, 0, "message", None, 2_000, day_start - 86_400 + 120);
        run(&db, 1, 0, "message", None, 500, day_start + 3);

        let f = db.forecast_at(t).unwrap();
        assert_eq!(f.history.len(), HISTORY_DAYS);
        let today = f.history.last().unwrap();
        assert_eq!((today.routines, today.other), (1_700, 500));
        assert_eq!(f.history[HISTORY_DAYS - 2].total, 5_000);
        assert_eq!(f.today.used, 2_200);
        assert!(f.today.projected >= f.today.used);
        // Only your own chats' routines are named; a guest's is one anonymous number.
        assert_eq!(f.routines.len(), 1);
        assert_eq!(f.routines[0].title, "Check the build");
        assert_eq!(f.other_chats_today, 700);
        assert!(!serde_json::to_string(&f).unwrap().contains("secret plans"));
        let r = &f.routines[0];
        assert_eq!(r.per_run, Some(2_000));
        assert_eq!(r.usage.status, "none");
        assert!(f.warnings.iter().any(|w| w.kind == "nocaps"));

        db.set_setting("pause:all", "0").unwrap();
        assert_eq!(db.forecast_at(t).unwrap().routines[0].runs_left, 0);
        db.setting_take("pause:all").unwrap();
        // A budget of its own: only tighter than Each routine, never for a guest's routine, a whole number above 0.
        db.set_setting("cap_routine", "50000").unwrap();
        assert!(db.forecast(&json!({"routine_id": busy.id, "cap": 60_000})).unwrap_err().to_string().contains("tighter"));
        assert!(db.forecast(&json!({"routine_id": busy.id, "cap": -5})).is_err());
        assert!(db.forecast(&json!({"routine_id": busy.id, "cap": "lots"})).is_err());
        assert!(db.forecast(&json!({"routine_id": guest.id, "cap": 100})).is_err());
        assert!(db.forecast(&json!({"routine_id": 9_999, "cap": 100})).is_err());
        let f = db.forecast(&json!({"routine_id": busy.id, "cap": 1_000})).unwrap();
        let r = f.routines.iter().find(|r| r.id == busy.id).unwrap();
        assert_eq!((r.own_cap, r.global_cap, r.usage.cap), (Some(1_000), Some(50_000), Some(1_000)));
        assert_eq!(r.usage.status, "over");
        // The scheduler holds it on its own cap, and the same "let it go on today" lets it go over.
        let (key, hold) = db.over_cap(&busy, day_start).unwrap().unwrap();
        assert_eq!(key, format!("hold:routine:{}", busy.id));
        assert!(hold.why.contains("own budget"));
        db.hold_set(&key, &hold).unwrap();
        let f = db.forecast_at(t).unwrap();
        assert!(f.warnings.iter().any(|w| w.level == "over" && w.routine_id == Some(busy.id)));
        assert_eq!(f.routines[0].runs_left, 0, "held until midnight: nothing more today");
        db.hold_clear(&key, true).unwrap();
        assert!(db.over_cap(&busy, day_start).unwrap().is_none());
        assert_eq!(db.forecast_at(t).unwrap().routines[0].usage.cap, Some(50_000));
        db.set_setting("cap_routine", "0").unwrap();
        assert_eq!(db.forecast_at(t).unwrap().routines[0].usage.status, "waived");
        // Lowering the default below its own cap: the tighter one applies, and the forecast says so.
        db.set_setting("cap_routine", "500").unwrap();
        let f = db.forecast_at(t).unwrap();
        assert_eq!(f.routines[0].usage.cap, Some(500));
        assert!(f.warnings.iter().any(|w| w.kind == "idle_cap"));
        // Taking it off.
        db.set_setting("cap_routine", "0").unwrap();
        let f = db.forecast(&json!({"routine_id": busy.id, "cap": null})).unwrap();
        assert_eq!(f.routines[0].own_cap, None);
        // Without a default, any cap tightens.
        assert!(db.forecast(&json!({"routine_id": busy.id, "cap": 10_000_000})).is_ok());
    }

    #[test]
    fn a_budget_goes_with_its_routine_and_never_passes_to_a_reused_id() {
        let db = open("reuse");
        let r = db.routine_create(1, 0, "0 8 * * *", "brief me", false).unwrap();
        db.routine_cap_set(r.id, Some(5_000)).unwrap();
        db.set_setting(&format!("cap_waived:routine:{}", r.id), "2000-01-01").unwrap();
        assert!(db.routine_delete(0, r.id).unwrap());
        assert_eq!(db.setting(&routine_cap_key(r.id)).unwrap(), None);
        assert_eq!(db.setting(&format!("cap_waived:routine:{}", r.id)).unwrap(), None);
        // Deleted another way (with its bot): what's left behind is ignored, then cleared when the id comes back.
        let r = db.routine_create(1, 0, "0 8 * * *", "brief me", false).unwrap();
        db.routine_cap_set(r.id, Some(5_000)).unwrap();
        db.c().execute("DELETE FROM routines WHERE id=?1", [r.id]).unwrap();
        assert_eq!(db.routine_cap(r.id).unwrap(), None);
        assert!(db.forecast_at(now()).unwrap().routines.is_empty());
        db.set_setting(&format!("hold:routine:{}", r.id), "7").unwrap();
        db.set_setting(&format!("cap_waived:own:{}", r.id), "2026-01-01").unwrap();
        let again = db.routine_create(1, 0, "0 8 * * *", "something else", false).unwrap();
        assert_eq!(again.id, r.id);
        assert_eq!(db.setting(&format!("cap_waived:own:{}", again.id)).unwrap(), None);
        assert_eq!(db.routine_cap(again.id).unwrap(), None);
        assert_eq!(db.setting(&format!("hold:routine:{}", again.id)).unwrap(), None);
    }

    #[test]
    fn usage_holds_catch_up_but_user_pauses_skip_the_missed_slot() -> Result<()> {
        let db = open("held");
        let morning = crate::day_start() + 8 * 3600;
        let t = morning + 3600;
        let r = db.routine_create(1, 0, "0 8 * * *", "Morning report", false)?;
        db.c().execute("UPDATE routines SET next_fire=?1 WHERE id=?2", [morning, r.id])?;
        run(&db, 1, 0, "routine", Some(r.id), 700, morning - 86_400);
        let until = t + 4 * 3600;
        db.hold_set("hold:1", &Hold { until, why: "usage limit".into(), waive: None })?;
        let f = db.forecast_at(t)?;
        assert_eq!(f.routines[0].runs_left, 1);
        assert_eq!(f.today.projected_routines, 700);
        db.set_setting("pause:1", &until.to_string())?;
        assert_eq!(db.forecast_at(t)?.routines[0].runs_left, 0);
        Ok(())
    }

    #[test]
    fn day_cap_warnings_and_trend() {
        let db = open("day");
        let day_start = crate::day_start();
        for d in 1..=14 {
            // The older week light, the last one heavy.
            run(&db, 1, 0, "message", None, if d <= 7 { 40_000 } else if d == 14 { 70_000 } else { 0 }, day_start - d * 86_400 + 43_200);
        }
        run(&db, 1, 0, "message", None, 30_000, day_start + 1);
        db.set_setting("cap_day", "20000").unwrap();
        let f = db.forecast_at(now()).unwrap();
        assert_eq!((f.avg_7d, f.avg_prev_7d), (40_000, 10_000));
        assert_eq!(f.all.status, "over");
        assert_eq!(f.warnings[0].kind, "day");
        assert!(f.warnings.iter().any(|w| w.kind == "trend"));
        db.set_setting("cap_waived:day", &Local::now().format("%Y-%m-%d").to_string()).unwrap();
        assert_eq!(db.forecast_at(now()).unwrap().all.status, "waived");
    }
}
