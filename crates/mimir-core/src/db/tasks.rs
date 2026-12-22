use super::*;
use chrono::{Days, Months, NaiveDate};
use serde::{Deserialize, Deserializer};

/// Where a task came from (a message, a meeting…). `kind` + `key` is stable: adding from the same place twice
/// returns the task already made from it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TaskSource {
    pub kind: String,
    pub key: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat_id: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bot_id: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_id: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TaskStep {
    pub text: String,
    #[serde(default)]
    pub done: bool,
}

/// One of the person's own tasks. Local to the owner: nothing here shows it to a bot or a channel.
#[derive(Debug, Clone, Serialize)]
pub struct Task {
    pub id: i64,
    pub title: String,
    pub notes: String,
    /// YYYY-MM-DD, or empty.
    pub due: String,
    /// normal | high | low
    pub priority: String,
    /// open | waiting | done
    pub status: String,
    /// none | daily | weekly | monthly
    pub repeat: String,
    pub steps: Vec<TaskStep>,
    /// Tasks in the same project (or both in none) that have to be done first.
    pub depends_on: Vec<i64>,
    pub bot_id: Option<i64>,
    pub project_id: Option<i64>,
    pub source: Option<TaskSource>,
    /// When it was done, oldest first; a repeating task keeps one per occurrence.
    pub completed: Vec<i64>,
    pub updated_at: i64,
}

/// What the app sends: `id` to edit, none to create; absent fields stay as they are.
#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct TaskPatch {
    id: Option<i64>,
    title: Option<String>,
    notes: Option<String>,
    due: Option<String>,
    priority: Option<String>,
    status: Option<String>,
    repeat: Option<String>,
    steps: Option<Vec<TaskStep>>,
    depends_on: Option<Vec<i64>>,
    #[serde(default, deserialize_with = "present")]
    bot_id: Option<Option<i64>>,
    #[serde(default, deserialize_with = "present")]
    project_id: Option<Option<i64>>,
    #[serde(default, deserialize_with = "present")]
    source: Option<Option<TaskSource>>,
    // A remote server can be on a different calendar day to the person ticking off a repeat.
    today: Option<String>,
    // Kept by Mimir: a whole task sent back is fine, but these are ignored.
    #[serde(rename = "completed")]
    _completed: Option<serde_json::Value>,
    updated_at: Option<i64>,
}

/// A field that's there, even as null (null clears it; absent leaves it).
fn present<'de, D: Deserializer<'de>, T: Deserialize<'de>>(d: D) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}

const SOURCE_KINDS: [&str; 7] = ["project", "message", "meeting", "email", "memory", "routine", "goal"];
const COLS: &str = "id, title, notes, due, priority, status, repeat, steps, depends_on, bot_id, project_id, source, completed, updated_at";

