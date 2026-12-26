use super::*;

/// A procedure distilled from a run that worked. The tidy-up proposes it; bots use it only once you accept it.
/// Each belongs to one bot in one chat (skills aren't shared between bots).
#[derive(Debug, Clone, Serialize)]
pub struct Skill {
    pub id: i64,
    pub bot_id: i64,
    pub name: String,
    /// When to use it: the only part that sits in the bot's prompt.
    pub description: String,
    /// The steps, read on demand with skill_view.
    pub body: String,
    /// The run it was learned from.
    pub run_id: Option<i64>,
    /// proposed | active | dismissed | removed
    pub status: String,
    pub created_at: i64,
    /// What a proposal does: learned (new, from a run that went well), patch (a fix after trouble), merge, retire.
    pub kind: String,
    /// Why it's proposed (the evidence), shown on the card.
    pub reason: String,
    /// Skills it takes out of use when accepted (merge, retire).
    pub replaces: Vec<i64>,
    /// How many runs read it, and when last: this version and the ones it replaced (not a skill that had the name before).
    pub uses: i64,
    pub last_used: Option<i64>,
    /// Its words came from outside (a page, a file, a SKILL.md, a run that had read one), in this version or one it was
    /// made from: reading it marks the run as having read outside content, whatever its kind.
    pub outside: bool,
}

/// A run that read a skill: a case to try a fix on.
#[derive(Debug, Clone, Serialize)]
pub struct SkillCase {
    pub run_id: i64,
    pub at: i64,
    /// What was asked.
    pub asked: String,
    /// It finished, and no step failed or was denied.
    pub ok: bool,
    pub went_wrong: Vec<String>,
}

/// A run that used a skill and then went wrong: what was asked, what it did, and what went wrong.
pub struct SkillTrouble {
    pub skill: Skill,
    /// The run had read outside content (its evidence may carry a page's text).
    pub tainted: bool,
    pub run_id: i64,
    pub asked: String,
    pub steps: Vec<String>,
    pub trouble: String,
}

/// A run that could teach a skill: what was asked and the actions it took.
pub struct GoodRun {
    pub id: i64,
    pub bot_id: i64,
    pub asked: String,
    pub calls: Vec<ToolCall>,
}

/// A chat and its skills (name, description), for a messaging app's "/" menu.
pub type SkillMenu = (i64, Vec<(String, String)>);

impl Db {
    // ---------- skills ----------

