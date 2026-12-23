use super::*;

#[derive(Debug, Clone, Serialize)]
pub struct Approval {
    pub id: i64,
    pub bot_id: i64,
    pub chat_id: i64,
    pub tool: String,
    pub summary: String,
    pub status: String,
    pub created_at: i64,
    pub expires_at: i64,
    pub tg_message_id: Option<i64>,
    /// Why it asks: `rule` (your rules say ask), `guarded` (the conversation read untrusted content), or
    /// `login` (a saved login would be typed). Only plain `rule` asks may grant temporary access.
    pub kind: String,
    /// The website involved, for a per-site "always allow".
    pub site: Option<String>,
    /// Parked by an unattended run (a routine): the exact call is stored and runs when approved.
    pub parked: bool,
    /// How often you already allowed this same kind of request (tool and site): the card offers "always" after a few.
    pub allowed_before: i64,
    /// The card's text you can change before it goes (an email's subject and body): field → text. Only these fields;
    /// who it's to never is.
    pub draft: Option<serde_json::Value>,
    /// Why you said no, in your words (the bot is told).
    pub reason: Option<String>,
    /// Asked in a guest's chat: the guest answers there, so its chat-app card never offers Always (your rules).
    pub guest: bool,
    /// `shown:<where>` once a card or the app showed it, `failed:<error>` if its card couldn't be sent; None: neither yet.
    pub delivery: Option<String>,
    /// A link to this card in the app, for chat-app cards you can edit there. Not stored.
    #[serde(skip)]
    pub edit_link: Option<String>,
    /// The goal this request belongs to, while that goal is still on.
    pub goal_id: Option<i64>,
    /// How the app may answer it (`Approval::answers`), so its buttons and `decide` agree.
    pub choices: Vec<&'static str>,
}

/// Where an approval is answered: the app (which can show what each choice means, and confirm), or a chat app, the
/// tray or a short channel (a button, no room to explain): fewer choices there.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Surface {
    App,
    ChatApp,
}

impl Approval {
    /// Every way this approval may be answered, least lasting first, in one place: the app's buttons, a chat app's
    /// card, the tray and `decide` all go by it, and `decide` refuses anything else.
    /// - `once`, `deny`: always.
    /// - `run`: anything like it until this reply ends; a plain ask from a reply still going.
    /// - `task`, `day`: a grant for this bot, in this chat, for this kind of request: until the chat's goal ends, or
    ///   for 24 hours. Only a plain ask, never in a guest's chat; a sent email, a saved login, a command never get one.
    ///   The app offers both; a chat app only `task` (and only with a goal).
    /// - `always`: every bot, every chat, no end. Not for what needs you every time (signing in, taking over, a
    ///   command, your files, your own Ask first rules, a routine's drift), and never in a guest's chat. In a chat app
    ///   not for outside content, sensitive sources, mismatches, reminders to others, loops or plans. For those
    ///   the app asks you to confirm first, and a button can't.
    pub fn answers(&self, at: Surface) -> Vec<&'static str> {
        let mut v = vec!["once", "deny"];
        if matches!(self.kind.as_str(), "signin" | "takeover" | "delegated") {
            return v;
        }
        let plain = self.kind == "rule" && !self.guest;
        if plain && !self.parked {
            v.push("run");
        }
        if plain && self.goal_id.is_some() {
            v.push("task");
        }
        if plain && at == Surface::App && self.chat_id != crate::INCOGNITO_CHAT {
            v.push("day");
        }
        let never = self.chat_id == crate::INCOGNITO_CHAT || matches!(self.kind.as_str(), "drift" | "userfile" | "target" | "shell") || self.guest;
        let confirm = matches!(self.kind.as_str(), "guarded" | "sensitive" | "unasked" | "remind" | "loop" | "plan");
        // A guest's card answered in your app: a plain allow for that tool (still guarded), not never-ask.
        let guest_kind = self.kind == "guest" && at == Surface::ChatApp;
        if !never && !guest_kind && !(confirm && at == Surface::ChatApp) {
            v.push("always");
        }
        v
    }
}

/// Committed together with the card, so even an immediate answer runs with the intended permissions.
pub(crate) struct ParkedCall {
    pub args: String,
    pub tainted: bool,
    pub actor: String,
    pub draft: Option<String>,
}

/// (tool, site, times allowed, the bot that asked last).
pub type AllowedOften = (String, Option<String>, i64, i64);

impl Db {
    // ---------- policy rules & approvals ----------

    /// User override for a tool, if any (None = use the built-in default).
    pub fn rule(&self, tool: &str) -> Result<Option<String>> {
        let a: Option<String> = self.c().query_row("SELECT action FROM policy_rules WHERE tool=?1", [tool], |r| r.get(0)).optional()?;
        self.with_always(a, &always_key(tool, None))
    }

