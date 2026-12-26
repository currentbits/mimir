//! Monthly budgets (#300): what a routine, a bot, or all bots together may spend in a calendar month, in money where
//! the AI account reports a price (OpenRouter and Claude's CLI give `cost_usd`; Mimir keeps no price table, which would
//! go stale) and otherwise in tokens weighed as the daily caps weigh them. Alerts at 50, 75 and 90%, once each a month
//! (crossing several at once is one alert, the highest). At 100% what runs on its own waits until the 1st, under its own
//! hold (`hold:budget:<scope>`), next to the daily caps' and usage limits' holds and pauses: lifting one never lifts
//! another. Your own messages are still answered.
//!
//! What a cleared history or a deleted bot took with it stays counted, as numbers only (`spent_kept`), so the month
//! never reads lower than what was really used.
use super::*;

/// Shares of a budget that alert, once each a month.
pub const LEVELS: [i64; 3] = [50, 75, 90];
/// Most a budget may be: far past any plan, in either unit.
const MOST: f64 = 1e12;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Unit {
    Usd,
    Tokens,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, serde::Deserialize)]
pub struct Budget {
    pub unit: Unit,
    pub amount: f64,
}

/// Whose budget: everything, one bot, or one routine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    All,
    Bot(i64),
    Routine(i64),
}

impl Scope {
    pub fn key(&self) -> String {
        match self {
            Scope::All => "all".into(),
            Scope::Bot(b) => format!("bot:{b}"),
            Scope::Routine(r) => format!("routine:{r}"),
        }
    }

    pub fn parse(s: &str) -> Option<Scope> {
        if s == "all" {
            return Some(Scope::All);
        }
        let (kind, id) = s.split_once(':')?;
        let id = id.parse().ok()?;
        match kind {
            "bot" => Some(Scope::Bot(id)),
            "routine" => Some(Scope::Routine(id)),
            _ => None,
        }
    }

    /// Its rows in `SPENT` (`s`), with its id as ?4.
    fn filter(&self) -> (&'static str, i64) {
        match self {
            Scope::All => ("?4 = ?4", 0),
            Scope::Bot(b) => ("s.bot_id = ?4", *b),
            Scope::Routine(r) => ("s.routine_id = ?4", *r),
        }
    }

    /// The hold that makes its background work wait until the 1st.
    pub fn hold_key(&self) -> String {
        format!("hold:budget:{}", self.key())
    }

    /// Set (to the date) when the person let it go on this month without a limit.
    fn waive_key(&self) -> String {
        format!("budget_waived:{}", self.key())
    }

    /// Set (to the month) when the person chose to wait for the 1st: Needs you stops asking.
    fn wait_key(&self) -> String {
        format!("budget_wait:{}", self.key())
    }

    fn alert_key(&self) -> String {
        format!("budget_alert:{}", self.key())
    }

    fn budget_key(&self) -> String {
        format!("budget:{}", self.key())
    }

    /// Every setting a budget keeps: they go with their bot or routine (bot_delete names them too).
    pub(crate) fn keys(&self) -> [String; 5] {
        [self.budget_key(), self.hold_key(), self.waive_key(), self.wait_key(), self.alert_key()]
    }
}

/// One month's spending, of a scope or a part of the view.
#[derive(Debug, Default, Clone, Copy, Serialize)]
pub struct Spent {
    pub tokens: i64,
    pub usd: f64,
    /// Runs that used tokens.
    pub runs: i64,
    /// Of those, runs whose account gave no price: a money total leaves them out, and says how many.
    pub unpriced: i64,
}

impl Spent {
    pub(super) fn add(&mut self, o: &Spent) {
        self.tokens += o.tokens;
        self.usd += o.usd;
        self.runs += o.runs;
        self.unpriced += o.unpriced;
    }

    pub fn of(&self, unit: Unit) -> f64 {
        match unit {
            Unit::Usd => self.usd,
            Unit::Tokens => self.tokens as f64,
        }
    }
}

/// This month's runs, and what deleted history took with it: ?1..?2 the month, ?3 its YYYY-MM.
pub(super) const SPENT: &str = "SELECT bot_id, chat_id, routine_id, trigger, provider, (tokens_in + tokens_out - cache_read * 9 / 10) AS tokens,
        coalesce(cost_usd, 0) AS usd, CASE WHEN (tokens_in + tokens_out - cache_read * 9 / 10) > 0 THEN 1 ELSE 0 END AS runs,
        CASE WHEN cost_usd IS NULL AND (tokens_in + tokens_out - cache_read * 9 / 10) > 0 THEN 1 ELSE 0 END AS unpriced
      FROM runs WHERE started_at >= ?1 AND started_at < ?2
    UNION ALL SELECT bot_id, chat_id, routine_id, trigger, provider, tokens, usd, runs, unpriced FROM spent_kept WHERE month = ?3";

/// Version 25: what deleting history (a chat's, or a bot with everything it did) took out of this month's run log,
/// as totals only, so a budget isn't reset by clearing history.
pub(super) fn migrate_spent_kept(c: &Connection) -> Result<()> {
    c.execute_batch(
        "CREATE TABLE IF NOT EXISTS spent_kept(month TEXT NOT NULL, bot_id INTEGER NOT NULL, chat_id INTEGER NOT NULL, routine_id INTEGER,
           trigger TEXT NOT NULL, provider TEXT NOT NULL, tokens INTEGER NOT NULL, usd REAL NOT NULL, runs INTEGER NOT NULL, unpriced INTEGER NOT NULL);
         CREATE INDEX IF NOT EXISTS spent_kept_month ON spent_kept(month);",
    )?;
    Ok(())
}

