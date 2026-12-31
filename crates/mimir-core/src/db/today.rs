//! Today is a read of the schedule and run log. In particular, never call due() or paused() here:
//! both do maintenance that belongs to the scheduler.
use super::*;

const LIMIT: usize = 24;
const DAY: i64 = 86_400;
pub(super) const OWN_CHATS: &str = "(chat_id = 0 OR chat_id IN (SELECT chat_id FROM chats WHERE guest = 0 AND chat_id != ?1))";
/// The chats whose things the Library and search show: `OWN_CHATS` without a chat API token's (whoever holds the token
/// isn't necessarily the person).
pub(crate) const MY_CHATS: &str = "(chat_id = 0 OR chat_id IN (SELECT chat_id FROM chats WHERE guest = 0 AND chat_id != ?1 AND coalesce(channel, '') != 'api'))";

#[derive(Serialize)]
pub(crate) struct Today {
    upcoming: Vec<Routine>,
    upcoming_count: usize,
    recent: Vec<Run>,
    recent_count: i64,
    quiet: i64,
    tracker_updates: Vec<trackers::TrackerUpdate>,
    tracker_updates_more: bool,
    chats: Vec<Chat>,
    since: i64,
}

#[derive(Serialize)]
pub(crate) struct DueTask {
    id: i64,
    title: String,
    due: String,
    bot_id: Option<i64>,
}

impl Db {
    /// The home page never needs notes, source data or completed tasks.
    pub(crate) fn tasks_due(&self, day: &str) -> Result<Vec<DueTask>> {
        let c = self.c();
        let mut st = c.prepare(
            "SELECT id, title, due, bot_id FROM tasks WHERE status!='done' AND due!='' AND due<=?1
             ORDER BY due, title COLLATE NOCASE, id",
        )?;
        Ok(st.query_map([day], |r| Ok(DueTask { id: r.get(0)?, title: r.get(1)?, due: r.get(2)?, bot_id: r.get(3)? }))?.collect::<Result<_, _>>()?)
    }


    pub(crate) fn today(&self, since: Option<i64>, until: Option<i64>) -> Result<Today> {
        let t = now();
        // Midnight on the viewer's device can differ from midnight on a self-hosted server.
        self.today_at(t, since.unwrap_or(t - DAY).clamp(t - 7 * DAY, t), until.unwrap_or_else(routines::midnight).clamp(t, t + 26 * 3600))
    }

    /// Upcoming shows the actual next slot of each routine so it can be moved or skipped.
    /// The device supplies midnight after its seventh day, allowing for clock changes.
    pub(crate) fn upcoming_schedule(&self, until: i64) -> Result<Vec<Routine>> {
        let t = now();
        self.upcoming_routines(t, t, until.clamp(t, t + 8 * DAY))
    }