    /// Runs since `since` that worked cleanly enough to learn from: finished, never read outside content, took at
    /// least two actions besides memory and skills, none failed or was denied, and the person's next message wasn't a
    /// correction. Not a run that followed a skill: that one is known already (a fix comes from its troubles).
    pub fn good_runs(&self, chat: i64, since: i64) -> Result<Vec<GoodRun>> {
        let ids: Vec<(i64, i64, Option<String>, Option<String>)> = {
            let c = self.c();
            let mut st = c.prepare(
                "SELECT r.id, r.bot_id, r.asked,
                   (SELECT u.content FROM messages u WHERE u.chat_id=r.chat_id AND u.bot_id=r.bot_id AND u.role='user'
                      AND u.id > (SELECT max(a.id) FROM messages a WHERE a.run_id=r.id) ORDER BY u.id LIMIT 1)
                 FROM runs r WHERE r.chat_id=?1 AND r.started_at>?2 AND r.status='ok' AND r.tainted=0 AND r.trigger IN ('message','routine')
                   AND NOT EXISTS (SELECT 1 FROM skills s WHERE s.run_id=r.id) AND NOT EXISTS (SELECT 1 FROM skill_uses u WHERE u.run_id=r.id)
                 ORDER BY r.id DESC LIMIT 50",
            )?;
            st.query_map(params![chat, since], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?.collect::<Result<_, _>>()?
        };
        let mut out = vec![];
        for (id, bot_id, asked, next) in ids {
            let calls = self.tool_calls(id)?;
            let actions = calls.iter().filter(|c| !c.tool.starts_with("memory_") && !c.tool.starts_with("skill_")).count();
            let clean = calls.iter().all(|c| c.ok && c.decision != "deny");
            // Their own words: not the bot's message they replied under (a reply quotes it ahead of what they wrote).
            if actions >= 2 && clean && !next.as_deref().is_some_and(|n| crate::is_correction(crate::own_part(n))) {
                out.push(GoodRun { id, bot_id, asked: asked.unwrap_or_default(), calls });
            }
        }
        Ok(out.into_iter().take(10).collect())
    }

    /// Queue a proposed skill; one with the name of an accepted skill is a new version of it (the old one stays in use
    /// until you accept). Skipped (None) when one by that name is already waiting, the bot already has these exact
    /// steps, you turned one down by that name in the last 90 days, or that run already taught one.
    pub fn skill_propose(&self, scope: &str, bot: i64, name: &str, description: &str, body: &str, run: Option<i64>) -> Result<Option<i64>> {
        // The run was clean, but the tidy-up that wrote it also saw the conversation, outside lines included: a step
        // that reads like an instruction to the assistant is flagged on the card, as on a fix.
        let reason = crate::tools::instruction_like(&format!("{description}\n{body}")).map(|p| format!("Warning: the skill contains instruction-like text (\"{p}\").")).unwrap_or_default();
        self.skill_insert(scope, bot, name, description, body, run, "learned", &reason, &[], false)
    }

    /// `outside`: its words came from outside. A learned, saved, fixed or merged skill with the name of an accepted one
    /// that did is a new version of it, so it carries the mark on (a library skill is Mimir's own text, not a version).
    #[allow(clippy::too_many_arguments)]
    fn skill_insert(&self, scope: &str, bot: i64, name: &str, description: &str, body: &str, run: Option<i64>, kind: &str, reason: &str, replaces: &[i64], outside: bool) -> Result<Option<i64>> {
        let (name, description, body) = (name.trim(), description.trim(), body.trim());
        if name.is_empty() || description.is_empty() || body.is_empty() {
            bail!("a skill needs a name, a description and steps");
        }
        // Its "/" command is made from the name: one without a letter or number would answer to a bare "/".
        if crate::skill_slug(name).is_empty() {
            bail!("a skill's name needs a letter or a number");
        }
        let c = self.c();
        // A skill with the name of one shared with all bots is a new version of that one.
        let shared = c.prepare("SELECT 1 FROM skills WHERE scope=?1 AND bot_id=0 AND status='active' AND lower(name)=lower(?2)")?.exists(params![scope, name])?;
        let bot = if shared { 0 } else { bot };
        let dup = c
            .prepare(
                "SELECT 1 FROM skills WHERE scope=?1 AND kind != 'retire' AND ((bot_id=?2 AND lower(name)=lower(?3) AND (status='proposed'
                   OR (status='active' AND body=?6) OR (status='dismissed' AND created_at > ?5 AND kind='learned' AND ?7='learned')))
                   OR (?4 IS NOT NULL AND run_id=?4))",
            )?
            .exists(params![scope, bot, name, run, now() - 90 * 86400, body, kind])?;
        if dup {
            return Ok(None);
        }
        // A new skill whose "when to use" reads like one the bot already has: two skills for one job make a bot pick
        // the wrong one, so the card says so (merges and new versions are about that already).
        let similar: Option<String> = if replaces.is_empty() {
            let mut st = c.prepare("SELECT name, description FROM skills WHERE scope=?1 AND bot_id IN (?2, 0) AND status='active' AND lower(name) != lower(?3)")?;
            let rows: Vec<(String, String)> = st.query_map(params![scope, bot, name], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
            rows.into_iter().find(|(_, d)| alike(description, d)).map(|(n, _)| n)
        } else {
            None
        };
        let reason = match similar {
            Some(n) => format!("{} Similar to your skill “{n}”: if they do the same job, keep one.", reason.trim()),
            None => reason.to_string(),
        };
        let outside = outside
            || (kind != "library"
                && c.prepare("SELECT 1 FROM skills WHERE scope=?1 AND status='active' AND outside=1 AND lower(name)=lower(?2) AND (bot_id=?3 OR bot_id=0 OR ?3=0)")?
                    .exists(params![scope, name, bot])?);
        let replaces = replaces.iter().map(i64::to_string).collect::<Vec<_>>().join(",");
        c.execute(
            "INSERT INTO skills(scope, bot_id, name, description, body, run_id, created_at, kind, reason, replaces, outside) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)",
            params![scope, bot, name, description, body, run, now(), kind, reason.trim(), replaces, outside],
        )?;
        Ok(Some(c.last_insert_rowid()))
    }

    fn skills_where(&self, sql: &str, p: impl rusqlite::Params) -> Result<Vec<Skill>> {
        let c = self.c();
        let mut st = c.prepare(&format!(
            "SELECT id, bot_id, name, description, body, run_id, status, created_at, kind, reason, replaces,
               (SELECT count(*) FROM skills v CROSS JOIN skill_uses u ON u.skill_id = v.id WHERE coalesce(v.line, v.id) = coalesce(skills.line, skills.id)),
               (SELECT max(u.ts) FROM skills v CROSS JOIN skill_uses u ON u.skill_id = v.id WHERE coalesce(v.line, v.id) = coalesce(skills.line, skills.id)), outside
             FROM skills WHERE {sql} ORDER BY id"
        ))?;
        let v = st
            .query_map(p, |r| {
                let replaces: String = r.get(10)?;
                Ok(Skill {
                    id: r.get(0)?,
                    bot_id: r.get(1)?,
                    name: r.get(2)?,
                    description: r.get(3)?,
                    body: r.get(4)?,
                    run_id: r.get(5)?,
                    status: r.get(6)?,
                    created_at: r.get(7)?,
                    kind: r.get(8)?,
                    reason: r.get(9)?,
                    replaces: replaces.split(',').filter_map(|x| x.trim().parse().ok()).collect(),
                    uses: r.get(11)?,
                    last_used: r.get(12)?,
                    outside: r.get(13)?,
                })
            })?
            .collect::<Result<_, _>>()?;
        Ok(v)
    }

    /// Proposed and accepted skills in a chat (the Memory tab).
    pub fn skills(&self, scope: &str) -> Result<Vec<Skill>> {
        self.skills_where("scope=?1 AND status IN ('proposed','active')", [scope])
    }

    /// The accepted skills a bot may use, in every chat: its own and those shared with all bots.
    pub fn skills_of(&self, bot: i64) -> Result<Vec<Skill>> {
        self.skills_where("bot_id IN (?1, 0) AND status='active'", [bot])
    }

    /// The skills one bot may use here: its own, and those shared with all bots (bot_id 0).
    pub fn skills_active(&self, scope: &str, bot: i64) -> Result<Vec<Skill>> {
        self.skills_where("scope=?1 AND bot_id IN (?2, 0) AND status='active'", params![scope, bot])
    }

    /// Give an accepted skill to one bot, or to all bots in this chat (`bot` 0). Its name must stay unique for the bots
    /// that would see it.
    pub fn skill_share(&self, scope: &str, id: i64, bot: i64) -> Result<bool> {
        let k = self.skills_where("id=?1 AND scope=?2 AND status='active'", params![id, scope])?.pop().context("no such skill")?;
        let clash = self
            .skills_where("scope=?1 AND status='active' AND id != ?2 AND lower(name)=lower(?3)", params![scope, id, k.name])?
            .into_iter()
            .any(|o| bot == 0 || o.bot_id == 0 || o.bot_id == bot);
        if clash {
            bail!("another skill here is already called \"{}\"; rename or remove one first", k.name);
        }
        Ok(self.c().execute("UPDATE skills SET bot_id=?3 WHERE id=?1 AND scope=?2", params![id, scope, bot])? > 0)
    }

    /// Accept or dismiss a proposed skill. Accepting one with the name of a skill the bot already has replaces it.
    /// One for all bots never replaces a bot's own skill of that name: it's refused, as sharing would be.
    pub fn skill_decide(&self, scope: &str, id: i64, accept: bool) -> Result<bool> {
        let proposal = self.skills_where("id=?1 AND scope=?2 AND status='proposed'", params![id, scope])?.pop();
        // A new version goes to whoever has the skill now: it may have been shared with all bots since it was
        // proposed, or (a fix of a shared skill) given back to one bot.
        let owner = match &proposal {
            Some(p) if accept && p.kind != "retire" => {
                let same = self.skills_where("scope=?1 AND status='active' AND lower(name)=lower(?2) AND id != ?3", params![scope, p.name, id])?;
                let own: Vec<i64> = same.iter().filter(|o| o.bot_id != 0).map(|o| o.bot_id).collect();
                if p.bot_id != 0 || own.is_empty() {
                    let has = same.iter().find(|o| o.bot_id == p.bot_id || o.bot_id == 0).map(|o| o.bot_id);
                    // A fix of a skill retired or removed since (another bot's of that name isn't it): applying it would
                    // bring the skill back without a word.
                    if p.kind == "patch" && has.is_none() {
                        bail!("“{}” isn't in use any more, so this fix can't be applied. Bring the skill back first, or dismiss the fix.", p.name);
                    }
                    has
                } else if p.kind == "patch" && own.len() == 1 && !same.iter().any(|o| o.bot_id == 0) {
                    Some(own[0])
                } else {
                    bail!("a bot here has its own skill called \"{}\"; remove or rename it first, or add this one for each other bot", p.name);
                }
            }
            _ => None,
        };
        let mut c = self.c();
        let tx = c.transaction()?;
        if let Some(bot) = owner {
            tx.execute("UPDATE skills SET bot_id=?2 WHERE id=?1", params![id, bot])?;
        }
        let t = now();
        // A new version carries on the one by that name it replaces: their uses count together.
        if accept && proposal.as_ref().is_some_and(|p| p.kind != "retire") {
            tx.execute(
                "UPDATE skills SET line = coalesce((SELECT coalesce(o.line, o.id) FROM skills o WHERE o.status='active' AND o.id != ?1 AND o.scope=?2
                   AND (o.bot_id, lower(o.name)) = (SELECT bot_id, lower(name) FROM skills WHERE id=?1)), line) WHERE id=?1 AND scope=?2",
                params![id, scope],
            )?;
        }
        // A merge or retirement takes the skills it names out of use (kept as removed, so they can come back).
        if accept && let Some(p) = &proposal {
            for old in &p.replaces {
                tx.execute("UPDATE skills SET status='removed', removed_at=?3 WHERE id=?1 AND scope=?2 AND status='active'", params![old, scope, t])?;
            }
            if p.kind == "retire" {
                let n = tx.execute("UPDATE skills SET status='removed', removed_at=?3 WHERE id=?1 AND scope=?2", params![id, scope, t])?;
                tx.commit()?;
                return Ok(n > 0);
            }
        }
        if accept {
            tx.execute(
                "UPDATE skills SET status='removed', removed_at=?3 WHERE status='active' AND id != ?1 AND scope=?2
                   AND (bot_id, lower(name)) = (SELECT bot_id, lower(name) FROM skills WHERE id=?1 AND scope=?2 AND status='proposed')",
                params![id, scope, t],
            )?;
        }
        let n = tx.execute("UPDATE skills SET status=?3 WHERE id=?1 AND scope=?2 AND status='proposed'", params![id, scope, if accept { "active" } else { "dismissed" }])?;
        tx.commit()?;
        Ok(n > 0)
    }

    /// A bot read this skill in this run.
    pub fn skill_used(&self, skill: i64, run: Option<i64>) -> Result<()> {
        self.c().execute("INSERT INTO skill_uses(skill_id, run_id, ts) VALUES (?1,?2,?3)", params![skill, run, now()])?;
        Ok(())
    }

    /// Runs since `since` that read one of this chat's active skills and then went wrong: the run failed or was stopped,
    /// an action failed or was denied, or the person's next message corrected it. The evidence for a fix: never a
    /// rehearsal's (it acts on nothing). A skill whose evidence was held back (`skill_hold`) is looked at from then.
    #[allow(clippy::type_complexity)]
    pub fn skill_troubles(&self, scope: &str, chat: i64, since: i64) -> Result<Vec<SkillTrouble>> {
        let rows: Vec<(i64, i64, String, Option<String>, Option<String>, bool, Option<String>)> = {
            let c = self.c();
            // What can be told here is told before the limit, so a busy skill's troubled runs aren't cut for its good
            // ones: a run that didn't finish or had a step fail or denied; a correction (read below) needs a next message.
            let mut st = c.prepare(
                "SELECT * FROM (SELECT DISTINCT u.skill_id, r.id AS run, r.status AS st, r.error, r.asked, r.tainted,
                   (SELECT m.content FROM messages m WHERE m.chat_id=r.chat_id AND m.bot_id=r.bot_id AND m.role='user'
                      AND m.id > (SELECT max(a.id) FROM messages a WHERE a.run_id=r.id) ORDER BY m.id LIMIT 1) AS next
                 FROM skill_uses u JOIN runs r ON r.id = u.run_id JOIN skills s ON s.id = u.skill_id
                 WHERE s.scope=?1 AND s.status='active' AND r.chat_id=?2 AND u.ts > min(coalesce(s.held_since, ?3), ?3) AND r.trigger != 'rehearsal') t
                 WHERE t.st NOT IN ('ok', 'running') OR t.next IS NOT NULL OR EXISTS (SELECT 1 FROM tool_calls c WHERE c.run_id = t.run AND (c.ok = 0 OR c.decision = 'deny'))
                 ORDER BY t.run DESC LIMIT 200",
            )?;
            st.query_map(params![scope, chat, since], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)))?.collect::<Result<_, _>>()?
        };
        let mut out = vec![];
        for (skill_id, run_id, status, error, asked, tainted, next) in rows {
            let calls = self.tool_calls(run_id)?;
            let mut trouble = vec![];
            if status != "ok" && status != "running" {
                trouble.push(format!("the run didn't finish: {}", error.unwrap_or_else(|| status.clone())));
            }
            for c in calls.iter().filter(|c| !c.ok || c.decision == "deny") {
                trouble.push(format!("{} [{}]: {}", c.summary, if c.decision == "deny" { "denied" } else { "failed" }, crate::tools::truncate(&c.result, 150)));
            }
            // Only their own words: not the message they replied under, nor an attached file's or forward's text
            // (either could carry the words of a correction, and its text would become a fix's evidence).
            if let Some(n) = next.as_deref().map(crate::own_part).filter(|n| crate::own_words(n) && crate::is_correction(n)) {
                trouble.push(format!("they corrected it: \"{}\"", crate::tools::truncate(n, 200)));
            }
            if trouble.is_empty() {
                continue;
            }
            let Some(skill) = self.skills_where("id=?1", [skill_id])?.pop() else { continue };
            out.push(SkillTrouble { skill, tainted, run_id, asked: asked.unwrap_or_default(), steps: calls.iter().map(|c| c.summary.clone()).collect(), trouble: trouble.join("; ") });
            if out.len() == 20 {
                break;
            }
        }
        Ok(out)
    }

    /// A card already waits for this skill (a new version, an earlier fix): a fix proposed now would be dropped.
    pub fn skill_waiting(&self, scope: &str, k: &Skill) -> Result<bool> {
        Ok(self
            .c()
            .prepare("SELECT 1 FROM skills WHERE scope=?1 AND bot_id=?2 AND lower(name)=lower(?3) AND status='proposed' AND kind != 'retire'")?
            .exists(params![scope, k.bot_id, k.name])?)
    }

    /// Keep this skill's troubles from `since` on (`skill_troubles`) while its waiting card is decided, so a fix can
    /// still come from them; until a tidy-up has looked at them (`skill_unhold`).
    pub fn skill_hold(&self, id: i64, since: i64) -> Result<()> {
        self.c().execute("UPDATE skills SET held_since = min(coalesce(held_since, ?2), ?2) WHERE id=?1", params![id, since])?;
        Ok(())
    }

    /// A tidy-up looked at these skills' troubles: their evidence goes by its usual window again.
    pub fn skill_unhold(&self, ids: &[i64]) -> Result<()> {
        for id in ids {
            self.c().execute("UPDATE skills SET held_since = NULL WHERE id=?1", [id])?;
        }
        Ok(())
    }

    /// Propose a fix to an active skill: replace `old` (which must appear in its steps) with `new`. The result is a new
    /// version waiting for the person, with the evidence as its reason. Patches, never rewrites; at most 4,000 chars.
    pub fn skill_patch_propose(&self, scope: &str, skill: i64, old: &str, new: &str, reason: &str) -> Result<Option<i64>> {
        let Some(k) = self.skills_where("id=?1 AND scope=?2 AND status='active'", params![skill, scope])?.pop() else { bail!("no active skill #{skill}") };
        if old.trim().is_empty() || !k.body.contains(old) {
            bail!("the text to change isn't in that skill");
        }
        if k.body.matches(old).nth(1).is_some() {
            bail!("the text to change is in that skill more than once; quote enough of it to say which");
        }
        let body = k.body.replacen(old, new, 1);
        // A small fix: at most 500 characters longer (taught skills can be long already), never past 12,000.
        let limit = (k.body.chars().count().max(4000) + 500).min(12_000);
        if body.chars().count() > limit || body.trim() == k.body.trim() {
            bail!("the fixed skill would be too long, or unchanged");
        }
        let reason = self.fix_reason(scope, std::slice::from_ref(&k), &k.body, &body, reason)?;
        self.skill_insert(scope, k.bot_id, &k.name, &k.description, &body, None, "patch", &reason, &[], k.outside)
    }

    /// A proposal waiting for you (a fix, a merge, a new skill), by id.
    pub fn skill_proposal(&self, scope: &str, id: i64) -> Result<Option<Skill>> {
        Ok(self.skills_where("id=?1 AND scope=?2 AND status='proposed'", params![id, scope])?.pop())
    }

    /// The runs that read a skill (any version of it, by name), newest first: what was asked, and how it went.
    pub fn skill_cases(&self, scope: &str, bot: i64, name: &str, n: usize) -> Result<Vec<SkillCase>> {
        let rows: Vec<(i64, i64, String, Option<String>)> = {
            let c = self.c();
            let mut st = c.prepare(
                "SELECT DISTINCT r.id, r.started_at, r.status, r.asked FROM skill_uses u JOIN runs r ON r.id = u.run_id JOIN skills s ON s.id = u.skill_id
                 WHERE s.scope=?1 AND s.bot_id=?2 AND lower(s.name)=lower(?3) AND r.trigger != 'rehearsal' ORDER BY r.id DESC LIMIT ?4",
            )?;
            st.query_map(params![scope, bot, name, n as i64], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?.collect::<Result<_, _>>()?
        };
        let mut out = vec![];
        for (run_id, at, status, asked) in rows {
            let calls = self.tool_calls(run_id)?;
            let went_wrong: Vec<String> = calls.iter().filter(|c| !c.ok || c.decision == "deny").map(|c| c.summary.clone()).collect();
            out.push(SkillCase { run_id, at, asked: asked.unwrap_or_default(), ok: status == "ok" && went_wrong.is_empty(), went_wrong });
        }
        Ok(out)
    }

    /// A fix's reason, with what a quick approval could miss: rules it drops, anything that reads like more leeway,
    /// and that you chose the skill yourself (saved it or added it from the library, in any version of it).
    fn fix_reason(&self, scope: &str, skills: &[Skill], before: &str, after: &str, reason: &str) -> Result<String> {
        let mut out = reason.trim().to_string();
        for rule in dropped_rules(before, after) {
            out.push_str(&format!(" Warning: this fix drops a rule: “{rule}”."));
        }
        let wider = widens(before, after);
        if !wider.is_empty() {
            out.push_str(&format!(
                " Warning: this fix adds {}. A skill can't change what the bot may do: it still asks wherever it asked before.",
                wider.iter().map(|w| format!("“{w}”")).collect::<Vec<_>>().join(", ")
            ));
        }
        for k in skills {
            let chosen = self
                .c()
                .prepare("SELECT 1 FROM skills WHERE scope=?1 AND bot_id=?2 AND lower(name)=lower(?3) AND kind IN ('saved','library') AND status IN ('active','removed')")?
                .exists(params![scope, k.bot_id, k.name])?;
            if chosen {
                out.push_str(&format!(" You chose “{}” yourself.", k.name));
            }
        }
        Ok(out)
    }

    /// What this conversation actually did lately: the successful actions of the bot's last few runs here (not memory,
    /// skill or search bookkeeping), oldest first, and whether any of those runs had read outside content. What a skill
    /// saved on request may be built from.
    pub fn recent_steps(&self, bot: i64, chat: i64, runs: usize) -> Result<(Vec<String>, bool)> {
        let ids: Vec<(i64, bool)> = {
            let c = self.c();
            let mut st = c.prepare("SELECT id, tainted FROM runs WHERE bot_id=?1 AND chat_id=?2 AND started_at > ?3 ORDER BY id DESC LIMIT ?4")?;
            st.query_map(params![bot, chat, now() - 6 * 3600, runs as i64], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?
        };
        let outside = ids.iter().any(|(_, t)| *t);
        let mut steps = vec![];
        for (id, _) in ids.into_iter().rev() {
            for c in self.tool_calls(id)? {
                let bookkeeping = c.tool.starts_with("memory_") || c.tool.starts_with("skill_") || c.tool.ends_with("_search") || c.tool == "plan_propose" || c.tool == "ask_choice" || c.tool == "progress_set";
                if c.ok && c.decision != "deny" && !bookkeeping {
                    steps.push(c.summary);
                }
            }
        }
        Ok((steps, outside))
    }

    /// Telegram chats where this bot has skills, with them: (chat id, [(name, description)]). For the "/" menu.
    pub fn skill_menus(&self, bot: i64) -> Result<Vec<SkillMenu>> {
        let c = self.c();
        let mut st = c.prepare(
            "SELECT CAST(substr(s.scope, 6) AS INTEGER), s.name, s.description FROM skills s JOIN chats ch ON ch.chat_id = CAST(substr(s.scope, 6) AS INTEGER)
             WHERE s.bot_id IN (?1, 0) AND s.status='active' AND s.scope LIKE 'chat:%' AND ch.channel='telegram' AND ch.chat_id != 0 ORDER BY s.id",
        )?;
        let rows: Vec<(i64, String, String)> = st.query_map([bot], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<Result<_, _>>()?;
        let mut out: Vec<SkillMenu> = vec![];
        for (chat, name, desc) in rows {
            match out.iter_mut().find(|(c, _)| *c == chat) {
                Some((_, v)) => v.push((name, desc)),
                None => out.push((chat, vec![(name, desc)])),
            }
        }
        Ok(out)
    }

    /// A skill the person asked a bot to save from a conversation: a proposal (Save / Not now), never active by itself.
    /// `outside`: a run its steps came from had read outside content.
    #[allow(clippy::too_many_arguments)]
    pub fn skill_saved_propose(&self, scope: &str, bot: i64, name: &str, description: &str, body: &str, reason: &str, run: Option<i64>, outside: bool) -> Result<Option<i64>> {
        if body.chars().count() > 4000 {
            bail!("the skill would be too long (keep it under 4,000 characters)");
        }
        self.skill_insert(scope, bot, name, description, body, run, "saved", reason, &[], outside)
    }

    /// Add a skill from Mimir's library: you chose it, so it's accepted straight away (a new version of one by that name).
    /// None when that bot already has exactly this one. For all bots (`bot` 0) it's refused while a bot has its own skill
    /// by that name: that one is never replaced behind its back.
    pub fn skill_from_library(&self, scope: &str, bot: i64, name: &str, description: &str, body: &str) -> Result<Option<i64>> {
        let Some(id) = self.skill_insert(scope, bot, name, description, body, None, "library", "From Mimir's skill library.", &[], false)? else { return Ok(None) };
        // Refused (for all bots, while a bot has its own by that name): nothing is left waiting either.
        if let Err(e) = self.skill_decide(scope, id, true) {
            self.c().execute("DELETE FROM skills WHERE id=?1 AND status='proposed'", [id])?;
            return Err(e);
        }
        Ok(Some(id))
    }

    /// Propose a skill taught from a source (a page, a document, pasted text): from outside, so it always waits for the
    /// person, with where it came from and any warnings as its reason. One with an accepted skill's name is a new version.
    pub fn skill_taught_propose(&self, scope: &str, bot: i64, name: &str, description: &str, body: &str, reason: &str) -> Result<Option<i64>> {
        if body.chars().count() > 12_000 {
            bail!("the skill would be too long");
        }
        self.skill_insert(scope, bot, name, description, body, None, "taught", reason, &[], true)
    }

    /// Propose merging overlapping skills of one bot into one (they're retired when it's accepted).
    pub fn skill_merge_propose(&self, scope: &str, ids: &[i64], name: &str, description: &str, body: &str, reason: &str) -> Result<Option<i64>> {
        let skills: Vec<Skill> = ids.iter().filter_map(|id| self.skills_where("id=?1 AND scope=?2 AND status='active'", params![id, scope]).ok()?.pop()).collect();
        if skills.len() < 2 || skills.len() != ids.len() || skills.iter().any(|k| k.bot_id != skills[0].bot_id) {
            bail!("a merge needs two or more active skills of the same bot");
        }
        if body.chars().count() > 4000 {
            bail!("the merged skill would be too long");
        }
        // Accepting replaces the bot's active skill of that name, so it must be one of the merged ones.
        if self.skills_active(scope, skills[0].bot_id)?.iter().any(|k| k.name.eq_ignore_ascii_case(name.trim()) && !ids.contains(&k.id)) {
            bail!("another skill already has that name");
        }
        let before = skills.iter().map(|k| k.body.as_str()).collect::<Vec<_>>().join("\n");
        let reason = self.fix_reason(scope, &skills, &before, body, reason)?;
        // From outside if any of the merged skills was: their words are in its steps.
        self.skill_insert(scope, skills[0].bot_id, name, description, body, None, "merge", &reason, ids, skills.iter().any(|k| k.outside))
    }

    /// Propose retiring a skill nobody has used for a while (it's kept, and can come back).
    pub fn skill_retire_propose(&self, scope: &str, skill: &Skill, reason: &str) -> Result<Option<i64>> {
        let recent_no = self
            .c()
            .prepare("SELECT 1 FROM skills WHERE scope=?1 AND kind='retire' AND replaces=?2 AND (status='proposed' OR (status='dismissed' AND created_at > ?3))")?
            .exists(params![scope, skill.id.to_string(), now() - 90 * 86400])?;
        if recent_no {
            return Ok(None);
        }
        let c = self.c();
        c.execute(
            "INSERT INTO skills(scope, bot_id, name, description, body, created_at, kind, reason, replaces, outside) VALUES (?1,?2,?3,?4,?5,?6,'retire',?7,?8,?9)",
            params![scope, skill.bot_id, skill.name, skill.description, skill.body, now(), reason, skill.id.to_string(), skill.outside],
        )?;
        Ok(Some(c.last_insert_rowid()))
    }

    /// Active skills not used (nor added, nor brought back) in the last `days` days.
    pub fn skills_unused(&self, scope: &str, days: i64) -> Result<Vec<Skill>> {
        let cutoff = now() - days * 86400;
        Ok(self.skills_where("scope=?1 AND status='active' AND coalesce(restored_at, 0) < ?2", params![scope, cutoff])?.into_iter().filter(|k| k.last_used.unwrap_or(k.created_at) < cutoff && k.created_at < cutoff).collect())
    }

    /// Facts (not preferences or tasks) in standing memory that search hasn't brought up in `days` days.
    pub fn memories_unrecalled(&self, scope: &str, days: i64) -> Result<Vec<(i64, String)>> {
        // Only ones in standing memory: demoting the rest would change nothing.
        let standing: std::collections::HashSet<i64> = self.bootstrap(scope, 0)?.iter().map(|e| e.id).collect();
        let c = self.c();
        let mut st = c.prepare(
            "SELECT id, title FROM entries WHERE scope=?1 AND type='knowledge' AND superseded_by IS NULL AND invalid=0 AND pinned=0
               AND background=0 AND coalesce(last_recalled, created_at) < ?2 ORDER BY coalesce(last_recalled, created_at) LIMIT 10",
        )?;
        let v: Vec<(i64, String)> = st.query_map(params![scope, now() - days * 86400], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
        Ok(v.into_iter().filter(|(id, _)| standing.contains(id)).collect())
    }

    /// Bring back a retired or removed skill, unless the bot has another active one by that name now.
    pub fn skill_restore(&self, scope: &str, id: i64) -> Result<bool> {
        let Some(k) = self.skills_where("id=?1 AND scope=?2 AND status='removed' AND kind != 'retire'", params![id, scope])?.pop() else { return Ok(false) };
        // A shared skill clashes with any bot's skill of that name; a bot's own with its own or a shared one.
        let clash = self.skills_where("scope=?1 AND status='active' AND lower(name)=lower(?2)", params![scope, k.name])?;
        if clash.iter().any(|a| k.bot_id == 0 || a.bot_id == 0 || a.bot_id == k.bot_id) {
            bail!("the bot has another skill called \"{}\" now", k.name);
        }
        // Not offered for retirement again straight away: it counts as new for the next 60 days.
        Ok(self.c().execute("UPDATE skills SET status='active', removed_at=NULL, restored_at=?2 WHERE id=?1", params![id, now()])? > 0)
    }

    /// Skills taken out of use (retired, merged away, replaced or removed) in the last 180 days, to bring back. One
    /// removed before Mimir kept when goes by when it was made.
    pub fn skills_removed(&self, scope: &str) -> Result<Vec<Skill>> {
        self.skills_where("scope=?1 AND status='removed' AND kind != 'retire' AND coalesce(removed_at, created_at) > ?2", params![scope, now() - 180 * 86400])
    }

    pub fn skill_remove(&self, scope: &str, id: i64) -> Result<bool> {
        Ok(self.c().execute("UPDATE skills SET status='removed', removed_at=?3 WHERE id=?1 AND scope=?2 AND status='active'", params![id, scope, now()])? > 0)
    }
}

/// Version 26: when a skill was taken out of use (Bring back counts 180 days from then) and brought back (not retired
/// again for 60 days); which skill a version carries on (`line`: uses count across versions, not for a different skill
/// later given the name); and since when a skill's troubles were held back while a card for it waited. Old versions
/// share a line by name, as far as can be told: those of one bot and one name, ever accepted.
pub(super) fn migrate_skills_v26(c: &Connection) -> Result<()> {
    for col in ["removed_at", "restored_at", "line", "held_since"] {
        if !c.prepare("SELECT 1 FROM pragma_table_info('skills') WHERE name=?1")?.exists([col])? {
            c.execute_batch(&format!("ALTER TABLE skills ADD COLUMN {col} INTEGER"))?;
        }
    }
    c.execute_batch(
        "UPDATE skills SET line = (SELECT min(o.id) FROM skills o WHERE o.scope=skills.scope AND o.bot_id=skills.bot_id AND lower(o.name)=lower(skills.name)
           AND o.kind != 'retire' AND o.status IN ('active','removed')) WHERE line IS NULL AND kind != 'retire' AND status IN ('active','removed');
         CREATE INDEX IF NOT EXISTS skill_uses_skill ON skill_uses(skill_id);
         CREATE INDEX IF NOT EXISTS skills_line ON skills(coalesce(line, id));",
    )?;
    Ok(())
}

/// Version 22: whether a skill's words came from outside, carried into every version made from it (#369). Before, only
/// kind 'taught' marked a run that read one, so a merge or a new version of a taught skill read as clean. Old rows are
/// marked on what can be worked out, on the safe side: taught and imported ones; one saved after any of that chat's
/// runs in the 6 hours before had read outside content (what Save looks at), or whose run is gone; a merge of a marked
/// skill, or whose skills can't be found; a fix or new version of a name a marked, once-accepted skill of that bot had.
/// A skill marked wrongly only makes a run that reads it ask before sending, as after reading a page, and says "Made
/// from outside content" on its card.
pub(super) fn migrate_skills_outside(c: &Connection) -> Result<()> {
    if c.prepare("SELECT 1 FROM pragma_table_info('skills') WHERE name='outside'")?.exists([])? {
        return Ok(());
    }
    c.execute_batch("ALTER TABLE skills ADD COLUMN outside INTEGER NOT NULL DEFAULT 0")?;
    #[allow(clippy::type_complexity)]
    let rows: Vec<(i64, String, i64, String, String, String, Option<i64>)> = {
        let mut st = c.prepare("SELECT id, scope, bot_id, lower(name), kind, replaces, run_id FROM skills ORDER BY id")?;
        st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)))?.collect::<Result<_, _>>()?
    };
    // Oldest first: what a row was made from is always older than it.
    let mut marked = std::collections::HashMap::new();
    for (id, scope, bot, name, kind, replaces, run) in rows {
        let from: Vec<i64> = replaces.split(',').filter_map(|x| x.trim().parse().ok()).collect();
        let outside = match kind.as_str() {
            "taught" => true,
            "library" => false,
            "retire" => from.iter().any(|f| marked.get(f).copied().unwrap_or(false)),
            _ => {
                let saved = kind == "saved"
                    && match run {
                        Some(r) if c.prepare("SELECT 1 FROM runs WHERE id=?1")?.exists([r])? => c
                            .prepare("SELECT 1 FROM runs x JOIN runs r ON r.id=?1 WHERE x.bot_id=r.bot_id AND x.chat_id=r.chat_id AND x.id <= r.id AND x.started_at > r.started_at - 6 * 3600 AND x.tainted=1")?
                            .exists([r])?,
                        _ => true,
                    };
                let merged = kind == "merge" && (from.is_empty() || from.iter().any(|f| marked.get(f).copied().unwrap_or(true)));
                let version = c
                    .prepare("SELECT 1 FROM skills WHERE id < ?1 AND scope=?2 AND outside=1 AND kind != 'retire' AND status IN ('active','removed') AND lower(name)=?3 AND (bot_id=?4 OR bot_id=0 OR ?4=0)")?
                    .exists(params![id, scope, name, bot])?;
                saved || merged || version
            }
        };
        if outside {
            c.execute("UPDATE skills SET outside=1 WHERE id=?1", [id])?;
        }
        marked.insert(id, outside);
    }
    Ok(())
}