/// Before runs are deleted (`cond` on `runs`): this month's go into `spent_kept`, as totals.
pub(super) fn keep_spent(c: &Connection, cond: &str, p: impl rusqlite::Params) -> Result<()> {
    let t = now();
    c.execute(
        &format!(
            "INSERT INTO spent_kept(month, bot_id, chat_id, routine_id, trigger, provider, tokens, usd, runs, unpriced)
             SELECT '{}', bot_id, chat_id, routine_id, trigger, provider, sum({WEIGHED}), sum(coalesce(cost_usd, 0)),
                    sum({WEIGHED} > 0), sum(cost_usd IS NULL AND {WEIGHED} > 0)
             FROM runs WHERE started_at >= {} AND ({cond}) GROUP BY bot_id, chat_id, routine_id, trigger, provider",
            month_key(t),
            month_start(t)
        ),
        p,
    )?;
    Ok(())
}

fn local(t: i64) -> chrono::DateTime<Local> {
    Local.timestamp_opt(t, 0).single().unwrap_or_else(Local::now)
}

fn first_of(y: i32, m: u32) -> i64 {
    chrono::NaiveDate::from_ymd_opt(y, m, 1)
        .and_then(|d| d.and_hms_opt(0, 0, 0))
        .and_then(|d| Local.from_local_datetime(&d).earliest())
        .map_or(0, |d| d.timestamp())
}

/// Local midnight on the 1st of `t`'s month.
pub fn month_start(t: i64) -> i64 {
    use chrono::Datelike;
    let d = local(t);
    first_of(d.year(), d.month())
}

/// Local midnight on the 1st of the next month: when a budget's hold ends.
pub fn month_end(t: i64) -> i64 {
    use chrono::Datelike;
    let d = local(t);
    let (y, m) = if d.month() == 12 { (d.year() + 1, 1) } else { (d.year(), d.month() + 1) };
    first_of(y, m)
}

/// YYYY-MM of `t`.
pub fn month_key(t: i64) -> String {
    local(t).format("%Y-%m").to_string()
}

/// $0.42, $12.50, $1,200.
pub fn money(usd: f64) -> String {
    if usd >= 1000.0 {
        let n = usd.round() as i64;
        let s = n.to_string();
        let mut out = String::new();
        for (i, ch) in s.chars().enumerate() {
            if i > 0 && (s.len() - i).is_multiple_of(3) {
                out.push(',');
            }
            out.push(ch);
        }
        format!("${out}")
    } else {
        format!("${usd:.2}")
    }
}

fn tokens(n: f64) -> String {
    let n = n.round() as i64;
    match n {
        n if n >= 1_000_000 => format!("{:.1}M tokens", n as f64 / 1e6),
        n if n >= 10_000 => format!("{}k tokens", n / 1000),
        n => format!("{n} tokens"),
    }
}

pub fn amount(unit: Unit, n: f64) -> String {
    match unit {
        Unit::Usd => money(n),
        Unit::Tokens => tokens(n),
    }
}

/// Accounts that report what a run cost.
pub const PRICED: [&str; 2] = ["claude", "openrouter"];

/// A budget alert that just happened, for the digest (and the phone at 90%).
#[derive(Debug, Clone, Serialize)]
pub struct Crossed {
    pub scope: String,
    pub level: i64,
    pub unit: Unit,
    pub spent: f64,
    pub amount: f64,
}

/// A budget's alert state this month: the highest level said, at which amount, and whether Needs you still shows it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, serde::Deserialize)]
struct AlertState {
    month: String,
    amount: f64,
    level: i64,
    open: bool,
}

/// One budget against this month's spending, for Settings, Needs you and the routine card.
#[derive(Debug, Clone, Serialize)]
pub struct BudgetUse {
    pub scope: String,
    pub unit: Unit,
    pub amount: f64,
    pub spent: f64,
    /// Runs this month that used tokens but had no price (a money budget can't count them).
    pub unpriced: i64,
    pub pct: f64,
    /// The person let it go on this month.
    pub waived: bool,
    /// Its background work waits until the 1st.
    pub held: bool,
}

/// The highest alert level at `pct` (100 at or past the budget), 0 under the first.
fn level_at(pct: f64) -> i64 {
    if pct >= 100.0 {
        return 100;
    }
    LEVELS.iter().rev().copied().find(|l| pct >= *l as f64).unwrap_or(0)
}

impl Db {
    pub fn budget(&self, s: &Scope) -> Result<Option<Budget>> {
        Ok(self.setting(&s.budget_key())?.and_then(|v| serde_json::from_str::<Budget>(&v).ok()).filter(|b| b.amount > 0.0))
    }