    /// "always": an allow that the person marked to never ask, not even after outside content. Kept as "allow" plus a
    /// mark in the settings (no new schema), so an older Mimir reads it as a plain allow.
    fn with_always(&self, action: Option<String>, key: &str) -> Result<Option<String>> {
        Ok(match action {
            Some(a) if a == "allow" && self.setting(key)?.is_some() => Some("always".into()),
            a => a,
        })
    }

    /// action = always | allow | ask | deny, or "default" to remove the override.
    pub fn set_rule(&self, tool: &str, action: &str) -> Result<()> {
        self.set_policy(tool, None, action)
    }

    /// A rule for one tool on one website (e.g. open github.com in the browser), checked before the tool's rule.
    pub fn site_rule(&self, tool: &str, host: &str) -> Result<Option<String>> {
        let a: Option<String> = self.c().query_row("SELECT action FROM site_rules WHERE tool=?1 AND host=?2", [tool, host], |r| r.get(0)).optional()?;
        self.with_always(a, &always_key(tool, Some(host)))
    }

    /// action = always | allow | ask | deny, or "default" to remove it.
    pub fn set_site_rule(&self, tool: &str, host: &str, action: &str) -> Result<()> {
        self.set_policy(tool, Some(host), action)
    }

    fn set_policy(&self, tool: &str, site: Option<&str>, action: &str) -> Result<()> {
        let mut c = self.c();
        let tx = c.transaction()?;
        Self::write_policy(&tx, tool, site, action)?;
        tx.commit()?;
        Ok(())
    }

    /// The Always marker and its rule change together, including when a card also needs deciding.
    fn write_policy(c: &Connection, tool: &str, site: Option<&str>, action: &str) -> Result<()> {
        let key = always_key(tool, site);
        let action = if action == "always" {
            c.execute("INSERT OR REPLACE INTO settings(key,value) VALUES (?1,'1')", [key])?;
            "allow"
        } else {
            c.execute("DELETE FROM settings WHERE key=?1", [key])?;
            action
        };
        match (site, action) {
            (Some(host), "default") => c.execute("DELETE FROM site_rules WHERE tool=?1 AND host=?2", [tool, host])?,
            (None, "default") => c.execute("DELETE FROM policy_rules WHERE tool=?1", [tool])?,
            (Some(host), _) => c.execute(
                "INSERT INTO site_rules(tool, host, action) VALUES (?1,?2,?3) ON CONFLICT(tool, host) DO UPDATE SET action = excluded.action",
                params![tool, host, action],
            )?,
            (None, _) => c.execute(
                "INSERT INTO policy_rules(tool, action) VALUES (?1, ?2) ON CONFLICT(tool) DO UPDATE SET action = excluded.action",
                params![tool, action],
            )?,
        };
        Ok(())
    }

    pub fn site_rules(&self) -> Result<Vec<(String, String, String)>> {
        let v: Vec<(String, String, String)> = {
            let c = self.c();
            let mut st = c.prepare("SELECT tool, host, action FROM site_rules ORDER BY host, tool")?;
            st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<Result<_, _>>()?
        };
        v.into_iter()
            .map(|(t, h, a)| {
                let a = self.with_always(Some(a), &always_key(&t, Some(&h)))?.unwrap_or_default();
                Ok((t, h, a))
            })
            .collect()
    }

    /// A new incognito chat starts clean: the last one's "read a web page" flag goes.
    pub fn incognito_reset(&self, bot: i64) -> Result<()> {
        self.set_session(bot, crate::INCOGNITO_CHAT, None)?;
        self.incognito_forget_approvals(bot)
    }

    /// An incognito turn's approvals (what it wanted to do) are deleted as soon as the turn ends.
    pub fn incognito_forget_approvals(&self, bot: i64) -> Result<()> {
        self.c().execute("DELETE FROM approvals WHERE bot_id=?1 AND chat_id=?2", params![bot, crate::INCOGNITO_CHAT])?;
        Ok(())
    }

    /// The routine whose run asked (a parked call's).
    pub fn approval_routine(&self, id: i64) -> Result<Option<i64>> {
        Ok(self.c().query_row("SELECT r.routine_id FROM approvals a JOIN runs r ON r.id = a.run_id WHERE a.id=?1", [id], |r| r.get(0)).optional()?.flatten())
    }

    /// "Allow all like this": the approval's tool (and site) needs no more OKs for the rest of its run. Call it
    /// before approving, so the plan is in place when the waiting tool goes on. Only for a pending plain ask from a
    /// run that's still going, in `chat` if given; returns false otherwise (and nothing changes).
    pub fn approval_allow_rest_of_run(&self, id: i64, chat: Option<i64>) -> Result<bool> {
        let mut c = self.c();
        let tx = c.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        Self::expire_stale(&tx)?;
        let allowed = Self::allow_rest_of_run(&tx, id, chat)?;
        tx.commit()?;
        Ok(allowed)
    }

