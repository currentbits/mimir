//! Inspect a routine without starting a turn. In particular, never gather live
//! trigger inputs, call a provider, reserve a grant, or write a run or approval.
use super::*;
use crate::db::{Grant, IDLE, Routine};
use crate::events::On;
use serde::Deserialize;

#[derive(Deserialize)]
pub(crate) struct Request {
    chat_id: i64,
    routine_id: Option<i64>,
    draft: Option<Draft>,
    #[serde(default)]
    outside: bool,
    #[serde(default)]
    sensitive: bool,
    sample: Option<Sample>,
}

#[derive(Deserialize)]
struct Sample {
    tool: String,
    destination: String,
}

#[derive(Deserialize)]
struct Draft {
    bot_id: i64,
    quiet: bool,
    cron: String,
    at: Option<i64>,
    watch: String,
    delivery: String,
    urgent: bool,
}

fn routine(db: &Db, req: &Request) -> Result<Routine> {
    let mut r = match req.routine_id {
        Some(id) => db
            .routine(id)?
            .filter(|r| r.chat_id == req.chat_id)
            .context("no such routine in this chat")?,
        None => Routine::rehearsal(req.draft.as_ref().context("choose a routine or a draft")?.bot_id, req.chat_id),
    };
    if let Some(d) = &req.draft {
        if d.bot_id != r.bot_id {
            bail!("the routine's bot changed; reopen the editor");
        }
        r.quiet = d.quiet;
        r.watch = if d.quiet { d.watch.trim().into() } else { String::new() };
        r.cron = d.cron.trim().into();
        r.delivery.clone_from(&d.delivery);
        r.next_fire = if r.cron.is_empty() {
            d.at.context("choose when to run it")?
        } else {
            crate::db::next_fire(&r.cron, crate::db::now())?
        };
    }
    db.check_trigger_chat(r.chat_id, &r.cron)?;
    if r.quiet {
        crate::watch::allowed(db, r.chat_id, &r.watch)?;
        crate::watch::fits(&r.cron, &r.watch)?;
    }
    Ok(r)
}

fn inputs(r: &Routine) -> Result<Vec<&'static str>> {
    let mut reads = vec![];
    if crate::calendar::trigger(&r.cron)?.is_some() {
        reads.push("Matching calendar event");
    }
    if let Some(event) = crate::events::on(&r.cron)? {
        reads.push(match event {
            On::Mail(_) => "Matching email",
            On::Webhook => "Incoming webhook data",
            On::Github(_) => "Matching GitHub event",
            On::Slack(_) => "Matching Slack message",
        });
    }
    if r.quiet && !r.watch.is_empty() {
        reads.push(if r.watch == "mail" { "Watched inbox" } else { "Watched page or feed" });
    }
    Ok(reads)
}

fn context(db: &Db, r: &Routine, outside: bool, sensitive: bool) -> Result<ToolCtx> {
    let mut ctx = ToolCtx::new(db.clone(), r.bot_id, r.chat_id);
    ctx.unattended = true;
    ctx.read_only = r.quiet;
    if r.id > 0 {
        ctx.restore_routine(r.id)?;
    }
    if crate::host::is_group_chat(r.chat_id) {
        if db.group_tainted(r.chat_id)? {
            ctx.pre_taint();
        }
        for kept in db.group_private(r.chat_id)? {
            ctx.restore_private(&kept);
        }
    }
    if outside || r.tainted {
        ctx.pre_taint();
    }
    if sensitive {
        ctx.pre_sensitive("a sensitive source");
    }
    Ok(ctx)
}

// Without a real run id, evaluate can see a grant for the chat's current goal.
// Independent routines never inherit it. Timed grants may end before a trigger.
fn grant_result(r: &Routine, tool: &str, v: &Verdict, grants: &[Grant]) -> (&'static str, &'static str, Option<i64>) {
    let expires = grants
        .iter()
        .filter(|g| g.live && g.goal_id.is_none() && g.bot_id == r.bot_id && g.chat_id == r.chat_id && g.tool == tool && g.site == v.site)
        .map(|g| g.expires_at)
        .max();
    match expires {
        Some(end) if r.next_fire < IDLE && end <= r.next_fire && !r.for_goal => ("ask", "Temporary access ends before the scheduled run.", expires),
        Some(_) => ("depends", "Temporary access in this chat only applies while it lasts.", expires),
        None if r.for_goal => ("depends", "Task access only applies while the linked goal is active.", None),
        None => ("ask", "Task access does not cover this independent routine.", None),
    }
}