    /// Every budget set, with its scope (a routine's or bot's that's gone doesn't count).
    pub fn budgets(&self) -> Result<Vec<(Scope, Budget)>> {
        let rows: Vec<(String, String)> = {
            let c = self.c();
            let mut st = c.prepare("SELECT substr(key, 8), value FROM settings WHERE key LIKE 'budget:%' ORDER BY key")?;
            st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?
        };
        let mut out = vec![];
        for (k, v) in rows {
            let (Some(s), Ok(b)) = (Scope::parse(&k), serde_json::from_str::<Budget>(&v)) else { continue };
            if b.amount > 0.0 && self.scope_exists(&s)? {
                out.push((s, b));
            }
        }
        Ok(out)
    }

    fn scope_exists(&self, s: &Scope) -> Result<bool> {
        Ok(match s {
            Scope::All => true,
            Scope::Bot(b) => self.c().query_row("SELECT 1 FROM bots WHERE id=?1", [b], |_| Ok(())).optional()?.is_some(),
            Scope::Routine(r) => self.c().query_row("SELECT 1 FROM routines WHERE id=?1", [r], |_| Ok(())).optional()?.is_some(),
        })
    }

    /// Whether a money budget can work for this scope: some run of it reports a price (its bot's account does; for all
    /// bots, any bot's).
    pub fn budget_priced(&self, s: &Scope) -> Result<bool> {
        let kinds: Vec<String> = {
            let c = self.c();
            let sql = match s {
                Scope::All => "SELECT provider FROM bots WHERE ?1 = ?1",
                Scope::Bot(_) => "SELECT provider FROM bots WHERE id = ?1",
                Scope::Routine(_) => "SELECT b.provider FROM bots b JOIN routines r ON r.bot_id = b.id WHERE r.id = ?1",
            };
            let mut st = c.prepare(sql)?;
            st.query_map([s.filter().1], |r| r.get(0))?.collect::<Result<_, _>>()?
        };
        Ok(kinds.iter().any(|k| PRICED.contains(&k.as_str())))
    }

    /// This month's spending of a scope, deleted history included.
    pub fn spent(&self, s: &Scope, t: i64) -> Result<Spent> {
        let (cond, id) = s.filter();
        Ok(self.c().query_row(
            &format!("SELECT coalesce(sum(tokens), 0), coalesce(sum(usd), 0), coalesce(sum(runs), 0), coalesce(sum(unpriced), 0) FROM ({SPENT}) s WHERE {cond}"),
            params![month_start(t), month_end(t), month_key(t), id],
            |r| Ok(Spent { tokens: r.get(0)?, usd: r.get(1)?, runs: r.get(2)?, unpriced: r.get(3)? }),
        )?)
    }

    /// What runs still going in this scope will likely add: each at this month's average run (they report their use
    /// only when they end, so several starting together would otherwise all pass the check).
    fn in_progress(&self, s: &Scope, t: i64, spent: &Spent) -> Result<Spent> {
        let (cond, id) = s.filter();
        let cond = cond.replace("s.", "");
        let n: i64 = self.c().query_row(
            &format!("SELECT count(*) FROM runs WHERE status='running' AND started_at >= ?1 AND started_at > ?2 AND ?3 = ?3 AND {cond}"),
            params![month_start(t), t - LONGEST, 0, id],
            |r| r.get(0),
        )?;
        if n == 0 || spent.runs == 0 {
            return Ok(Spent::default());
        }
        Ok(Spent { tokens: spent.tokens / spent.runs * n, usd: spent.usd / spent.runs as f64 * n as f64, runs: n, unpriced: 0 })
    }

    fn budget_waived(&self, s: &Scope, t: i64) -> Result<bool> {
        Ok(self.setting(&s.waive_key())?.is_some_and(|v| v.starts_with(&month_key(t))))
    }

    /// One budget against this month (None: no budget).
    pub fn budget_use(&self, s: &Scope, t: i64) -> Result<Option<BudgetUse>> {
        let Some(b) = self.budget(s)? else { return Ok(None) };
        let spent = self.spent(s, t)?;
        let used = spent.of(b.unit);
        let held = self.hold(&s.hold_key())?.is_some_and(|h| h.until > t);
        Ok(Some(BudgetUse {
            scope: s.key(),
            unit: b.unit,
            amount: b.amount,
            spent: used,
            unpriced: if b.unit == Unit::Usd { spent.unpriced } else { 0 },
            pct: used * 100.0 / b.amount,
            waived: self.budget_waived(s, t)?,
            held,
        }))
    }

