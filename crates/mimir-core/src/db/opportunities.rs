//! Opportunities: things worth a look that only show up when two pieces of your own data are read together (a
//! deadline and the unfinished task it waits on, a reminder booked after the date it's for). Off until the person
//! turns it on. Every rule is a fixed, local read of tasks, projects and routines: no AI, no network, nothing sent and
//! nothing changed. Accepting one only opens the thing to review. The only writes are to settings: the person's
//! choices, what was last shown (so a daily or weekly batch stays put) and what they set aside.
use super::*;
use chrono::{Days, NaiveDate};
use serde::Deserialize;
use serde_json::Value;
use std::collections::{HashMap, HashSet};

const CONFIG_KEY: &str = "opportunities";
const PRESENTED_KEY: &str = "opportunities:presented";
const DISMISSED_KEY: &str = "opportunities:dismissed";
pub(crate) const SOURCES: [&str; 4] = ["tasks", "commitments", "routines", "projects"];
const FREQUENCIES: [&str; 3] = ["always", "daily", "weekly"];
pub(crate) const MAX_LIMIT: usize = 10;
/// Something set aside comes back after this long if it's still true.
const DISMISS_FOR: i64 = 90 * 86_400;
/// How far ahead a deadline counts as close.
const SOON_DAYS: u64 = 7;
const STALL_DAYS: i64 = 14;
const WAITING_DAYS: i64 = 7;
const UNDATED_DAYS: i64 = 5;
const ENDING_SECS: i64 = 3 * 86_400;

/// The person's choices. Absent fields keep their defaults, so an older saved value still reads.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct OpportunityConfig {
    pub enabled: bool,
    /// Which kinds of data the rules may read: tasks | commitments | routines | projects.
    pub sources: Vec<String>,
    /// always (every visit) | daily | weekly: how often a new batch may appear on Today.
    pub frequency: String,
    /// Most shown at once (1–10).
    pub max: usize,
}

impl Default for OpportunityConfig {
    fn default() -> Self {
        Self { enabled: false, sources: SOURCES.iter().map(|s| s.to_string()).collect(), frequency: "daily".into(), max: 3 }
    }
}

impl OpportunityConfig {
    fn check(mut self) -> Result<Self> {
        if let Some(bad) = self.sources.iter().find(|s| !SOURCES.contains(&s.as_str())) {
            bail!("unknown opportunity source '{bad}'");
        }
        // Kept in a fixed order without repeats, so the same choice always saves the same way.
        self.sources = SOURCES.iter().filter(|s| self.sources.iter().any(|x| x == *s)).map(|s| s.to_string()).collect();
        if !FREQUENCIES.contains(&self.frequency.as_str()) {
            bail!("frequency is always, daily or weekly");
        }
        if !(1..=MAX_LIMIT).contains(&self.max) {
            bail!("show between 1 and {MAX_LIMIT} suggestions");
        }
        Ok(self)
    }