pub(crate) fn routine_access(db: &Db, req: Request) -> Result<Value> {
    let r = routine(db, &req)?;
    let bot = db.bot(r.bot_id)?;
    let reads = inputs(&r)?;
    let mailboxes: Vec<_> = if r.quiet && r.watch == "mail" {
        crate::email::accounts(db).into_iter().map(|a| a.user).collect()
    } else if matches!(crate::events::on(&r.cron)?, Some(On::Mail(_))) {
        crate::email::account(db).into_iter().map(|a| a.user).collect()
    } else {
        vec![]
    };
    let ctx = context(db, &r, req.outside || !reads.is_empty(), req.sensitive)?;
    let grants = db.grants()?;
    let sites = db.site_rules()?;
    let mut rows = vec![];
    // Turning off Quiet also removes the watch, hence any outside content
    // introduced solely by that watch. Do not share the context's taint flags.
    let normal = if r.quiet {
        let mut standard = r.clone();
        standard.quiet = false;
        Some(context(db, &standard, req.outside || !inputs(&standard)?.is_empty(), req.sensitive)?)
    } else {
        None
    };
    for (name, ..) in all_specs(db) {
        let tool = name.as_str();
        let sample = req.sample.as_ref();
        if sample.is_some_and(|s| s.tool != tool) {
            continue;
        }
        let read = is_read_only(db, tool);
        let destination = if site_scoped(tool) {
            Some("site")
        } else if matches!(tool, "email_send" | "email_draft" | "mail_send") {
            Some("email")
        } else {
            None
        };
        if sample.is_some() && destination.is_none() {
            bail!("choose a website or email action");
        }
        let args = preview_args(tool, sample.map(|s| s.destination.trim()))?;
        let v = evaluate(&ctx, tool, &args)?;
        let quiet_only = normal.as_ref().filter(|ctx| !v.enabled && bot.allows(tool) && usable(ctx, tool));
        let site = v.site.as_deref();
        let rule = db.rule(tool)?;
        let site_rule = site.map(|host| db.site_rule(tool, host)).transpose()?.flatten();
        let mut expires = None;
        let (decision, reason) = if !v.enabled {
            (
                "deny",
                if !bot.allows(tool) {
                    "Disabled for this bot."
                } else if quiet_only.is_some() {
                    "Quiet checks cannot use this action."
                } else {
                    "Unavailable in this chat or routine, or the connection is missing."
                },
            )
        } else if v.why == "target" {
            (v.decision.as_str(), "A destination rule takes priority.")
        } else if site.is_none() && sites.iter().any(|(t, ..)| t == tool) {
            ("depends", "Site rules can override the general rule. Check a website below.")
        } else if v.decision == "deny" {
            ("deny", "Blocked by the current rule.")
        } else if v.grant.is_some() {
            let result = grant_result(&r, tool, &v, &grants);
            expires = result.2;
            (result.0, result.1)
        } else if v.decision == "ask" {
            (
                "ask",
                match v.why {
                    "guarded" => "Outside content requires a check.",
                    "sensitive" => "The run has seen sensitive data.",
                    "shell" => "Every command needs approval.",
                    "bot" => "Creating a bot requires approval.",
                    "send" => "Sending requires approval.",
                    _ if r.quiet && QUIET_EXTRA.contains(&tool) => "Quiet checks need approval for drafts.",
                    _ => "The current rule asks first.",
                },
            )
        } else if !read || (sample.is_none() && (destination.is_some() || sends_out(&ctx, tool, &args))) {
            (
                "depends",
                if v.trusted {
                    "Trusted by default. A destination or file rule may still apply."
                } else {
                    "Allowed by default. Actual arguments and earlier steps can change this."
                },
            )
        } else {
            ("read", "Available for reading under the current rules.")
        };
        let (source, settings) = if !v.enabled {
            (None, None)
        } else if let Some(target) = &v.target {
            (Some(format!("{} · {} · all bots", target.label(), target.action)), Some(target.label()))
        } else if let (Some(host), Some(action)) = (site, site_rule) {
            (Some(format!("{host} · {action} · all bots")), Some(host.to_string()))
        } else if v.grant.is_some() && (decision != "ask" || expires.is_some()) {
            (
                Some(format!("{} · temporary access in this chat", bot.name)),
                Some("Active access".to_string()),
            )
        } else if v.trusted && hands_off(&ctx) && v.decision == "allow" {
            (Some(format!("{} · Don’t ask me first", bot.name)), Some("Active access".to_string()))
        } else if tool == "file_write" && !bot.file_write.is_empty() && v.decision != "deny" {
            (Some(format!("{} · file writing · {}", bot.name, bot.file_write)), None)
        } else {
            let rule = rule.map_or_else(
                || format!("Mimir default · {}", default_for(db, tool)),
                |action| format!("All bots · {action}"),
            );
            (Some(rule), Some("tool".to_string()))
        };
        let without_quiet = if let Some(normal) = quiet_only {
            let v = evaluate(normal, tool, &args)?;
            Some(match v.decision.as_str() {
                "deny" => "still blocked",
                "ask" => "asks first",
                "grant" if grant_result(&r, tool, &v, &grants).0 == "ask" => "asks first",
                _ => "available, subject to input",
            })
        } else {
            None
        };
        rows.push(
            json!({"tool":name,"decision":decision,"reason":reason,"rule":source,"settings":settings,"expires":expires,
            "without_quiet":without_quiet,"destination":destination,"sensitive":is_sensitive(db,tool)}),
        );
    }
    if req.sample.is_some() && rows.is_empty() {
        bail!("that tool is no longer available");
    }
    let history = if r.id > 0 { db.last_rehearsal(&r)? } else { None };
    let urgent = req.draft.as_ref().map_or(!r.urgent.is_empty(), |d| d.urgent);
    Ok(
        json!({"bot":bot.name,"provider":bot.provider,"chat":r.chat_id,"quiet":r.quiet,"inputs":reads,"mailboxes":mailboxes,
        "outside":ctx.is_tainted(),"sensitive":ctx.sensitive().is_some(),"delivery":r.delivery,"urgent":urgent,
        "history":history,"tools":rows}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db(tag: &str) -> Result<Db> {
        let path = std::env::temp_dir().join(format!("mimir-access-{tag}-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        Db::open(&path)
    }

    fn check(db: &Db, req: Value) -> Result<Value> {
        routine_access(db, serde_json::from_value(req)?)
    }

    fn row<'a>(v: &'a Value, name: &str) -> &'a Value {
        v["tools"].as_array().unwrap().iter().find(|t| t["tool"] == name).unwrap()
    }

    #[test]
    fn routine_access_is_local_and_honours_the_trigger_and_quiet_mode() -> Result<()> {
        let d = db("draft")?;
        let mut req = json!({"chat_id":0,"draft":{"bot_id":1,"cron":"webhook","watch":"","quiet":false,"delivery":"digest","urgent":true}});
        let before = d.c().total_changes();
        let event = check(&d, req.clone())?;
        assert_eq!(event["outside"], true);
        assert_eq!(row(&event, "routine_create")["decision"], "ask");
        assert_eq!(row(&event, "file_read")["decision"], "read");
        assert_eq!(row(&event, "ask_choice")["decision"], "deny");
        req["draft"]["cron"] = json!("0 9 * * *");
        req["draft"]["watch"] = json!("https://example.invalid/path?secret=hidden");
        req["draft"]["quiet"] = json!(true);
        let quiet = check(&d, req)?;
        assert_eq!(row(&quiet, "file_write")["decision"], "deny");
        assert!(row(&quiet, "file_write")["without_quiet"].is_string());
        assert_eq!(quiet["inputs"], json!(["Watched page or feed"]));
        assert!(!quiet.to_string().contains("hidden"));
        assert_eq!(before, d.c().total_changes());
        Ok(())
    }

    #[test]
    fn routine_access_checks_real_chat_grants_and_previous_rehearsal() -> Result<()> {
        let d = db("grants")?;
        let r = d.routine_once(1, 0, crate::db::now() + 7200, "Test", false)?;
        let req = json!({"chat_id":0,"routine_id":r.id});
        assert!(check(&d, json!({"chat_id":7,"routine_id":r.id})).is_err());
        let run = d.run_start(1, 0, "rehearsal", Some(r.id), "test")?;
        d.tool_call_log(Some(run), 0, "file_read", "private summary", "allow", true, "private result")?;
        d.run_finish(run, Ok(&crate::db::Usage::default()))?;
        d.grant_add(1, 7, "file_delete", None, None, 14400, None)?;
        let goal = d.goal_set(1, 0, "test", "done", 2, false)?;
        d.grant_add(1, 0, "file_delete", None, Some(goal.id), 0, None)?;
        let v = check(&d, req.clone())?;
        assert_eq!(row(&v, "file_delete")["decision"], "ask");
        assert_eq!(v["history"][1], json!(["file_read"]));
        assert!(!v.to_string().contains("private summary"));
        d.grant_add(1, 0, "file_delete", None, None, 60, None)?;
        let v = check(&d, req.clone())?;
        assert!(row(&v, "file_delete")["reason"].as_str().unwrap().contains("ends before"));
        d.grant_add(1, 0, "file_delete", None, None, 14400, None)?;
        assert_eq!(row(&check(&d, req)?, "file_delete")["decision"], "depends");
        assert!(d.grants()?.iter().all(|g| g.uses == 0));
        Ok(())
    }

    #[test]
    fn routine_access_checks_recipient_rules_and_bot_restrictions() -> Result<()> {
        let d = db("recipient")?;
        d.set_setting(
            "email_accounts",
            r#"[{"host":"127.0.0.1","port":9,"user":"me@example.com","oauth":"gone"}]"#,
        )?;
        d.set_rule("email_send", "always")?;
        set_target_rules(
            &d,
            &[TargetRule {
                kind: "email".into(),
                pattern: "!example.com".into(),
                action: "deny".into(),
            }],
        )?;
        let r = d.routine_create(1, 0, "0 9 * * *", "test", false)?;
        let mut req = json!({"chat_id":0,"routine_id":r.id});
        assert_eq!(row(&check(&d, req.clone())?, "email_send")["decision"], "depends");
        req["sample"] = json!({"tool":"email_send","destination":"other@example.org"});
        let v = check(&d, req.clone())?;
        assert_eq!(row(&v, "email_send")["decision"], "deny");
        assert!(row(&v, "email_send")["rule"].as_str().unwrap().contains("outside example.com"));
        let mut bot = d.bot(1)?;
        bot.tools = "file_read".into();
        d.bot_save(&bot)?;
        assert_eq!(row(&check(&d, req)?, "email_send")["reason"], "Disabled for this bot.");
        assert!(d.approvals_pending()?.is_empty());
        Ok(())
    }

    #[test]
    fn routine_access_rechecks_site_rules_and_sensitive_inputs() -> Result<()> {
        let d = db("site")?;
        let r = d.routine_create(1, 0, "0 9 * * *", "read", false)?;
        let mut req = json!({"chat_id":0,"routine_id":r.id,"sample":{"tool":"web_fetch","destination":"example.org"}});
        d.set_site_rule("web_fetch", "example.org", "deny")?;
        let v = check(&d, req.clone())?;
        assert_eq!(row(&v, "web_fetch")["decision"], "deny");
        assert!(row(&v, "web_fetch")["rule"].as_str().unwrap().contains("example.org"));
        req["sample"]["destination"] = json!("another.example");
        let ctx = ToolCtx::new(d.clone(), 1, 0);
        ctx.pre_sensitive("sensitive source");
        ctx.mark_routine(r.id)?;
        let v = check(&d, req)?;
        assert_eq!(v["sensitive"], true);
        assert_eq!(row(&v, "web_fetch")["decision"], "ask");
        Ok(())
    }
}