    /// Set (or, with None, take off) a monthly budget. A routine's only in your own chats; money only where the account
    /// reports prices. A new amount starts the alerts from where the month now stands (no alert for what's already
    /// passed), and a higher one ends its own hold, never another.
    pub fn budget_set(&self, s: &Scope, b: Option<Budget>) -> Result<Option<Budget>> {
        let t = now();
        match s {
            Scope::All => {}
            Scope::Bot(_) if !self.scope_exists(s)? => bail!("choose an existing bot"),
            Scope::Routine(id) => {
                if !self.c().prepare(&format!("SELECT 1 FROM routines WHERE {} AND id=?2", today::OWN_CHATS))?.exists([crate::INCOGNITO_CHAT, *id])? {
                    bail!("choose an existing routine in one of your own chats");
                }
            }
            Scope::Bot(_) => {}
        }
        let Some(b) = b.filter(|b| b.amount != 0.0) else {
            let c = self.c();
            for k in s.keys() {
                c.execute("DELETE FROM settings WHERE key=?1", [k])?;
            }
            return Ok(None);
        };
        if !b.amount.is_finite() || b.amount < 0.0 {
            bail!("a budget is an amount above 0");
        }
        if b.amount > MOST {
            bail!("that budget is too large");
        }
        if b.unit == Unit::Usd && !self.budget_priced(s)? {
            bail!("this AI account doesn't report prices, so a budget in money can't work: set it in tokens");
        }
        let b = Budget { unit: b.unit, amount: if b.unit == Unit::Tokens { b.amount.round().max(1.0) } else { (b.amount * 100.0).round().max(1.0) / 100.0 } };
        self.set_setting(&s.budget_key(), &serde_json::to_string(&b)?)?;
        let used = self.spent(s, t)?.of(b.unit);
        let state = AlertState { month: month_key(t), amount: b.amount, level: level_at(used * 100.0 / b.amount), open: false };
        self.set_setting(&s.alert_key(), &serde_json::to_string(&state)?)?;
        if used < b.amount {
            self.c().execute("DELETE FROM settings WHERE key IN (?1, ?2)", [s.hold_key(), s.wait_key()])?;
        }
        Ok(Some(b))
    }

    /// The first monthly budget a run of this routine (or, without one, this bot's work) would go over, counting runs
    /// still going: (the hold's key, the hold). None when under all of them, or the person let it go on this month.
    pub fn over_budget(&self, r: Option<&Routine>, bot: i64, t: i64) -> Result<Option<(String, Hold)>> {
        let scopes = r.map(|r| Scope::Routine(r.id)).into_iter().chain([Scope::Bot(bot), Scope::All]);
        for s in scopes {
            let Some(b) = self.budget(&s)? else { continue };
            if self.budget_waived(&s, t)? {
                continue;
            }
            let mut spent = self.spent(&s, t)?;
            let used = spent.of(b.unit);
            spent.add(&self.in_progress(&s, t, &spent)?);
            if spent.of(b.unit) < b.amount {
                continue;
            }
            let who = match s {
                Scope::Routine(_) => "this routine",
                Scope::Bot(_) => "this bot",
                Scope::All => "all your bots together",
            };
            let why = format!("{who} reached the monthly budget of {} ({} used this month)", amount(b.unit, b.amount), amount(b.unit, used));
            return Ok(Some((s.hold_key(), Hold { until: month_end(t), why, waive: Some(s.waive_key()) })));
        }
        Ok(None)
    }

    /// Before background work of this bot (or this routine) starts: false when a monthly budget's hold is on, or it
    /// just went over one, which then holds it (Needs you asks). True: go ahead.
    pub fn budget_allows(&self, r: Option<&Routine>, bot: i64, t: i64) -> Result<bool> {
        match self.budget_held(r.map(|r| r.id), bot, t)? {
            Some((_, h)) if h.until > t => return Ok(false),
            Some((key, _)) => self.budget_hold_end(&key)?,
            None => {}
        }
        match self.over_budget(r, bot, t)? {
            Some((key, h)) => {
                self.hold_set(&key, &h)?;
                Ok(false)
            }
            None => Ok(true),
        }
    }

    /// A monthly budget's hold on this routine (or bot): its own, its bot's or all bots'. One still on first; else one
    /// that has ended (the 1st came, or you let it go on), so a late run can say why (`budget_hold_end` removes it).
    pub fn budget_held(&self, routine: Option<i64>, bot: i64, t: i64) -> Result<Option<(String, Hold)>> {
        let mut ended = None;
        for s in routine.map(Scope::Routine).into_iter().chain([Scope::Bot(bot), Scope::All]) {
            match self.hold(&s.hold_key())? {
                Some(h) if h.until > t => return Ok(Some((s.hold_key(), h))),
                Some(h) => {
                    ended.get_or_insert((s.hold_key(), h));
                }
                None => {}
            }
        }
        Ok(ended)
    }

    /// An ended monthly budget's hold goes, with its Wait until the 1st.
    pub fn budget_hold_end(&self, key: &str) -> Result<()> {
        let wait = key.strip_prefix("hold:budget:").and_then(Scope::parse).map(|s| s.wait_key()).unwrap_or_default();
        self.c().execute("DELETE FROM settings WHERE key IN (?1, ?2)", [key, wait.as_str()])?;
        Ok(())
    }

    /// Needs you's Wait until the 1st: the hold stays, and Needs you stops asking about it this month.
    pub fn budget_wait(&self, s: &Scope) -> Result<bool> {
        let t = now();
        if !self.hold(&s.hold_key())?.is_some_and(|h| h.until > t) {
            return Ok(false);
        }
        self.set_setting(&s.wait_key(), &month_key(t))?;
        Ok(true)
    }

    /// Whether the person chose to wait for the 1st on this hold (Needs you leaves it out).
    pub fn budget_waiting(&self, hold_key: &str) -> bool {
        let Some(s) = hold_key.strip_prefix("hold:budget:").and_then(Scope::parse) else { return false };
        self.setting(&s.wait_key()).ok().flatten().is_some_and(|m| m == month_key(now()))
    }