    fn reads(&self, source: &str) -> bool {
        self.sources.iter().any(|s| s == source)
    }
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct Evidence {
    pub label: String,
    pub detail: String,
}

/// Where accepting goes. Opening it changes nothing.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub(crate) struct Review {
    /// task (one task) | tasks (the task list) | routine (a routine in its chat)
    pub kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chat_id: Option<i64>,
    /// The button's words: "Review “Draft budget”".
    pub label: String,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct Opportunity {
    /// Stable while the facts behind it stay the same; changes when they change (so setting it aside lasts until then).
    pub key: String,
    pub kind: &'static str,
    pub source: &'static str,
    /// high | medium | low
    pub level: &'static str,
    pub title: String,
    pub evidence: Vec<Evidence>,
    pub why: String,
    pub recommendation: String,
    /// What happens if you accept.
    pub outcome: String,
    pub review: Review,
    #[serde(skip)]
    sort: (u8, String),
}

#[derive(Debug, Serialize)]
pub(crate) struct Opportunities {
    pub enabled: bool,
    /// Asked from a guest's or an incognito chat: nothing is read or shown there.
    pub restricted: bool,
    pub config: OpportunityConfig,
    pub items: Vec<Opportunity>,
    /// How many there are before `max` (after what you set aside).
    pub total: usize,
    /// The batch is the one already shown this period: new ones wait until `next` (YYYY-MM-DD).
    pub held: bool,
    pub next: Option<String>,
    pub sources: &'static [&'static str],
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Presented {
    day: String,
    at: i64,
    keys: Vec<String>,
    /// The choices it was made with: changing them starts a new batch.
    sources: Vec<String>,
}

fn short(s: &str, max: usize) -> String {
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    match s.char_indices().nth(max) {
        Some((i, _)) => format!("{}…", s[..i].trim_end()),
        None => s,
    }
}

fn q(s: &str) -> String {
    format!("“{}”", short(s, 60))
}

fn day(s: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(s, "%Y-%m-%d").ok()
}

fn ymd(d: NaiveDate) -> String {
    d.format("%Y-%m-%d").to_string()
}

fn local_day(ts: i64) -> NaiveDate {
    Local.timestamp_opt(ts, 0).single().map(|t| t.date_naive()).unwrap_or_default()
}

/// "today", "tomorrow", "yesterday", "in 3 days", "4 days ago", or the date.
fn when(d: NaiveDate, today: NaiveDate) -> String {
    match (d - today).num_days() {
        0 => "today".into(),
        1 => "tomorrow".into(),
        -1 => "yesterday".into(),
        n @ 2..=13 => format!("in {n} days"),
        n @ -13..=-2 => format!("{} days ago", -n),
        _ => format!("on {}", d.format("%-d %b %Y")),
    }
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// A short, stable fingerprint for keys built from many ids.
fn fnv(parts: &[i64]) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for p in parts {
        for b in p.to_le_bytes() {
            h ^= b as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
    }
    format!("{h:016x}")
}

fn level_rank(l: &str) -> u8 {
    match l {
        "high" => 0,
        "medium" => 1,
        _ => 2,
    }
}

fn task_review(t: &Task) -> Review {
    Review { kind: "task", id: Some(t.id), chat_id: None, label: format!("Review {}", q(&t.title)) }
}

fn source_name(kind: &str) -> &'static str {
    match kind {
        "meeting" => "a meeting",
        "email" => "an email",
        _ => "a message",
    }
}

/// Everything the rules read, loaded once and already limited to what the owner may see here.
struct Facts {
    today: NaiveDate,
    now: i64,
    tasks: Vec<Task>,
    projects: Vec<Project>,
    routines: Vec<Routine>,
}

impl Facts {
    fn open(&self) -> impl Iterator<Item = &Task> {
        self.tasks.iter().filter(|t| t.status != "done")
    }
}

fn push(out: &mut Vec<Opportunity>, mut o: Opportunity, date: &str) {
    o.sort = (level_rank(o.level), if date.is_empty() { "9999".into() } else { date.into() });
    out.push(o);
}

fn tasks_rules(f: &Facts, out: &mut Vec<Opportunity>) {
    let by_id: HashMap<i64, &Task> = f.tasks.iter().map(|t| (t.id, t)).collect();
    let soon = f.today.checked_add_days(Days::new(SOON_DAYS)).unwrap_or(f.today);

    // A deadline that's close (or past) on a task still waiting on unfinished ones; or one due before what it waits on.
    for t in f.open() {
        let Some(due) = day(&t.due) else { continue };
        let deps: Vec<&Task> = t.depends_on.iter().filter_map(|d| by_id.get(d).copied()).filter(|d| d.blocks_dependents()).collect();
        if deps.is_empty() {
            continue;
        }
        let later: Vec<&Task> = deps.iter().copied().filter(|d| day(&d.due).is_some_and(|dd| dd > due)).collect();
        if due > soon && later.is_empty() {
            continue;
        }
        // Review the one that holds it up most: due last, then no date, then the oldest.
        let first = *deps.iter().max_by_key(|d| (day(&d.due).map(|x| (1, x)).unwrap_or((0, NaiveDate::MIN)), std::cmp::Reverse(d.id))).unwrap_or(&deps[0]);
        let first = later.first().copied().unwrap_or(first);
        let level = if due <= f.today.checked_add_days(Days::new(2)).unwrap_or(f.today) || !later.is_empty() { "high" } else { "medium" };
        let mut evidence = vec![Evidence { label: "Deadline".into(), detail: format!("{} is due {} ({})", q(&t.title), when(due, f.today), t.due) }];
        for d in &deps {
            let state = if d.status == "waiting" { "waiting" } else { "not started or in progress" };
            let detail = match day(&d.due) {
                Some(dd) if dd > due => format!("{} is {state}, and due {} — after the task that needs it", q(&d.title), when(dd, f.today)),
                Some(dd) => format!("{} is {state}, due {}", q(&d.title), when(dd, f.today)),
                None => format!("{} is {state}, with no due date", q(&d.title)),
            };
            evidence.push(Evidence { label: "Depends on".into(), detail });
        }
        let why = if later.is_empty() {
            format!("{} can’t be finished until {} done, and its deadline is close.", q(&t.title), if deps.len() == 1 { "that task is".to_string() } else { format!("{} tasks are", deps.len()) })
        } else {
            format!("{} is due before {}, so the dates can’t both hold.", q(&t.title), if later.len() == 1 { q(&later[0].title) } else { format!("{} of the tasks it needs", later.len()) })
        };
        let recommendation = if later.is_empty() {
            format!("Start on {} now, or move the deadline of {}.", q(&first.title), q(&t.title))
        } else {
            format!("Bring {} forward, or move {} to after it.", q(&first.title), q(&t.title))
        };
        let mut parts = vec![t.id, due.to_epoch_days() as i64];
        parts.extend(deps.iter().flat_map(|d| [d.id, day(&d.due).map(|x| x.to_epoch_days() as i64).unwrap_or(0)]));
        push(out, Opportunity {
            key: format!("blocked:{}:{}", t.id, fnv(&parts)),
            kind: "blocked_deadline",
            source: "tasks",
            level,
            title: format!("{} is due {} but waits on {}", q(&t.title), when(due, f.today), plural(deps.len(), "unfinished task", "unfinished tasks")),
            evidence,
            why,
            recommendation,
            outcome: format!("Opens {} so you can review it. Nothing changes until you edit it yourself.", q(&first.title)),
            review: task_review(first),
            sort: Default::default(),
        }, &t.due);
    }

    // One step left, nothing in the way: a quick finish.
    for t in f.open() {
        let left: Vec<&TaskStep> = t.steps.iter().filter(|s| !s.done).collect();
        if t.steps.len() < 2 || left.len() != 1 || t.status == "waiting" || t.depends_on.iter().any(|d| by_id.get(d).is_some_and(|d| d.blocks_dependents())) {
            continue;
        }
        let due = day(&t.due);
        let close = due.is_some_and(|d| d <= soon);
        let mut evidence = vec![Evidence { label: "Steps".into(), detail: format!("{} of {} done; left: {}", t.steps.len() - 1, t.steps.len(), q(&left[0].text)) }];
        if let Some(d) = due {
            evidence.push(Evidence { label: "Deadline".into(), detail: format!("Due {} ({})", when(d, f.today), t.due) });
        }
        push(out, Opportunity {
            key: format!("last_step:{}:{}", t.id, fnv(&[t.steps.len() as i64, t.updated_at])),
            kind: "last_step",
            source: "tasks",
            level: if close { "medium" } else { "low" },
            title: format!("One step left on {}", q(&t.title)),
            evidence,
            why: "Everything else on it is ticked off and nothing it depends on is unfinished.".into(),
            recommendation: format!("Do the last step, {}, then mark the task done.", q(&left[0].text)),
            outcome: format!("Opens {} so you can finish it. Nothing is ticked off for you.", q(&t.title)),
            review: task_review(t),
            sort: Default::default(),
        }, &t.due);
    }

    // Several overdue at once: better to choose than to carry them all.
    let mut overdue: Vec<&Task> = f.open().filter(|t| t.status != "waiting" && day(&t.due).is_some_and(|d| d < f.today)).collect();
    if overdue.len() >= 3 {
        overdue.sort_by(|a, b| (&a.due, a.id).cmp(&(&b.due, b.id)));
        let oldest = day(&overdue[0].due).unwrap_or(f.today);
        let ids: Vec<i64> = overdue.iter().map(|t| t.id).collect();
        push(out, Opportunity {
            key: format!("overdue:{}", fnv(&ids)),
            kind: "overdue_pile",
            source: "tasks",
            level: "medium",
            title: format!("{} are overdue", plural(overdue.len(), "task", "tasks")),
            evidence: overdue.iter().take(3).map(|t| Evidence { label: "Overdue".into(), detail: format!("{} was due {}", q(&t.title), when(day(&t.due).unwrap_or(f.today), f.today)) })
                .chain((overdue.len() > 3).then(|| Evidence { label: "And".into(), detail: plural(overdue.len() - 3, "more", "more") }))
                .collect(),
            why: format!("The oldest has been overdue since {}. Dates that keep passing stop meaning anything.", oldest.format("%-d %b")),
            recommendation: "Pick the one that matters today, and give the rest a real date or drop them.".into(),
            outcome: "Opens your task list. Nothing is moved or deleted for you.".into(),
            review: Review { kind: "tasks", id: None, chat_id: None, label: "Review tasks".into() },
            sort: Default::default(),
        }, &overdue[0].due);
    }
}

fn commitment_rules(f: &Facts, out: &mut Vec<Opportunity>) {
    for t in f.open() {
        let due = day(&t.due);
        let quiet_days = (f.now - t.updated_at) / 86_400;
        // Waiting on someone, and the date has gone (or it's been a week without a date).
        if t.status == "waiting" && (due.is_some_and(|d| d < f.today) || (due.is_none() && quiet_days >= WAITING_DAYS)) {
            let mut evidence = vec![Evidence { label: "Status".into(), detail: format!("Waiting, last changed {}", when(local_day(t.updated_at), f.today)) }];
            if let Some(d) = due {
                evidence.push(Evidence { label: "Deadline".into(), detail: format!("Was due {} ({})", when(d, f.today), t.due) });
            }
            if let Some(s) = &t.source {
                evidence.push(Evidence { label: "From".into(), detail: short(&s.label, 80) });
            }
            let late = due.is_some_and(|d| (f.today - d).num_days() > 3);
            push(out, Opportunity {
                key: format!("waiting:{}:{}", t.id, fnv(&[t.updated_at, due.map(|d| d.to_epoch_days() as i64).unwrap_or(0)])),
                kind: "waiting_overdue",
                source: "commitments",
                level: if late { "high" } else { "medium" },
                title: format!("Still waiting on {}", q(&t.title)),
                evidence,
                why: if due.is_some() { "It’s past its date and still marked as waiting on someone else.".into() } else { format!("It’s been marked as waiting for {quiet_days} days without a date to chase.") },
                recommendation: "Follow up with whoever you’re waiting on, or set a new date.".into(),
                outcome: format!("Opens {} so you can review it. No one is contacted for you.", q(&t.title)),
                review: task_review(t),
                sort: Default::default(),
            }, &t.due);
            continue;
        }
        // Something you agreed to in a conversation, with no date, left alone for days.
        if t.status == "open"
            && due.is_none()
            && quiet_days >= UNDATED_DAYS
            && let Some(s) = t.source.as_ref().filter(|s| ["message", "meeting", "email"].contains(&s.kind.as_str()))
        {
            push(out, Opportunity {
                key: format!("undated:{}:{}", t.id, t.updated_at),
                kind: "undated_commitment",
                source: "commitments",
                level: "low",
                title: format!("{} came from {} and has no date", q(&t.title), source_name(&s.kind)),
                evidence: vec![
                    Evidence { label: "From".into(), detail: format!("{}: {}", source_name(&s.kind), short(&s.label, 80)) },
                    Evidence { label: "Untouched".into(), detail: format!("Last changed {}", when(local_day(t.updated_at), f.today)) },
                ],
                why: "Promises made in conversation slip most easily when nothing says when.".into(),
                recommendation: "Give it a due date, or mark it done if it’s already handled.".into(),
                outcome: format!("Opens {} so you can set a date. Nothing changes until you do.", q(&t.title)),
                review: task_review(t),
                sort: Default::default(),
            }, "");
        }
    }
}

fn routine_rules(f: &Facts, out: &mut Vec<Opportunity>) {
    let soon = f.today.checked_add_days(Days::new(SOON_DAYS)).unwrap_or(f.today);
    let by_id: HashMap<i64, &Routine> = f.routines.iter().map(|r| (r.id, r)).collect();
    let routine_review = |r: &Routine, what: &str| Review { kind: "routine", id: Some(r.id), chat_id: Some(r.chat_id), label: format!("Review {what}") };
    // Tasks made from a reminder or routine, read against it.
    for t in f.open() {
        let Some(r) = t.source.as_ref().filter(|s| s.kind == "routine").and_then(|s| s.key.parse::<i64>().ok()).and_then(|id| by_id.get(&id).copied()) else { continue };
        let Some(due) = day(&t.due) else { continue };
        let fires = local_day(r.next_fire);
        let noun = if r.once { "reminder" } else { "routine" };
        if r.paused {
            if due <= soon {
                push(out, Opportunity {
                    key: format!("paused:{}:{}:{}", t.id, r.id, due.to_epoch_days()),
                    kind: "paused_routine",
                    source: "routines",
                    level: "medium",
                    title: format!("The {noun} behind {} is paused", q(&t.title)),
                    evidence: vec![
                        Evidence { label: "Deadline".into(), detail: format!("{} is due {}", q(&t.title), when(due, f.today)) },
                        Evidence { label: "Paused".into(), detail: format!("{} won’t run until it’s resumed", q(&r.prompt)) },
                    ],
                    why: format!("The task is close to its date, but the {noun} it came from has stopped."),
                    recommendation: format!("Resume the {noun} if you still rely on it, or keep track of the task yourself."),
                    outcome: format!("Opens the {noun} in its chat. It stays paused until you resume it."),
                    review: routine_review(r, noun),
                    sort: Default::default(),
                }, &t.due);
            }
        } else if r.once && r.next_fire < IDLE && fires > due {
            push(out, Opportunity {
                key: format!("late_reminder:{}:{}:{}", t.id, r.id, fnv(&[r.next_fire, due.to_epoch_days() as i64])),
                kind: "late_reminder",
                source: "routines",
                level: "high",
                title: format!("The {noun} for {} comes after its deadline", q(&t.title)),
                evidence: vec![
                    Evidence { label: "Deadline".into(), detail: format!("{} is due {} ({})", q(&t.title), when(due, f.today), t.due) },
                    Evidence { label: "Next run".into(), detail: format!("{} runs {}", q(&r.prompt), when(fires, f.today)) },
                ],
                why: format!("By the time the {noun} goes off, the task will already be late."),
                recommendation: format!("Move the {noun} earlier, or change the task’s due date."),
                outcome: format!("Opens the {noun} in its chat. Its time stays as it is until you change it."),
                review: routine_review(r, noun),
                sort: Default::default(),
            }, &t.due);
        }
    }
    // A repeating routine about to reach the end date you gave it.
    for r in f.routines.iter().filter(|r| !r.once && !r.paused && r.ends > f.now && r.ends - f.now <= ENDING_SECS) {
        let end = local_day(r.ends);
        push(out, Opportunity {
            key: format!("ending:{}:{}", r.id, r.ends),
            kind: "routine_ending",
            source: "routines",
            level: "low",
            title: format!("{} stops {}", q(&r.prompt), when(end, f.today)),
            evidence: vec![Evidence { label: "Ends".into(), detail: format!("Its last run is before {}", end.format("%-d %b %Y")) }],
            why: "It was set to end, and that date is close.".into(),
            recommendation: "Extend its end date if you still want it, or let it finish.".into(),
            outcome: "Opens the routine in its chat. It ends as planned unless you change it.".into(),
            review: routine_review(r, "routine"),
            sort: Default::default(),
        }, &ymd(end));
    }
}

fn project_rules(f: &Facts, out: &mut Vec<Opportunity>) {
    let horizon = f.today.checked_add_days(Days::new(STALL_DAYS as u64)).unwrap_or(f.today);
    for p in f.projects.iter().filter(|p| !p.archived) {
        let all: Vec<&Task> = f.tasks.iter().filter(|t| t.project_id == Some(p.id)).collect();
        let mut open: Vec<&Task> = all.iter().copied().filter(|t| t.status != "done" && day(&t.due).is_some_and(|d| d <= horizon)).collect();
        let last = all.iter().map(|t| t.updated_at).max().unwrap_or(0).max(p.updated_at);
        let idle = (f.now - last) / 86_400;
        if open.is_empty() || idle < STALL_DAYS {
            continue;
        }
        open.sort_by(|a, b| (&a.due, a.id).cmp(&(&b.due, b.id)));
        let next = open[0];
        let due = day(&next.due).unwrap_or(f.today);
        push(out, Opportunity {
            key: format!("stalled:{}:{}", p.id, last),
            kind: "project_stalled",
            source: "projects",
            level: if due <= f.today { "high" } else { "medium" },
            title: format!("{} has had no task updates for {idle} days", q(&p.name)),
            evidence: vec![
                Evidence { label: "Quiet".into(), detail: format!("Nothing in it changed since {}", local_day(last).format("%-d %b")) },
                Evidence { label: "Next deadline".into(), detail: format!("{} is due {}", q(&next.title), when(due, f.today)) },
                Evidence { label: "Open".into(), detail: plural(open.len(), "dated task in the next two weeks", "dated tasks in the next two weeks") },
            ],
            why: "A deadline is coming up in a project nobody has touched for a while.".into(),
            recommendation: format!("Check whether {} is still on track, or move its date.", q(&next.title)),
            outcome: format!("Opens {} so you can review it. Nothing changes until you edit it yourself.", q(&next.title)),
            review: task_review(next),
            sort: Default::default(),
        }, &next.due);
    }
}

impl Db {
    pub(crate) fn opportunity_config(&self) -> Result<OpportunityConfig> {
        Ok(self.setting(CONFIG_KEY)?.and_then(|v| serde_json::from_str::<OpportunityConfig>(&v).ok()).and_then(|c| c.check().ok()).unwrap_or_default())
    }

