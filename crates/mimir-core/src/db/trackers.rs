//! Private Library comparisons. Only the owner API edits the baseline and annotations.
//! A routine can replace values, never read notes or change its own tracker settings.
use super::*;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet};

pub(super) fn migrate_trackers(c: &Connection) -> Result<()> {
    c.execute_batch(
        "CREATE TABLE IF NOT EXISTS trackers(
            id INTEGER PRIMARY KEY AUTOINCREMENT, bot_id INTEGER NOT NULL, title TEXT NOT NULL, data TEXT NOT NULL,
            revision INTEGER NOT NULL DEFAULT 1, checked INTEGER NOT NULL, changed INTEGER NOT NULL,
            routine_id INTEGER, managed INTEGER NOT NULL DEFAULT 0, pending_run INTEGER, issue TEXT);
         CREATE INDEX IF NOT EXISTS tracker_source ON trackers(routine_id);
         CREATE TRIGGER IF NOT EXISTS tracker_bot_deleted AFTER DELETE ON bots BEGIN
            DELETE FROM trackers WHERE bot_id=old.id;
         END;
         CREATE TRIGGER IF NOT EXISTS tracker_detach AFTER DELETE ON routines BEGIN
            UPDATE trackers SET routine_id=NULL, managed=0, pending_run=NULL, revision=revision+1,
              issue='The linked routine was deleted.' WHERE routine_id=old.id;
         END;
         CREATE TRIGGER IF NOT EXISTS tracker_start AFTER INSERT ON runs WHEN new.trigger='routine' AND new.chat_id=0 BEGIN
            UPDATE trackers SET pending_run=new.id WHERE routine_id=new.routine_id AND bot_id=new.bot_id;
         END;
         CREATE TRIGGER IF NOT EXISTS tracker_failed AFTER UPDATE OF status ON runs
            WHEN new.trigger='routine' AND new.status NOT IN ('running','ok') BEGIN
            UPDATE trackers SET issue='The routine did not finish successfully.',pending_run=NULL,revision=revision+1 WHERE pending_run=new.id;
         END;
         CREATE TRIGGER IF NOT EXISTS tracker_run_deleted AFTER DELETE ON runs BEGIN
            UPDATE trackers SET pending_run=NULL WHERE pending_run=old.id;
         END;",
    )?;
    Ok(())
}

// Both Today and Library poll. Compute counts when a snapshot or shortlist changes so neither
// screen needs to decode every saved table (or load any private notes) on each read.
pub(super) fn migrate_tracker_reviews(c: &Connection) -> Result<()> {
    if !c
        .prepare("SELECT 1 FROM pragma_table_info('trackers') WHERE name='unreviewed'")?
        .exists([])?
    {
        c.execute_batch(
            "ALTER TABLE trackers ADD COLUMN unreviewed INTEGER NOT NULL DEFAULT 0;
            ALTER TABLE trackers ADD COLUMN starred_changes INTEGER NOT NULL DEFAULT 0;
            ALTER TABLE trackers ADD COLUMN today_mode TEXT NOT NULL DEFAULT 'all';",
        )?;
        let mut st = c.prepare("SELECT id,data FROM trackers ORDER BY id")?;
        let mut rows = st.query([])?;
        while let Some(row) = rows.next()? {
            let data: Data = serde_json::from_str(row.get_ref(1)?.as_str()?)?;
            let (total, starred) = data.changes();
            c.execute(
                "UPDATE trackers SET unreviewed=?2,starred_changes=?3 WHERE id=?1",
                params![row.get::<_, i64>(0)?, total, starred],
            )?;
        }
    }
    Ok(())
}

#[derive(Serialize)]
pub(super) struct TrackerUpdate {
    id: i64,
    bot_id: i64,
    title: String,
    checked: i64,
    failed: bool,
    unreviewed: i64,
    starred_changes: i64,
    today_mode: String,
}

type Table = Vec<Vec<String>>;

#[derive(Serialize, Deserialize)]
struct View {
    query: String,
    picked: Vec<String>,
    only: bool,
    sort: Option<Sort>,
}

#[derive(Serialize, Deserialize)]
struct Sort {
    col: usize,
    dir: String,
}

#[derive(Serialize, Deserialize)]
struct Data {
    key: usize,
    rows: Table,
    baseline: Table,
    baseline_at: i64,
    view: View,
    notes: BTreeMap<String, String>,
}