pub(super) fn migrate_tasks(c: &Connection) -> Result<()> {
    // A memory's numeric rowid can be reused after a permanent erase. Give task memories
    // a stable capture key, including any that already existed when upgrading.
    if !c.prepare("SELECT 1 FROM pragma_table_info('entries') WHERE name='capture_key'")?.exists([])? {
        c.execute_batch("ALTER TABLE entries ADD COLUMN capture_key TEXT")?;
    }
    c.execute_batch(
        "UPDATE entries SET capture_key=lower(hex(randomblob(16))) WHERE type='task' AND capture_key IS NULL;
         CREATE TRIGGER IF NOT EXISTS task_memory_key AFTER INSERT ON entries WHEN new.type='task' BEGIN
           UPDATE entries SET capture_key=lower(hex(randomblob(16))) WHERE id=new.id;
         END;
         CREATE TABLE IF NOT EXISTS tasks(
           id INTEGER PRIMARY KEY AUTOINCREMENT, title TEXT NOT NULL, notes TEXT NOT NULL DEFAULT '', due TEXT NOT NULL DEFAULT '',
           priority TEXT NOT NULL DEFAULT 'normal', status TEXT NOT NULL DEFAULT 'open', repeat TEXT NOT NULL DEFAULT 'none',
           steps TEXT NOT NULL DEFAULT '[]', depends_on TEXT NOT NULL DEFAULT '[]', bot_id INTEGER, project_id INTEGER,
           source TEXT, source_kind TEXT, source_key TEXT, completed TEXT NOT NULL DEFAULT '[]',
           created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL
         );
         CREATE UNIQUE INDEX IF NOT EXISTS tasks_source ON tasks(source_kind, source_key) WHERE source_kind IS NOT NULL;
         CREATE INDEX IF NOT EXISTS tasks_project ON tasks(project_id);
         -- A deleted source can no longer be followed. Keep the saved work independently
         -- and release its key before SQLite reuses the source id.
         CREATE TRIGGER IF NOT EXISTS task_routine_removed AFTER DELETE ON routines BEGIN
           UPDATE tasks SET source=NULL, source_kind=NULL, source_key=NULL WHERE source_kind='routine' AND source_key=CAST(old.id AS TEXT);
         END;
         CREATE TRIGGER IF NOT EXISTS task_goal_removed AFTER DELETE ON goals BEGIN
           UPDATE tasks SET source=NULL, source_kind=NULL, source_key=NULL WHERE source_kind='goal' AND source_key=CAST(old.id AS TEXT);
         END;
         CREATE TRIGGER IF NOT EXISTS task_meeting_removed AFTER DELETE ON meetings BEGIN
           UPDATE tasks SET source=NULL, source_kind=NULL, source_key=NULL WHERE source_kind='meeting' AND source_key GLOB old.id || ':*';
         END;",
    )?;
    Ok(())
}

fn row(r: &rusqlite::Row) -> rusqlite::Result<Task> {
    fn json<T: serde::de::DeserializeOwned>(r: &rusqlite::Row, i: usize) -> rusqlite::Result<T> {
        let s: String = r.get(i)?;
        serde_json::from_str(&s).map_err(|e| rusqlite::Error::FromSqlConversionFailure(i, rusqlite::types::Type::Text, e.into()))
    }
    let source: Option<String> = r.get(11)?;
    Ok(Task {
        id: r.get(0)?,
        title: r.get(1)?,
        notes: r.get(2)?,
        due: r.get(3)?,
        priority: r.get(4)?,
        status: r.get(5)?,
        repeat: r.get(6)?,
        steps: json(r, 7)?,
        depends_on: json(r, 8)?,
        bot_id: r.get(9)?,
        project_id: r.get(10)?,
        source: match source {
            Some(s) => Some(serde_json::from_str(&s).map_err(|e| rusqlite::Error::FromSqlConversionFailure(11, rusqlite::types::Type::Text, e.into()))?),
            None => None,
        },
        completed: json(r, 12)?,
        updated_at: r.get(13)?,
    })
}

fn to_json<T: Serialize>(v: &T) -> String {
    serde_json::to_string(v).unwrap_or_else(|_| "[]".into())
}

fn get(c: &Connection, id: i64) -> Result<Option<Task>> {
    Ok(c.query_row(&format!("SELECT {COLS} FROM tasks WHERE id=?1"), [id], row).optional()?)
}

fn all(c: &Connection) -> Result<Vec<Task>> {
    let mut st = c.prepare(&format!("SELECT {COLS} FROM tasks ORDER BY id"))?;
    Ok(st.query_map([], row)?.collect::<Result<_, _>>()?)
}

/// Collapses whitespace and checks the length.
fn line(s: &str, what: &str, max: usize) -> Result<String> {
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if s.chars().count() > max {
        bail!("{what} can be up to {max} characters");
    }
    Ok(s)
}

/// The next due date after completing a repeating task: one step on from its due date (today without one), and
/// on until it's after today, so a long-overdue daily task doesn't come back overdue.
// ponytail: monthly steps from the last due date, so the 31st becomes the 28th after February and stays there
fn next_due(due: &str, repeat: &str, today: NaiveDate) -> Result<String> {
    let mut d = if due.is_empty() { today } else { NaiveDate::parse_from_str(due, "%Y-%m-%d")? };
    loop {
        d = match repeat {
            "daily" => d.checked_add_days(Days::new(1)),
            "weekly" => d.checked_add_days(Days::new(7)),
            _ => d.checked_add_months(Months::new(1)),
        }
        .context("due date out of range")?;
        if d > today {
            let next = d.format("%Y-%m-%d").to_string();
            if next.len() != 10 {
                bail!("next due date is out of range");
            }
            return Ok(next);
        }
    }
}