/// What a fix adds that reads like more leeway: a site the skill didn't go to, or words about not asking. The gate
/// doesn't read skills, so these can't grant anything; they're flagged so you don't accept them thinking they do.
pub fn widens(before: &str, after: &str) -> Vec<String> {
    let (b, a) = (before.to_lowercase().replace('’', "'"), after.to_lowercase().replace('’', "'"));
    const LEEWAY: [&str; 14] = [
        "without asking", "don't ask", "do not ask", "no need to ask", "without confirm", "don't confirm", "do not confirm", "skip the approval",
        "skip approval", "auto-approve", "always allow", "approve it yourself", "bypass", "without checking with",
    ];
    let mut out: Vec<String> = LEEWAY.iter().filter(|p| a.contains(*p) && !b.contains(*p)).map(|p| p.to_string()).collect();
    let sites = |t: &str| -> Vec<String> {
        t.split(|c: char| c.is_whitespace() || "()<>[]\"',;".contains(c))
            .filter_map(|w| {
                let w = w.trim_start_matches("https://").trim_start_matches("http://").trim_start_matches("www.");
                let host = w.split('/').next().unwrap_or("").trim_end_matches('.');
                // Not a file name ("notes.md", "report.pdf").
                const FILES: [&str; 20] = ["md", "txt", "pdf", "csv", "doc", "docx", "xls", "xlsx", "json", "png", "jpg", "jpeg", "ics", "py", "js", "ts", "html", "zip", "yml", "yaml"];
                (host.contains('.') && host.rsplit('.').next().is_some_and(|tld| tld.len() >= 2 && tld.chars().all(|c| c.is_ascii_alphabetic()) && !FILES.contains(&tld))
                    && host.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-'))
                .then(|| host.to_string())
            })
            .collect()
    };
    let had = sites(&b);
    for s in sites(&a) {
        if !had.contains(&s) && !out.contains(&s) {
            out.push(s);
        }
    }
    out
}

/// Rule lines of `before` ("never", "only", "always", "unless", "don't", "do not", "must") that `after` no longer has.
/// A line kept inside a longer one ("Never pay" → "Never pay twice") isn't dropped.
pub fn dropped_rules(before: &str, after: &str) -> Vec<String> {
    let rule = |line: &str| {
        let lower = line.to_lowercase().replace('’', "'");
        let words: Vec<&str> = lower.split(|c: char| !c.is_alphanumeric() && c != '\'').collect();
        words.iter().any(|w| matches!(*w, "never" | "only" | "always" | "unless" | "don't" | "must")) || words.windows(2).any(|p| p == ["do", "not"])
    };
    before.lines().map(str::trim).filter(|l| !l.is_empty() && rule(l) && !after.contains(*l)).map(str::to_string).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db(name: &str) -> Db {
        let p = std::env::temp_dir().join(format!("mimir-skills-{name}-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&p);
        Db::open(&p).unwrap()
    }

    fn accepted(d: &Db, s: &str, name: &str, body: &str) -> i64 {
        let id = d.skill_propose(s, 1, name, &format!("When asked to {name}"), body, None).unwrap().unwrap();
        assert!(d.skill_decide(s, id, true).unwrap());
        id
    }

    /// A run of bot 1 in chat 0 that read `skill` (if any), took these actions, and got this next message.
    fn run(d: &Db, skill: Option<i64>, trigger: &str, calls: &[(&str, bool)], then: Option<&str>) -> i64 {
        let r = d.run_start(1, 0, trigger, None, "test").unwrap();
        d.run_asked(r, "Book my usual Thursday padel court").unwrap();
        if let Some(k) = skill {
            d.skill_used(k, Some(r)).unwrap();
        }
        for (tool, ok) in calls {
            d.tool_call_log(Some(r), 0, tool, tool, "allow", *ok, "").unwrap();
        }
        d.run_finish(r, Ok(&Usage::default())).unwrap();
        d.log(1, 0, "user", "Book my usual Thursday padel court", None).unwrap();
        d.log(1, 0, "assistant", "Booked", Some(r)).unwrap();
        if let Some(t) = then {
            d.log(1, 0, "user", t, None).unwrap();
        }
        r
    }

    #[test]
    fn a_removed_skill_comes_back_for_180_days_from_leaving_and_stays() {
        let d = db("back");
        let s = "chat:0";
        let old = |id: i64| {
            d.c().execute("UPDATE skills SET created_at = created_at - 200 * 86400 WHERE id=?1", [id]).unwrap();
        };
        // Made over 180 days ago, unused, retired today: it's listed to bring back.
        let padel = accepted(&d, s, "Book padel", "1. Open the club site");
        old(padel);
        let stale = d.skills_unused(s, 60).unwrap();
        assert_eq!(stale.iter().map(|k| k.id).collect::<Vec<_>>(), [padel]);
        let retire = d.skill_retire_propose(s, &stale[0], "unused").unwrap().unwrap();
        d.skill_decide(s, retire, true).unwrap();
        // Merged away, replaced by a new version, and removed by hand: the same.
        let (a, b) = (accepted(&d, s, "Pay bills", "1. Open the bank"), accepted(&d, s, "Pay invoices", "1. Open the bank\n2. Pay"));
        let v1 = accepted(&d, s, "Weekly report", "1. Collect");
        let gone = accepted(&d, s, "Water plants", "1. Water");
        [a, b, v1, gone].into_iter().for_each(old);
        let merged = d.skill_merge_propose(s, &[a, b], "Pay", "When paying", "1. Open the bank\n2. Pay", "same job").unwrap().unwrap();
        d.skill_decide(s, merged, true).unwrap();
        accepted(&d, s, "Weekly report", "1. Collect\n2. Send");
        d.skill_remove(s, gone).unwrap();
        let mut back: Vec<i64> = d.skills_removed(s).unwrap().iter().map(|k| k.id).collect();
        back.sort();
        assert_eq!(back, [padel, a, b, v1, gone]);
        // One taken out of use 181 days ago has gone from the list; one removed before Mimir kept when goes by its age.
        d.c().execute("UPDATE skills SET removed_at = removed_at - 181 * 86400 WHERE id=?1", [gone]).unwrap();
        d.c().execute("UPDATE skills SET removed_at = NULL WHERE id=?1", [a]).unwrap();
        assert!(d.skills_removed(s).unwrap().iter().all(|k| k.id != gone && k.id != a));
        // Brought back, it isn't offered for retiring at the next upkeep, nor for the next 60 days.
        assert!(d.skill_restore(s, padel).unwrap());
        assert!(d.skills_removed(s).unwrap().iter().all(|k| k.id != padel));
        assert!(d.skills_unused(s, 60).unwrap().iter().all(|k| k.id != padel), "just brought back");
        d.c().execute("UPDATE skills SET restored_at = restored_at - 61 * 86400 WHERE id=?1", [padel]).unwrap();
        assert!(d.skills_unused(s, 60).unwrap().iter().any(|k| k.id == padel), "60 days on, still unused");
    }

    #[test]
    fn a_run_that_followed_a_skill_isnt_learned_as_a_new_one() {
        let d = db("followed");
        let s = "chat:0";
        let padel = accepted(&d, s, "Book padel", "1. Open the club site\n2. Book");
        // A routine running /book-padel: it read the skill, then booked. One real action.
        let routine = run(&d, Some(padel), "routine", &[("skill_view", true), ("browser__click", true)], None);
        // Two real actions, but it followed the skill.
        let followed = run(&d, Some(padel), "message", &[("skill_view", true), ("browser__navigate", true), ("browser__click", true)], None);
        let fresh = run(&d, None, "message", &[("browser__navigate", true), ("browser__click", true)], None);
        let good: Vec<i64> = d.good_runs(0, 0).unwrap().iter().map(|g| g.id).collect();
        assert_eq!(good, [fresh]);
        assert!(!good.contains(&routine) && !good.contains(&followed));
    }

    #[test]
    fn uses_carry_over_to_new_versions_not_to_a_new_skill_of_that_name() {
        let d = db("uses");
        let s = "chat:0";
        let v1 = accepted(&d, s, "Book padel", "1. Open the club site\n2. Book");
        run(&d, Some(v1), "message", &[], None);
        let r2 = run(&d, Some(v1), "message", &[], None);
        let last = d.skills_active(s, 1).unwrap()[0].last_used;
        // Apply fix, then a new version under the name in another case: still 2 uses, last used as before.
        let fix = d.skill_patch_propose(s, v1, "2. Book", "2. Book indoors", "outdoor court").unwrap().unwrap();
        d.skill_decide(s, fix, true).unwrap();
        let v3 = d.skill_propose(s, 1, "book PADEL", "When asked to book padel", "1. Open the app\n2. Book indoors", None).unwrap().unwrap();
        d.skill_decide(s, v3, true).unwrap();
        let k = d.skills_active(s, 1).unwrap().pop().unwrap();
        assert_eq!((k.id, k.uses, k.last_used), (v3, 2, last));
        // Read for every reply, so counted through the indexes, never by going over every use.
        let plan: Vec<String> = d.c().prepare("EXPLAIN QUERY PLAN SELECT (SELECT count(*) FROM skills v CROSS JOIN skill_uses u ON u.skill_id = v.id WHERE coalesce(v.line, v.id) = coalesce(skills.line, skills.id)) FROM skills")
            .unwrap().query_map([], |r| r.get(3)).unwrap().collect::<Result<_, _>>().unwrap();
        assert!(plan.iter().any(|l| l.contains("skills_line")) && plan.iter().any(|l| l.contains("skill_uses_skill")), "{plan:?}");
        // Each version keeps its own runs as evidence: a run that read an old one isn't the new one's trouble.
        d.log(1, 0, "user", "No, that's wrong", None).unwrap();
        assert!(d.skill_troubles(s, 0, 0).unwrap().iter().all(|t| t.run_id != r2));
        // Removed, then a different skill given the name: it starts from nothing.
        d.skill_remove(s, v3).unwrap();
        let other = accepted(&d, s, "Book padel", "1. Ask the coach");
        assert_eq!(d.skills_active(s, 1).unwrap().iter().map(|k| (k.id, k.uses)).collect::<Vec<_>>(), [(other, 0)]);
        // Brought back, the old one has its uses again.
        d.skill_remove(s, other).unwrap();
        d.skill_restore(s, v3).unwrap();
        assert_eq!(d.skills_active(s, 1).unwrap()[0].uses, 2);
    }

    #[test]
    fn troubles_leave_out_rehearsals_and_arent_cut_by_good_runs() {
        let d = db("troubles");
        let s = "chat:0";
        let padel = accepted(&d, s, "Book padel", "1. Open the club site\n2. Book");
        let failed = run(&d, Some(padel), "message", &[("browser__click", false)], None);
        // A rehearsal that went wrong is no evidence for a fix.
        run(&d, Some(padel), "rehearsal", &[("browser__click", false)], None);
        // Then 25 runs that went fine, each with a thank-you: the trouble is still found behind them.
        for _ in 0..25 {
            run(&d, Some(padel), "message", &[("browser__click", true)], Some("thanks!"));
        }
        let t = d.skill_troubles(s, 0, 0).unwrap();
        assert_eq!(t.iter().map(|t| t.run_id).collect::<Vec<_>>(), [failed]);
    }

    #[test]
    fn a_waiting_card_holds_a_fix_back_without_losing_its_evidence() {
        let d = db("held");
        let s = "chat:0";
        let padel = accepted(&d, s, "Book padel", "1. Open the club site\n2. Book");
        let taught = d.skill_taught_propose(s, 1, "Book padel", "When booking padel", "1. Use the app", "Taught from a page").unwrap().unwrap();
        let bad = run(&d, Some(padel), "message", &[("browser__click", false)], None);
        let k = d.skills_active(s, 1).unwrap().pop().unwrap();
        assert!(d.skill_waiting(s, &k).unwrap());
        // A fix now would be dropped (one card per skill): its evidence is held from this tidy-up's window.
        assert_eq!(d.skill_patch_propose(s, padel, "2. Book", "2. Book indoors", "r").unwrap(), None);
        d.skill_hold(padel, 0).unwrap();
        d.skill_decide(s, taught, false).unwrap();
        assert!(!d.skill_waiting(s, &k).unwrap());
        let later = now() + 10;
        assert_eq!(d.skill_troubles(s, 0, later).unwrap().iter().map(|t| t.run_id).collect::<Vec<_>>(), [bad], "still there for the next tidy-up");
        d.skill_unhold(&[padel]).unwrap();
        assert!(d.skill_troubles(s, 0, later).unwrap().is_empty(), "once looked at, the window moves on");
    }

    #[test]
    fn small_guards() {
        let d = db("guards");
        let s = "chat:0";
        let padel = accepted(&d, s, "Book padel", "1. Open the club site\n2. Book\n3. Book a coach too");
        // A patch whose text is there more than once is refused: it would change whichever came first.
        let e = d.skill_patch_propose(s, padel, "Book", "Reserve", "r").unwrap_err().to_string();
        assert!(e.contains("more than once"), "{e}");
        // A fix for a skill retired since says so; it doesn't bring the skill back.
        let fix = d.skill_patch_propose(s, padel, "2. Book", "2. Book indoors", "r").unwrap().unwrap();
        d.skill_remove(s, padel).unwrap();
        let e = d.skill_decide(s, fix, true).unwrap_err().to_string();
        assert!(e.contains("isn't in use any more"), "{e}");
        assert!(d.skills_active(s, 1).unwrap().is_empty());
        // Another bot's skill of that name isn't the one it fixes.
        let theirs = d.skill_propose(s, 2, "Book padel", "When asked to book padel", "1. Ask the coach", None).unwrap().unwrap();
        d.skill_decide(s, theirs, true).unwrap();
        assert!(d.skill_decide(s, fix, true).is_err() && d.skills_active(s, 1).unwrap().is_empty());
        assert!(d.skill_decide(s, fix, false).unwrap(), "it can still be dismissed");
        // A name that makes no "/" command is refused.
        assert!(d.skill_propose(s, 1, "!!!", "When shouting", "1. Shout", None).is_err());
        assert!(d.skill_taught_propose(s, 1, " - ", "When", "1. x", "r").is_err());
    }

    #[test]
    fn a_version_25_database_upgrades() {
        let dir = std::env::temp_dir().join(format!("mimir-skills-v25-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("mimir.db");
        let s = "chat:0";
        let (v1, v2, other, gone) = {
            let d = Db::open(&p).unwrap();
            let v1 = accepted(&d, s, "Book padel", "1. Open the club site");
            run(&d, Some(v1), "message", &[], None);
            let v2 = accepted(&d, s, "book padel", "1. Open the app");
            run(&d, Some(v2), "message", &[], None);
            let other = accepted(&d, s, "Water plants", "1. Water");
            let gone = accepted(&d, s, "Pay bills", "1. Pay");
            d.skill_remove(s, gone).unwrap();
            (v1, v2, other, gone)
        };
        Connection::open(&p)
            .unwrap()
            .execute_batch(
                "DROP INDEX skill_uses_skill; DROP INDEX skills_line; ALTER TABLE skills DROP COLUMN removed_at; ALTER TABLE skills DROP COLUMN restored_at;
                 ALTER TABLE skills DROP COLUMN line; ALTER TABLE skills DROP COLUMN held_since; PRAGMA user_version = 25",
            )
            .unwrap();
        let d = Db::open(&p).unwrap();
        assert_eq!(super::super::user_version(&d.c()).unwrap(), super::super::VERSION);
        // Old versions of one name count together; another skill doesn't.
        let active = d.skills_active(s, 1).unwrap();
        assert_eq!(active.iter().map(|k| (k.id, k.uses)).collect::<Vec<_>>(), [(v2, 2), (other, 0)]);
        assert!(d.skills_removed(s).unwrap().iter().any(|k| k.id == v1) && d.skills_removed(s).unwrap().iter().any(|k| k.id == gone), "by when they were made");
        // Safe to run again (two processes can open the same old file).
        migrate_skills_v26(&d.c()).unwrap();
        assert_eq!(d.skills_active(s, 1).unwrap()[0].uses, 2);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