impl Data {
    fn keys(&self) -> impl Iterator<Item = &String> {
        self.rows.iter().skip(1).map(|row| &row[self.key])
    }

    // A reordering, a filter, a private note or a change that reverted since review counts as zero.
    fn changes(&self) -> (i64, i64) {
        let mut before: BTreeMap<_, _> = self.baseline.iter().skip(1).map(|row| (&row[self.key], row)).collect();
        let picked: HashSet<_> = self.view.picked.iter().collect();
        let mut total = 0;
        let mut starred = 0;
        let mut count = |key: &String| {
            total += 1;
            starred += i64::from(picked.contains(key));
        };
        for row in self.rows.iter().skip(1) {
            let key = &row[self.key];
            if before.remove(key) != Some(row) {
                count(key);
            }
        }
        for key in before.keys() {
            count(key);
        }
        (total, starred)
    }

    fn set_view(&mut self, mut view: View) -> Result<()> {
        if view.query.len() > 1024
            || view
                .sort
                .as_ref()
                .is_some_and(|s| s.col >= self.rows[0].len() || !matches!(s.dir.as_str(), "asc" | "desc"))
        {
            bail!("invalid comparison filter or sort");
        }
        let current: HashSet<_> = self.keys().collect();
        if view.picked.iter().any(|k| !current.contains(k)) {
            bail!("the rows changed, reload this tracker");
        }
        // Keep stars for missing rows. They can return in a later snapshot.
        view.picked.extend(self.view.picked.iter().filter(|k| !current.contains(k)).cloned());
        view.picked.sort();
        view.picked.dedup();
        if view.picked.len() > 1000 {
            bail!("too many shortlisted rows");
        }
        self.view = view;
        Ok(())
    }

    fn replace(&mut self, rows: Table) -> Result<bool> {
        if rows.first() != self.rows.first() {
            bail!("the columns must match the saved comparison, in order");
        }
        validate(&rows, self.key)?;
        // A re-sort is a successful check but no value changed.
        let old: BTreeMap<_, _> = self.keys().zip(self.rows.iter().skip(1)).collect();
        let same = self.rows.len() == rows.len() && rows.iter().skip(1).all(|row| old.get(&row[self.key]) == Some(&row));
        self.rows = rows;
        Ok(!same)
    }
}

fn validate(rows: &Table, key: usize) -> Result<()> {
    let width = rows.first().map_or(0, Vec::len);
    if !(2..=501).contains(&rows.len())
        || !(2..=32).contains(&width)
        || key >= width
        || rows.iter().any(|r| r.len() != width)
        || rows.iter().flatten().map(String::len).sum::<usize>() > 256_000
    {
        bail!("use a rectangular table with 2–32 columns, 1–500 entries and up to 256 KB of text");
    }
    let mut keys = HashSet::new();
    for row in rows.iter().skip(1) {
        let k = row[key].trim();
        if k.is_empty() || k.len() > 256 || !keys.insert(k.to_lowercase()) {
            bail!("choose a column with a unique, nonempty identifier for every row (up to 256 bytes)");
        }
    }
    Ok(())
}

// The same pipe tables as markdown.tsx. Fenced examples and chart blocks (which
// carry their units outside the table) cannot silently become new values.
fn tables(text: &str) -> Vec<Table> {
    let mut result = vec![];
    let mut lines = text.lines().map(str::trim).peekable();
    let mut code = false;
    let mut chart = false;
    while let Some(line) = lines.next() {
        if line.starts_with("```") {
            code = !code;
        }
        if !code && line.starts_with('|') {
            let mut rows = vec![];
            for l in std::iter::once(line).chain(std::iter::from_fn(|| lines.next_if(|l| l.starts_with('|')))) {
                if l.chars().all(|c| c.is_whitespace() || "|:-".contains(c)) {
                    continue;
                }
                let s = &l[1..];
                rows.push(s.strip_suffix('|').unwrap_or(s).split('|').map(|c| c.trim().to_owned()).collect());
            }
            if !chart && rows.len() > 1 {
                result.push(rows);
            }
        }
        chart = line.starts_with(crate::chart::MARK);
    }
    result
}

