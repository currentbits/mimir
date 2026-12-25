use super::*;

/// Access you gave one bot, in one chat, for one kind of request (a tool, or a tool on one site), for a while: until
/// the chat's goal ends (`goal_id`), or until a time (`expires_at`). Narrower than Always, which is every bot, every
/// chat, with no end. A grant only stands in for a plain ask: after outside content, or for a task another bot
/// handed over, it still asks. Revoked, expired or with its goal over, it's kept (for Settings' history) but unused.
#[derive(Debug, Clone, Serialize)]
pub struct Grant {
    pub id: i64,
    pub bot_id: i64,
    pub chat_id: i64,
    pub tool: String,
    pub site: Option<String>,
    /// For this goal while it's on (active, blocked or waiting for your review); None: until `expires_at`.
    pub goal_id: Option<i64>,
    /// The goal's words, for saying what it's for.
    pub goal: Option<String>,
    /// Unix seconds it ends at (0 with a goal: when the goal does).
    pub expires_at: i64,
    pub uses: i64,
    pub last_used: Option<i64>,
    pub created_at: i64,
    /// Still in use: not revoked, not past its time, its goal still on.
    pub live: bool,
}

/// How long "For 24 hours" lasts.
pub const GRANT_DAY: i64 = 86400;

/// The SQL that says a grant can still be used (needs `now` as ?1 and the table as `grants`).
const LIVE_GRANT: &str = "grants.revoked = 0 AND (grants.expires_at = 0 OR grants.expires_at > ?1)
    AND (grants.goal_id IS NULL OR grants.goal_id IN (SELECT id FROM goals WHERE chat_id=grants.chat_id AND status IN ('active','blocked','review')))";

impl Db {
    /// Give `bot` this kind of request in `chat`: for the chat's live goal (`goal`), or for `secs` from now.
    #[allow(clippy::too_many_arguments)]
    pub fn grant_add(&self, bot: i64, chat: i64, tool: &str, site: Option<&str>, goal: Option<i64>, secs: i64, approval: Option<i64>) -> Result<i64> {
        Self::insert_grant(&self.c(), bot, chat, tool, site, goal, secs, approval)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn insert_grant(c: &Connection, bot: i64, chat: i64, tool: &str, site: Option<&str>, goal: Option<i64>, secs: i64, approval: Option<i64>) -> Result<i64> {
        if goal.is_none() && secs <= 0 {
            bail!("a grant ends with a goal or at a time");
        }
        let t = now();
        let expires = if goal.is_some() { 0 } else { t + secs };
        c.execute(
            "INSERT INTO grants(bot_id, chat_id, tool, site, goal_id, expires_at, approval_id, created_at) VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
            params![bot, chat, tool, site, goal, expires, approval, t],
        )?;
        Ok(c.last_insert_rowid())
    }

    /// Task access never covers an independent routine running in the same chat.
    pub fn grant_live(&self, bot: i64, chat: i64, tool: &str, site: Option<&str>, run: Option<i64>) -> Result<Option<i64>> {
        Ok(self
            .c()
            .query_row(
                &format!("SELECT id FROM grants WHERE bot_id=?2 AND chat_id=?3 AND tool=?4 AND site IS ?5 AND {LIVE_GRANT}
                    AND (goal_id IS NULL OR ?6 IS NULL OR EXISTS (SELECT 1 FROM runs r WHERE r.id=?6 AND
                        (r.trigger='message' OR r.goal_id=grants.goal_id))) ORDER BY id DESC LIMIT 1"),
                params![now(), bot, chat, tool, site, run],
                |r| r.get(0),
            )
            .optional()?)
    }

    /// A grant stood in for an ask: counted, for Settings.
    pub fn grant_use(&self, id: i64) -> Result<bool> {
        Ok(self.c().execute(&format!("UPDATE grants SET uses=uses+1, last_used=?1 WHERE id=?2 AND {LIVE_GRANT}"), params![now(), id])? == 1)
    }

    /// Ends a grant now. False if there was no such grant still on.
    pub fn grant_revoke(&self, id: i64) -> Result<bool> {
        Ok(self.c().execute(&format!("UPDATE grants SET revoked = 1 WHERE id=?2 AND {LIVE_GRANT}"), params![now(), id])? > 0)
    }

    /// Ends every grant a bot has (it's deleted, or you took its access away).
    pub fn grants_revoke_bot(&self, bot: i64) -> Result<usize> {
        Ok(self.c().execute("UPDATE grants SET revoked = 1 WHERE bot_id=?1 AND revoked = 0", [bot])?)
    }

    /// Ends every grant for a tool.
    pub fn grants_revoke_tool(&self, tool: &str) -> Result<usize> {
        Ok(self.c().execute("UPDATE grants SET revoked = 1 WHERE tool=?1 AND revoked = 0", [tool])?)
    }

    /// Grants for Settings: every live one, then those that ended in the last week (newest first).
    pub fn grants(&self) -> Result<Vec<Grant>> {
        let t = now();
        let c = self.c();
        let mut st = c.prepare(&format!(
            "SELECT grants.id, grants.bot_id, grants.chat_id, grants.tool, grants.site, grants.goal_id, CASE WHEN grants.revoked=0 THEN g.text END, grants.expires_at,
                    grants.uses, grants.last_used, grants.created_at, ({LIVE_GRANT})
             FROM grants LEFT JOIN goals g ON g.id = grants.goal_id
             WHERE ({LIVE_GRANT}) OR grants.created_at > ?1 - 7 * 86400
             ORDER BY ({LIVE_GRANT}) DESC, grants.id DESC"
        ))?;
        let v = st
            .query_map([t], |r| {
                Ok(Grant {
                    id: r.get(0)?,
                    bot_id: r.get(1)?,
                    chat_id: r.get(2)?,
                    tool: r.get(3)?,
                    site: r.get(4)?,
                    goal_id: r.get(5)?,
                    goal: r.get(6)?,
                    expires_at: r.get(7)?,
                    uses: r.get(8)?,
                    last_used: r.get(9)?,
                    created_at: r.get(10)?,
                    live: r.get(11)?,
                })
            })?
            .collect::<Result<_, _>>()?;
        Ok(v)
    }
}
