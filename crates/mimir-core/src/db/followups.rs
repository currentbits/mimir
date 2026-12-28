//! One queued message per private app conversation. The slot is created with its
//! preceding run. Its random revision prevents stale edits, removals and sends
//! even after history is cleared and SQLite reuses a run id.
use super::*;

pub(super) fn migrate_followups(c: &Connection) -> Result<()> {
    c.execute_batch(
        "CREATE TABLE IF NOT EXISTS followups(
            bot_id INTEGER PRIMARY KEY, run_id INTEGER NOT NULL UNIQUE,
            revision TEXT NOT NULL DEFAULT (lower(hex(randomblob(16)))),
            text TEXT NOT NULL DEFAULT '', paused INTEGER NOT NULL DEFAULT 0
         );
         CREATE TRIGGER IF NOT EXISTS followup_gone AFTER DELETE ON runs BEGIN
            DELETE FROM followups WHERE run_id=old.id;
         END;",
    )?;
    Ok(())
}

#[derive(Serialize, Debug)]
pub(crate) struct Followup {
    pub bot_id: i64,
    pub run_id: i64,
    pub revision: String,
    pub text: String,
    pub running: bool,
    pub paused: bool,
}

impl Db {
    pub(crate) fn followup(&self, bot: i64) -> Result<Option<Followup>> {
        Ok(self.c().query_row(
            "SELECT f.run_id, f.revision, f.text, r.status='running', f.paused
             FROM followups f JOIN runs r ON r.id=f.run_id WHERE f.bot_id=?1 AND (f.text!='' OR r.status='running')",
            [bot], |r| Ok(Followup { bot_id: bot, run_id: r.get(0)?, revision: r.get(1)?, text: r.get(2)?, running: r.get(3)?, paused: r.get(4)? }),
        ).optional()?)
    }

    pub(crate) fn update_followup(&self, bot: i64, revision: &str, text: &str, pause: bool) -> Result<()> {
        let text = text.trim();
        if text.chars().count() > 16000 {
            bail!("shorten the follow-up to 16,000 characters");
        }
        let changed = self.c().execute(
            "UPDATE followups SET text=?3, paused=?4, revision=lower(hex(randomblob(16)))
             WHERE bot_id=?1 AND revision=?2 AND (text!='' OR EXISTS(SELECT 1 FROM runs WHERE id=run_id AND status='running'))",
            params![bot, revision, text, pause],
        )?;
        if changed != 1 {
            bail!("the reply or its follow-up changed; check the chat");
        }
        Ok(())
    }

    /// Claiming the message and recording the new run commit together. Only the
    /// worker that saw the original turn finish may advance it automatically.
    pub(crate) fn start_local(&self, bot: i64, provider: &str, text: &str, start: crate::LocalStart) -> Result<i64> {
        if matches!(start, crate::LocalStart::Queued { .. }) && self.paused(bot, now())?.is_some() {
            bail!("that bot is paused");
        }
        let mut c = self.c();
        let tx = c.transaction()?;
        if let crate::LocalStart::Queued { revision, automatic_after } = start {
            // A helper can answer successfully even if an action failed. Check the
            // whole delegation tree in the same statement that claims the slot.
            let claimed = tx.execute(
                &format!("{} DELETE FROM followups WHERE bot_id=?2 AND revision=?3 AND text=?4 AND text!=''
                 AND NOT EXISTS(SELECT 1 FROM runs WHERE bot_id=?2 AND chat_id=0 AND trigger='message' AND status='running')
                 AND NOT EXISTS(SELECT 1 FROM approvals WHERE bot_id=?2 AND chat_id=0 AND status='pending')
                 AND (?1 IS NULL OR (run_id=?1 AND paused=0 AND EXISTS(
                     SELECT 1 FROM runs r WHERE r.id=?1 AND length(trim(r.reply))>0
                     AND EXISTS(SELECT 1 FROM messages m WHERE m.run_id=r.id AND m.role='assistant' AND m.chat_id=0 AND m.bot_id=?2)
                     AND NOT EXISTS(SELECT 1 FROM runs WHERE id IN tree AND (status!='ok' OR delivered LIKE 'not sent%'))
                     AND NOT EXISTS(SELECT 1 FROM tool_calls WHERE run_id IN tree AND ok=0)
                     AND NOT EXISTS(SELECT 1 FROM approvals WHERE run_id IN tree AND status!='approved')
                     AND NOT EXISTS(SELECT 1 FROM runs newer WHERE newer.bot_id=?2 AND newer.chat_id=0 AND newer.trigger='message' AND newer.id>r.id)
                 )))", runs::RUN_TREE),
                params![automatic_after, bot, revision, text],
            )?;
            if claimed != 1 {
                bail!("check the previous reply and any pending approvals before sending");
            }
        }
        let run = runs::start_message(&tx, bot, 0, 0, provider, Some(text))?;
        // A paused draft stays with its original turn even if the person sends another message.
        tx.execute("DELETE FROM followups WHERE bot_id=?1 AND text=''", [bot])?;
        tx.execute("INSERT OR IGNORE INTO followups(bot_id,run_id) VALUES (?1,?2)", params![bot, run])?;
        tx.commit()?;
        Ok(run)
    }
}