/// A bot may be assigned to a task in a project only if it's one of the project's members.
fn check_assignment(c: &Connection, bot: Option<i64>, project: Option<i64>) -> Result<()> {
    if let Some(b) = bot
        && !c.prepare("SELECT 1 FROM bots WHERE id=?1")?.exists([b])?
    {
        bail!("no bot #{b}");
    }
    if let Some(p) = project {
        let (members, archived): (String, bool) = c
            .query_row("SELECT members, archived FROM projects WHERE id=?1", [p], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?
            .with_context(|| format!("no project #{p}"))?;
        if archived {
            bail!("that project is archived");
        }
        if let Some(b) = bot {
            let members: Vec<i64> = serde_json::from_str(&members).unwrap_or_default();
            if !members.contains(&b) {
                bail!("that bot isn't a member of the project");
            }
        }
    }
    Ok(())
}

impl Task {
    // One completed occurrence satisfies a repeating prerequisite even after its next due date is set.
    pub(super) fn blocks_dependents(&self) -> bool {
        self.status != "done" && (self.repeat == "none" || self.completed.is_empty())
    }
}

/// Dependencies exist, share the task's project and don't loop back to it.
fn check_dependencies(tasks: &[Task], t: &Task) -> Result<()> {
    let by_id: std::collections::HashMap<i64, &Task> = tasks.iter().map(|x| (x.id, x)).collect();
    for d in &t.depends_on {
        let dep = by_id.get(d).with_context(|| format!("no task #{d} to depend on"))?;
        if *d == t.id {
            bail!("a task can't depend on itself");
        }
        if dep.project_id != t.project_id {
            bail!("a task can only depend on tasks in the same project");
        }
    }
    // Tasks that depend on this one (stored), which have to stay in its project.
    if tasks.iter().any(|x| x.id != t.id && x.depends_on.contains(&t.id) && x.project_id != t.project_id) {
        bail!("other tasks depend on this one; it has to stay in their project");
    }
    // Walk from its dependencies: reaching it again is a loop.
    let mut stack = t.depends_on.clone();
    let mut seen = std::collections::HashSet::new();
    while let Some(id) = stack.pop() {
        if id == t.id {
            bail!("those dependencies would go round in a circle");
        }
        if seen.insert(id)
            && let Some(x) = by_id.get(&id)
        {
            stack.extend(&x.depends_on);
        }
    }
    Ok(())
}

impl Db {
    /// All of the person's tasks, oldest first.
    pub fn tasks(&self) -> Result<Vec<Task>> {
        all(&self.c())
    }

    pub fn task(&self, id: i64) -> Result<Task> {
        get(&self.c(), id)?.with_context(|| format!("no task #{id}"))
    }

    /// Creates (no id) or edits a task from a partial patch, returning the whole task. Created from a source it
    /// already made a task from, returns that one unchanged. Marking a repeating task done records it and moves it
    /// on to its next due date, open with its steps unticked.
    pub fn task_save(&self, patch: &serde_json::Value) -> Result<Task> {
        let p: TaskPatch = serde_json::from_value(patch.clone()).context("that task isn't valid")?;
        let mut c = self.c();
        let tx = c.transaction()?;
        let t0 = now();
        let old = match p.id {
            Some(id) => Some(get(&tx, id)?.with_context(|| format!("no task #{id}"))?),
            None => None,
        };
        if let (Some(task), Some(seen)) = (&old, p.updated_at)
            && task.updated_at != seen
        {
            bail!("this task changed elsewhere; reopen it before saving");
        }
        if old.is_none()
            && let Some(Some(s)) = &p.source
            && let Some(id) = tx.query_row("SELECT id FROM tasks WHERE source_kind=?1 AND source_key=?2", params![s.kind, s.key.trim()], |r| r.get(0)).optional()?
        {
            return get(&tx, id)?.context("task gone");
        }
        let mut t = old.clone().unwrap_or(Task {
            id: 0,
            title: String::new(),
            notes: String::new(),
            due: String::new(),
            priority: "normal".into(),
            status: "open".into(),
            repeat: "none".into(),
            steps: vec![],
            depends_on: vec![],
            bot_id: None,
            project_id: None,
            source: None,
            completed: vec![],
            updated_at: t0,
        });

        if let Some(s) = p.title {
            t.title = line(&s, "a task title", 200)?;
        }
        if t.title.is_empty() {
            bail!("a task needs a title");
        }
        if let Some(s) = p.notes {
            if s.chars().count() > 10_000 {
                bail!("notes can be up to 10000 characters");
            }
            t.notes = s.trim().to_string();
        }
        if let Some(s) = p.due {
            let s = s.trim();
            if !s.is_empty() && (s.len() != 10 || s.starts_with("0000") || NaiveDate::parse_from_str(s, "%Y-%m-%d").is_err()) {
                bail!("a due date is YYYY-MM-DD");
            }
            t.due = s.to_string();
        }
        if let Some(s) = p.priority {
            if !["normal", "high", "low"].contains(&s.as_str()) {
                bail!("priority is normal, high or low");
            }
            t.priority = s;
        }
        if let Some(s) = p.repeat {
            if !["none", "daily", "weekly", "monthly"].contains(&s.as_str()) {
                bail!("repeat is none, daily, weekly or monthly");
            }
            t.repeat = s;
        }
        if let Some(steps) = p.steps {
            if steps.len() > 50 {
                bail!("a task can have up to 50 steps");
            }
            t.steps.clear();
            for s in steps {
                let text = line(&s.text, "a step", 200)?;
                if !text.is_empty() {
                    t.steps.push(TaskStep { text, done: s.done });
                }
            }
        }
        if let Some(mut deps) = p.depends_on {
            deps.sort_unstable();
            deps.dedup();
            if deps.len() > 50 {
                bail!("a task can depend on up to 50 others");
            }
            t.depends_on = deps;
        }
        if let Some(b) = p.bot_id {
            t.bot_id = b;
        }
        if let Some(pr) = p.project_id {
            t.project_id = pr;
        }
        if let Some(s) = p.source {
            match (&old, s) {
                (None, Some(s)) => {
                    if !SOURCE_KINDS.contains(&s.kind.as_str()) {
                        bail!("that isn't a kind of source");
                    }
                    let key = s.key.trim();
                    if key.is_empty() || key.len() > 200 {
                        bail!("a source needs a key of up to 200 characters");
                    }
                    t.source = Some(TaskSource { key: key.into(), label: line(&s.label, "a source label", 200)?, ..s });
                }
                (None, None) => {}
                // Where it came from stays as it was; sending it back unchanged is fine.
                (Some(o), s) if o.source.as_ref().map(|x| (&x.kind, &x.key)) == s.as_ref().map(|x| (&x.kind, &x.key)) => {}
                _ => bail!("a task's source can't be changed"),
            }
        }

        // A bot or project set now is checked; one that was already there (a member since removed) isn't held against
        // an edit of something else.
        if old.as_ref().is_none_or(|o| o.bot_id != t.bot_id || o.project_id != t.project_id) {
            check_assignment(&tx, t.bot_id, t.project_id)?;
        }
        let mut tasks = all(&tx)?;
        if old.as_ref().is_none_or(|o| o.depends_on != t.depends_on || o.project_id != t.project_id) {
            check_dependencies(&tasks, &t)?;
        }

        if let Some(s) = p.status {
            if !["open", "waiting", "done"].contains(&s.as_str()) {
                bail!("status is open, waiting or done");
            }
            let was_done = t.status == "done";
            if s == "done" && !was_done {
                tasks.retain(|x| t.depends_on.contains(&x.id) && x.blocks_dependents());
                if let Some(x) = tasks.first() {
                    bail!("\"{}\" has to be done first", x.title);
                }
                t.completed.push(t0);
                if t.repeat == "none" {
                    t.status = s;
                } else {
                    t.due = next_due(&t.due, &t.repeat, p.today.as_deref().map(str::parse).transpose()?.unwrap_or_else(|| Local::now().date_naive()))?;
                    t.status = "open".into();
                    t.steps.iter_mut().for_each(|s| s.done = false);
                }
            } else if s != "done" && was_done {
                // Reopened: it wasn't done after all.
                t.completed.pop();
                t.status = s;
            } else {
                t.status = s;
            }
        }

        t.updated_at = old.as_ref().map_or(t0, |o| t0.max(o.updated_at + 1));
        let source = t.source.as_ref().map(serde_json::to_string).transpose()?;
        let (sk, sy) = (t.source.as_ref().map(|s| s.kind.as_str()), t.source.as_ref().map(|s| s.key.as_str()));
        if old.is_none() {
            tx.execute(
                "INSERT INTO tasks(title, notes, due, priority, status, repeat, steps, depends_on, bot_id, project_id, source, source_kind, source_key, completed, created_at, updated_at)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?15)",
                params![t.title, t.notes, t.due, t.priority, t.status, t.repeat, to_json(&t.steps), to_json(&t.depends_on), t.bot_id, t.project_id, source, sk, sy, to_json(&t.completed), t.updated_at],
            )?;
            t.id = tx.last_insert_rowid();
        } else {
            tx.execute(
                "UPDATE tasks SET title=?2, notes=?3, due=?4, priority=?5, status=?6, repeat=?7, steps=?8, depends_on=?9, bot_id=?10, project_id=?11, completed=?12, updated_at=?13 WHERE id=?1",
                params![t.id, t.title, t.notes, t.due, t.priority, t.status, t.repeat, to_json(&t.steps), to_json(&t.depends_on), t.bot_id, t.project_id, to_json(&t.completed), t.updated_at],
            )?;
        }
        tx.commit()?;
        Ok(t)
    }

    /// Deletes a task, and takes it off the tasks that waited on it.
    pub fn task_delete(&self, id: i64) -> Result<()> {
        let mut c = self.c();
        let tx = c.transaction()?;
        if tx.execute("DELETE FROM tasks WHERE id=?1", [id])? == 0 {
            bail!("no task #{id}");
        }
        let t0 = now();
        for mut t in all(&tx)?.into_iter().filter(|t| t.depends_on.contains(&id)) {
            t.depends_on.retain(|d| *d != id);
            tx.execute("UPDATE tasks SET depends_on=?2, updated_at=max(updated_at+1, ?3) WHERE id=?1", params![t.id, serde_json::to_string(&t.depends_on)?, t0])?;
        }
        tx.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn db() -> Db {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let p = std::env::temp_dir().join(format!("mimir-tasks-test-{}-{n}.db", std::process::id()));
        let _ = std::fs::remove_file(&p);
        Db::open(&p).unwrap()
    }

    fn bot(d: &Db, name: &str) -> i64 {
        let b = Bot {
            id: 0,
            name: name.into(),
            persona: String::new(),
            provider: "claude".into(),
            model: String::new(),
            base_url: String::new(),
            tools: String::new(),
            look: String::new(),
            workdir: String::new(),
            file_write: String::new(),
        };
        d.bot_save(&b).unwrap()
    }

    fn save(d: &Db, v: serde_json::Value) -> Result<Task> {
        d.task_save(&v)
    }

    #[test]
    fn creates_and_patches_partially() {
        let d = db();
        let t = save(&d, json!({"title": "  Pay   rent ", "due": "2030-01-05", "steps": [{"text": "log in"}, {"text": " "}]})).unwrap();
        assert_eq!((t.title.as_str(), t.priority.as_str(), t.status.as_str(), t.steps.len()), ("Pay rent", "normal", "open", 1));
        let t2 = save(&d, json!({"id": t.id, "notes": "from savings"})).unwrap();
        assert!(save(&d, json!({"id":t.id, "updated_at":t.updated_at, "notes":"stale"})).is_err());
        assert_eq!((t2.title.as_str(), t2.due.as_str(), t2.notes.as_str()), ("Pay rent", "2030-01-05", "from savings"));
        // The whole task sent back, with the fields Mimir keeps, is fine.
        let back = serde_json::to_value(&t2).unwrap();
        assert_eq!(save(&d, back).unwrap().notes, "from savings");
        assert_eq!(d.tasks().unwrap().len(), 1);

        for bad in [
            json!({"title": ""}),
            json!({"title": "x", "due": "5 Jan"}),
            json!({"title": "x", "priority": "urgent"}),
            json!({"title": "x", "status": "later"}),
            json!({"title": "x", "repeat": "yearly"}),
            json!({"title": "x", "colour": "red"}),
            json!({"id": 999, "title": "x"}),
            json!({"title": "x", "bot_id": 999}),
            json!({"title": "x", "project_id": 999}),
        ] {
            assert!(save(&d, bad.clone()).is_err(), "{bad}");
        }
    }

    #[test]
    fn erased_memory_id_can_be_reused_without_reusing_its_task() -> Result<()> {
        let d = db();
        let capture = |title: &str| -> Result<(i64, Task)> {
            let id = d.store("chat:0", "task", title, "Call the agent", "", None)?;
            let entry = d.entries("chat:0")?.remove(0);
            let task = d.task_save(&json!({"title":title,"source":{"kind":"memory","key":entry.capture_key,"label":title}}))?;
            Ok((id, task))
        };
        let (old_id, old) = capture("Before")?;
        assert_eq!(d.erase("chat:0", old_id)?, 1);
        let (new_id, new) = capture("After")?;
        assert_eq!(old_id, new_id);
        assert_ne!(old.id, new.id);
        assert_eq!(new.title, "After");
        assert_eq!(capture("After")?.1.id, new.id);
        Ok(())
    }

    #[test]
    fn deleting_a_reminder_releases_its_source_link_but_keeps_the_task() -> Result<()> {
        let d = db();
        let r = d.routine_once(1, 0, now() + 3600, "Review", false)?;
        let task = d.task_save(&json!({"title":"Review","source":{"kind":"routine","key":r.id.to_string(),"label":"Reminder"}}))?;
        assert!(d.routine_delete(0, r.id)?);
        assert!(d.task(task.id)?.source.is_none());
        let next = d.task_save(&json!({"title":"Follow up","source":{"kind":"routine","key":r.id.to_string(),"label":"Reminder"}}))?;
        assert_ne!(task.id, next.id);
        Ok(())
    }

    #[test]
    fn same_source_returns_existing_and_stays_put() {
        let d = db();
        let src = json!({"kind": "message", "key": "chat:1:42", "label": "Lunch?", "chat_id": 1});
        let a = save(&d, json!({"title": "Book lunch", "source": src})).unwrap();
        let b = save(&d, json!({"title": "Something else", "source": src})).unwrap();
        assert_eq!((a.id, b.title.as_str()), (b.id, "Book lunch"));
        assert_eq!(d.tasks().unwrap().len(), 1);
        assert!(save(&d, json!({"id": a.id, "source": {"kind": "email", "key": "x", "label": ""}})).is_err());
        assert!(save(&d, json!({"id": a.id, "source": null})).is_err());
        assert!(save(&d, json!({"title": "x", "source": {"kind": "rumour", "key": "x", "label": ""}})).is_err());
        let s = serde_json::to_value(&a.source).unwrap();
        assert_eq!(s, json!({"kind": "message", "key": "chat:1:42", "label": "Lunch?", "chat_id": 1}));
    }

    #[test]
    fn completion_and_reopen_keep_history() {
        let d = db();
        let t = save(&d, json!({"title": "Call mum"})).unwrap();
        let done = save(&d, json!({"id": t.id, "status": "done"})).unwrap();
        assert_eq!((done.status.as_str(), done.completed.len()), ("done", 1));
        // Saving it done again doesn't count twice.
        assert_eq!(save(&d, json!({"id": t.id, "status": "done"})).unwrap().completed.len(), 1);
        let open = save(&d, json!({"id": t.id, "status": "open"})).unwrap();
        assert_eq!((open.status.as_str(), open.completed.len()), ("open", 0));
    }

    #[test]
    fn repeating_task_moves_on_when_done() {
        let d = db();
        let t = save(&d, json!({"title": "Water plants", "repeat": "weekly", "due": "2099-03-01", "steps": [{"text": "ferns", "done": true}]})).unwrap();
        let n = save(&d, json!({"id": t.id, "status": "done"})).unwrap();
        assert_eq!((n.status.as_str(), n.due.as_str(), n.completed.len(), n.steps[0].done), ("open", "2099-03-08", 1, false));
        let n = save(&d, json!({"id": t.id, "status": "done"})).unwrap();
        assert_eq!((n.due.as_str(), n.completed.len()), ("2099-03-15", 2));

        let today = NaiveDate::from_ymd_opt(2030, 1, 10).unwrap();
        let daily = save(&d, json!({"title":"Call", "due":"2030-01-10", "repeat":"daily"})).unwrap();
        let next = save(&d, json!({"id":daily.id, "status":"done", "today":"2030-01-11"})).unwrap();
        assert_eq!(next.due, "2030-01-12");
        assert_eq!(next_due("2030-01-31", "monthly", today).unwrap(), "2030-02-28");
        assert_eq!(next_due("2029-12-01", "daily", today).unwrap(), "2030-01-11", "long overdue comes back after today");
        assert_eq!(next_due("", "weekly", today).unwrap(), "2030-01-17");
    }

    #[test]
    fn dependencies_are_checked() {
        let d = db();
        let a = save(&d, json!({"title": "A"})).unwrap();
        let b = save(&d, json!({"title": "B", "depends_on": [a.id, a.id]})).unwrap();
        assert_eq!(b.depends_on, vec![a.id]);
        assert!(save(&d, json!({"id": a.id, "depends_on": [b.id]})).is_err(), "cycle");
        assert!(save(&d, json!({"id": a.id, "depends_on": [a.id]})).is_err(), "self");
        assert!(save(&d, json!({"title": "C", "depends_on": [999]})).is_err(), "missing");
        assert!(save(&d, json!({"id": b.id, "status": "done"})).is_err(), "unfinished dependency");
        save(&d, json!({"id": a.id, "status": "done"})).unwrap();
        save(&d, json!({"id": b.id, "status": "done"})).unwrap();

        // A recurring prerequisite is satisfied by the first completed occurrence.
        let weekly = save(&d, json!({"title":"Check", "repeat":"weekly"})).unwrap();
        let follow = save(&d, json!({"title":"Review", "depends_on":[weekly.id]})).unwrap();
        assert!(save(&d, json!({"id":follow.id, "status":"done"})).is_err());
        save(&d, json!({"id":weekly.id, "status":"done"})).unwrap();
        save(&d, json!({"id":follow.id, "status":"done"})).unwrap();

        // Deleting a task takes it off those that waited on it.
        let c = save(&d, json!({"title": "C", "depends_on": [a.id]})).unwrap();
        d.task_delete(a.id).unwrap();
        assert!(d.task(c.id).unwrap().depends_on.is_empty());
        assert!(d.task_delete(a.id).is_err());
    }

    #[test]
    fn projects_scope_bots_and_dependencies() {
        let d = db();
        let (member, other) = (bot(&d, "Ada"), bot(&d, "Bo"));
        let p = d.project_save(&json!({"name": "House", "members": [member]})).unwrap();
        let t = save(&d, json!({"title": "Quotes", "project_id": p.id, "bot_id": member})).unwrap();
        assert_eq!((t.project_id, t.bot_id), (Some(p.id), Some(member)));
        assert!(save(&d, json!({"title": "x", "project_id": p.id, "bot_id": other})).is_err(), "not a member");
        // Outside a project any bot can be assigned.
        save(&d, json!({"title": "y", "bot_id": other})).unwrap();

        let loose = save(&d, json!({"title": "Loose"})).unwrap();
        assert!(save(&d, json!({"title": "z", "project_id": p.id, "depends_on": [loose.id]})).is_err(), "cross-project");
        let dep = save(&d, json!({"title": "After quotes", "project_id": p.id, "depends_on": [t.id]})).unwrap();
        assert!(save(&d, json!({"id": t.id, "project_id": null})).is_err(), "a dependent stays in its project");
        assert_eq!(dep.depends_on, vec![t.id]);

        d.project_save(&json!({"id": p.id, "archived": true})).unwrap();
        assert!(save(&d, json!({"title": "new", "project_id": p.id})).is_err(), "archived");
        // Its existing tasks can still be finished.
        save(&d, json!({"id": t.id, "status": "done"})).unwrap();
    }
}