    /// The `opportunities` command. Optional args: `day` (the viewer's YYYY-MM-DD), `config` (save these choices
    /// first), `dismiss` (a key to set aside), `chat_id` / `incognito` (where it's asked from).
    pub(crate) fn opportunities(&self, a: &Value) -> Result<Opportunities> {
        let t = now();
        let today = a.get("day").and_then(Value::as_str).and_then(day).unwrap_or_else(|| local_day(t));
        let restricted = a.get("incognito").and_then(Value::as_bool).unwrap_or(false) || match a.get("chat_id").and_then(Value::as_i64) {
            Some(crate::INCOGNITO_CHAT) => true,
            Some(chat) => self.c().prepare("SELECT 1 FROM chats WHERE chat_id=?1 AND guest=1")?.exists([chat])?,
            None => false,
        };
        if restricted {
            if a.get("config").is_some_and(|c| !c.is_null()) || a.get("dismiss").is_some_and(|d| !d.is_null()) {
                bail!("opportunities can only be changed from your own app");
            }
            return Ok(Opportunities { enabled: false, restricted: true, config: OpportunityConfig::default(), items: vec![], total: 0, held: false, next: None, sources: &SOURCES });
        }
        if let Some(c) = a.get("config").filter(|c| !c.is_null()) {
            let c: OpportunityConfig = serde_json::from_value(c.clone()).context("those opportunity settings aren't valid")?;
            let c = c.check()?;
            self.set_setting(CONFIG_KEY, &serde_json::to_string(&c)?)?;
            // New choices: the next look starts a fresh batch.
            self.c().execute("DELETE FROM settings WHERE key=?1", [PRESENTED_KEY])?;
        }
        if let Some(key) = a.get("dismiss").filter(|d| !d.is_null()) {
            let key = key.as_str().filter(|k| !k.is_empty() && k.len() <= 200).context("bad or missing argument 'dismiss'")?;
            let mut d = self.dismissed(t)?;
            d.insert(key.to_string(), t);
            self.set_setting(DISMISSED_KEY, &serde_json::to_string(&d)?)?;
        }
        let config = self.opportunity_config()?;
        if !config.enabled {
            return Ok(Opportunities { enabled: false, restricted: false, config, items: vec![], total: 0, held: false, next: None, sources: &SOURCES });
        }
        let dismissed = self.dismissed(t)?;
        let mut found: Vec<Opportunity> = self.detect(&config, today, t)?.into_iter().filter(|o| !dismissed.contains_key(&o.key)).collect();

        // Within a daily or weekly period, the batch already shown stays (minus what's been handled or set aside).
        let presented: Option<Presented> = self.setting(PRESENTED_KEY)?.and_then(|v| serde_json::from_str(&v).ok());
        let period = match config.frequency.as_str() {
            "daily" => Some(1),
            "weekly" => Some(7),
            _ => None,
        };
        let mut held = false;
        let mut next = None;
        if let Some(days) = period {
            let start = presented.as_ref().filter(|p| p.sources == config.sources).and_then(|p| day(&p.day).map(|d| (d, p)));
            match start {
                Some((d, p)) if today >= d && (today - d).num_days() < days => {
                    let keep: HashSet<&str> = p.keys.iter().map(String::as_str).collect();
                    found.retain(|o| keep.contains(o.key.as_str()));
                    held = true;
                    next = d.checked_add_days(Days::new(days as u64)).map(ymd);
                }
                _ => {
                    found.sort_by(|x, y| x.sort.cmp(&y.sort).then_with(|| x.key.cmp(&y.key)));
                    let keys = found.iter().take(config.max).map(|o| o.key.clone()).collect();
                    self.set_setting(PRESENTED_KEY, &serde_json::to_string(&Presented { day: ymd(today), at: t, keys, sources: config.sources.clone() })?)?;
                    next = today.checked_add_days(Days::new(days as u64)).map(ymd);
                }
            }
        }
        found.sort_by(|x, y| x.sort.cmp(&y.sort).then_with(|| x.key.cmp(&y.key)));
        let total = found.len();
        found.truncate(config.max);
        Ok(Opportunities { enabled: true, restricted: false, config, items: found, total, held, next, sources: &SOURCES })
    }

