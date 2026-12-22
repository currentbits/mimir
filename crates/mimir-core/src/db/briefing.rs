//! Briefings: a morning, evening or weekly read of what Mimir already knows (decisions waiting, tasks, what bots did,
//! what didn't work). Nothing here asks an AI or does scheduler maintenance: like Today, it only reads. The one thing it
//! writes is your say on what a briefing should hold, kept in one setting so it can always be changed back.
//!
//! Dates are the viewer's: the app sends its own calendar day and midnight, since a self-hosted server's clock may
//! be in another time zone. Guest chats, the incognito chat and runs for other people stay out, as on Today.
use super::today::OWN_CHATS;
use super::*;
use std::collections::{BTreeMap, HashMap};

const DAY: i64 = 86_400;
/// Your say per category: category → useful | less | never | always.
pub(crate) const PREFS_KEY: &str = "briefing:prefs";
const PREFS: [&str; 4] = ["useful", "less", "never", "always"];
const KINDS: [&str; 3] = ["morning", "evening", "weekly"];
/// Every category a briefing can hold, with how much each kind cares about it by default (0: only if you ask).
/// Order: decisions, due, done, tomorrow, changed, quiet, bots, issues.
const CATEGORIES: [&str; 8] = ["decisions", "due", "done", "tomorrow", "changed", "quiet", "bots", "issues"];
const BASE: [[i64; 8]; 3] = [
    // morning: what needs you and what happened overnight
    [90, 80, 0, 0, 60, 30, 0, 70],
    // evening: what got done, what's left, what's tomorrow
    [90, 65, 80, 75, 50, 30, 0, 60],
    // weekly: a recap by bot, issues and what got done
    [70, 50, 80, 0, 60, 40, 90, 75],
];
/// Rows per section: fewer when you said "less like this", more when you said it's useful.
const SHOW: usize = 3;
const SHOW_MORE: usize = 5;

#[derive(Serialize, Debug, Clone, PartialEq)]
pub(crate) struct Go {
    /// approval | goal | task | tasks | run | routine | bot | following (watches) | finished | inbox (what needs you)
    to: &'static str,
    id: i64,
    chat_id: Option<i64>,
}

#[derive(Serialize, Debug)]
pub(crate) struct Item {
    key: String,
    title: String,
    detail: String,
    tone: &'static str,
    bot_id: Option<i64>,
    /// A time the app formats in the viewer's zone (a routine's next run).
    at: Option<i64>,
    go: Go,
}

#[derive(Serialize, Debug)]
pub(crate) struct Section {
    category: &'static str,
    title: String,
    tone: &'static str,
    pref: Option<String>,
    count: i64,
    items: Vec<Item>,
    more: i64,
    /// Said when an "always include" section has nothing in it.
    empty: String,
    all: Option<Go>,
    #[serde(skip)]
    score: i64,
}

#[derive(Serialize, Debug)]
pub(crate) struct Category {
    id: &'static str,
    title: &'static str,
    pref: Option<String>,
}

#[derive(Serialize, Debug)]
pub(crate) struct Briefing {
    kind: &'static str,
    title: &'static str,
    headline: String,
    /// Nothing changed, nothing failed and nothing waits for you.
    calm: bool,
    since: i64,
    until: i64,
    day: String,
    sections: Vec<Section>,
    /// Categories you said never to include, so they can be brought back.
    hidden: Vec<Category>,
    categories: Vec<Category>,
}

/// The viewer's calendar and the window a kind looks back over.
struct Window {
    kind: usize,
    now: i64,
    day: String,
    tomorrow: String,
    /// The viewer's midnight starting tomorrow.
    end: i64,
    tomorrow_end: i64,
    since: i64,
}

fn category_title(c: &str) -> &'static str {
    match c {
        "decisions" => "Decisions",
        "due" => "Tasks due",
        "done" => "Tasks done",
        "tomorrow" => "Tomorrow",
        "changed" => "What changed",
        "quiet" => "Quiet checks",
        "bots" => "Recap by bot",
        _ => "Issues",
    }
}

