//! Alert controls on a routine's results: why one came now, and "only tell me when …" checked against what it said
//! before, so a rule's effect can be seen before it's saved.

use crate::db::{Db, Routine};
use anyhow::{Context, Result};
use rusqlite::OptionalExtension;
use serde::Serialize;
use serde_json::{Value, json};

/// A numeric comparison that we can estimate from past results without running the bot.
#[derive(Debug, PartialEq)]
enum Comparison { Below, Above, AtMost, AtLeast }

fn threshold(rule: &str) -> Option<(Comparison, f64, &'static str)> {
    use Comparison::*;
    let r = rule.to_lowercase();
    let ops = [
        ("<=", AtMost), (">=", AtLeast), ("<", Below), (">", Above),
        ("below", Below), ("under", Below), ("less than", Below), ("cheaper than", Below), ("lower than", Below),
        ("at most", AtMost), ("drops to", AtMost), ("max", AtMost),
        ("above", Above), ("over", Above), ("more than", Above), ("higher than", Above), ("exceeds", Above), ("at least", AtLeast),
    ];
    // Match whole words: "delivery" or "cover" shouldn't make a price an "over" rule.
    let (at, word, op) = ops.into_iter().filter_map(|(word, op)| {
        let (at, _) = r.match_indices(word).find(|(i, _)| {
            word.starts_with(['<', '>']) || (!r[..*i].ends_with(char::is_alphabetic) && !r[*i + word.len()..].starts_with(char::is_alphabetic))
        })?;
        Some((at, word, op))
    }).min_by_key(|(at, _, _)| *at)?;
    let (n, unit) = numbers(&r[at + word.len()..]).into_iter().next()?;
    Some((op, n, unit))
}

/// The numbers in a text, each with the unit beside it ("$", "€", "£", "%", or "").
fn numbers(text: &str) -> Vec<(f64, &'static str)> {
    let chars: Vec<char> = text.chars().collect();
    let (mut out, mut i) = (vec![], 0);
    let unit_of = |c: char| match c {
        '$' => "$",
        '€' => "€",
        '£' => "£",
        '%' => "%",
        _ => "",
    };
    while i < chars.len() {
        if !chars[i].is_ascii_digit() {
            i += 1;
            continue;
        }
        let start = i;
        while i < chars.len() && (chars[i].is_ascii_digit() || ((chars[i] == ',' || chars[i] == '.') && chars.get(i + 1).is_some_and(char::is_ascii_digit))) {
            i += 1;
        }
        let raw: String = chars[start..i].iter().collect();
        // "1,200" and "1.200" are thousands; "12,50" and "12.50" are decimals.
        let n = match raw.rfind([',', '.']) {
            Some(p) if raw.len() - p - 1 == 3 && raw.matches([',', '.']).count() == 1 => raw.replace([',', '.'], ""),
            Some(p) => format!("{}.{}", raw[..p].replace([',', '.'], ""), &raw[p + 1..]),
            None => raw,
        };
        let before = chars[..start].iter().rev().find(|c| **c != ' ').copied().map_or("", unit_of);
        let after = chars.get(i).copied().map_or("", unit_of);
        if let Ok(v) = n.parse() {
            out.push((v, if before.is_empty() { after } else { before }));
        }
    }
    out
}

/// Would a result have come through under `rule`? None when Mimir can't tell (the bot judges it on each run).
pub fn would_send(rule: &str, said: &str) -> Option<bool> {
    let (op, limit, unit) = threshold(rule)?;
    Some(numbers(said).into_iter().filter(|(_, u)| unit.is_empty() || *u == unit).any(|(v, _)| match op {
        Comparison::Below => v < limit,
        Comparison::Above => v > limit,
        Comparison::AtMost => v <= limit,
        Comparison::AtLeast => v >= limit,
    }))
}

#[derive(Serialize)]
pub struct Past {
    pub at: i64,
    pub said: String,
    /// Under the rule being tried: would it have come through (None: can't tell; it said nothing anyway counts as false).
    pub send: Option<bool>,
}