    /// Today and the evening briefing must agree on which routines can actually run.
    pub(super) fn upcoming_routines(&self, t: i64, from: i64, until: i64) -> Result<Vec<Routine>> {
        if self.away().is_some() {
            return Ok(vec![]);
        }
        let mut upcoming = self.routines_where(
            &format!("{OWN_CHATS} AND paused = 0 AND next_fire < ?3 AND (next_fire >= ?2 OR (once=0 AND ?4 > ?2))
                AND (ends=0 OR ends >= ?4)"),
            [crate::INCOGNITO_CHAT, t, until, from],
        )?;
        let holds = self.holds(t)?;
        let pauses = self.settings_like("pause:")?;
        upcoming.retain_mut(|r| {
            if r.goal_held { return false; }
            let bot_pause = format!("pause:{}", r.bot_id);
            let resume = pauses.iter().filter(|(k, _)| k == "pause:all" || k == &bot_pause)
                .filter_map(|(_, v)| v.parse::<i64>().ok()).map(|v| if v == 0 { IDLE } else { v }).max().unwrap_or(t);
            let held = holds.iter().filter(|h| hold_covers(h, r)).map(|(_, _, _, h)| h.until).max().unwrap_or(t);
            let earliest = from.max(resume).max(held);
            if earliest >= until { return false; }
            // Only project a later slot for a future day's briefing. Keep Today's actual next-fire semantics.
            if r.next_fire < earliest {
                if r.once || from == t { return false; }
                r.next_fire = next_fire(&r.cron, earliest - 1).unwrap_or(IDLE);
            }
            r.next_fire < until && (r.ends == 0 || r.next_fire <= r.ends)
        });
        upcoming.sort_by_key(|r| (r.next_fire, r.id));
        Ok(upcoming)
    }

    fn today_at(&self, t: i64, since: i64, until: i64) -> Result<Today> {
        let mut upcoming = self.upcoming_routines(t, t, until)?;
        let upcoming_count = upcoming.len();
        upcoming.truncate(LIMIT);

        // Only visible outcomes. Failures already have their own place in Needs your attention.
        let filter = format!("{OWN_CHATS} AND person IS NULL AND ended_at > ?2 AND ended_at <= ?3 AND trigger IN ('message','routine','reported','delegated')");
        let args = [crate::INCOGNITO_CHAT, since, t];
        let (recent_count, quiet) = self.c().query_row(
            &format!("SELECT count(*) FILTER (WHERE status='ok'), count(*) FILTER (WHERE status='unchanged') FROM runs WHERE {filter}"),
            args,
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let mut recent = self.query_runs(&format!("{filter} AND status='ok' ORDER BY ended_at DESC, id DESC LIMIT {LIMIT}"), args)?;
        // The full reply is available in Activity.
        for r in &mut recent {
            r.reply = r.reply.as_deref().map(|s| crate::tools::truncate(s, 400));
        }
        let chats = self.chats()?.into_iter().filter(|c| !c.guest && c.chat_id != crate::INCOGNITO_CHAT).collect();
        let mut tracker_updates = self.tracker_updates(LIMIT + 1)?;
        let tracker_updates_more = tracker_updates.len() > LIMIT;
        tracker_updates.truncate(LIMIT);
        Ok(Today { upcoming, upcoming_count, recent, recent_count, quiet, tracker_updates, tracker_updates_more, chats, since })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upcoming_keeps_real_slots_beyond_todays_short_list() -> Result<()> {
        let path = std::env::temp_dir().join(format!("mimir-upcoming-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let db = Db::open(&path)?;
        let start = now() + 3600;
        let end = start + 6 * DAY;
        db.pair(12, "My chat")?;
        db.pair(13, "Guest")?;
        db.chat_set_guest(13, true)?;
        let add = |chat, at| db.routine_once(1, chat, at, "reminder", false);
        let last = add(12, end - 1)?;
        add(0, end)?;
        add(13, start)?;
        add(crate::INCOGNITO_CHAT, start)?;
        add(0, end + 4 * DAY)?;
        for i in 0..=LIMIT {
            add(0, start + i as i64)?;
        }
        let daily = db.routine_create(1, 0, "0 9 * * *", "briefing", false)?;
        let saved = start + 2 * DAY;
        db.routine_set_next(daily.id, saved)?;
        let rows = db.upcoming_schedule(end)?;
        assert_eq!(rows.len(), LIMIT + 3);
        assert_eq!(rows.last().unwrap().id, last.id);
        assert_eq!(rows.iter().filter(|r| r.id == daily.id).map(|r| r.next_fire).collect::<Vec<_>>(), [saved]);
        assert!(rows.windows(2).all(|pair| pair[0].next_fire <= pair[1].next_fire));
        assert_eq!(db.upcoming_schedule(i64::MAX)?.len(), rows.len() + 1);
        assert!(db.upcoming_schedule(0)?.is_empty());
        db.pause_set(Some(1), 0)?;
        assert!(db.upcoming_schedule(end)?.is_empty());
        Ok(())
    }

    #[test]
    fn today_is_a_read_only_bounded_schedule_and_recap() -> Result<()> {
        let path = std::env::temp_dir().join(format!("mimir-today-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let db = Db::open(&path)?;
        let t = now() + 100;
        db.pair(12, "My chat")?;
        db.pair(13, "Guest")?;
        db.chat_set_guest(13, true)?;
        let add = |bot, chat, offset| db.routine_once(bot, chat, t + offset, "remind me", false);
        let later = add(1, 0, 60)?;
        let first = add(1, 12, 0)?;
        add(1, 0, 120)?;
        add(1, 0, -1)?;
        add(1, 13, 30)?;
        add(1, crate::INCOGNITO_CHAT, 30)?;
        add(1, 14, 30)?;
        add(2, 0, 40)?;
        db.pause_set(Some(2), 0)?;
        db.pause_set(Some(1), t - 10)?;
        let held = add(1, 0, 35)?;
        db.hold_set(&format!("hold:routine:{}", held.id), &Hold { until: t + 60, why: "limit".into(), waive: None })?;
        let paused = add(1, 0, 50)?;
        db.c().execute("UPDATE routines SET paused=1 WHERE id=?1", [paused.id])?;
        let finished = |chat, trigger, status, end| -> Result<i64> {
            let id = db.run_start(1, chat, trigger, None, "test")?;
            db.c().execute("UPDATE runs SET status=?2, ended_at=?3 WHERE id=?1", params![id, status, end])?;
            Ok(id)
        };
        let latest = finished(12, "message", "ok", t)?;
        finished(0, "routine", "unchanged", t - 5)?;
        finished(0, "catch_up", "ok", t)?;
        finished(0, "message", "ok", t - 60)?;
        finished(0, "routine", "error", t)?;
        for chat in [13, 14, crate::INCOGNITO_CHAT] {
            finished(chat, "message", "ok", t)?;
        }
        let view = db.today_at(t, t - 60, t + 120)?;
        assert_eq!(view.upcoming.iter().map(|r| r.id).collect::<Vec<_>>(), [first.id, later.id]);
        assert_eq!((view.recent_count, view.quiet), (1, 1));
        assert_eq!(view.recent[0].id, latest);
        assert!(view.chats.iter().all(|c| !c.guest));
        assert_eq!(db.setting("pause:1")?, Some((t - 10).to_string()), "viewing must not resume a bot");
        for _ in 0..201 {
            finished(12, "message", "ok", t)?;
        }
        let view = db.today_at(t, t - 60, t + 120)?;
        assert_eq!((view.recent.len(), view.recent_count), (LIMIT, 202));
        assert!(db.activity(12, Some(latest))?.iter().any(|r| r.id == latest));
        assert!(!db.activity(0, Some(latest))?.iter().any(|r| r.id == latest));
        assert!(db.today(Some(0), None)?.since >= t - 100 - 7 * DAY);
        Ok(())
    }
}