fn plural(n: i64, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// One plain line of a reply or prompt: the first line with words, without markdown marks, at most `max` characters.
fn line(text: &str, max: usize) -> String {
    let first = text
        .lines()
        .map(|l| l.trim().trim_start_matches(['#', '>', '-', '*', '+', ' ']).trim())
        .find(|l| !l.is_empty() && !l.starts_with("```"))
        .unwrap_or("");
    let t: String = first.chars().filter(|c| !matches!(c, '*' | '_' | '`' | '~')).collect();
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.chars().count() > max { format!("{}…", t.chars().take(max - 1).collect::<String>().trim_end()) } else { t }
}

fn valid_day(s: &str) -> Option<chrono::NaiveDate> {
    chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").ok().filter(|d| d.succ_opt().is_some())
}

impl Db {
    /// Your say on each category (unknown categories and values are dropped).
    pub(crate) fn briefing_prefs(&self) -> Result<BTreeMap<String, String>> {
        let raw = self.setting(PREFS_KEY)?.unwrap_or_default();
        let mut m: BTreeMap<String, String> = serde_json::from_str(&raw).unwrap_or_default();
        m.retain(|k, v| CATEGORIES.contains(&k.as_str()) && PREFS.contains(&v.as_str()));
        Ok(m)
    }

    /// Set (or with `pref` null, clear) your say on one category; `reset` clears them all.
    fn briefing_pref_set(&self, a: &serde_json::Value) -> Result<()> {
        if a.get("reset").and_then(|v| v.as_bool()) == Some(true) {
            self.c().execute("DELETE FROM settings WHERE key=?1", [PREFS_KEY])?;
        }
        let Some(set) = a.get("set").filter(|v| !v.is_null()) else { return Ok(()) };
        let cat = set["category"].as_str().unwrap_or_default();
        if !CATEGORIES.contains(&cat) {
            bail!("there's no briefing category called \"{cat}\"");
        }
        let pref = match &set["pref"] {
            serde_json::Value::Null => None,
            serde_json::Value::String(s) if PREFS.contains(&s.as_str()) => Some(s.clone()),
            _ => bail!("a briefing preference is useful, less, never, always or null"),
        };
        let mut m = self.briefing_prefs()?;
        match pref {
            Some(p) => m.insert(cat.into(), p),
            None => m.remove(cat),
        };
        self.set_setting(PREFS_KEY, &serde_json::to_string(&m)?)
    }

    /// The `briefing` command: `{kind, day, start, end, since, set?: {category, pref}, reset?}`. All optional; the
    /// app sends its own day and midnights so dates are the viewer's.
    pub(crate) fn briefing(&self, a: &serde_json::Value) -> Result<Briefing> {
        self.briefing_pref_set(a)?;
        let t = now();
        let kind = a["kind"].as_str().and_then(|k| KINDS.iter().position(|x| *x == k)).unwrap_or(0);
        let day = a["day"].as_str().and_then(valid_day).unwrap_or_else(|| Local::now().date_naive());
        // A midnight more than a day and a bit off isn't the viewer's: use the server's.
        let start = a["start"].as_i64().filter(|s| (t - 26 * 3600..=t + 3600).contains(s)).unwrap_or_else(|| routines::midnight() - DAY);
        let end = a["end"].as_i64().filter(|e| *e > start && *e <= start + 25 * 3600).unwrap_or(start + DAY);
        let tomorrow_end = a["tomorrow_end"].as_i64().filter(|e| (end + 23 * 3600..=end + 25 * 3600).contains(e)).unwrap_or(end + DAY);
        let since = match kind {
            // The morning looks back to your last visit, at least overnight and at most a day before midnight.
            0 => a["since"].as_i64().unwrap_or(start - DAY).clamp(start - DAY, start - 6 * 3600),
            1 => start,
            _ => a["week_start"].as_i64().filter(|v| (start - 6 * DAY - 7200..=start - 6 * DAY + 7200).contains(v)).unwrap_or(start - 6 * DAY),
        }
        .min(t);
        let w = Window { kind, now: t, day: day.to_string(), tomorrow: (day + chrono::Duration::days(1)).to_string(), end, tomorrow_end, since };
        self.briefing_at(&w)
    }

    fn briefing_at(&self, w: &Window) -> Result<Briefing> {
        let prefs = self.briefing_prefs()?;
        let names: HashMap<i64, String> = {
            let c = self.c();
            let mut st = c.prepare("SELECT id, name FROM bots")?;
            st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?
        };
        let name = |id: i64| names.get(&id).cloned().unwrap_or_else(|| format!("Bot {id}"));
        let this = ["this morning", "today", "this week"][w.kind];
        let mut sections = vec![];
        let mut hidden = vec![];
        let include = |i: usize| match prefs.get(CATEGORIES[i]).map(String::as_str) {
            Some("never") => false,
            Some("always") => true,
            _ => BASE[w.kind][i] > 0,
        };
        // The recap counts all completed tasks, even if the person hides the standalone list.
        let mut done_by_bot: HashMap<i64, i64> = HashMap::new();
        let mut completed = vec![];
        if CATEGORIES.iter().enumerate().any(|(i, c)| matches!(*c, "done" | "bots") && include(i)) {
            completed = self.briefing_done(w, &name)?;
            for bot in completed.iter().filter_map(|it| it.bot_id) {
                *done_by_bot.entry(bot).or_default() += 1;
            }
        }

        for (i, cat) in CATEGORIES.iter().enumerate() {
            let pref = prefs.get(*cat).cloned();
            if !include(i) {
                if pref.as_deref() == Some("never") {
                    hidden.push(Category { id: cat, title: category_title(cat), pref });
                }
                continue;
            }
            let base = BASE[w.kind][i];
            let always = pref.as_deref() == Some("always");
            let (title, tone, count, items, empty, all) = match *cat {
                "decisions" => {
                    let items = self.briefing_decisions(w, &name)?;
                    let n = items.len() as i64;
                    ("Decisions waiting".to_string(), "waiting", n, items, "No decisions waiting for you.".to_string(), Some(Go { to: "inbox", id: 0, chat_id: None }))
                }
                "due" => {
                    let items = self.briefing_due(w, &name)?;
                    let n = items.len() as i64;
                    let title = match items.iter().filter(|i| i.tone == "blocked").count() {
                        0 => "Due today",
                        late if late == items.len() => "Overdue",
                        _ => "Overdue and due today",
                    };
                    let tone = if items.iter().any(|i| i.tone == "blocked") { "blocked" } else { "waiting" };
                    (title.to_string(), tone, n, items, "Nothing is due today.".to_string(), Some(Go { to: "tasks", id: 0, chat_id: None }))
                }
                "done" => {
                    let items = std::mem::take(&mut completed);
                    let n = items.len() as i64;
                    let title = ["Done since yesterday", "Done today", "Done this week"][w.kind];
                    (title.to_string(), "done", n, items, format!("No tasks were finished {}.", ["since yesterday", "today", "this week"][w.kind]), Some(Go { to: "tasks", id: 0, chat_id: None }))
                }
                "tomorrow" => {
                    let items = self.briefing_tomorrow(w, &name)?;
                    let n = items.len() as i64;
                    ("Tomorrow".to_string(), "neutral", n, items, "Nothing is planned for tomorrow yet.".to_string(), None)
                }
                "changed" => {
                    let (n, items) = self.briefing_changed(w, &name)?;
                    let title = ["Since yesterday", "What changed today", "What changed this week"][w.kind];
                    (title.to_string(), "done", n, items, format!("Nothing new {}.", if w.kind == 0 { "overnight" } else { this }), Some(Go { to: "finished", id: 0, chat_id: None }))
                }
                "quiet" => {
                    let (n, items) = self.briefing_quiet(w, &name)?;
                    ("Quiet checks".to_string(), "neutral", n, items, "No checks ran.".to_string(), Some(Go { to: "following", id: 0, chat_id: None }))
                }
                "bots" => {
                    let items = self.briefing_bots(w, &name, &done_by_bot)?;
                    let n = items.len() as i64;
                    let tone = if items.iter().any(|i| i.tone == "blocked") { "blocked" } else { "done" };
                    ("Recap by bot".to_string(), tone, n, items, format!("No bot ran {this}."), None)
                }
                _ => {
                    let (n, items) = self.briefing_issues(w, &name)?;
                    ("Issues".to_string(), "blocked", n, items, format!("Nothing went wrong {this}."), Some(Go { to: "inbox", id: 0, chat_id: None }))
                }
            };
            if count == 0 && !always {
                continue;
            }
            let score = base
                + match pref.as_deref() {
                    Some("always") => 1000,
                    Some("useful") => 25,
                    Some("less") => -40,
                    _ => 0,
                };
            let show = match pref.as_deref() {
                Some("less") => 1,
                Some("useful") => SHOW_MORE,
                _ => SHOW,
            };
            let mut items = items;
            let more = (count - show as i64).max(0);
            items.truncate(show);
            sections.push(Section { category: cat, title, tone, pref, count, items, more, empty, all, score });
        }
        sections.sort_by_key(|s| std::cmp::Reverse(s.score));

        let count = |c: &str| sections.iter().find(|s| s.category == c).map_or(0, |s| s.count);
        let calm = count("decisions") == 0 && count("issues") == 0 && count("changed") == 0;
        let phrases: Vec<String> = sections
            .iter()
            .filter(|s| s.count > 0)
            .map(|s| {
                let n = s.count;
                match s.category {
                    "decisions" => plural(n, "decision waits for you", "decisions wait for you"),
                    "due" => plural(n, "task due", "tasks due"),
                    "done" => plural(n, "task done", "tasks done"),
                    "tomorrow" => plural(n, "thing planned for tomorrow", "things planned for tomorrow"),
                    "changed" => plural(n, "new result", "new results"),
                    "quiet" => plural(n, "quiet check", "quiet checks"),
                    "bots" => plural(n, "bot at work", "bots at work"),
                    _ => plural(n, "issue", "issues"),
                }
            })
            .take(3)
            .collect();
        let headline = match phrases.as_slice() {
            [] if !hidden.is_empty() => "No updates in the categories you’ve chosen.".to_string(),
            [] => format!("All quiet {this}."),
            [a] => format!("{}.", capitalize(a)),
            [a, b] => format!("{} and {b}.", capitalize(a)),
            [a, b, c, ..] => format!("{}, {b} and {c}.", capitalize(a)),
        };
        let categories = CATEGORIES.iter().map(|c| Category { id: c, title: category_title(c), pref: prefs.get(*c).cloned() }).collect();
        Ok(Briefing {
            kind: KINDS[w.kind],
            title: ["Morning briefing", "Evening briefing", "Weekly briefing"][w.kind],
            headline,
            calm,
            since: w.since,
            until: w.now,
            day: w.day.clone(),
            sections,
            hidden,
            categories,
        })
    }

    /// Approvals still waiting and goals that need you, soonest to expire first.
    fn briefing_decisions(&self, w: &Window, name: &dyn Fn(i64) -> String) -> Result<Vec<Item>> {
        let c = self.c();
        let mut out = vec![];
        let mut st = c.prepare(&format!(
            "SELECT id, bot_id, chat_id, summary, expires_at FROM approvals
             WHERE {OWN_CHATS} AND status='pending' AND kind != 'signing' AND expires_at > ?2 ORDER BY expires_at, id"
        ))?;
        let rows = st.query_map(params![crate::INCOGNITO_CHAT, w.now], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?, r.get::<_, String>(3)?, r.get::<_, i64>(4)?)))?;
        for row in rows {
            let (id, bot, chat, summary, expires) = row?;
            let left = expires - w.now;
            let soon = if left < 3600 { format!(" · answer within {} min", (left / 60).max(1)) } else { String::new() };
            out.push(Item {
                key: format!("approval-{id}"),
                title: line(&summary, 140),
                detail: format!("{} asks{soon}", name(bot)),
                tone: if left < 3600 { "blocked" } else { "waiting" },
                bot_id: Some(bot),
                at: None,
                go: Go { to: "approval", id, chat_id: Some(chat) },
            });
        }
        let mut st = c.prepare(&format!(
            "SELECT id, bot_id, chat_id, text, status, why FROM goals WHERE {OWN_CHATS} AND status IN ('blocked','review') ORDER BY status, updated_at DESC"
        ))?;
        let rows = st.query_map([crate::INCOGNITO_CHAT], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?, r.get::<_, String>(3)?, r.get::<_, String>(4)?, r.get::<_, String>(5)?)))?;
        for row in rows {
            let (id, bot, chat, text, status, why) = row?;
            let what = if status == "blocked" { "needs you" } else { "is ready for your review" };
            out.push(Item {
                key: format!("goal-{id}"),
                title: format!("“{}” {what}", line(&text, 100)),
                detail: if why.is_empty() { name(bot) } else { format!("{} · {}", name(bot), line(&why, 100)) },
                tone: "waiting",
                bot_id: Some(bot),
                at: None,
                go: Go { to: "goal", id, chat_id: Some(chat) },
            });
        }
        Ok(out)
    }

    /// Open tasks due by the viewer's today, overdue first.
    fn briefing_due(&self, w: &Window, name: &dyn Fn(i64) -> String) -> Result<Vec<Item>> {
        let c = self.c();
        let mut st = c.prepare(
            "SELECT id, title, due, bot_id, priority FROM tasks WHERE status != 'done' AND due != '' AND due <= ?1
             ORDER BY due, priority = 'high' DESC, title COLLATE NOCASE, id",
        )?;
        let rows = st.query_map([&w.day], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, Option<i64>>(3)?, r.get::<_, String>(4)?)))?;
        let mut out = vec![];
        for row in rows {
            let (id, title, due, bot, priority) = row?;
            let late = due < w.day;
            let mut detail = if late { format!("Overdue since {due}") } else { "Due today".into() };
            if priority == "high" {
                detail.push_str(" · high priority");
            }
            if let Some(b) = bot {
                detail.push_str(&format!(" · {}", name(b)));
            }
            out.push(Item { key: format!("task-{id}"), title, detail, tone: if late { "blocked" } else { "waiting" }, bot_id: bot, at: None, go: Go { to: "task", id, chat_id: None } });
        }
        Ok(out)
    }

    /// Tasks ticked off in the window (a repeating task counts once), latest first.
    fn briefing_done(&self, w: &Window, name: &dyn Fn(i64) -> String) -> Result<Vec<Item>> {
        let c = self.c();
        let mut st = c.prepare(
            "SELECT t.id, t.title, t.bot_id, max(CAST(j.value AS INTEGER)) AS at, count(*) FROM tasks t, json_each(t.completed) j
             WHERE CAST(j.value AS INTEGER) >= ?1 AND CAST(j.value AS INTEGER) <= ?2 GROUP BY t.id ORDER BY at DESC, t.id DESC",
        )?;
        let rows = st.query_map([w.since, w.now], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, Option<i64>>(2)?, r.get::<_, i64>(3)?, r.get::<_, i64>(4)?)))?;
        let mut out = vec![];
        for row in rows {
            let (id, title, bot, at, times) = row?;
            let mut detail = if times > 1 { format!("Done {times} times") } else { "Done".into() };
            if let Some(b) = bot {
                detail.push_str(&format!(" · {}", name(b)));
            }
            out.push(Item { key: format!("done-{id}"), title, detail, tone: "done", bot_id: bot, at: Some(at), go: Go { to: "task", id, chat_id: None } });
        }
        Ok(out)
    }

    /// Tasks due on the viewer's tomorrow, then routines that run tomorrow.
    fn briefing_tomorrow(&self, w: &Window, name: &dyn Fn(i64) -> String) -> Result<Vec<Item>> {
        let mut out = vec![];
        {
            let c = self.c();
            let mut st = c.prepare("SELECT id, title, bot_id FROM tasks WHERE status != 'done' AND due = ?1 ORDER BY priority = 'high' DESC, title COLLATE NOCASE, id")?;
            let rows = st.query_map([&w.tomorrow], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, Option<i64>>(2)?)))?;
            for row in rows {
                let (id, title, bot) = row?;
                let detail = bot.map_or("Task due".into(), |b| format!("Task due · {}", name(b)));
                out.push(Item { key: format!("task-{id}"), title, detail, tone: "neutral", bot_id: bot, at: None, go: Go { to: "task", id, chat_id: None } });
            }
        }
        for r in self.upcoming_routines(w.now, w.end, w.tomorrow_end)? {
            let kind = if r.quiet { "Quiet check" } else if r.once { "Reminder" } else { "Routine" };
            out.push(Item {
                key: format!("routine-{}", r.id),
                title: line(&r.prompt, 120),
                detail: format!("{kind} · {}", name(r.bot_id)),
                tone: "neutral",
                bot_id: Some(r.bot_id),
                at: Some(r.next_fire),
                go: Go { to: "routine", id: r.id, chat_id: Some(r.chat_id) },
            });
        }
        Ok(out)
    }

    /// Visible outcomes in the window, as on Today: replies, routines, reports and handed-over work.
    fn run_filter() -> String {
        format!("{OWN_CHATS} AND person IS NULL AND ended_at > ?2 AND ended_at <= ?3")
    }

    fn briefing_changed(&self, w: &Window, name: &dyn Fn(i64) -> String) -> Result<(i64, Vec<Item>)> {
        let filter = format!("{} AND status='ok' AND trigger IN ('message','routine','reported','delegated')", Self::run_filter());
        let args = params![crate::INCOGNITO_CHAT, w.since, w.now];
        let n: i64 = self.c().query_row(&format!("SELECT count(*) FROM runs WHERE {filter}"), args, |r| r.get(0))?;
        let runs = self.query_runs(&format!("{filter} ORDER BY ended_at DESC, id DESC LIMIT {SHOW_MORE}"), args)?;
        let items = runs
            .into_iter()
            .map(|r| {
                let what = match r.trigger.as_str() {
                    "message" => "Reply",
                    "routine" => "Routine",
                    "reported" => "Report",
                    _ => "Handed-over task",
                };
                let title = line(r.reply.as_deref().unwrap_or(""), 140);
                Item {
                    key: format!("run-{}", r.id),
                    title: if title.is_empty() { format!("{what} finished") } else { title },
                    detail: format!("{what} · {}", name(r.bot_id)),
                    tone: "done",
                    bot_id: Some(r.bot_id),
                    at: r.ended_at,
                    go: Go { to: "run", id: r.id, chat_id: Some(r.chat_id) },
                }
            })
            .collect();
        Ok((n, items))
    }

    /// Checks that ran and found nothing new, one row per bot.
    fn briefing_quiet(&self, w: &Window, name: &dyn Fn(i64) -> String) -> Result<(i64, Vec<Item>)> {
        let c = self.c();
        let mut st = c.prepare(&format!(
            "SELECT bot_id, count(*), max(ended_at) FROM runs WHERE {} AND status='unchanged' GROUP BY bot_id ORDER BY count(*) DESC, bot_id",
            Self::run_filter()
        ))?;
        let rows: Vec<(i64, i64, i64)> = st.query_map(params![crate::INCOGNITO_CHAT, w.since, w.now], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<Result<_, _>>()?;
        let n = rows.iter().map(|r| r.1).sum();
        let items = rows
            .into_iter()
            .map(|(bot, k, at)| Item {
                key: format!("quiet-{bot}"),
                title: format!("{} found nothing new", name(bot)),
                detail: plural(k, "quiet check", "quiet checks"),
                tone: "neutral",
                bot_id: Some(bot),
                at: Some(at),
                go: Go { to: "following", id: 0, chat_id: None },
            })
            .collect();
        Ok((n, items))
    }

    /// Runs that didn't work or were missed, one row per bot and routine (or chat), the latest first.
    fn briefing_issues(&self, w: &Window, name: &dyn Fn(i64) -> String) -> Result<(i64, Vec<Item>)> {
        let c = self.c();
        let mut st = c.prepare(&format!(
            "SELECT bot_id, chat_id, max(id), count(*), sum(status='missed') FROM runs WHERE {} AND status IN ('error','missed')
             GROUP BY bot_id, chat_id, coalesce(routine_id, 0) ORDER BY max(ended_at) DESC, max(id) DESC",
            Self::run_filter()
        ))?;
        let rows: Vec<(i64, i64, i64, i64, i64)> =
            st.query_map(params![crate::INCOGNITO_CHAT, w.since, w.now], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))?.collect::<Result<_, _>>()?;
        let mut items = vec![];
        let mut n = 0;
        for (bot, chat, id, k, missed) in rows {
            n += k;
            let (error, ended): (Option<String>, Option<i64>) = c.query_row("SELECT error, ended_at FROM runs WHERE id=?1", [id], |r| Ok((r.get(0)?, r.get(1)?)))?;
            let error = line(error.as_deref().unwrap_or(""), 120);
            let title = if missed == k { "A run was missed".to_string() } else if error.is_empty() { "A run didn’t work".to_string() } else { error };
            items.push(Item {
                key: format!("issue-{id}"),
                title,
                detail: format!("{}{}", name(bot), if k > 1 { format!(" · {k} times") } else { String::new() }),
                tone: if missed == k { "waiting" } else { "blocked" },
                bot_id: Some(bot),
                at: ended,
                go: Go { to: "run", id, chat_id: Some(chat) },
            });
        }
        Ok((n, items))
    }

    /// What each bot did in the window: results, quiet checks, issues and tasks done for it. Busiest first.
    fn briefing_bots(&self, w: &Window, name: &dyn Fn(i64) -> String, done: &HashMap<i64, i64>) -> Result<Vec<Item>> {
        let c = self.c();
        let mut st = c.prepare(&format!(
            "SELECT bot_id, count(*) FILTER (WHERE status='ok' AND trigger IN ('message','routine','reported','delegated')),
                    count(*) FILTER (WHERE status='unchanged'), count(*) FILTER (WHERE status IN ('error','missed'))
             FROM runs WHERE {} GROUP BY bot_id",
            Self::run_filter()
        ))?;
        let mut rows: HashMap<i64, (i64, i64, i64)> =
            st.query_map(params![crate::INCOGNITO_CHAT, w.since, w.now], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?, r.get(3)?))))?.collect::<Result<_, _>>()?;
        for b in done.keys() {
            rows.entry(*b).or_default();
        }
        let mut rows: Vec<_> = rows.into_iter().filter(|(b, (ok, q, bad))| ok + q + bad + done.get(b).copied().unwrap_or(0) > 0).collect();
        rows.sort_by_key(|(b, (ok, q, bad))| (std::cmp::Reverse(ok + bad + done.get(b).copied().unwrap_or(0)), std::cmp::Reverse(*q), *b));
        Ok(rows
            .into_iter()
            .map(|(bot, (ok, quiet, bad))| {
                let tasks = done.get(&bot).copied().unwrap_or(0);
                let mut parts = vec![];
                if ok > 0 {
                    parts.push(plural(ok, "result", "results"));
                }
                if tasks > 0 {
                    parts.push(plural(tasks, "task done", "tasks done"));
                }
                if quiet > 0 {
                    parts.push(plural(quiet, "quiet check", "quiet checks"));
                }
                if bad > 0 {
                    parts.push(plural(bad, "issue", "issues"));
                }
                Item {
                    key: format!("bot-{bot}"),
                    title: name(bot),
                    detail: parts.join(" · "),
                    tone: if bad > 0 { "blocked" } else if ok + tasks > 0 { "done" } else { "neutral" },
                    bot_id: Some(bot),
                    at: None,
                    go: Go { to: "bot", id: bot, chat_id: None },
                }
            })
            .collect())
    }
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or_else(String::new, |f| f.to_uppercase().chain(c).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn db(name: &str) -> Result<Db> {
        let path = std::env::temp_dir().join(format!("mimir-briefing-{name}-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let db = Db::open(&path)?;
        db.c().execute_batch("INSERT OR REPLACE INTO bots(id, name, created_at) VALUES (1, 'Ada', 0), (2, 'Bo', 0)")?;
        db.pair(12, "My chat")?;
        db.pair(13, "Guest")?;
        db.chat_set_guest(13, true)?;
        Ok(db)
    }

    fn finished(db: &Db, bot: i64, chat: i64, trigger: &str, status: &str, end: i64) -> Result<i64> {
        let id = db.run_start(bot, chat, trigger, None, "test")?;
        db.c().execute("UPDATE runs SET status=?2, ended_at=?3, reply='## Weather\nSunny all day' WHERE id=?1", params![id, status, end])?;
        Ok(id)
    }

    fn task(db: &Db, title: &str, due: &str) -> Result<i64> {
        Ok(db.task_save(&json!({"title": title, "due": due}))?.id)
    }

    fn section<'a>(b: &'a Briefing, cat: &str) -> Option<&'a Section> {
        b.sections.iter().find(|s| s.category == cat)
    }

    fn window(kind: usize, now: i64, day: &str) -> Window {
        let start = now - 10 * 3600;
        let d = valid_day(day).unwrap();
        Window { kind, now, day: day.into(), tomorrow: (d + chrono::Duration::days(1)).to_string(), end: start + DAY, tomorrow_end: start + 2 * DAY, since: [start - DAY, start, start - 6 * DAY][kind] }
    }

    #[test]
    fn morning_puts_decisions_and_due_tasks_first_and_leaves_out_guests_and_incognito() -> Result<()> {
        let db = db("morning")?;
        let t = now();
        db.approval_create(1, 12, "send_email", "Send the invoice to Sam", 600, "rule", None)?;
        db.approval_create(1, 13, "send_email", "Guest asks", 600, "rule", None)?;
        db.approval_create(1, crate::INCOGNITO_CHAT, "send_email", "Incognito asks", 600, "rule", None)?;
        let late = task(&db, "Pay rent", "2030-01-01")?;
        let today = task(&db, "Call the plumber", "2030-01-05")?;
        task(&db, "Later", "2030-01-09")?;
        finished(&db, 1, 12, "routine", "ok", t - 60)?;
        finished(&db, 1, 13, "message", "ok", t - 60)?;
        finished(&db, 1, crate::INCOGNITO_CHAT, "message", "ok", t - 60)?;
        let other = finished(&db, 2, 12, "message", "ok", t - 30)?;
        db.c().execute("UPDATE runs SET person=7 WHERE id=?1", [other])?;
        finished(&db, 2, 0, "routine", "unchanged", t - 20)?;

        let b = db.briefing_at(&window(0, t, "2030-01-05"))?;
        assert_eq!(b.kind, "morning");
        assert_eq!(b.sections[0].category, "decisions");
        let decisions = section(&b, "decisions").unwrap();
        assert_eq!(decisions.count, 1, "guest and incognito approvals stay out");
        assert_eq!(decisions.items[0].detail, "Ada asks · answer within 10 min");
        let due = section(&b, "due").unwrap();
        assert_eq!(due.items.iter().map(|i| i.go.id).collect::<Vec<_>>(), [late, today]);
        assert_eq!(due.items[0].tone, "blocked");
        let changed = section(&b, "changed").unwrap();
        assert_eq!(changed.count, 1, "guest, incognito and other people's runs stay out");
        assert_eq!(changed.items[0].title, "Weather");
        assert_eq!(section(&b, "quiet").unwrap().count, 1);
        assert!(section(&b, "done").is_none() && section(&b, "bots").is_none(), "not part of a morning by default");
        assert!(!b.calm);
        assert!(b.headline.starts_with("1 decision waits for you, 2 tasks due"), "{}", b.headline);
        Ok(())
    }

    #[test]
    fn evening_counts_what_got_done_and_whats_tomorrow_on_the_viewers_calendar() -> Result<()> {
        let db = db("evening")?;
        let done = task(&db, "Write report", "2030-01-05")?;
        db.task_save(&json!({"id": done, "status": "done"}))?;
        let t = now();
        let open = task(&db, "Reply to Kim", "2030-01-05")?;
        let next = task(&db, "Dentist", "2030-01-06")?;
        let r = db.routine_once(2, 12, t - 10 * 3600 + DAY + 3600, "Check the trains", false)?;
        db.routine_once(2, 13, t - 10 * 3600 + DAY + 3600, "Guest routine", false)?;

        let b = db.briefing_at(&window(1, t, "2030-01-05"))?;
        assert_eq!(section(&b, "done").unwrap().items[0].go, Go { to: "task", id: done, chat_id: None });
        assert_eq!(section(&b, "due").unwrap().items.iter().map(|i| i.go.id).collect::<Vec<_>>(), [open]);
        let tomorrow = section(&b, "tomorrow").unwrap();
        assert_eq!(tomorrow.items.iter().map(|i| i.key.clone()).collect::<Vec<_>>(), [format!("task-{next}"), format!("routine-{}", r.id)]);
        assert_eq!(tomorrow.items[1].detail, "Reminder · Bo");
        assert!(b.calm, "nothing changed or failed");
        let daily = db.routine_create(2, 12, "0 * * * *", "Hourly report", false)?;
        let b = db.briefing_at(&window(1, t, "2030-01-05"))?;
        assert!(section(&b, "tomorrow").unwrap().items.iter().any(|i| i.go.to == "routine" && i.go.id == daily.id));
        db.set_setting("pause:2", "0")?;
        assert_eq!(section(&db.briefing_at(&window(1, t, "2030-01-05"))?, "tomorrow").unwrap().items.len(), 1);
        db.setting_take("pause:2")?;
        // Another viewer's day: the same task is overdue for them, not due.
        let b = db.briefing_at(&window(1, t, "2030-01-07"))?;
        assert!(section(&b, "tomorrow").is_none_or(|s| s.items.iter().all(|i| !i.key.starts_with("task-"))));
        assert!(section(&b, "due").unwrap().items.iter().all(|i| i.tone == "blocked"));
        Ok(())
    }

    #[test]
    fn weekly_recaps_each_bot_and_groups_repeated_issues() -> Result<()> {
        let db = db("weekly")?;
        let t = now();
        for _ in 0..3 {
            finished(&db, 1, 12, "routine", "ok", t - 2 * DAY)?;
        }
        finished(&db, 2, 0, "routine", "unchanged", t - DAY)?;
        let first = finished(&db, 2, 12, "routine", "error", t - 3 * DAY)?;
        let last = finished(&db, 2, 12, "routine", "error", t - DAY)?;
        db.c().execute("UPDATE runs SET error='Login expired\nmore' WHERE id IN (?1, ?2)", [first, last])?;
        finished(&db, 1, 12, "routine", "error", t - 9 * DAY)?;
        let id = db.task_save(&json!({"title": "Book flights", "bot_id": 1}))?.id;
        db.task_save(&json!({"id": id, "status": "done"}))?;

        // Take the snapshot after task_save records the completion, even across a clock tick.
        let w = window(2, now(), "2030-01-05");
        let b = db.briefing_at(&w)?;
        assert_eq!(b.sections[0].category, "bots");
        let bots = section(&b, "bots").unwrap();
        assert_eq!(bots.items.iter().map(|i| i.title.as_str()).collect::<Vec<_>>(), ["Ada", "Bo"]);
        assert_eq!(bots.items[0].detail, "3 results · 1 task done");
        assert_eq!(bots.items[1].detail, "1 quiet check · 2 issues");
        assert_eq!(bots.items[1].tone, "blocked");
        let issues = section(&b, "issues").unwrap();
        assert_eq!((issues.count, issues.items.len()), (2, 1), "older than a week stays out; repeats are one row");
        assert_eq!(issues.items[0].title, "Login expired");
        assert_eq!(issues.items[0].go, Go { to: "run", id: last, chat_id: Some(12) });
        assert_eq!(issues.items[0].detail, "Bo · 2 times");
        db.briefing_pref_set(&json!({"set":{"category":"done","pref":"never"}}))?;
        let hidden = db.briefing_at(&w)?;
        assert!(section(&hidden, "done").is_none());
        assert_eq!(section(&hidden, "bots").unwrap().items[0].detail, "3 results · 1 task done");
        Ok(())
    }

    #[test]
    fn preferences_reorder_trim_hide_and_can_be_taken_back() -> Result<()> {
        let db = db("prefs")?;
        let t = now();
        for i in 0..6 {
            task(&db, &format!("Task {i}"), "2030-01-05")?;
        }
        finished(&db, 1, 12, "routine", "ok", t - 60)?;
        let at = |a: serde_json::Value| -> Result<Briefing> {
            db.briefing_pref_set(&a)?;
            db.briefing_at(&window(0, t, "2030-01-05"))
        };
        let b = at(json!({}))?;
        assert_eq!(section(&b, "due").unwrap().items.len(), SHOW);
        assert_eq!(section(&b, "due").unwrap().more, 6 - SHOW as i64);

        let b = at(json!({"set": {"category": "due", "pref": "less"}}))?;
        let due = section(&b, "due").unwrap();
        assert_eq!((due.items.len(), due.more, due.pref.as_deref()), (1, 5, Some("less")));
        assert_eq!(b.sections[0].category, "changed", "less like this moves it down");

        let b = at(json!({"set": {"category": "due", "pref": "useful"}}))?;
        assert_eq!(section(&b, "due").unwrap().items.len(), SHOW_MORE);

        let b = at(json!({"set": {"category": "changed", "pref": "never"}}))?;
        assert!(section(&b, "changed").is_none());
        assert_eq!(b.hidden.iter().map(|c| c.id).collect::<Vec<_>>(), ["changed"]);

        // Always: shown even when empty, and on top, even for a category a morning leaves out.
        let b = at(json!({"set": {"category": "bots", "pref": "always"}}))?;
        assert_eq!(b.sections[0].category, "bots");
        let b = at(json!({"set": {"category": "decisions", "pref": "always"}}))?;
        let d = section(&b, "decisions").unwrap();
        assert_eq!((d.count, d.empty.as_str()), (0, "No decisions waiting for you."));

        let b = at(json!({"set": {"category": "changed", "pref": null}}))?;
        assert!(section(&b, "changed").is_some() && b.hidden.is_empty());
        assert_eq!(db.briefing_prefs()?.len(), 3);
        assert!(db.briefing_pref_set(&json!({"set": {"category": "nope", "pref": "less"}})).is_err());
        assert!(db.briefing_pref_set(&json!({"set": {"category": "due", "pref": "loud"}})).is_err());
        at(json!({"reset": true}))?;
        assert!(db.briefing_prefs()?.is_empty());
        // Junk in the setting is ignored, not an error.
        db.set_setting(PREFS_KEY, "{\"due\":\"never\",\"x\":\"always\",\"quiet\":\"loud\"}")?;
        assert_eq!(db.briefing_prefs()?.into_iter().collect::<Vec<_>>(), [("due".to_string(), "never".to_string())]);
        db.set_setting(PREFS_KEY, "not json")?;
        assert!(db.briefing_prefs()?.is_empty());
        Ok(())
    }

    #[test]
    fn the_command_reads_the_viewers_dates_and_sets_preferences() -> Result<()> {
        let db = db("command")?;
        let t = now();
        task(&db, "Due on the viewer's day", "2030-01-05")?;
        let start = t - 3600;
        let b = db.briefing(&json!({"kind": "evening", "day": "2030-01-05", "start": start, "end": start + DAY, "set": {"category": "due", "pref": "always"}}))?;
        assert_eq!((b.kind, b.day.as_str(), b.since), ("evening", "2030-01-05", start));
        assert_eq!(section(&b, "due").unwrap().pref.as_deref(), Some("always"));
        assert!(serde_json::to_value(&b)?["sections"][0]["items"][0]["go"]["to"] == "task");
        // Unknown kinds and nonsense dates fall back to a morning on the server's calendar.
        let b = db.briefing(&json!({"kind": "lunch", "day": "soon", "start": 5}))?;
        assert_eq!(b.kind, "morning");
        assert_eq!(b.day, Local::now().date_naive().to_string());
        assert!(b.since >= t - 3 * DAY && b.since <= t);
        let b = db.briefing(&json!({"kind": "weekly", "start": start}))?;
        assert_eq!(b.since, start - 6 * DAY);
        assert!(db.setting(PREFS_KEY)?.is_some());
        Ok(())
    }

    #[test]
    fn a_line_is_plain_and_short() {
        assert_eq!(line("\n## Weather\nSunny", 50), "Weather");
        assert_eq!(line("**Bold** _move_ `x`", 50), "Bold move x");
        assert_eq!(line("abcdefghij", 5), "abcd…");
        assert_eq!(line("```\ncode\n```", 50), "code");
    }
}