/// A routine's last results, newest first: what each said ("" for a silent run).
pub fn history(db: &Db, routine: i64, n: usize) -> Result<Vec<(i64, String)>> {
    let c = db.c();
    let mut st = c.prepare("SELECT started_at, coalesce(reply, '') FROM runs WHERE routine_id=?1 AND status='ok' ORDER BY id DESC LIMIT ?2")?;
    let v = st.query_map(rusqlite::params![routine, n as i64], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
    Ok(v)
}

/// "Only tell me when …" tried against the last 20 results.
pub fn preview(db: &Db, routine: i64, rule: &str) -> Result<Value> {
    let past: Vec<Past> = history(db, routine, 20)?
        .into_iter()
        .map(|(at, said)| {
            let silent = said.trim().is_empty() || crate::is_nothing(&said);
            // A silent run has nothing to show ("" rather than the NOTHING it replied).
            Past { at, send: if silent { Some(false) } else { would_send(rule, &said) }, said: if silent { String::new() } else { crate::tools::truncate(said.trim(), 160) } }
        })
        .collect();
    let understood = threshold(rule).is_some();
    Ok(json!({
        "understood": understood,
        "checked": past.len(),
        "said_something": past.iter().filter(|p| !p.said.is_empty()).count(),
        "would_send": past.iter().filter(|p| p.send == Some(true)).count(),
        "past": past.into_iter().take(6).collect::<Vec<_>>(),
    }))
}

/// Why this run's message came now: what started it, where its results go, and the rules it ran under.
pub fn why_now(db: &Db, chat: i64, run_id: i64) -> Result<Value> {
    let (routine_id, started_at, delivered, reply): (Option<i64>, i64, Option<String>, String) = db
        .c()
        .query_row("SELECT routine_id, started_at, delivered, coalesce(reply, '') FROM runs WHERE id=?1 AND chat_id=?2", rusqlite::params![run_id, chat], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })
        .optional()?
        .context("no such run in this chat")?;
    let routine: Option<Routine> = match routine_id {
        Some(id) => db.routine(id)?.filter(|r| r.chat_id == chat),
        None => None,
    };
    let mut why = vec![];
    match &routine {
        None if routine_id.is_some() => why.push("It came from a routine that's since been removed.".to_string()),
        None => why.push("It's a reply in this chat, not a routine's result.".to_string()),
        Some(r) => {
            if r.once {
                why.push(if r.followup { "It's a follow-up the bot booked to check back.".into() } else { "It's a one-off reminder you or the bot set.".into() });
            }
            if reply.trim_start().starts_with("🔔") {
                why.push(format!("It came through right away because it matched your rule: “{}”.", r.urgent));
            } else if r.delivery == "now" || r.delivery.is_empty() {
                why.push("Its results are set to come right away.".into());
            }
            if r.quiet {
                why.push("It's a quiet check: it only writes when something needs you, and this run found something.".into());
            }
            if !r.only_when.is_empty() {
                why.push(format!("You asked to hear from it only when: “{}”. The bot judged that it held.", r.only_when));
            }
            if !r.watch.is_empty() {
                why.push(format!("It watches {}: something changed there.", if r.watch == "mail" { "your mail" } else { r.watch.as_str() }));
            }
        }
    }
    let past = match &routine {
        Some(r) => history(db, r.id, 20)?,
        None => vec![],
    };
    let spoke = past.iter().filter(|(_, s)| !s.trim().is_empty() && !crate::is_nothing(s)).count();
    Ok(json!({"routine": routine, "started_at": started_at, "delivered": delivered, "why": why, "runs": past.len(), "spoke": spoke}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rule_with_a_number_is_checked_against_what_was_said() {
        assert_eq!(threshold("only when it's below $80"), Some((Comparison::Below, 80.0, "$")));
        assert_eq!(threshold("if it drops under €1.200"), Some((Comparison::Below, 1200.0, "€")));
        assert_eq!(threshold("more than 25% off"), Some((Comparison::Above, 25.0, "%")));
        assert_eq!(would_send("cover below $80", "$80"), Some(false));
        assert_eq!(would_send("cover below $80", "$79"), Some(true));
        assert_eq!(would_send("at most $80", "$80"), Some(true));
        assert_eq!(would_send("price <= $80", "$80"), Some(true));
        assert_eq!(would_send("at least 25%", "25%"), Some(true));
        assert_eq!(would_send("discount >=25%", "25%"), Some(true));
        assert_eq!(threshold("when Sam replies"), None);
        assert_eq!(would_send("below $80", "AMS→LIS is $74 today (was $89), 12:30 departure"), Some(true));
        assert_eq!(would_send("below $80", "Cheapest is $89; 3 seats at 14:05"), Some(false), "times and counts aren't prices");
        assert_eq!(would_send("under 12,50", "now 12.10"), Some(true));
        assert_eq!(would_send("when Sam replies", "Sam replied"), None);
        assert_eq!(numbers("€1,234.50 and 7%"), [(1234.5, "€"), (7.0, "%")]);
    }

    #[test]
    fn why_a_routines_message_came_now() {
        let p = std::env::temp_dir().join(format!("mimir-why-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&p);
        let db = Db::open(&p).unwrap();
        let r = db.routine_create(1, 4, "0 9 * * *", "Check flight prices to Lisbon", true).unwrap();
        db.routine_set_only_when(4, r.id, "it's below $80").unwrap();
        let mut last = 0;
        for said in ["Cheapest is $89.", "NOTHING", "Down to $74!"] {
            last = db.run_start(1, 4, "routine", Some(r.id), "test").unwrap();
            db.run_reply(last, said).unwrap();
            db.run_finish(last, Ok(&Default::default())).unwrap();
        }
        let w = why_now(&db, 4, last).unwrap();
        let why: Vec<&str> = w["why"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
        assert!(why.iter().any(|w| w.contains("quiet check")) && why.iter().any(|w| w.contains("only when: “it's below $80”")), "{why:?}");
        assert_eq!((w["runs"].as_u64(), w["spoke"].as_u64()), (Some(3), Some(2)));
        let p2 = preview(&db, r.id, "under $70").unwrap();
        assert_eq!((p2["understood"].as_bool(), p2["checked"].as_u64(), p2["would_send"].as_u64()), (Some(true), Some(3), Some(0)));
        let p1 = preview(&db, r.id, "below $80").unwrap();
        assert_eq!((p1["would_send"].as_u64(), p1["said_something"].as_u64(), p1["past"][1]["said"].as_str()), (Some(1), Some(2), Some("")), "a silent run shows nothing");
        assert!(why_now(&db, 5, last).is_err(), "another chat's");
        let _ = std::fs::remove_file(&p);
    }
}