    fn allow_rest_of_run(c: &Connection, id: i64, chat: Option<i64>) -> Result<bool> {
        let row: Option<(i64, String, Option<String>)> = c
            .query_row(
                "SELECT a.run_id, a.tool, a.site FROM approvals a JOIN runs r ON r.id = a.run_id
                 WHERE a.id=?1 AND a.status='pending' AND a.kind='rule' AND a.parked_args IS NULL AND r.status='running'
                   AND (?2 IS NULL OR a.chat_id=?2)",
                params![id, chat],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        let Some((run, tool, site)) = row else { return Ok(false) };
        let key = format!("plan:{run}");
        let mut plan: Vec<(String, Option<String>)> = c.query_row("SELECT value FROM settings WHERE key=?1", [&key], |r| r.get::<_, String>(0))
            .optional()?.and_then(|v| serde_json::from_str(&v).ok()).unwrap_or_default();
        if !plan.contains(&(tool.clone(), site.clone())) {
            plan.push((tool, site));
        }
        c.execute("INSERT OR REPLACE INTO settings(key,value) VALUES (?1,?2)", params![key, serde_json::to_string(&plan)?])?;
        Ok(true)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn approval_create(&self, bot: i64, chat: i64, tool: &str, summary: &str, ttl_secs: i64, kind: &str, site: Option<&str>) -> Result<i64> {
        self.approval_for_run(bot, chat, tool, summary, ttl_secs, kind, site, None)
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn approval_for_run(&self, bot: i64, chat: i64, tool: &str, summary: &str, ttl_secs: i64, kind: &str, site: Option<&str>, run: Option<i64>) -> Result<i64> {
        self.approval_insert(bot, chat, tool, summary, ttl_secs, kind, site, run, None)
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn approval_insert(&self, bot: i64, chat: i64, tool: &str, summary: &str, ttl_secs: i64, kind: &str, site: Option<&str>, run: Option<i64>, parked: Option<ParkedCall>) -> Result<i64> {
        let parked = parked.as_ref();
        let id = {
            let c = self.c();
            let t = now();
            c.execute(
                "INSERT INTO approvals(bot_id, chat_id, tool, summary, created_at, expires_at, kind, site, run_id, goal_id, parked_args, tainted, parked_as, draft)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,CASE WHEN ?9 IS NULL THEN
                   (SELECT id FROM goals WHERE chat_id=?2 AND status IN ('active','blocked','review'))
                   ELSE (SELECT goal_id FROM runs WHERE id=?9) END, ?10,?11,?12,?13)",
                params![bot, chat, tool, summary, t, t + ttl_secs, kind, site, run,
                    parked.map(|p| &p.args), parked.is_some_and(|p| p.tainted), parked.map(|p| &p.actor), parked.and_then(|p| p.draft.as_ref())],
            )?;
            c.last_insert_rowid()
        };
        // Every ask goes through here (a rule, a sign-in, taking over the computer): Webhooks out hears of each.
        crate::hooks::fire(self, bot, chat, crate::hooks::Event::Approval { id, tool, summary });
        Ok(id)
    }

    fn expire_stale(c: &Connection) -> Result<()> {
        c.execute("UPDATE approvals SET status='expired' WHERE status='pending' AND expires_at <= ?1", [now()])?;
        Ok(())
    }

    /// Current status; flips overdue pending approvals to 'expired' first.
    pub fn approval_status(&self, id: i64) -> Result<String> {
        let c = self.c();
        Self::expire_stale(&c)?;
        Ok(c.query_row("SELECT status FROM approvals WHERE id=?1", [id], |r| r.get(0))?)
    }

    /// Decide a still-pending approval. `chat` (when given) must match, so one chat can't approve another's request.
    /// A sign-in card can only be turned down here: it's done by signing in (`approval_claim`).
    pub fn approval_decide(&self, id: i64, approve: bool, chat: Option<i64>) -> Result<Option<Approval>> {
        self.approval_decide_scoped(id, approve, chat, None, Surface::App)
    }

    /// The winning tap and its permission must commit together, before the waiting worker sees either.
    pub(crate) fn approval_decide_scoped(&self, id: i64, approve: bool, chat: Option<i64>, scope: Option<&str>, at: Surface) -> Result<Option<Approval>> {
        let mut c = self.c();
        let tx = c.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        Self::expire_stale(&tx)?;
        let Some(mut a) = Self::approvals_on(&tx, "id=?1 AND status='pending'", id)?.pop()
            .filter(|a| chat.is_none_or(|x| x == a.chat_id) && a.kind != "signing" && !(approve && a.kind == "signin"))
        else {
            tx.commit()?;
            return Ok(None);
        };
        if let Some(s) = scope.filter(|_| approve) {
            if !a.answers(at).contains(&s) {
                bail!("this request no longer offers that permission. Review the current card and choose again");
            }
            match s {
                "run" => { Self::allow_rest_of_run(&tx, id, chat)?; }
                "always" => Self::write_policy(&tx, &a.tool, a.site.as_deref(), if a.kind == "guest" { "allow" } else { "always" })?,
                "task" | "day" => {
                    let goal = if s == "task" { Some(a.goal_id.context("this goal has ended")?) } else { None };
                    Self::insert_grant(&tx, a.bot_id, a.chat_id, &a.tool, a.site.as_deref(), goal, GRANT_DAY, Some(id))?;
                }
                _ => {}
            }
        }
        a.status = if approve { "approved" } else { "denied" }.into();
        tx.execute("UPDATE approvals SET status=?2 WHERE id=?1", params![id, a.status])?;
        tx.commit()?;
        Ok(Some(a))
    }

    /// Take a waiting sign-in card for its form, once: the first submit gets it (kind `signing` while Mimir types,
    /// with two minutes for that), any later one, or one after it ran out, gets None.
    pub fn approval_claim(&self, id: i64) -> Result<Option<Approval>> {
        let c = self.c();
        Self::expire_stale(&c)?;
        let n = c.execute("UPDATE approvals SET kind='signing', expires_at=?2 WHERE id=?1 AND status='pending' AND kind='signin'", [id, now() + 120])?;
        drop(c);
        Ok(if n == 1 { self.approvals_where("id = ?1", id)?.pop() } else { None })
    }

    /// How a claimed sign-in went: approved = signed in.
    pub fn approval_signed_in(&self, id: i64, ok: bool) -> Result<()> {
        let c = self.c();
        c.execute("UPDATE approvals SET status=?2, kind='signin' WHERE id=?1 AND status='pending' AND kind='signing'", params![id, if ok { "approved" } else { "denied" }])?;
        c.execute("DELETE FROM settings WHERE key=?1", [format!("signin:{id}")])?;
        Ok(())
    }

    /// What a sign-in card's form shows besides the site (the full address, warnings), kept while it waits. Ones of
    /// cards no longer waiting go when a new one is made.
    pub fn signin_card_set(&self, id: i64, card: &serde_json::Value) -> Result<()> {
        self.c().execute(
            "DELETE FROM settings WHERE key LIKE 'signin:%' AND CAST(substr(key, 8) AS INTEGER) NOT IN (SELECT id FROM approvals WHERE status='pending')",
            [],
        )?;
        self.set_setting(&format!("signin:{id}"), &card.to_string())
    }

    pub fn signin_card(&self, id: i64) -> Result<serde_json::Value> {
        Ok(self.setting(&format!("signin:{id}"))?.and_then(|v| serde_json::from_str(&v).ok()).unwrap_or_default())
    }

    /// Sites someone signed in to with a sign-in card before.
    pub fn signin_sites(&self) -> Result<Vec<String>> {
        let c = self.c();
        let mut st = c.prepare("SELECT DISTINCT site FROM approvals WHERE kind='signin' AND status='approved' AND site IS NOT NULL")?;
        let v = st.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?;
        Ok(v)
    }

    fn approvals_where(&self, sql: &str, p: i64) -> Result<Vec<Approval>> {
        Self::approvals_on(&self.c(), sql, p)
    }

    fn approvals_on(c: &Connection, sql: &str, p: i64) -> Result<Vec<Approval>> {
        let mut st = c.prepare(&format!(
            "SELECT id, chat_id, tool, summary, status, created_at, expires_at, tg_message_id, bot_id, kind, site, parked_args IS NOT NULL,
             (SELECT COUNT(*) FROM approvals p WHERE p.tool = approvals.tool AND p.site IS approvals.site AND p.kind = 'rule' AND p.status = 'approved' AND p.id < approvals.id),
             draft, reason, coalesce((SELECT guest FROM chats WHERE chats.chat_id = approvals.chat_id AND approvals.chat_id != 0), 0),
             delivery, (SELECT id FROM goals WHERE goals.id=approvals.goal_id AND goals.chat_id = approvals.chat_id AND goals.status IN ('active','blocked','review'))
             FROM approvals WHERE {sql} ORDER BY id"
        ))?;
        let v = st
            .query_map([p], |r| {
                Ok(Approval {
                    id: r.get(0)?,
                    chat_id: r.get(1)?,
                    tool: r.get(2)?,
                    summary: r.get(3)?,
                    status: r.get(4)?,
                    created_at: r.get(5)?,
                    expires_at: r.get(6)?,
                    tg_message_id: r.get(7)?,
                    bot_id: r.get(8)?,
                    kind: r.get(9)?,
                    site: r.get(10)?,
                    parked: r.get(11)?,
                    allowed_before: r.get(12)?,
                    draft: r.get::<_, Option<String>>(13)?.and_then(|d| serde_json::from_str(&d).ok()),
                    reason: r.get(14)?,
                    guest: r.get(15)?,
                    delivery: r.get(16)?,
                    edit_link: None,
                    goal_id: r.get(17)?,
                    choices: vec![],
                })
            })?
            .collect::<Result<Vec<Approval>, _>>()?;
        Ok(v.into_iter().map(|mut a| { a.choices = a.answers(Surface::App); a }).collect())
    }

    pub fn approval(&self, id: i64) -> Result<Option<Approval>> {
        Ok(self.approvals_where("id = ?1", id)?.pop())
    }

    /// What a card you can edit holds, as it's made.
    pub fn approval_set_draft(&self, id: i64, draft: &serde_json::Value) -> Result<()> {
        self.c().execute("UPDATE approvals SET draft=?2 WHERE id=?1", params![id, draft.to_string()])?;
        Ok(())
    }

    /// Your edits, while it's still pending, and the card's text with them. False if it isn't pending any more.
    pub fn approval_edit(&self, id: i64, draft: &serde_json::Value, summary: &str) -> Result<bool> {
        let c = self.c();
        Self::expire_stale(&c)?;
        Ok(c.execute("UPDATE approvals SET draft=?2, summary=?3 WHERE id=?1 AND status='pending' AND draft IS NOT NULL", params![id, draft.to_string(), summary])? > 0)
    }

    /// Why you said no (before denying it).
    pub fn approval_set_reason(&self, id: i64, reason: &str) -> Result<()> {
        self.c().execute("UPDATE approvals SET reason=?2 WHERE id=?1 AND status='pending'", params![id, reason])?;
        Ok(())
    }

    /// The pending ask (not a take-over) whose card in `chat` is the message `card`, for a reply to it (the newest if
    /// several). Discord's cards are kept as "channel/message", a Slack card posted in a thread as "thread/card": only
    /// the card's own id finds it. Slack threads don't nest, so a message in the thread a card sits in is chat (it may
    /// be "go ahead", or steering), not an answer to the card.
    pub fn approval_by_card(&self, chat: i64, card: &str) -> Result<Option<i64>> {
        let c = self.c();
        Self::expire_stale(&c)?;
        Ok(c.query_row(
            "SELECT id FROM approvals WHERE status='pending' AND kind != 'takeover' AND (
               chat_id=?1 AND (card_ref=?2 OR card_ref LIKE '%/' || ?2)
               OR mirror_chat=?1 AND (mirror_ref=?2 OR mirror_ref LIKE '%/' || ?2))
             ORDER BY id DESC LIMIT 1",
            params![chat, card],
            |r| r.get(0),
        )
        .optional()?)
    }

    /// Park an approval for an unattended run: the call's arguments are kept so it can run once approved.
    /// Keep a call to run once approved, and whether the run that asked had read outside content.
    pub fn approval_park(&self, id: i64, args: &str, tainted: bool) -> Result<()> {
        self.c().execute("UPDATE approvals SET parked_args=?2, tainted=?3 WHERE id=?1", params![id, args, tainted])?;
        Ok(())
    }

    /// The routine was deleted: the asks its runs (and tasks they handed over) left waiting go with it, so approving one
    /// later can't do what the routine no longer should, nor book it again. Closed as run out, kept out of the inbox's
    /// missed list. Not a one-off that finished: its asks stay answerable (that's routine_done, not a delete).
    pub(super) fn approvals_drop_for_routine(tx: &rusqlite::Transaction<'_>, routine: i64) -> Result<usize> {
        Self::drop_waiting(
            tx,
            "run_id IN (SELECT id FROM runs WHERE routine_id=?1)
             OR run_id IN (SELECT h.id FROM runs h JOIN runs p ON p.id = h.parent_run WHERE p.routine_id=?1)
             OR (tool='computer_handoff' AND parked_args IS NOT NULL AND json_valid(parked_args) AND json_extract(parked_args, '$.routine')=?1)",
            routine,
        )
    }

    /// The goal was paused, finished or removed: what its runs and handed-over tasks left waiting in the inbox goes, so
    /// it can't go on through an old card. (A plain ask in a conversation with you isn't the goal's work: it stays.)
    pub(super) fn approvals_drop_for_goal(tx: &rusqlite::Transaction<'_>, goal: i64) -> Result<usize> {
        Self::drop_waiting(tx, "parked_args IS NOT NULL AND (goal_id=?1 OR run_id IN (SELECT id FROM runs WHERE goal_id=?1))", goal)
    }

    fn drop_waiting(tx: &rusqlite::Transaction<'_>, cond: &str, p: i64) -> Result<usize> {
        tx.execute(&format!("INSERT OR IGNORE INTO inbox_dismissed(kind, ref) SELECT 'approval', id FROM approvals WHERE status='pending' AND ({cond})"), [p])?;
        Ok(tx.execute(&format!("UPDATE approvals SET status='expired' WHERE status='pending' AND ({cond})"), [p])?)
    }

    /// Older cards have no recorded actor and use the original card's bot and chat.
    pub(crate) fn approval_args(&self, id: i64) -> Result<Option<(String, bool, Option<String>)>> {
        Ok(self.c().query_row(
            "SELECT parked_args, tainted, parked_as FROM approvals WHERE id=?1 AND parked_args IS NOT NULL",
            [id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        ).optional()?)
    }

    /// Approvals that ran out unanswered since `since` (not yet dismissed from the inbox).
    pub fn approvals_missed(&self, since: i64) -> Result<Vec<Approval>> {
        Self::expire_stale(&self.c())?;
        self.approvals_where("status = 'expired' AND chat_id != -1 AND created_at > ?1 AND id NOT IN (SELECT ref FROM inbox_dismissed WHERE kind='approval')", since)
    }

    /// Failed runs since `since` (not yet dismissed from the inbox), newest first: one item per routine's failures in a
    /// row (a routine failing every 15 minutes is one item, with how often and its streak), and results that couldn't be sent.
    pub fn runs_failed(&self, since: i64) -> Result<Vec<Run>> {
        let gone: std::collections::HashSet<i64> = {
            let c = self.c();
            let mut st = c.prepare("SELECT ref FROM inbox_dismissed WHERE kind='run'")?;
            st.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?
        };
        // A routine's failures in a row, and those Mimir paused for failing: the pause (in holds) is their one item.
        let (streaks, paused): (std::collections::HashMap<i64, i64>, std::collections::HashSet<i64>) = {
            let c = self.c();
            let mut st = c.prepare("SELECT key, value FROM settings WHERE key LIKE 'routine-fails:%' OR key LIKE 'hold:failing:%'")?;
            let rows: Vec<(String, String)> = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
            let id = |k: &str, p: &str| k.strip_prefix(p).and_then(|i| i.parse::<i64>().ok());
            (rows.iter().filter_map(|(k, v)| Some((id(k, "routine-fails:")?, v.parse().ok()?))).collect(), rows.iter().filter_map(|(k, _)| id(k, "hold:failing:")).collect())
        };
        let failed = |r: &Run| {
            (r.status == "missed" || r.status == "error" && r.error.as_deref() != Some("Stopped by you") || r.delivered.as_deref().is_some_and(|d| d.starts_with(NOT_SENT)))
                && !r.routine_id.is_some_and(|id| r.status == "error" && paused.contains(&id))
        };
        // A routine's failures, whatever their cause, are one item until it works again (a streak); a usage limit is a
        // wait, not a failure, and is its own.
        let key = |r: &Run| match r.routine_id {
            Some(id) if r.status == "error" && crate::cause(r.error.as_deref().unwrap_or("")) == crate::Cause::Quota => format!("{id}:quota"),
            Some(id) if r.status == "error" => format!("{id}:failed"),
            Some(id) if r.status == "missed" => format!("{id}:missed"),
            Some(id) => format!("{id}:delivery"),
            None => format!("run:{}", r.id),
        };
        let mut out: Vec<Run> = vec![];
        let mut seen: std::collections::HashMap<String, usize> = Default::default();
        // Newest first: the first of each kind stands for the rest. Dismissing it dismisses them all (a new one shows again).
        // A rehearsal's failure was seen where it was run.
        // Picked in SQL first: the inbox asks every few seconds, and what a run was asked can hold a whole document.
        let recent = self.query_runs(
            "r.id IN (SELECT id FROM runs ORDER BY id DESC LIMIT 300) AND r.started_at > ?1 AND r.trigger != 'rehearsal'
             AND (r.status IN ('missed','error') OR substr(r.delivered, 1, length(?2)) = ?2) ORDER BY r.id DESC",
            rusqlite::params![since, NOT_SENT],
        )?;
        for r in recent.into_iter().filter(failed) {
            match seen.get(&key(&r)) {
                Some(&i) => out[i].repeats += i64::from(!gone.contains(&r.id)),
                None => {
                    seen.insert(key(&r), out.len());
                    let streak = r.routine_id.filter(|_| key(&r).ends_with(":failed")).and_then(|id| streaks.get(&id).copied()).unwrap_or(0);
                    let pauses = streak > 0 && r.routine_id.is_some_and(|id| self.routine(id).ok().flatten().is_some_and(|x| !x.for_goal));
                    out.push(Run { streak, pauses, ..r });
                }
            }
        }
        Ok(out.into_iter().filter(|r| !gone.contains(&r.id)).collect())
    }

    /// Pending memory suggestions per chat.
    /// The last `n` weeks up to `now`, oldest first.
    pub fn weeks(&self, chat: i64, n: i64, now: i64) -> Result<Vec<Week>> {
        let c = self.c();
        let scope = format!("chat:{chat}");
        let count = |sql: &str, p: &dyn rusqlite::ToSql, from: i64, to: i64| -> Result<i64> { Ok(c.query_row(sql, params![p, from, to], |r| r.get(0))?) };
        let signals = "SELECT count(*) FROM signals WHERE chat_id=?1 AND ts>=?2 AND ts<?3 AND kind=";
        let sugg = "SELECT count(*) FROM suggestions WHERE scope=?1 AND created_at>=?2 AND created_at<?3 AND status=";
        (0..n)
            .rev()
            .map(|i| {
                let (from, to) = (now - (i + 1) * 7 * 86400, now - i * 7 * 86400);
                Ok(Week {
                    start: from,
                    turns: count("SELECT count(*) FROM messages WHERE chat_id=?1 AND ts>=?2 AND ts<?3 AND role='user'", &chat, from, to)?,
                    corrections: count(&format!("{signals}'correction'"), &chat, from, to)?,
                    stops: count(&format!("{signals}'stopped'"), &chat, from, to)?,
                    denials: count(&format!("{signals}'denied'"), &chat, from, to)?,
                    tool_calls: count("SELECT count(*) FROM tool_calls WHERE chat_id=?1 AND ts>=?2 AND ts<?3", &chat, from, to)?,
                    tool_errors: count("SELECT count(*) FROM tool_calls WHERE chat_id=?1 AND ts>=?2 AND ts<?3 AND ok=0", &chat, from, to)?,
                    accepted: count(&format!("{sugg}'accepted'"), &scope, from, to)?,
                    dismissed: count(&format!("{sugg}'dismissed'"), &scope, from, to)?,
                    repeats: count(&format!("{signals}'repeated'"), &chat, from, to)?,
                    undone: count("SELECT count(*) FROM entries WHERE scope=?1 AND undone_at>=?2 AND undone_at<?3 AND origin IN ('bot','tidy','import')", &scope, from, to)?,
                    forgot: count(
                        &format!("{signals}'correction' AND lower(detail) LIKE '%they replied: %told you%'"),
                        &chat,
                        from,
                        to,
                    )?,
                })
            })
            .collect()
    }

    /// Memories saved after reading outside content and not confirmed yet, per chat: the bots don't use them until then.
    pub fn unconfirmed_counts(&self) -> Result<Vec<(i64, i64)>> {
        let c = self.c();
        let mut st = c.prepare("SELECT scope, count(*) FROM entries WHERE tainted=1 AND invalid=0 AND superseded_by IS NULL GROUP BY scope")?;
        let v: Vec<(String, i64)> = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
        Ok(v.into_iter().filter_map(|(s, n)| Some((s.strip_prefix("chat:")?.parse().ok()?, n))).collect())
    }

    pub fn suggestion_counts(&self) -> Result<Vec<(i64, i64)>> {
        let c = self.c();
        let mut st = c.prepare(
            "SELECT scope, count(*) FROM (SELECT scope FROM suggestions WHERE status='pending' UNION ALL SELECT scope FROM skills WHERE status='proposed') GROUP BY scope",
        )?;
        let v: Vec<(String, i64)> = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
        Ok(v.into_iter().filter_map(|(s, n)| Some((s.strip_prefix("chat:")?.parse().ok()?, n))).collect())
    }

    pub fn inbox_dismiss(&self, kind: &str, id: i64) -> Result<()> {
        self.c().execute("INSERT OR IGNORE INTO inbox_dismissed(kind, ref) VALUES (?1,?2)", params![kind, id])?;
        Ok(())
    }

    /// Tool (and site) pairs whose plain asks were allowed at least `min` times since `since` and never denied then (any
    /// card for the pair, after outside content too). Only `rule` asks
    /// count, so never one after outside content, an email, a new bot or a saved login (those have their own kinds).
    pub fn approvals_allowed_often(&self, since: i64, min: i64) -> Result<Vec<AllowedOften>> {
        let c = self.c();
        // SQLite fills the bare bot_id from the row max(id) picked: the newest card's bot.
        let mut st = c.prepare(
            "SELECT tool, site, sum(kind = 'rule' AND status = 'approved') AS n, bot_id, max(id) FROM approvals WHERE created_at > ?1
             GROUP BY tool, site HAVING n >= ?2 AND sum(status = 'denied') = 0 ORDER BY n DESC",
        )?;
        let v = st.query_map(params![since, min], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?.collect::<Result<_, _>>()?;
        Ok(v)
    }

    /// Just the outstanding IDs for browser notifications. Also sees approvals created by CLI helpers.
    pub fn push_approvals(&self) -> Result<Vec<(i64, i64)>> {
        let c = self.c();
        let mut st = c.prepare("SELECT id, created_at FROM approvals WHERE status='pending' AND kind!='signing' AND expires_at>?1 AND chat_id!=?2")?;
        Ok(st.query_map([now(), crate::INCOGNITO_CHAT], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?)
    }

    pub fn approvals_pending(&self) -> Result<Vec<Approval>> {
        Self::expire_stale(&self.c())?;
        self.approvals_where("status = 'pending' AND kind != 'signing' AND ?1 = ?1", 0)
    }

    /// This bot's pending Telegram approvals that haven't been sent as a card yet.
    pub fn approvals_to_notify(&self, bot: i64) -> Result<Vec<Approval>> {
        self.approvals_where("status = 'pending' AND notified = 0 AND chat_id NOT IN (0, -1) AND bot_id = ?1", bot)
    }

    /// The card was sent (`card_ref`: its message, if the channel said).
    pub fn approval_mark_notified(&self, id: i64, card_ref: Option<&str>) -> Result<()> {
        self.c().execute("UPDATE approvals SET notified=1, card_ref=?2 WHERE id=?1", params![id, card_ref])?;
        Ok(())
    }

    /// Its card reached the person: on a chat app (`where`: telegram, slack…).
    pub fn approval_shown(&self, id: i64, place: &str) -> Result<()> {
        self.c().execute("UPDATE approvals SET delivery='shown:' || ?2 WHERE id=?1", params![id, place])?;
        Ok(())
    }

    /// Its card couldn't be sent (kept unless something showed it since).
    pub fn approval_send_failed(&self, id: i64, error: &str) -> Result<()> {
        self.c().execute("UPDATE approvals SET delivery='failed:' || ?2 WHERE id=?1 AND (delivery IS NULL OR delivery LIKE 'failed:%')", params![id, error])?;
        Ok(())
    }

    /// The app (window, web page, menu bar or tray) listed what's pending: each is shown, unless a card already was. A
    /// card that failed is still told (`shown:app; card failed:…`), so the app can say so.
    pub fn approvals_shown_in_app(&self) -> Result<()> {
        self.c().execute(
            "UPDATE approvals SET delivery = CASE WHEN delivery LIKE 'failed:%' THEN 'shown:app; card ' || delivery ELSE 'shown:app' END
             WHERE status='pending' AND (delivery IS NULL OR delivery LIKE 'failed:%')",
            [],
        )?;
        Ok(())
    }

    /// This bot's cards whose approval was decided elsewhere (app, tray, CLI) or ran out: (approval, card message).
    pub fn approvals_to_close(&self, bot: i64) -> Result<Vec<(Approval, String)>> {
        Self::expire_stale(&self.c())?;
        let list = self.approvals_where("status != 'pending' AND notified = 1 AND card_ref IS NOT NULL AND bot_id = ?1", bot)?;
        let c = self.c();
        let mut out = vec![];
        for a in list {
            let card: String = c.query_row("SELECT card_ref FROM approvals WHERE id=?1", [a.id], |r| r.get(0))?;
            out.push((a, card));
        }
        Ok(out)
    }

    /// The card now shows the outcome; don't edit it again.
    pub fn approval_mark_closed(&self, id: i64) -> Result<()> {
        self.c().execute("UPDATE approvals SET notified=2 WHERE id=?1", [id])?;
        Ok(())
    }

    /// This bot's pending routine asks from other chats (not incognito) not yet sent to the decisions chat `to`.
    pub fn approvals_to_mirror(&self, bot: i64, to: i64) -> Result<Vec<Approval>> {
        self.approvals_where(&format!("status = 'pending' AND parked_args IS NOT NULL AND mirror_chat IS NULL AND chat_id NOT IN (-1, {to}) AND bot_id = ?1"), bot)
    }

    /// The ask was sent to the decisions chat `chat` (`card_ref`: its message, if the channel said).
    pub fn approval_mark_mirrored(&self, id: i64, chat: i64, card_ref: Option<&str>) -> Result<()> {
        self.c().execute("UPDATE approvals SET mirror_chat=?2, mirror_ref=?3 WHERE id=?1", params![id, chat, card_ref])?;
        Ok(())
    }

    /// The decisions chat this ask was also sent to, if any.
    pub fn approval_mirror(&self, id: i64) -> Result<Option<i64>> {
        Ok(self.c().query_row("SELECT mirror_chat FROM approvals WHERE id=?1", [id], |r| r.get(0)).optional()?.flatten())
    }

    /// This bot's decisions-chat cards whose ask was answered elsewhere or ran out: (approval, its chat, card message).
    pub fn mirrors_to_close(&self, bot: i64) -> Result<Vec<(Approval, i64, String)>> {
        Self::expire_stale(&self.c())?;
        let list = self.approvals_where("status != 'pending' AND mirror_ref IS NOT NULL AND bot_id = ?1", bot)?;
        let c = self.c();
        let mut out = vec![];
        for a in list {
            let (chat, card) = c.query_row("SELECT mirror_chat, mirror_ref FROM approvals WHERE id=?1", [a.id], |r| Ok((r.get(0)?, r.get(1)?)))?;
            out.push((a, chat, card));
        }
        Ok(out)
    }

    /// The decisions-chat card now shows the outcome; don't edit it again.
    pub fn mirror_mark_closed(&self, id: i64) -> Result<()> {
        self.c().execute("UPDATE approvals SET mirror_ref=NULL WHERE id=?1", [id])?;
        Ok(())
    }
}

/// The settings mark that makes a tool's (or a tool-on-a-site's) allow an "always".
fn always_key(tool: &str, host: Option<&str>) -> String {
    match host {
        Some(h) => format!("always:{tool}@{h}"),
        None => format!("always:{tool}"),
    }
}
