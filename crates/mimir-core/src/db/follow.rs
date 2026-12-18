//! "What changed while I was away?": the goals and watches every bot is following, what finished, and one goal's
//! timeline, from what's already kept (goals, runs and their calls, approvals, handed-over tasks, routines). Local
//! queries only; nothing here is written.

use super::*;
use serde_json::{Value, json};

/// How long a finished goal stays under Finished.
const FINISHED_DAYS: i64 = 14;

/// One thing that happened for a goal, oldest first in its timeline.
#[derive(Debug, Clone, Serialize)]
pub struct Event {
    pub at: i64,
    /// set | run | asked | approved | denied | expired | handed | review | done
    pub kind: &'static str,
    pub bot_id: i64,
    pub text: String,
    /// Receipts and results from the run log, one per line ("" for none).
    pub detail: String,
    /// The run it came from, to open in Activity.
    pub run_id: Option<i64>,
}

/// Something coming up for a goal or a watch.
#[derive(Debug, Clone, Serialize)]
pub struct Next {
    pub at: i64,
    pub routine_id: i64,
    pub text: String,
    pub followup: bool,
}

impl Db {
    /// What a goal's runs did, ask by ask and receipt by receipt; who it's waiting on; what's next.
    pub fn goal_timeline(&self, chat: i64) -> Result<Value> {
        let Some(g) = self.goal(chat)? else { return Ok(Value::Null) };
        let mut ev = vec![Event { at: g.created_at, kind: "set", bot_id: g.bot_id, text: format!("Goal set: {} (done when {})", g.text, g.done_when), detail: String::new(), run_id: None }];
        // Its runs: a follow-up, a handed-over task, or a turn in its chat. A turn shows only when it did something
        // (a receipt, a result, an ask): the rest is conversation, counted at the end.
        let runs: Vec<(i64, i64, String, String, i64)> = {
            let c = self.c();
            let mut st = c.prepare("SELECT id, bot_id, trigger, status, started_at FROM runs WHERE goal_id=?1 ORDER BY id")?;
            st.query_map([g.id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))?.collect::<Result<_, _>>()?
        };
        let mut quiet_turns = 0;
        for (id, bot, trigger, status, at) in runs {
            let calls = self.calls_for_run(id, Some(g.id))?;
            let shows: Vec<String> = crate::receipts::evidence(&calls).into_iter().map(|e| e.line).collect();
            let asked = calls.iter().filter(|c| matches!(c.decision.as_str(), "ask" | "loop") && !c.ok).count();
            let text = match (trigger.as_str(), status.as_str()) {
                (_, "error") => "A step didn't work".to_string(),
                ("routine", _) => "Follow-up ran".into(),
                ("delegated", _) => "Worked on a handed-over task".into(),
                ("reported", _) => "Reported back on a handed-over task".into(),
                (_, _) if shows.is_empty() && asked == 0 => {
                    quiet_turns += 1;
                    continue;
                }
                _ => "Worked on it in the chat".into(),
            };
            ev.push(Event { at, kind: "run", bot_id: bot, text, detail: shows.join("\n"), run_id: Some(id) });
        }
        // Requests made for this goal, and what you said.
        let asks: Vec<(i64, i64, String, String)> = {
            let c = self.c();
            let mut st = c.prepare("SELECT created_at, bot_id, status, summary FROM approvals WHERE goal_id=?1 AND status IN ('approved','denied','expired','pending') ORDER BY id")?;
            st.query_map([g.id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?.collect::<Result<_, _>>()?
        };
        for (at, bot, status, summary) in asks {
            let (kind, said) = match status.as_str() {
                "approved" => ("approved", "You approved"),
                "denied" => ("denied", "You said no to"),
                "expired" => ("expired", "Nobody answered"),
                _ => ("asked", "Waiting for your OK"),
            };
            ev.push(Event { at, kind, bot_id: bot, text: format!("{said}: {}", crate::tools::truncate(&summary, 160)), detail: String::new(), run_id: None });
        }
        // Tasks it handed to other bots.
        let handed: Vec<(i64, i64, String, String, bool)> = {
            let c = self.c();
            let mut st = c.prepare("SELECT created_at, to_bot, task, status, failed FROM delegations WHERE goal_id=?1 ORDER BY id")?;
            st.query_map([g.id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))?.collect::<Result<_, _>>()?
        };
        for (at, to, task, status, failed) in handed {
            let how = match (status.as_str(), failed) {
                ("done", true) => "didn't manage",
                ("done", false) => "done",
                ("stopped", _) => "stopped",
                ("running", _) => "working on it",
                _ => "waiting to start",
            };
            ev.push(Event { at, kind: "handed", bot_id: to, text: format!("Handed over ({how}): {}", crate::tools::truncate(&task, 160)), detail: String::new(), run_id: None });
        }
        match g.status.as_str() {
            "review" => ev.push(Event { at: g.updated_at, kind: "review", bot_id: g.bot_id, text: format!("Ready for your review: {}", g.why), detail: g.evidence.clone(), run_id: None }),
            "done" => ev.push(Event { at: g.done_at.unwrap_or(g.updated_at), kind: "done", bot_id: g.bot_id, text: "Done".into(), detail: g.evidence.clone(), run_id: None }),
            _ => {}
        }
        ev.sort_by_key(|e| e.at);
        Ok(json!({"goal": g, "events": ev, "next": self.goal_next(&g)?, "turns": quiet_turns, "waiting_on": waiting_on(&g)}))
    }

    /// A goal's follow-ups and routines still to come, soonest first (none while it's paused or done).
    fn goal_next(&self, g: &Goal) -> Result<Vec<Next>> {
        if !GOAL_LIVE.contains(&g.status.as_str()) {
            return Ok(vec![]);
        }
        let mut v: Vec<Next> = self
            .routines_where("goal_id = ?1 AND paused = 0", [g.id])?
            .into_iter()
            .map(|r| Next { at: r.next_fire, routine_id: r.id, text: r.prompt, followup: r.followup })
            .collect();
        v.sort_by_key(|n| n.at);
        Ok(v)
    }

    /// Across every bot: the goals still on and the quiet checks and watches running (Following), and goals finished
    /// in the last two weeks (Finished). Not the incognito chat (nothing there is kept).
    pub fn following(&self) -> Result<Value> {
        let chats: Vec<i64> = {
            let c = self.c();
            let mut st = c.prepare(&format!("SELECT chat_id FROM goals WHERE chat_id != {} AND (status != 'done' OR done_at > ?1) ORDER BY updated_at DESC", crate::INCOGNITO_CHAT))?;
            st.query_map([now() - FINISHED_DAYS * 86400], |r| r.get(0))?.collect::<Result<_, _>>()?
        };
        let (mut goals, mut finished) = (vec![], vec![]);
        for chat in chats {
            let Some(g) = self.goal(chat)? else { continue };
            let last = self.goal_last(&g)?;
            if g.status == "done" {
                finished.push(json!({"goal": g, "last": last}));
            } else {
                let next = self.goal_next(&g)?.into_iter().next();
                goals.push(json!({"goal": g, "next": next, "last": last, "waiting_on": waiting_on(&g)}));
            }
        }
        // Quiet checks and watches: what they look for, when they last looked and what came of it, when they look next.
        let watches: Vec<Value> = self
            .routines_where(&format!("(quiet = 1 OR watch != '') AND once = 0 AND chat_id != {}", crate::INCOGNITO_CHAT), [])?
            .into_iter()
            .map(|r| {
                let last: Option<(i64, String, Option<String>, Option<String>)> = self
                    .c()
                    .query_row("SELECT started_at, status, reply, delivered FROM runs WHERE routine_id=?1 ORDER BY id DESC LIMIT 1", [r.id], |x| {
                        Ok((x.get(0)?, x.get(1)?, x.get(2)?, x.get(3)?))
                    })
                    .optional()
                    .ok()
                    .flatten();
                let found = last.as_ref().map(|(at, status, reply, delivered)| {
                    let said = match (status.as_str(), reply.as_deref().map(str::trim).filter(|t| !t.is_empty())) {
                        ("error", _) => "Didn't work".to_string(),
                        (_, None) => "No change".into(),
                        (_, Some(t)) => crate::tools::truncate(t.lines().next().unwrap_or(t), 140),
                    };
                    json!({"at": at, "said": said, "told": delivered.as_deref().is_some_and(|d| !d.starts_with("not sent"))})
                });
                json!({"routine": r, "last": found})
            })
            .collect();
        Ok(json!({"goals": goals, "watches": watches, "finished": finished}))
    }

    /// The latest thing done for a goal, in a line: its last receipt or result, or its progress.
    fn goal_last(&self, g: &Goal) -> Result<Value> {
        let calls = self.goal_calls(g)?;
        let at = calls.last().map(|c| c.ts).unwrap_or(g.updated_at).max(g.updated_at);
        let line = crate::receipts::evidence(&calls).pop().map(|e| e.line).filter(|_| g.progress.is_empty()).unwrap_or_else(|| g.progress.clone());
        Ok(json!({"at": at, "line": line}))
    }
}

/// Who a goal is waiting on, in a word: "you" (blocked on you, or ready for your review), "budget" (paused by it),
/// "paused" (by you), or "bot" (it's working, or waiting for its next check).
fn waiting_on(g: &Goal) -> &'static str {
    match g.status.as_str() {
        "blocked" | "review" => "you",
        "paused" if !g.why.is_empty() => "budget",
        "paused" => "paused",
        "done" => "nobody",
        _ => "bot",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_steps_owned_by_the_goal_can_support_it() {
        let p = std::env::temp_dir().join(format!("mimir-goal-links-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&p);
        let d = Db::open(&p).unwrap();
        let goal = || d.goal_set(1, 9, "Contact North", "North is emailed", 0, false).unwrap();
        let first = goal();
        let log = |run| d.tool_call_log(run, 9, "email_send", "Send an email to returns@north.example: \"Order 1842\"", "ask", true, "sent").unwrap();
        let ask = |run| d.approval_for_run(1, 9, "routine_delete", "Delete #1", 60, "rule", None, run).unwrap();
        let routine = d.routine_create(1, 9, "0 9 * * *", "Daily report for North", false).unwrap();
        let other = d.run_start(1, 9, "routine", Some(routine.id), "m").unwrap();
        d.goal_claim_run(other, 9, Some(routine.id), None).unwrap();
        log(Some(other));
        let unrelated = ask(Some(other));
        assert!(!d.approval(unrelated).unwrap().unwrap().choices.contains(&"task"));
        assert!(d.goal_calls(&first).unwrap().is_empty());
        assert_eq!(d.goal_timeline(9).unwrap()["events"].as_array().unwrap().len(), 1);
        let turn = d.run_start(1, 9, "message", None, "m").unwrap();
        log(Some(turn));
        let pending = ask(Some(turn));
        assert!(d.approval(pending).unwrap().unwrap().choices.contains(&"task"));
        assert_eq!(d.goal_calls(&first).unwrap().len(), 1);
        let id = d.grant_add(1, 9, "routine_delete", None, Some(first.id), 0, None).unwrap();
        assert_eq!(d.grant_live(1, 9, "routine_delete", None, Some(other)).unwrap(), None);
        assert_eq!(d.grant_live(1, 9, "routine_delete", None, Some(turn)).unwrap(), Some(id));
        d.goal_status(9, "paused", "").unwrap();
        d.goal_status(9, "active", "").unwrap();
        assert!(!d.grant_use(id).unwrap(), "resuming cannot restore expired access");
        d.goal_delete(9).unwrap();
        let second = goal();
        assert_eq!(first.id, second.id);
        let late = d.approval_decide(unrelated, true, None).unwrap().unwrap();
        d.log_parked_result(&late, true, "deleted").unwrap();
        assert_eq!(d.tool_calls(other).unwrap().len(), 2);
        assert!(d.goal_calls(&second).unwrap().is_empty());
        assert_eq!(d.goal_timeline(9).unwrap()["events"].as_array().unwrap().len(), 1);
        assert!(crate::tools::answer(&d, pending, true, Some("task"), Surface::App, None).is_err());
        assert_eq!(d.approval_status(pending).unwrap(), "pending");
        assert!(!d.grants().unwrap().iter().any(|g| g.live));
    }

    #[test]
    fn upgrading_links_only_requests_and_receipts_from_matching_runs() {
        let p = std::env::temp_dir().join(format!("mimir-goal-upgrade-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&p);
        let d = Db::open(&p).unwrap();
        let g = d.goal_set(1, 9, "Contact North", "North is emailed", 0, false).unwrap();
        let old = d.run_start(1, 9, "message", None, "m").unwrap();
        let current = d.run_start(1, 9, "message", None, "m").unwrap();
        let card = |run| {
            d.tool_call_log(run, 9, "email_send", "Send email", "ask", true, "sent").unwrap();
            d.approval_for_run(1, 9, "routine_delete", "Delete #1", 60, "rule", None, run).unwrap()
        };
        let stale = card(Some(old));
        let linked = card(Some(current));
        let unknown = card(None);
        d.c().execute("UPDATE runs SET started_at=?1 WHERE id=?2", params![g.created_at - 10, old]).unwrap();
        d.c().execute_batch(
            "DROP INDEX calls_goal; DROP INDEX approvals_goal;
             ALTER TABLE approvals DROP COLUMN goal_id; ALTER TABLE tool_calls DROP COLUMN goal_id;
             PRAGMA user_version=18;",
        ).unwrap();
        drop(d);
        let d = Db::open(&p).unwrap();
        assert_eq!(d.goal_calls(&g).unwrap().len(), 1);
        assert_eq!(d.approval(linked).unwrap().unwrap().goal_id, Some(g.id));
        for id in [stale, unknown] {
            assert_eq!(d.approval(id).unwrap().unwrap().goal_id, None);
        }
    }

    #[test]
    fn temporary_access_stays_with_its_original_owner() {
        let p = std::env::temp_dir().join(format!("mimir-approval-owner-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&p);
        let d = Db::open(&p).unwrap();
        d.pair(9, "Work").unwrap();
        let ask = |chat| d.approval_create(1, chat, "routine_delete", "Delete #1", 60, "rule", None).unwrap();
        let grant = |id| crate::tools::answer(&d, id, true, Some("day"), Surface::App, None).unwrap();
        let a = ask(9);
        assert!(grant(a).is_some());
        assert!(grant(a).is_none());
        assert_eq!(d.grants().unwrap().len(), 1);
        let always = ask(9);
        crate::tools::answer(&d, always, true, Some("always"), Surface::App, None).unwrap().unwrap();
        assert_eq!(d.rule("routine_delete").unwrap().as_deref(), Some("always"));
        assert!(d.set_rule("routine_delete", "invalid").is_err());
        assert_eq!(d.rule("routine_delete").unwrap().as_deref(), Some("always"), "a failed rule change rolls back the marker");
        d.set_rule("routine_delete", "default").unwrap();
        let b = ask(9);
        d.chat_set_guest(9, true).unwrap();
        assert!(grant(b).is_none());
        d.chat_set_guest(9, false).unwrap();
        assert!(!d.grants().unwrap().iter().any(|g| g.live));
        assert!(grant(ask(9)).is_some());
        let c = ask(9);
        d.unpair(9).unwrap();
        d.pair(9, "New pairing").unwrap();
        assert!(grant(c).is_none());
        assert!(d.grants().unwrap().is_empty());
        let private = d.approval(ask(crate::INCOGNITO_CHAT)).unwrap().unwrap();
        assert!(!private.choices.contains(&"day") && !private.choices.contains(&"always"));
    }

    #[test]
    fn a_goal_timeline_and_what_every_bot_is_following() {
        let p = std::env::temp_dir().join(format!("mimir-follow-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&p);
        let d = Db::open(&p).unwrap();
        d.goal_set(1, 9, "Get my $84 refund for order 1842", "the $84 is credited to my card", 0, false).unwrap();
        // A turn in its chat that sent the request, one that only talked, and a follow-up booked for tomorrow.
        let sent = d.run_start(1, 9, "message", None, "m").unwrap();
        d.goal_claim_run(sent, 9, None, None).unwrap();
        d.tool_call_log(Some(sent), 9, "email_send", "Send an email to returns@north.example: \"Order 1842\"", "ask", true, "sent").unwrap();
        let chat = d.run_start(1, 9, "message", None, "m").unwrap();
        d.goal_claim_run(chat, 9, None, None).unwrap();
        let f = d.routine_create(1, 9, "0 9 * * *", "Check for North's reply", false).unwrap();
        d.routine_set_followup(f.id).unwrap();
        d.goal_claim_routine(f.id, 9).unwrap();
        let ask = d.approval_create(1, 9, "email_send", "Send an email to returns@north.example", 60, "send", None).unwrap();
        d.approval_decide(ask, true, None).unwrap();
        // A quiet check in another chat, by another bot.
        let w = d.routine_create(2, 4, "0 18 * * *", "Fares Boston to Lisbon under $300", true).unwrap();
        let looked = d.run_start(2, 4, "routine", Some(w.id), "m").unwrap();
        let _ = looked;

        let t = d.goal_timeline(9).unwrap();
        let kinds: Vec<&str> = t["events"].as_array().unwrap().iter().map(|e| e["kind"].as_str().unwrap()).collect();
        assert_eq!(kinds.first(), Some(&"set"));
        assert!(kinds.contains(&"run") && kinds.contains(&"approved"), "{kinds:?}");
        let run = t["events"].as_array().unwrap().iter().find(|e| e["kind"] == "run").unwrap();
        assert!(run["detail"].as_str().unwrap().contains("Sent an email to returns@north.example") && run["run_id"] == sent);
        assert_eq!(t["turns"], 1, "a turn that only talked is counted, not listed");
        assert_eq!(t["next"][0]["routine_id"], f.id);
        assert_eq!(t["waiting_on"], "bot");

        let all = d.following().unwrap();
        assert_eq!(all["goals"].as_array().unwrap().len(), 1);
        assert_eq!(all["goals"][0]["next"]["routine_id"], f.id);
        let watch = &all["watches"].as_array().unwrap()[0];
        assert!(watch["routine"]["id"] == w.id && watch["last"]["said"] == "No change", "{watch}");
        assert!(all["finished"].as_array().unwrap().is_empty());
        // Waiting for review: it's the person's; done, it moves to Finished, with nothing next.
        d.goal_review(9, &["Sent an email to returns@north.example".into()], "Asked North", "only you can say whether the $84 is credited to my card", false).unwrap();
        assert!(!d.goal(9).unwrap().unwrap().tainted);
        // Moved to review by a run that had read outside content: the goal stays marked.
        d.goal_review(9, &[], "", "check it", true).unwrap();
        assert!(d.goal(9).unwrap().unwrap().tainted);
        d.goal_review(9, &["Sent an email to returns@north.example".into()], "Asked North", "only you can say whether the $84 is credited to my card", false).unwrap();
        assert!(d.goal(9).unwrap().unwrap().tainted, "and stays marked");
        assert_eq!(d.goal_timeline(9).unwrap()["waiting_on"], "you");
        d.goal_status(9, "done", "").unwrap();
        let all = d.following().unwrap();
        assert!(all["goals"].as_array().unwrap().is_empty());
        assert_eq!(all["finished"][0]["goal"]["chat_id"], 9);
        let t = d.goal_timeline(9).unwrap();
        assert!(t["next"].as_array().unwrap().is_empty() && t["events"].as_array().unwrap().last().unwrap()["kind"] == "done");
    }
}