fn read(c: &Connection, id: i64, revision: i64) -> Result<(i64, Data, Option<i64>, bool)> {
    let (bot, data, routine, managed): (i64, String, Option<i64>, bool) = c
        .query_row(
            "SELECT bot_id,data,routine_id,managed FROM trackers WHERE id=?1 AND revision=?2",
            params![id, revision],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?
        .context("this tracker changed or was deleted, reload it before saving")?;
    Ok((bot, serde_json::from_str(&data)?, routine, managed))
}

fn apply(c: &Connection, id: i64, data: &Data, changed: bool) -> Result<()> {
    let (total, starred) = data.changes();
    c.execute(
        "UPDATE trackers SET data=?2, unreviewed=?5, starred_changes=?6, checked=?3, changed=CASE WHEN ?4 THEN ?3 ELSE changed END,
        revision=revision+1, pending_run=NULL,issue=NULL WHERE id=?1",
        params![id, serde_json::to_string(data)?, now(), changed, total, starred],
    )?;
    Ok(())
}

#[derive(Deserialize)]
struct Save {
    message_id: i64,
    bot_id: i64,
    rows: Table,
    id: Option<i64>,
    revision: Option<i64>,
    title: Option<String>,
    key: Option<usize>,
    view: Option<View>,
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
enum Edit {
    Review,
    Today { mode: String },
    View { view: View },
    Note { row: String, text: String },
    Move { from: String, to: String },
    Link { routine_id: i64 },
    Schedule { prompt: String, hour: u8, minute: u8, weekly: bool },
    Disconnect,
    Delete,
}

impl Db {
    // Unlike the recent run log, this is relative to each tracker's explicit review, independent
    // of when the user last visited Today. Failed refreshes leave the last good counts intact.
    pub(super) fn tracker_updates(&self, limit: usize) -> Result<Vec<TrackerUpdate>> {
        let c = self.c();
        let mut st = c.prepare(
            "SELECT id,bot_id,title,checked,issue IS NOT NULL,unreviewed,starred_changes,today_mode
            FROM trackers WHERE unreviewed>0 AND (today_mode='all' OR (today_mode='starred' AND starred_changes>0))
            ORDER BY changed DESC,id DESC LIMIT ?1",
        )?;
        let updates = st
            .query_map([limit as i64], |r| {
                Ok(TrackerUpdate {
                    id: r.get(0)?,
                    bot_id: r.get(1)?,
                    title: r.get(2)?,
                    checked: r.get(3)?,
                    failed: r.get(4)?,
                    unreviewed: r.get(5)?,
                    starred_changes: r.get(6)?,
                    today_mode: r.get(7)?,
                })
            })?
            .collect::<Result<_, _>>()?;
        Ok(updates)
    }

    pub(crate) fn trackers(&self) -> Result<Value> {
        let c = self.c();
        let mut st = c.prepare(
            "SELECT id,bot_id,title,revision,checked,changed,routine_id,issue,unreviewed,starred_changes FROM trackers ORDER BY checked DESC,id DESC",
        )?;
        let rows = st
            .query_map([], |r| {
                Ok(json!({"id":r.get::<_,i64>(0)?,"bot_id":r.get::<_,i64>(1)?,"title":r.get::<_,String>(2)?,
            "revision":r.get::<_,i64>(3)?,"checked":r.get::<_,i64>(4)?,"changed":r.get::<_,i64>(5)?,
            "routine_id":r.get::<_,Option<i64>>(6)?,"issue":r.get::<_,Option<String>>(7)?,
            "unreviewed":r.get::<_,i64>(8)?,"starred_changes":r.get::<_,i64>(9)?}))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Value::Array(rows))
    }

    pub(crate) fn tracker(&self, id: i64) -> Result<Value> {
        let c = self.c();
        let mut item: Value = c
            .query_row(
                "SELECT bot_id,title,revision,checked,changed,routine_id,managed,issue,data,today_mode FROM trackers WHERE id=?1",
                [id],
                |r| {
                    Ok(
                        json!({"id":id,"bot_id":r.get::<_,i64>(0)?,"title":r.get::<_,String>(1)?,"revision":r.get::<_,i64>(2)?,
                "checked":r.get::<_,i64>(3)?,"changed":r.get::<_,i64>(4)?,"routine_id":r.get::<_,Option<i64>>(5)?,
                "managed":r.get::<_,bool>(6)?,"issue":r.get::<_,Option<String>>(7)?,"data":r.get::<_,String>(8)?,"today_mode":r.get::<_,String>(9)?}),
                    )
                },
            )
            .optional()?
            .context("this tracker is no longer in the Library")?;
        item["data"] = serde_json::from_str(item["data"].as_str().context("missing comparison")?)?;
        Ok(item)
    }

    pub(crate) fn save_tracker(&self, a: &Value) -> Result<Value> {
        let s: Save = serde_json::from_value(a.clone())?;
        let source: String = self
            .c()
            .query_row(
                "SELECT content FROM messages WHERE id=?1 AND role='assistant' AND bot_id=?2 AND chat_id=0",
                params![s.message_id, s.bot_id],
                |r| r.get(0),
            )
            .optional()?
            .context("choose a saved reply in your built-in chat")?;
        let masked = crate::redact::mask(self, &crate::visible(&source));
        if !tables(&masked.text).contains(&s.rows) {
            bail!("this table changed or contains hidden values, reopen the reply");
        }
        let mut c = self.c();
        let tx = c.transaction()?;
        if !tx.prepare("SELECT 1 FROM messages m JOIN bots b ON m.bot_id=b.id WHERE m.id=?1 AND m.bot_id=?2 AND m.chat_id=0 AND m.role='assistant' AND m.content=?3")?
            .exists(params![s.message_id,s.bot_id,source])? {bail!("that reply is gone");}
        let id = if let Some(id) = s.id {
            let (bot, mut data, ..) = read(&tx, id, s.revision.context("reopen the tracker")?)?;
            if bot != s.bot_id {
                bail!("choose a comparison by the same bot");
            }
            let changed = data.replace(s.rows)?;
            apply(&tx, id, &data, changed)?;
            id
        } else {
            let title = s.title.as_deref().unwrap_or("").trim();
            if title.is_empty() || title.chars().count() > 100 {
                bail!("give the tracker a name of up to 100 characters");
            }
            let key = s.key.context("choose how to match rows")?;
            validate(&s.rows, key)?;
            let t = now();
            let mut data = Data {
                key,
                baseline: s.rows.clone(),
                baseline_at: t,
                rows: s.rows,
                view: View {
                    query: String::new(),
                    only: false,
                    picked: vec![],
                    sort: None,
                },
                notes: BTreeMap::new(),
            };
            if let Some(view) = s.view {
                data.set_view(view)?;
            }
            tx.execute(
                "INSERT INTO trackers(bot_id,title,checked,changed,data) VALUES (?1,?2,?3,?3,?4)",
                params![s.bot_id, title, t, serde_json::to_string(&data)?],
            )?;
            tx.last_insert_rowid()
        };
        tx.commit()?;
        Ok(json!(id))
    }

    pub(crate) fn update_tracker(&self, a: &Value) -> Result<Value> {
        let id = a["id"].as_i64().context("choose a tracker")?;
        let revision = a["revision"].as_i64().context("reopen the tracker")?;
        let edit: Edit = serde_json::from_value(a.clone())?;
        let mut c = self.c();
        let tx = c.transaction()?;
        let (bot, mut data, linked, managed) = read(&tx, id, revision)?;
        match edit {
            Edit::Review => {
                data.baseline.clone_from(&data.rows);
                data.baseline_at = now();
            }
            Edit::Today { mode } => {
                if !matches!(mode.as_str(), "all" | "starred" | "off") {
                    bail!("choose all changes, starred rows only or off");
                }
                tx.execute("UPDATE trackers SET today_mode=?2 WHERE id=?1", params![id, mode])?;
            }
            Edit::View { view } => data.set_view(view)?,
            Edit::Note { row, text } => {
                if !data.keys().any(|k| k == &row) && !data.notes.contains_key(&row) {
                    bail!("choose a current row");
                }
                if text.chars().count() > 1000 {
                    bail!("a note can have up to 1000 characters");
                }
                if text.trim().is_empty() {
                    data.notes.remove(&row);
                } else {
                    data.notes.insert(row, text);
                }
                if data.notes.len() > 500 {
                    bail!("this tracker has 500 notes already");
                }
            }
            Edit::Move { from, to } => {
                if data.keys().any(|k| k == &from) || !data.keys().any(|k| k == &to) || data.notes.contains_key(&to) {
                    bail!("choose a current row without a note");
                }
                let note = data.notes.remove(&from).context("that note is gone")?;
                data.notes.insert(to, note);
            }
            Edit::Link { routine_id } => {
                if linked.is_some()
                    || !tx
                        .prepare("SELECT 1 FROM routines WHERE id=?1 AND bot_id=?2 AND chat_id=0 AND once=0")?
                        .exists(params![routine_id, bot])?
                {
                    bail!("choose an available recurring routine by this bot in the built-in chat");
                }
                tx.execute("UPDATE trackers SET routine_id=?2,issue=NULL WHERE id=?1", params![id, routine_id])?;
            }
            Edit::Schedule {
                prompt,
                hour,
                minute,
                weekly,
            } => {
                if linked.is_some() || hour > 23 || minute > 59 || prompt.trim().is_empty() || prompt.chars().count() > 4000 {
                    bail!("check the schedule and instructions");
                }
                let mut r = Routine::rehearsal(bot, 0);
                r.cron = format!("{minute} {hour} * * {}", if weekly { "Mon" } else { "*" });
                r.next_fire = next_fire(&r.cron, now())?;
                r.once = false;
                r.quiet = true;
                r.delivery = "log".into();
                r.prompt = prompt;
                Self::insert_routine(&tx, &mut r)?;
                tx.execute("UPDATE trackers SET routine_id=?2,managed=1,issue=NULL WHERE id=?1", params![id, r.id])?;
            }
            Edit::Disconnect | Edit::Delete => {
                if managed && let Some(routine) = linked {
                    tx.execute(
                        "UPDATE routines SET paused=1 WHERE id=?1 AND bot_id=?2 AND chat_id=0",
                        params![routine, bot],
                    )?;
                }
                if matches!(edit, Edit::Delete) {
                    tx.execute("DELETE FROM trackers WHERE id=?1", [id])?;
                    tx.commit()?;
                    return Ok(Value::Null);
                }
                tx.execute(
                    "UPDATE trackers SET routine_id=NULL,managed=0,pending_run=NULL,issue=NULL WHERE id=?1",
                    [id],
                )?;
            }
        }
        let (total, starred) = data.changes();
        tx.execute(
            "UPDATE trackers SET data=?2,revision=revision+1,unreviewed=?3,starred_changes=?4 WHERE id=?1",
            params![id, serde_json::to_string(&data)?, total, starred],
        )?;
        tx.commit()?;
        Ok(json!(id))
    }

    // Use the full reply here. Activity may abbreviate a long table. The run
    // must have started while linked and still be the latest attempt.
    pub(crate) fn refresh_trackers(&self, run: i64, text: &str) -> Result<()> {
        if !self.c().prepare("SELECT 1 FROM trackers WHERE pending_run=?1")?.exists([run])? {
            return Ok(());
        }
        let masked = crate::redact::mask(self, &crate::visible(text));
        let tables = tables(&masked.text);
        let mut c = self.c();
        let tx = c.transaction()?;
        let ok = tx
            .prepare(&format!(
                "{} SELECT 1 FROM runs WHERE id=?1 AND trigger='routine' AND chat_id=0
            AND NOT EXISTS(SELECT 1 FROM runs WHERE id IN tree AND status!='ok')
            AND NOT EXISTS(SELECT 1 FROM tool_calls WHERE run_id IN tree AND ok=0)
            AND NOT EXISTS(SELECT 1 FROM approvals WHERE run_id IN tree AND status!='approved')",
                runs::RUN_TREE
            ))?
            .exists([run])?;
        let pending = tx
            .prepare("SELECT id,revision FROM trackers WHERE pending_run=?1")?
            .query_map([run], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))?
            .collect::<Result<Vec<_>, _>>()?;
        for (id, revision) in pending {
            let (_, mut data, ..) = read(&tx, id, revision)?;
            let mut matches = tables.iter().filter(|rows| rows[0] == data.rows[0]);
            let issue = if !ok {
                "A step failed or needs approval.".to_string()
            } else if !masked.hidden.is_empty() {
                "The result contains hidden values.".into()
            } else if let (Some(rows), None) = (matches.next(), matches.next()) {
                match data.replace(rows.clone()) {
                    Ok(changed) => {
                        apply(&tx, id, &data, changed)?;
                        continue;
                    }
                    Err(e) => e.to_string(),
                }
            } else {
                "Expected one table with the saved columns in the same order.".into()
            };
            tx.execute(
                "UPDATE trackers SET issue=?2,pending_run=NULL,revision=revision+1 WHERE id=?1",
                params![id, issue],
            )?;
        }
        tx.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const START: &str = "| Shop | Price |\n|---|---|\n| North | $80 |\n| South | $70 |\n| West | $60 |";

    fn setup(tag: &str) -> Result<(Db, i64)> {
        let path = std::env::temp_dir().join(format!("mimir-track-{tag}-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let db = Db::open(&path)?;
        db.log(1, 0, "assistant", START, None)?;
        let m = db.messages(0, 1)?[0].id;
        let id = db.save_tracker(&json!({"message_id":m,"bot_id":1,"title":"Offers","key":0,"rows":tables(START)[0],
          "view":{"picked":["North"],"only":false,"query":"North","sort":{"col":1,"dir":"asc"}}}))?;
        Ok((db, id.as_i64().unwrap()))
    }

    fn edit(db: &Db, id: i64, mut a: Value) -> Result<()> {
        a["id"] = json!(id);
        a["revision"] = db.tracker(id)?["revision"].clone();
        db.update_tracker(&a)?;
        Ok(())
    }

    fn refresh(db: &Db, r: i64, text: &str) -> Result<()> {
        let run = db.run_start(1, 0, "routine", Some(r), "test")?;
        db.run_finish(run, Ok(&Usage::default()))?;
        db.refresh_trackers(run, text)
    }

    #[test]
    fn tracker_search_is_title_only_and_read_only() -> Result<()> {
        let (db, id) = setup("search")?;
        let r = db.routine_create(1, 0, "0 8 * * *", "test", true)?.id;
        edit(&db, id, json!({"action":"link","routine_id":r}))?;
        edit(&db, id, json!({"action":"note","row":"North","text":"balcony"}))?;
        edit(&db, id, json!({"action":"today","mode":"off"}))?;
        refresh(&db, r, &START.replace("$80", "$55"))?;
        refresh(&db, r, "No table")?;
        let before = db.tracker(id)?;
        let other = db.save_tracker(&json!({"message_id":db.messages(0,1)?[0].id,"bot_id":1,
            "title":"Café offers","key":0,"rows":tables(START)[0]}))?;
        let find = |q: &str| db.find(q, &["trackers".into()], 1);
        for term in ["balcony", "North", "55", "review"] {
            assert!(find(term)?.is_empty());
        }
        let groups = find("OFF")?;
        let first = &groups[0];
        assert!(first.more);
        assert_eq!(first.hits.len(), 1);
        let h = &first.hits[0];
        assert_eq!((h.kind, h.id, h.bot_id), ("tracker", id, Some(1)));
        assert_eq!(h.title, "Offers");
        let result = serde_json::to_value(h)?;
        assert_eq!(result["tracker"], json!({"unreviewed":1,"starred_changes":1,"failed":true}));
        assert!(h.excerpt.is_empty());
        assert_eq!(db.tracker(id)?, before);
        assert_eq!(find("cafe off")?[0].hits[0].id, other);
        assert!(db.find("cafe off", &[], 5)?.iter().any(|g| g.kind == "trackers"));
        edit(&db, id, json!({"action":"review"}))?;
        let all = db.find("offers", &["trackers".into()], 20)?;
        assert!(!all[0].more);
        assert_eq!(all[0].hits.len(), 2);
        let reviewed = all[0].hits.iter().find(|h| h.id == id).unwrap();
        assert_eq!(reviewed.tracker.as_ref().unwrap().unreviewed, 0);
        Ok(())
    }

    #[test]
    fn tracker_today_respects_reviews_and_saved_stars() -> Result<()> {
        let (db, id) = setup("today")?;
        let today = || -> Result<Value> { Ok(serde_json::to_value(db.today(Some(now()), None)?)?["tracker_updates"].clone()) };
        let r = db.routine_create(1, 0, "0 8 * * *", "test", true)?.id;
        edit(&db, id, json!({"action":"link","routine_id":r}))?;
        edit(&db, id, json!({"action":"note","row":"North","text":"private detail"}))?;
        refresh(&db, r, "|Shop|Price|\n|West|$60|\n|North|$80|\n|South|$70|")?;
        assert_eq!(today()?, json!([]));
        refresh(&db, r, &START.replace("$70", "$75"))?;
        let snapshot = db.tracker(id)?;
        let updates = today()?;
        assert_eq!(updates[0]["unreviewed"], 1, "includes rows hidden by a filter");
        assert_eq!(updates[0]["starred_changes"], 0);
        for private in ["private detail", "North", "$75"] {
            assert!(!updates.to_string().contains(private));
        }
        assert_eq!(db.tracker(id)?, snapshot, "visiting Today is read-only");
        edit(&db, id, json!({"action":"today","mode":"starred"}))?;
        assert_eq!(today()?, json!([]));
        assert_eq!(db.trackers()?[0]["unreviewed"], 1);
        assert!(
            db.update_tracker(&json!({"id":id,"revision":snapshot["revision"],"action":"today","mode":"off"}))
                .is_err()
        );
        assert!(edit(&db, id, json!({"action":"today","mode":"invalid"})).is_err());
        refresh(&db, r, "| Shop | Price |\n| South | $75 |\n| West | $60 |\n| East | $50 |")?;
        assert_eq!(today()?[0]["unreviewed"], 3, "added, changed and missing");
        assert_eq!(today()?[0]["starred_changes"], 1, "missing starred row counts");
        edit(
            &db,
            id,
            json!({"action":"view","view":{"picked":["South"],"only":true,"sort":null,"query":""}}),
        )?;
        assert_eq!(today()?[0]["starred_changes"], 2, "saved stars and missing stars both count");
        refresh(&db, r, "No table")?;
        assert_eq!(today()?[0]["failed"], true);
        assert_eq!(today()?[0]["starred_changes"], 2);
        edit(&db, id, json!({"action":"today","mode":"off"}))?;
        assert_eq!(today()?, json!([]));
        assert_eq!(db.tracker(id)?["routine_id"], r);
        assert!(!db.routine(r)?.unwrap().paused);
        edit(&db, id, json!({"action":"today","mode":"all"}))?;
        refresh(&db, r, START)?;
        assert_eq!(today()?, json!([]), "back to the baseline");
        refresh(&db, r, &START.replace("$80", "$99"))?;
        assert_eq!(today()?[0]["failed"], false);
        edit(&db, id, json!({"action":"review"}))?;
        assert_eq!(today()?, json!([]));
        assert_eq!(db.trackers()?[0]["unreviewed"], 0);
        Ok(())
    }

    #[test]
    fn tracker_reviews_backfill_existing_manual_changes() -> Result<()> {
        let (db, id) = setup("upgrade")?;
        let reply = START.replace("$80", "$90");
        db.log(1, 0, "assistant", &reply, None)?;
        db.save_tracker(&json!({"id":id,"revision":1,"bot_id":1,"message_id":db.messages(0,1)?[0].id,"rows":tables(&reply)[0]}))?;
        let before = db.tracker(id)?;
        assert_eq!(db.trackers()?[0]["starred_changes"], 1);
        let path = db.c().path().unwrap().to_string();
        db.c().execute_batch(
            "ALTER TABLE trackers DROP COLUMN unreviewed;
            ALTER TABLE trackers DROP COLUMN starred_changes;
            ALTER TABLE trackers DROP COLUMN today_mode;
            PRAGMA user_version=29;",
        )?;
        drop(db);
        let db = Db::open(Path::new(&path))?;
        assert_eq!(db.tracker(id)?, before);
        let updates = db.tracker_updates(1)?;
        assert_eq!((updates[0].unreviewed, updates[0].starred_changes), (1, 1));
        assert_eq!(db.trackers()?[0]["unreviewed"], 1);
        Ok(())
    }

    #[test]
    fn tracker_three_checks_keep_the_reviewed_baseline_and_private_state() -> Result<()> {
        let (db, id) = setup("baseline")?;
        edit(&db, id, json!({"action":"note","row":"North","text":"private detail"}))?;
        edit(
            &db,
            id,
            json!({"action":"schedule","prompt":"Return current offers","hour":9,"minute":15,"weekly":true}),
        )?;
        let r = db.routines(0)?.remove(0);
        assert!(r.quiet && !r.once && r.delivery == "log" && r.cron == "15 9 * * Mon");
        assert_eq!(r.prompt, "Return current offers");
        assert!(!db.trackers()?.to_string().contains("private detail"));
        for price in ["$74", "$62", "$0"] {
            refresh(&db, r.id, &format!("|Shop|Price|\n|West|$60|\n|North|{price}|"))?;
        }
        let t = db.tracker(id)?;
        assert_eq!(t["data"]["rows"][2][1], "$0");
        assert_eq!(t["data"]["baseline"][1][1], "$80");
        assert_eq!(t["data"]["notes"]["North"], "private detail");
        assert_eq!(t["data"]["view"]["picked"], json!(["North"]));
        assert_eq!(t["data"]["view"]["query"], "North");
        assert_eq!(t["data"]["view"]["sort"]["col"], 1);
        assert!(db.update_tracker(&json!({"id":id,"revision":1,"action":"review"})).is_err());
        edit(&db, id, json!({"action":"review"}))?;
        assert_eq!(db.tracker(id)?["data"]["baseline"], t["data"]["rows"]);
        edit(&db, id, json!({"action":"delete"}))?;
        assert!(db.routine(r.id)?.unwrap().paused);
        assert!(db.tracker(id).is_err());
        Ok(())
    }

    #[test]
    fn tracker_rejects_bad_refreshes_and_ignores_rehearsals_and_old_runs() -> Result<()> {
        let (db, id) = setup("failed")?;
        let r = db.routine_create(1, 0, "0 8 * * *", "test", true)?.id;
        let old = db.run_start(1, 0, "routine", Some(r), "test")?;
        edit(&db, id, json!({"action":"link","routine_id":r}))?;
        let original = db.tracker(id)?;
        let rehearsal = db.run_start(1, 0, "rehearsal", Some(r), "test")?;
        for run in [old, rehearsal] {
            db.run_finish(run, Ok(&Usage::default()))?;
            db.refresh_trackers(run, &START.replace("$80", "$1"))?;
            assert_eq!(db.tracker(id)?, original);
        }
        for bad in [
            "no data",
            "|Other|Price|\n|x|1|",
            "|Shop|Price|\n|x|1|\n|X|2|",
            "|Shop|Price|\n|X|",
            "|Shop|Price|\n|x|1|\n\n|Shop|Price|\n|y|2|",
        ] {
            refresh(&db, r, bad)?;
            let t = db.tracker(id)?;
            assert!(t["issue"].is_string());
            assert_eq!(t["data"], original["data"]);
            assert_eq!(t["checked"], original["checked"]);
        }
        let run = db.run_start(1, 0, "routine", Some(r), "test")?;
        db.tool_call_log(Some(run), 0, "web_fetch", "failed", "deny", false, "blocked")?;
        db.run_finish(run, Ok(&Usage::default()))?;
        db.refresh_trackers(run, &START.replace("$80", "$1"))?;
        assert_eq!(db.tracker(id)?["data"], original["data"]);
        let run = db.run_start(1, 0, "routine", Some(r), "test")?;
        db.run_finish(run, Err("offline"))?;
        assert!(db.tracker(id)?["issue"].as_str().unwrap().contains("finish"));
        db.routine_delete(0, r)?;
        assert!(db.tracker(id)?["routine_id"].is_null());
        Ok(())
    }

    #[test]
    fn tracker_rechecks_saved_table_and_requires_explicit_note_moves() -> Result<()> {
        let (db, id) = setup("move")?;
        let other = db.routine_create(1, 7, "0 8 * * *", "other chat", true)?;
        assert!(edit(&db, id, json!({"action":"link","routine_id":other.id})).is_err());
        let reply = START.replace("North", "East");
        db.log(1, 7, "assistant", &reply, None)?;
        let mut req = json!({"id":id,"revision":1,"bot_id":1,"message_id":db.messages(7,1)?[0].id,"rows":tables(&reply)[0]});
        assert!(db.save_tracker(&req).is_err());
        edit(&db, id, json!({"action":"note","row":"North","text":"Call first"}))?;
        db.log(1, 0, "assistant", &reply, None)?;
        req["revision"] = json!(2);
        req["message_id"] = json!(db.messages(0, 1)?[0].id);
        db.save_tracker(&req)?;
        assert_eq!(db.tracker(id)?["data"]["notes"], json!({"North":"Call first"}));
        edit(&db, id, json!({"action":"move","from":"North","to":"East"}))?;
        assert_eq!(db.tracker(id)?["data"]["notes"], json!({"East":"Call first"}));
        Ok(())
    }
}