    /// Every budget's alerts: the levels passed since the last look, said once each a month (crossing several at once
    /// is one, the highest). At 100% it holds the scope's background work, unless let go on. Each change is written only
    /// if nobody wrote it first, so two bots looking at once say it once. Returns what's new, for the digest.
    pub fn budget_check(&self, t: i64) -> Result<Vec<Crossed>> {
        let mut out = vec![];
        for (s, b) in self.budgets()? {
            let used = self.spent(&s, t)?.of(b.unit);
            let level = level_at(used * 100.0 / b.amount);
            let key = s.alert_key();
            let old_raw = self.setting(&key)?;
            let old: AlertState = old_raw.as_deref().and_then(|v| serde_json::from_str(v).ok()).unwrap_or_default();
            let mut state = if old.month != month_key(t) {
                AlertState { month: month_key(t), amount: b.amount, level: 0, open: false }
            } else if old.amount != b.amount {
                // Changed some other way than budget_set: start from where it stands, saying nothing.
                AlertState { amount: b.amount, level, open: false, ..old.clone() }
            } else {
                old.clone()
            };
            let waived = self.budget_waived(&s, t)?;
            let new = level > state.level && !waived;
            if new {
                state.level = level;
                // At the budget, Needs you asks about the hold instead.
                state.open = level < 100;
            }
            if state != old {
                let value = serde_json::to_string(&state)?;
                let wrote = match &old_raw {
                    Some(v) => self.c().execute("UPDATE settings SET value=?2 WHERE key=?1 AND value=?3", params![key, value, v])?,
                    None => self.c().execute("INSERT OR IGNORE INTO settings(key, value) VALUES (?1, ?2)", params![key, value])?,
                };
                if wrote == 0 {
                    continue;
                }
                if new {
                    out.push(Crossed { scope: s.key(), level, unit: b.unit, spent: used, amount: b.amount });
                }
            }
            if level == 100 && !waived && !self.hold(&s.hold_key())?.is_some_and(|h| h.until > t) {
                let bot = match s {
                    Scope::Routine(id) => self.routine(id)?.map_or(0, |r| r.bot_id),
                    Scope::Bot(b) => b,
                    Scope::All => 0,
                };
                let r = match s {
                    Scope::Routine(id) => self.routine(id)?,
                    _ => None,
                };
                if let Some((key, h)) = self.over_budget(r.as_ref(), bot, t)?.filter(|(k, _)| *k == s.hold_key()) {
                    self.hold_set(&key, &h)?;
                }
            }
        }
        Ok(out)
    }

    /// Budget alerts Needs you shows: at 50, 75 or 90% this month, not dismissed.
    pub fn budget_alerts(&self, t: i64) -> Result<Vec<BudgetUse>> {
        let mut out = vec![];
        for (s, _) in self.budgets()? {
            let state: Option<AlertState> = self.setting(&s.alert_key())?.and_then(|v| serde_json::from_str(&v).ok());
            if state.is_some_and(|a| a.open && a.month == month_key(t))
                && let Some(u) = self.budget_use(&s, t)?
            {
                out.push(u);
            }
        }
        Ok(out)
    }

    /// Dismiss a budget alert in Needs you (it doesn't come back for the same level this month).
    pub fn budget_alert_dismiss(&self, s: &Scope) -> Result<()> {
        let key = s.alert_key();
        if let Some(mut a) = self.setting(&key)?.and_then(|v| serde_json::from_str::<AlertState>(&v).ok()) {
            a.open = false;
            self.set_setting(&key, &serde_json::to_string(&a)?)?;
        }
        Ok(())
    }

    /// What one routine will likely cost a month: its runs a month from the schedule, at the average of its last runs
    /// (or, with none yet, of the rehearsal `run`). None for the money when a run it goes by had no price.
    pub fn routine_projection(&self, r: &Routine, rehearsal: Option<i64>, t: i64) -> Result<Projection> {
        let last: Vec<(i64, Option<f64>)> = {
            let c = self.c();
            let mut st = c.prepare(&format!(
                "SELECT {WEIGHED}, cost_usd FROM runs WHERE routine_id=?1 AND trigger='routine' AND status NOT IN ('missed','running')
                   AND (status != 'error' OR {WEIGHED} > 0) ORDER BY started_at DESC, id DESC LIMIT 10"
            ))?;
            st.query_map([r.id], |x| Ok((x.get(0)?, x.get(1)?)))?.collect::<Result<_, _>>()?
        };
        let (basis, rows) = if !last.is_empty() {
            ("runs", last)
        } else if let Some(run) = rehearsal {
            let row: Option<(i64, Option<f64>)> = self.c().query_row(&format!("SELECT {WEIGHED}, cost_usd FROM runs WHERE id=?1"), [run], |x| Ok((x.get(0)?, x.get(1)?))).optional()?;
            ("rehearsal", row.into_iter().collect())
        } else {
            ("none", vec![])
        };
        let n = rows.len() as i64;
        let per_run = if n > 0 { rows.iter().map(|x| x.0).sum::<i64>() / n } else { 0 };
        // Money only when every run it goes by had one (a quiet check that found nothing costs nothing, and says so).
        let priced = rows.iter().all(|x| x.1.is_some() || x.0 == 0) && rows.iter().any(|x| x.1.is_some());
        let per_run_usd = (n > 0 && priced).then(|| rows.iter().filter_map(|x| x.1).sum::<f64>() / n as f64);
        let runs_month = runs_a_month(r, t);
        Ok(Projection {
            basis: basis.into(),
            runs: n,
            per_run,
            per_run_usd,
            runs_month,
            month_tokens: runs_month.map(|m| (m * per_run as f64).round() as i64),
            month_usd: runs_month.zip(per_run_usd).map(|(m, u)| m * u),
        })
    }
}