    /// What's been set aside, without the ones old enough to come back.
    fn dismissed(&self, t: i64) -> Result<HashMap<String, i64>> {
        let mut d: HashMap<String, i64> = self.setting(DISMISSED_KEY)?.and_then(|v| serde_json::from_str(&v).ok()).unwrap_or_default();
        d.retain(|_, at| t - *at < DISMISS_FOR);
        Ok(d)
    }

    /// Run every rule the config allows against the owner's own data. Reads only.
    fn detect(&self, config: &OpportunityConfig, today: NaiveDate, t: i64) -> Result<Vec<Opportunity>> {
        // Content from a guest's chat, an incognito chat or a chat that's gone is never read here.
        let own: HashSet<i64> = {
            let c = self.c();
            let mut st = c.prepare("SELECT chat_id FROM chats WHERE guest = 0 AND chat_id != ?1")?;
            st.query_map([crate::INCOGNITO_CHAT], |r| r.get(0))?.collect::<Result<_, _>>()?
        };
        let projects = self.projects()?;
        let archived: HashSet<i64> = projects.iter().filter(|p| p.archived).map(|p| p.id).collect();
        let tasks = self
            .tasks()?
            .into_iter()
            .filter(|x| x.source.as_ref().and_then(|s| s.chat_id).is_none_or(|c| c == 0 || own.contains(&c)))
            .filter(|x| x.project_id.is_none_or(|p| !archived.contains(&p)))
            .collect();
        let routines = if config.reads("routines") {
            self.routines_where(&format!("{} AND (ends = 0 OR next_fire <= ends)", today::OWN_CHATS), [crate::INCOGNITO_CHAT])?
        } else {
            vec![]
        };
        let f = Facts { today, now: t, tasks, projects, routines };
        let mut out = vec![];
        if config.reads("tasks") {
            tasks_rules(&f, &mut out);
        }
        if config.reads("commitments") {
            commitment_rules(&f, &mut out);
        }
        if config.reads("routines") {
            routine_rules(&f, &mut out);
        }
        if config.reads("projects") {
            project_rules(&f, &mut out);
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn db() -> Db {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let p = std::env::temp_dir().join(format!("mimir-opportunities-test-{}-{n}.db", std::process::id()));
        let _ = std::fs::remove_file(&p);
        Db::open(&p).unwrap()
    }

    fn on(d: &Db, frequency: &str, max: usize, sources: &[&str]) -> Opportunities {
        d.opportunities(&json!({"config": {"enabled": true, "frequency": frequency, "max": max, "sources": sources}})).unwrap()
    }

    fn task(d: &Db, v: Value) -> Task {
        d.task_save(&v).unwrap()
    }

    fn offset(days: i64) -> String {
        ymd(local_day(now()).checked_add_signed(chrono::Duration::days(days)).unwrap())
    }

    fn kinds(o: &Opportunities) -> Vec<&'static str> {
        o.items.iter().map(|i| i.kind).collect()
    }

    fn snapshot(d: &Db) -> String {
        let tasks = serde_json::to_string(&d.tasks().unwrap()).unwrap();
        let routines: Vec<(i64, i64, bool)> = d.routines_where("1=1", []).unwrap().iter().map(|r| (r.id, r.next_fire, r.paused)).collect();
        format!("{tasks}{routines:?}")
    }

    #[test]
    fn off_by_default_and_reads_nothing() {
        let d = db();
        task(&d, json!({"title": "A", "due": offset(-3)}));
        let o = d.opportunities(&json!({})).unwrap();
        assert!(!o.enabled && o.items.is_empty() && o.total == 0);
        assert_eq!(o.config, OpportunityConfig::default());
        assert_eq!(d.setting(PRESENTED_KEY).unwrap(), None, "looking while off stores nothing");
    }

    #[test]
    fn config_is_validated_and_normalised() {
        let d = db();
        assert!(d.opportunities(&json!({"config": {"enabled": true, "sources": ["mail"]}})).is_err());
        assert!(d.opportunities(&json!({"config": {"enabled": true, "frequency": "hourly"}})).is_err());
        assert!(d.opportunities(&json!({"config": {"enabled": true, "max": 0}})).is_err());
        assert!(d.opportunities(&json!({"config": {"enabled": true, "max": 11}})).is_err());
        assert!(d.opportunities(&json!({"config": {"enabled": true, "surprise": 1}})).is_err());
        let o = on(&d, "always", 2, &["routines", "tasks", "tasks"]);
        assert_eq!(o.config.sources, ["tasks", "routines"]);
        assert_eq!(d.opportunity_config().unwrap().max, 2);
        // A corrupt saved value falls back to off.
        d.set_setting(CONFIG_KEY, "{\"enabled\": true, \"max\": 99}").unwrap();
        assert!(!d.opportunity_config().unwrap().enabled);
    }

    #[test]
    fn open_dependency_against_a_deadline() {
        let d = db();
        let dep = task(&d, json!({"title": "Get quotes", "due": offset(5)}));
        let t = task(&d, json!({"title": "Send proposal", "due": offset(2), "depends_on": [dep.id]}));
        let before = snapshot(&d);
        let o = on(&d, "always", 5, &["tasks"]);
        let b = o.items.iter().find(|i| i.kind == "blocked_deadline").expect("found");
        assert_eq!(b.level, "high", "the dependency is due after the task");
        assert_eq!(b.review, Review { kind: "task", id: Some(dep.id), chat_id: None, label: "Review “Get quotes”".into() });
        assert!(b.title.contains("Send proposal") && b.evidence.len() == 2 && !b.why.is_empty() && !b.recommendation.is_empty() && b.outcome.contains("Nothing changes"));
        assert_eq!(snapshot(&d), before, "nothing is changed by looking");
        // Done dependency: gone.
        task(&d, json!({"id": dep.id, "status": "done"}));
        assert!(!kinds(&on(&d, "always", 5, &["tasks"])).contains(&"blocked_deadline"));
        let recurring = task(&d, json!({"title":"Weekly review", "repeat":"weekly", "due":offset(1)}));
        task(&d, json!({"id":t.id, "depends_on":[recurring.id]}));
        assert!(kinds(&on(&d, "always", 5, &["tasks"])).contains(&"blocked_deadline"));
        task(&d, json!({"id":recurring.id, "status":"done"}));
        assert!(!kinds(&on(&d, "always", 5, &["tasks"])).contains(&"blocked_deadline"));
        // Far-off deadline with an undated dependency: not yet.
        let dep2 = task(&d, json!({"title": "Research"}));
        task(&d, json!({"id": t.id, "due": offset(30), "depends_on": [dep2.id]}));
        assert!(!kinds(&on(&d, "always", 5, &["tasks"])).contains(&"blocked_deadline"));
    }

    #[test]
    fn last_step_and_overdue_pile() {
        let d = db();
        task(&d, json!({"title": "Pack", "steps": [{"text": "Clothes", "done": true}, {"text": "Charger"}]}));
        for n in 0..3 {
            task(&d, json!({"title": format!("Late {n}"), "due": offset(-1 - n)}));
        }
        let o = on(&d, "always", 10, &["tasks"]);
        assert!(kinds(&o).contains(&"last_step"));
        let pile = o.items.iter().find(|i| i.kind == "overdue_pile").unwrap();
        assert_eq!(pile.review.kind, "tasks");
        assert!(pile.title.starts_with("3 tasks"));
    }

    #[test]
    fn commitments_need_their_source() {
        let d = db();
        let w = task(&d, json!({"title": "Contract back from Sam", "status": "waiting", "due": offset(-5)}));
        let o = on(&d, "always", 10, &["tasks"]);
        assert!(!kinds(&o).contains(&"waiting_overdue"), "commitments not chosen");
        let o = on(&d, "always", 10, &["commitments"]);
        let i = o.items.iter().find(|i| i.kind == "waiting_overdue").unwrap();
        assert_eq!((i.level, i.review.id), ("high", Some(w.id)));
        // Undated promise from a meeting, untouched for a week.
        let m = task(&d, json!({"title": "Share notes", "source": {"kind": "meeting", "key": "9:1", "label": "Planning"}}));
        d.c().execute("UPDATE tasks SET updated_at=?2 WHERE id=?1", params![m.id, now() - 8 * 86_400]).unwrap();
        assert!(kinds(&on(&d, "always", 10, &["commitments"])).contains(&"undated_commitment"));
    }

    #[test]
    fn reminders_read_against_their_tasks() {
        let d = db();
        let r = d.routine_once(1, 0, now() + 10 * 86_400, "Remind me about the invoice", false).unwrap();
        let t = task(&d, json!({"title": "Pay invoice", "due": offset(3), "source": {"kind": "routine", "key": r.id.to_string(), "label": "Reminder"}}));
        let o = on(&d, "always", 10, &["routines"]);
        let i = o.items.iter().find(|i| i.kind == "late_reminder").unwrap();
        assert_eq!(i.review, Review { kind: "routine", id: Some(r.id), chat_id: Some(0), label: "Review reminder".into() });
        d.c().execute("UPDATE routines SET once=0 WHERE id=?1", [r.id]).unwrap();
        assert!(!kinds(&on(&d, "always", 10, &["routines"])).contains(&"late_reminder"));
        d.c().execute("UPDATE routines SET once=1, next_fire=?2 WHERE id=?1", [r.id, IDLE]).unwrap();
        assert!(!kinds(&on(&d, "always", 10, &["routines"])).contains(&"late_reminder"));
        d.c().execute("UPDATE routines SET paused=1 WHERE id=?1", [r.id]).unwrap();
        assert!(kinds(&on(&d, "always", 10, &["routines"])).contains(&"paused_routine"));
        assert!(on(&d, "always", 10, &["tasks"]).items.iter().all(|i| i.source != "routines"));
        let _ = t;
    }

    #[test]
    fn guests_people_and_incognito_stay_out() {
        let d = db();
        d.pair(12, "Mine").unwrap();
        d.pair(13, "Guest").unwrap();
        d.chat_set_guest(13, true).unwrap();
        for chat in [13, crate::INCOGNITO_CHAT] {
            let r = d.routine_once(1, chat, now() + 10 * 86_400, "Secret", false).unwrap();
            task(&d, json!({"title": format!("Theirs {chat}"), "due": offset(1), "source": {"kind": "routine", "key": r.id.to_string(), "label": "x"}}));
            task(&d, json!({"title": format!("From {chat}"), "status": "waiting", "due": offset(-5),
                "source": {"kind": "message", "key": format!("chat:{chat}:1"), "label": "x", "chat_id": chat}}));
        }
        let o = on(&d, "always", 10, &SOURCES);
        assert!(o.items.iter().all(|i| i.kind != "late_reminder" && i.kind != "waiting_overdue"), "{:?}", kinds(&o));
        // Asked from a guest's or incognito chat: nothing, and no changes allowed.
        for chat in [13, crate::INCOGNITO_CHAT] {
            let o = d.opportunities(&json!({"chat_id": chat})).unwrap();
            assert!(o.restricted && !o.enabled && o.items.is_empty());
            assert!(d.opportunities(&json!({"chat_id": chat, "config": {"enabled": false}})).is_err());
        }
        assert!(d.opportunities(&json!({"incognito": true})).unwrap().restricted);
        assert!(!d.opportunities(&json!({"chat_id": 12})).unwrap().restricted);
    }

    #[test]
    fn max_dismiss_and_frequency() {
        let d = db();
        for n in 0..4 {
            let dep = task(&d, json!({"title": format!("Dep {n}")}));
            task(&d, json!({"title": format!("Goal {n}"), "due": offset(n), "depends_on": [dep.id]}));
        }
        let o = on(&d, "always", 2, &["tasks"]);
        assert_eq!((o.items.len(), o.total, o.held), (2, 4, false), "4 blocked, and due today is not overdue");
        let first = o.items[0].key.clone();
        let o = d.opportunities(&json!({"dismiss": first})).unwrap();
        assert!(o.items.iter().all(|i| i.key != first) && o.total == 3);

        // Daily: the batch stays put for the day, new ones wait.
        let o = on(&d, "daily", 2, &["tasks"]);
        assert!(!o.held && o.next.as_deref() == Some(offset(1).as_str()));
        let shown: Vec<String> = o.items.iter().map(|i| i.key.clone()).collect();
        let dep = task(&d, json!({"title": "Urgent dep"}));
        task(&d, json!({"title": "Urgent", "due": offset(-1), "depends_on": [dep.id]}));
        let again = d.opportunities(&json!({})).unwrap();
        assert!(again.held);
        assert_eq!(again.items.iter().map(|i| i.key.clone()).collect::<Vec<_>>(), shown);
        // The next day brings the new one in.
        let tomorrow = d.opportunities(&json!({"day": offset(1)})).unwrap();
        assert!(!tomorrow.held && tomorrow.items.iter().any(|i| i.title.contains("Urgent")));
    }
}