/// A routine's likely monthly cost (`Db::routine_projection`).
#[derive(Debug, Clone, Serialize)]
pub struct Projection {
    /// What it goes by: runs (its last ones), rehearsal (none yet; the rehearsal's own use) or none.
    pub basis: String,
    pub runs: i64,
    pub per_run: i64,
    pub per_run_usd: Option<f64>,
    /// Runs in a month by its schedule (None: it runs on events, or once).
    pub runs_month: Option<f64>,
    pub month_tokens: Option<i64>,
    pub month_usd: Option<f64>,
}

/// Runs in 30 days by the schedule: a week's slots, times 30/7 (an every-minute check is counted, up to 1,500 a day).
/// None for a routine that runs on events or once, or is paused.
fn runs_a_month(r: &Routine, t: i64) -> Option<f64> {
    if r.once || r.cron.is_empty() || r.paused || super::routines::next_fire(&r.cron, t).is_err() {
        return None;
    }
    let (week, most) = (t + 7 * 86400, 1_500 * 7);
    let (mut n, mut at) = (0, t);
    while let Ok(next) = super::routines::next_fire(&r.cron, at) {
        if next > week || next <= at || n >= most || (r.ends > 0 && next > r.ends) {
            break;
        }
        n += 1;
        at = next;
    }
    Some(n as f64 * 30.0 / 7.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open(name: &str) -> Db {
        let p = std::env::temp_dir().join(format!("mimir-budget-{name}-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&p);
        Db::open(&p).unwrap()
    }

    /// A finished run now: `tokens` in, at `usd` (None: the account gave no price).
    fn run(db: &Db, bot: i64, chat: i64, routine: Option<i64>, tokens: i64, usd: Option<f64>) -> i64 {
        let id = db.run_start(bot, chat, if routine.is_some() { "routine" } else { "message" }, routine, "claude -p").unwrap();
        db.run_finish(id, Ok(&Usage { tokens_in: tokens, cost_usd: usd, ..Default::default() })).unwrap();
        id
    }

    fn usd(n: f64) -> Option<Budget> {
        Some(Budget { unit: Unit::Usd, amount: n })
    }

    fn tok(n: f64) -> Option<Budget> {
        Some(Budget { unit: Unit::Tokens, amount: n })
    }

    #[test]
    fn a_version_24_database_gets_the_kept_totals_and_keeps_its_runs() -> Result<()> {
        let p = std::env::temp_dir().join(format!("mimir-budget-v24-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&p);
        {
            let d = Db::open(&p)?;
            run(&d, 1, 0, None, 700, Some(0.07));
        }
        Connection::open(&p)?.execute_batch("DROP TABLE spent_kept; PRAGMA user_version = 24")?;
        let d = Db::open(&p)?;
        assert_eq!(super::super::user_version(&d.c())?, super::super::VERSION);
        assert_eq!(d.spent(&Scope::All, now())?.tokens, 700, "old runs count");
        d.chat_history_clear(0)?;
        assert_eq!(d.spent(&Scope::All, now())?.usd, 0.07, "and are kept when cleared");
        // Safe to run again (two processes can open the same old file).
        migrate_spent_kept(&d.c())?;
        Ok(())
    }

    #[test]
    fn month_bounds_and_money() {
        let t = now();
        assert!(month_start(t) <= t && t < month_end(t));
        assert_eq!(month_key(month_end(t)), month_key(month_end(t) + 3600));
        assert_ne!(month_key(month_end(t) - 1), month_key(month_end(t)));
        assert_eq!((money(0.9), money(12.5), money(1234.4)), ("$0.90".into(), "$12.50".into(), "$1,234".into()));
        assert_eq!([level_at(10.0), level_at(50.0), level_at(89.9), level_at(90.0), level_at(130.0)], [0, 50, 75, 90, 100]);
    }

    #[test]
    fn money_only_where_a_price_is_reported_and_unpriced_runs_are_counted() -> Result<()> {
        let db = open("priced");
        db.c().execute("UPDATE bots SET provider='codex' WHERE id=1", [])?;
        let err = db.budget_set(&Scope::Bot(1), usd(5.0)).unwrap_err().to_string();
        assert!(err.contains("doesn't report prices"), "{err}");
        assert!(db.budget_set(&Scope::All, usd(5.0)).is_err(), "no bot reports a price");
        assert!(db.budget_set(&Scope::Bot(1), tok(100_000.0)).is_ok(), "tokens always work");
        db.c().execute("UPDATE bots SET provider='claude' WHERE id=1", [])?;
        db.budget_set(&Scope::All, usd(5.0))?;
        run(&db, 1, 0, None, 1_000, Some(1.25));
        run(&db, 1, 0, None, 2_000, None);
        run(&db, 1, 0, None, 0, None);
        let u = db.budget_use(&Scope::All, now())?.unwrap();
        assert_eq!((u.spent, u.unpriced, u.pct), (1.25, 1, 25.0), "a run without a price is counted, not guessed");
        assert!(db.budget_set(&Scope::All, usd(-1.0)).is_err() && db.budget_set(&Scope::All, usd(f64::NAN)).is_err() && db.budget_set(&Scope::All, tok(1e13)).is_err());
        assert!(db.budget_set(&Scope::Bot(99), tok(5.0)).is_err(), "no such bot");
        Ok(())
    }

    #[test]
    fn alerts_once_each_the_highest_and_a_new_budget_starts_from_where_it_stands() -> Result<()> {
        let db = open("alerts");
        let t = now();
        db.budget_set(&Scope::Bot(1), tok(10_000.0))?;
        run(&db, 1, 0, None, 4_000, None);
        assert!(db.budget_check(t)?.is_empty(), "under half");
        run(&db, 1, 0, None, 4_500, None);
        let c = db.budget_check(t)?;
        assert_eq!(c.iter().map(|c| c.level).collect::<Vec<_>>(), vec![75], "50 and 75 at once: one alert, the highest");
        assert!(db.budget_check(t)?.is_empty(), "said once");
        assert_eq!(db.budget_alerts(t)?.len(), 1);
        db.budget_alert_dismiss(&Scope::Bot(1))?;
        assert!(db.budget_alerts(t)?.is_empty() && db.budget_check(t)?.is_empty(), "dismissed, not said again");
        // Raised: what's passed under the new amount isn't said again, the next level is.
        db.budget_set(&Scope::Bot(1), tok(15_000.0))?;
        assert!(db.budget_check(t)?.is_empty(), "8,500 of 15,000 is past 50: already passed, said nothing");
        run(&db, 1, 0, None, 3_000, None);
        assert_eq!(db.budget_check(t)?.iter().map(|c| c.level).collect::<Vec<_>>(), vec![75]);
        // A new month starts over.
        let next = month_end(t) + 60;
        assert!(db.budget_check(next)?.is_empty(), "nothing spent in the new month");
        let s: AlertState = serde_json::from_str(&db.setting("budget_alert:bot:1")?.unwrap())?;
        assert_eq!((s.level, s.month), (0, month_key(next)));
        Ok(())
    }

    #[test]
    fn at_the_budget_background_work_waits_on_its_own_hold_and_lifting_it_lifts_nothing_else() -> Result<()> {
        let db = open("hold");
        let t = now();
        let r = db.routine_create(1, 0, "0 8 * * *", "brief me", false)?;
        db.budget_set(&Scope::Routine(r.id), tok(1_000.0))?;
        run(&db, 1, 0, Some(r.id), 600, None);
        assert!(db.budget_allows(Some(&r), 1, t)?, "under it");
        // A run still going counts, at the average: two starting together don't both pass.
        let going = db.run_start(1, 0, "routine", Some(r.id), "claude -p")?;
        assert!(!db.budget_allows(Some(&r), 1, t)?, "600 + one more at the average reaches it");
        db.run_finish(going, Ok(&Usage { tokens_in: 500, ..Default::default() }))?;
        let key = Scope::Routine(r.id).hold_key();
        let h = db.hold(&key)?.expect("held");
        assert!(h.until == month_end(t) && h.why.contains("this routine reached the monthly budget of 1000 tokens"), "{h:?}");
        assert!(db.holds(t)?.iter().any(|x| x.0 == key && x.2 == Some(r.id) && x.1 == 1), "Needs you lists it, with its bot");
        // The daily cap's and the usage limit's holds are others: each lifted on its own.
        db.hold_set(&format!("hold:routine:{}", r.id), &Hold { until: t + 60, why: "daily cap".into(), waive: Some(format!("cap_waived:routine:{}", r.id)) })?;
        db.hold_set("hold:1", &Hold { until: t + 60, why: "usage limit".into(), waive: None })?;
        db.pause_set(Some(1), 0)?;
        db.hold_clear(&key, true)?;
        assert!(db.hold(&format!("hold:routine:{}", r.id))?.is_some_and(|h| h.until > t) && db.hold("hold:1")?.is_some_and(|h| h.until > t));
        assert!(db.paused(1, t)?.is_some(), "a pause stays");
        // Let go on this month: no hold again until the 1st.
        assert!(db.budget_allows(Some(&r), 1, t)?);
        assert!(db.over_budget(Some(&r), 1, month_end(t) + 60)?.is_none(), "a new month starts at nothing spent");
        // Lifting the daily cap's hold leaves the budget's alone.
        db.setting_take(&Scope::Routine(r.id).waive_key())?;
        assert!(!db.budget_allows(Some(&r), 1, t)?);
        db.hold_clear(&format!("hold:routine:{}", r.id), true)?;
        let on = |db: &Db| db.budget_held(Some(r.id), 1, t).unwrap().is_some_and(|(_, h)| h.until > t);
        assert!(on(&db));
        // Raising it above what's spent ends its own hold; Wait until the 1st keeps it, out of Needs you.
        db.budget_set(&Scope::Routine(r.id), tok(5_000.0))?;
        assert!(db.budget_held(Some(r.id), 1, t)?.is_none(), "gone, not just ended");
        db.budget_set(&Scope::Routine(r.id), tok(100.0))?;
        assert!(!db.budget_allows(Some(&r), 1, t)?);
        assert!(db.budget_wait(&Scope::Routine(r.id))?);
        assert!(db.budget_waiting(&key) && on(&db));
        // A bot's budget holds its other work too; all bots' holds every bot.
        db.budget_set(&Scope::All, tok(500.0))?;
        assert!(!db.budget_allows(None, 2, t)?);
        assert_eq!(db.budget_held(None, 2, t)?.map(|h| h.0), Some("hold:budget:all".to_string()));
        Ok(())
    }

    #[test]
    fn at_100_the_check_holds_and_asks_instead_of_alerting() -> Result<()> {
        let db = open("full");
        let t = now();
        db.budget_set(&Scope::Bot(1), tok(1_000.0))?;
        run(&db, 1, 0, None, 1_200, None);
        let c = db.budget_check(t)?;
        assert_eq!(c.iter().map(|c| c.level).collect::<Vec<_>>(), vec![100]);
        assert!(db.budget_alerts(t)?.is_empty(), "Needs you asks about the hold, not an alert too");
        assert!(db.hold("hold:budget:bot:1")?.is_some_and(|h| h.until == month_end(t)));
        // Let go on: no alert or hold again this month.
        db.hold_clear("hold:budget:bot:1", true)?;
        run(&db, 1, 0, None, 5_000, None);
        assert!(db.budget_check(t)?.is_empty() && db.budget_allows(None, 1, t)?);
        assert!(db.budget_held(None, 1, t)?.is_none(), "the ended hold went when it was let go on");
        Ok(())
    }

    #[test]
    fn clearing_history_or_deleting_a_bot_never_lowers_the_month() -> Result<()> {
        let db = open("kept");
        db.c().execute("UPDATE bots SET provider='claude' WHERE id=1", [])?;
        db.bot_save(&Bot { id: 0, name: "Two".into(), ..db.bot(1)? })?;
        db.pair(12, "Mine")?;
        run(&db, 1, 12, None, 3_000, Some(0.5));
        run(&db, 2, 0, None, 1_000, None);
        let before = db.spent(&Scope::All, now())?;
        db.chat_history_clear(12)?;
        db.bot_delete(2)?;
        let after = db.spent(&Scope::All, now())?;
        assert_eq!((after.tokens, after.usd, after.unpriced), (before.tokens, before.usd, before.unpriced));
        assert_eq!(db.spent(&Scope::Bot(1), now())?.tokens, 3_000, "still the bot's");
        let n: i64 = db.c().query_row("SELECT count(*) FROM runs", [], |r| r.get(0))?;
        assert_eq!(n, 0, "the runs themselves are gone");
        Ok(())
    }

    #[test]
    fn a_budget_goes_with_its_routine_or_bot() -> Result<()> {
        let db = open("gone");
        db.pair(13, "Guest")?;
        db.chat_set_guest(13, true)?;
        let guest = db.routine_create(1, 13, "0 9 * * *", "theirs", false)?;
        assert!(db.budget_set(&Scope::Routine(guest.id), tok(5.0)).is_err(), "never a guest's routine");
        let r = db.routine_create(1, 0, "0 8 * * *", "brief me", false)?;
        db.budget_set(&Scope::Routine(r.id), tok(5_000.0))?;
        db.routine_delete(0, r.id)?;
        assert!(Scope::Routine(r.id).keys().iter().all(|k| db.setting(k).unwrap().is_none()));
        let r = db.routine_create(1, 0, "0 8 * * *", "brief me", false)?;
        db.budget_set(&Scope::Routine(r.id), tok(5_000.0))?;
        db.c().execute("DELETE FROM routines WHERE id=?1", [r.id])?;
        assert!(db.budgets()?.is_empty(), "left behind by a routine that's gone: not counted");
        let again = db.routine_create(1, 0, "0 8 * * *", "else", false)?;
        assert_eq!(again.id, r.id);
        assert!(db.budget(&Scope::Routine(again.id))?.is_none(), "never passed to a reused id");
        Ok(())
    }

    #[test]
    fn projection_from_the_last_runs_or_the_rehearsal() -> Result<()> {
        let db = open("projection");
        let t = now();
        let r = db.routine_create(1, 0, "*/30 * * * *", "check", false)?;
        let p = db.routine_projection(&r, None, t)?;
        assert_eq!((p.basis.as_str(), p.month_tokens), ("none", Some(0)));
        assert!((p.runs_month.unwrap() - 1440.0).abs() < 2.0, "48 a day: {:?}", p.runs_month);
        let rehearsal = db.run_start(1, 0, "rehearsal", Some(r.id), "claude -p")?;
        db.run_finish(rehearsal, Ok(&Usage { tokens_in: 900, cost_usd: Some(0.01), ..Default::default() }))?;
        let p = db.routine_projection(&r, Some(rehearsal), t)?;
        assert_eq!((p.basis.as_str(), p.per_run, p.per_run_usd), ("rehearsal", 900, Some(0.01)));
        run(&db, 1, 0, Some(r.id), 400, Some(0.002));
        run(&db, 1, 0, Some(r.id), 600, None);
        let p = db.routine_projection(&r, Some(rehearsal), t)?;
        assert_eq!((p.basis.as_str(), p.per_run, p.per_run_usd), ("runs", 500, None), "a run without a price: no money guess");
        let once = db.routine_once(1, 0, t + 3600, "remind me", false)?;
        assert_eq!(db.routine_projection(&once, None, t)?.runs_month, None);
        Ok(())
    }
}
