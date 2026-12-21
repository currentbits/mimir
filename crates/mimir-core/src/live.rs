//! Replies being written right now, so a UI can show them as they stream in. In-process only:
//! providers run in the host process (only tools run in the MCP subprocess).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

static DRAFTS: Mutex<Option<HashMap<(i64, i64), String>>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut HashMap<(i64, i64), String>) -> R) -> R {
    f(DRAFTS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new))
}

/// Said at the end of a draft whose reply changed course, until the new answer's first words.
const TURNING: &str = "_Changing course…_";

/// Append streamed text for (bot, chat).
pub fn push(bot: i64, chat: i64, delta: &str) {
    with(|m| {
        let d = m.entry((bot, chat)).or_default();
        if d.ends_with(TURNING) {
            d.clear();
        }
        d.push_str(delta)
    });
}

/// A new assistant message started (e.g. after a tool call): show only the current one (or that it's changing course).
pub fn reset(bot: i64, chat: i64) {
    with(|m| {
        let d = m.entry((bot, chat)).or_default();
        *d = if d.ends_with(TURNING) { TURNING.to_string() } else { String::new() };
    });
}

pub fn get(bot: i64, chat: i64) -> Option<String> {
    with(|m| m.get(&(bot, chat)).cloned())
}

pub fn end(bot: i64, chat: i64) {
    with(|m| m.remove(&(bot, chat)));
    set_step(bot, chat, None);
    inbox(|m| m.remove(&(bot, chat)));
}

/// The reply changed course (a message sent while it was being written): what it had so far, saying so, until the
/// new answer starts.
pub fn turned(bot: i64, chat: i64) {
    with(|m| {
        let d = m.entry((bot, chat)).or_default();
        *d = format!("{}\n\n{TURNING}", d.trim_end()).trim_start().to_string();
    });
}

/// Messages sent while a reply is being written, for the run writing it (steering).
#[derive(Default)]
struct Inbox {
    open: bool,
    waiting: Vec<String>,
    /// Taken in by the run: logged with the message it answers.
    taken: Vec<String>,
    bell: std::sync::Arc<tokio::sync::Notify>,
}

static INBOX: Mutex<Option<HashMap<(i64, i64), Inbox>>> = Mutex::new(None);

fn inbox<R>(f: impl FnOnce(&mut HashMap<(i64, i64), Inbox>) -> R) -> R {
    f(INBOX.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new))
}

/// A reply to a person started: messages sent before it ends can steer it.
pub fn listen(bot: i64, chat: i64) {
    inbox(|m| m.insert((bot, chat), Inbox { open: true, ..Default::default() }));
}

/// Rung when a message arrives for the reply being written; None when nothing there takes one.
pub fn bell(bot: i64, chat: i64) -> Option<std::sync::Arc<tokio::sync::Notify>> {
    inbox(|m| m.get(&(bot, chat)).filter(|i| i.open).map(|i| i.bell.clone()))
}

/// A message sent while a reply is being written here: true if that reply takes it in, false if it should wait its
/// turn as a message of its own (nothing being written, or it's just finishing).
pub fn steer(bot: i64, chat: i64, text: &str) -> bool {
    inbox(|m| match m.get_mut(&(bot, chat)).filter(|i| i.open) {
        Some(i) => {
            i.waiting.push(text.to_string());
            i.bell.notify_one();
            true
        }
        None => false,
    })
}

/// The messages waiting for the run to take in (and so taken).
pub fn steers(bot: i64, chat: i64) -> Vec<String> {
    inbox(|m| {
        let Some(i) = m.get_mut(&(bot, chat)) else { return vec![] };
        let w = std::mem::take(&mut i.waiting);
        i.taken.extend(w.iter().cloned());
        w
    })
}

/// The run has its answer: any message that just arrived, to take in first; with none, the inbox closes (one sent
/// from now on is a message of its own).
pub fn last_call(bot: i64, chat: i64) -> Vec<String> {
    let w = steers(bot, chat);
    if w.is_empty() {
        inbox(|m| m.get_mut(&(bot, chat)).map(|i| i.open = false));
    }
    w
}

/// Every message that steered this reply, in order.
pub fn steered(bot: i64, chat: i64) -> Vec<String> {
    inbox(|m| m.get(&(bot, chat)).map(|i| i.taken.iter().chain(&i.waiting).cloned().collect()).unwrap_or_default())
}

/// The task each run in progress runs in, by run id: Stop cuts off the exact run it was pressed for, never another
/// run that happens to share its bot and chat (a rehearsal, a tidy-up, a newer reply). A handed-over task asked and
/// waited for (ask_bot) runs inside its asker's task, so both share one. An entry lasts as long as its run.
static RUN_TASKS: Mutex<Option<HashMap<i64, tokio::task::Id>>> = Mutex::new(None);
/// Replies in their own task (`spawn_reply`) that haven't ended, by task: what Stop waits on. An entry lasts as long
/// as its task.
static REPLIES: Mutex<Option<HashMap<tokio::task::Id, Arc<ReplyState>>>> = Mutex::new(None);

fn run_tasks<R>(f: impl FnOnce(&mut HashMap<i64, tokio::task::Id>) -> R) -> R {
    f(RUN_TASKS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new))
}

fn replies<R>(f: impl FnOnce(&mut HashMap<tokio::task::Id, Arc<ReplyState>>) -> R) -> R {
    f(REPLIES.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new))
}

tokio::task_local! {
    /// The reply whose task this is, for the runs started in it.
    static REPLY: Arc<ReplyState>;
}

/// One reply's task, from spawn to end. Kept by the reply alone (and whoever waits on it), so nothing piles up.
struct ReplyState {
    marks: Mutex<Marks>,
    /// Closed when the task has ended, finished or cut off, and its runs have said whether they finished.
    ended: tokio::sync::watch::Receiver<()>,
}

#[derive(Default)]
struct Marks {
    ended: bool,
    /// Its future ran to the end (it answered, or failed and said so).
    completed: bool,
    /// It panicked: a crash, not a Stop.
    crashed: bool,
    /// Its reply's own run (`message`) ended by itself, answered (and saved) or failed: past where Stop has anything to
    /// save, though the task may not have returned yet.
    saved: bool,
    /// Runs started in it that never finished: they were dropped with it.
    cut: Vec<i64>,
}

impl ReplyState {
    fn marks(&self) -> std::sync::MutexGuard<'_, Marks> {
        self.marks.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// How a reply's task ended, once it has (`ReplyWatch::ended`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplyEnd {
    /// Cut off before its reply was saved: Stop has to save what was asked and written, once, and close `cut`.
    /// False when it finished on its own (or crashed) even if Stop was pressed as it did.
    pub stopped: bool,
    /// The runs it left unfinished, oldest first: its own and any it asked another bot and waited for.
    pub cut: Vec<i64>,
}

/// A reply in a task of its own, to wait on its end.
#[derive(Clone)]
pub struct ReplyWatch(Arc<ReplyState>);

impl ReplyWatch {
    /// Once its task has ended: how. Right away if it already has.
    pub async fn ended(&self) -> ReplyEnd {
        let mut rx = self.0.ended.clone();
        while rx.changed().await.is_ok() {}
        let m = self.0.marks();
        let mut cut = m.cut.clone();
        cut.sort_unstable();
        ReplyEnd { stopped: !m.completed && !m.crashed && !m.saved, cut }
    }
}

/// Marks the end when the reply's future goes, whether it finished, crashed or was cut off (even before it started).
struct End {
    state: Arc<ReplyState>,
    _tx: tokio::sync::watch::Sender<()>,
}

impl Drop for End {
    fn drop(&mut self) {
        replies(|m| {
            m.retain(|_, s| !Arc::ptr_eq(s, &self.state));
            self.state.marks().ended = true;
        });
        // `_tx` goes after this: waiters wake to the marks already set.
    }
}

/// A reply's future, then its end: fields drop in order, so every run in it has said whether it finished before the
/// end is marked.
struct Tracked<T> {
    fut: std::pin::Pin<Box<dyn std::future::Future<Output = T> + Send>>,
    end: End,
}

impl<T> std::future::Future for Tracked<T> {
    type Output = T;
    fn poll(self: std::pin::Pin<&mut Self>, cx: &mut std::task::Context<'_>) -> std::task::Poll<T> {
        let this = self.get_mut();
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| this.fut.as_mut().poll(cx))) {
            Ok(std::task::Poll::Ready(v)) => {
                this.end.state.marks().completed = true;
                std::task::Poll::Ready(v)
            }
            Ok(p) => p,
            Err(panic) => {
                this.end.state.marks().crashed = true;
                std::panic::resume_unwind(panic)
            }
        }
    }
}

/// Run a reply (a person's message being answered) in a task of its own that Stop can cut off: the runs started in it
/// say, when it ends, whether they finished (`ReplyWatch::ended`), and `reply_of` finds it by task until then.
pub fn spawn_reply<T: Send + 'static>(fut: impl std::future::Future<Output = T> + Send + 'static) -> (tokio::task::JoinHandle<T>, ReplyWatch) {
    let (tx, rx) = tokio::sync::watch::channel(());
    let state = Arc::new(ReplyState { marks: Mutex::default(), ended: rx });
    let tracked = Tracked { fut: Box::pin(fut), end: End { state: state.clone(), _tx: tx } };
    let task = tokio::spawn(REPLY.scope(state.clone(), tracked));
    // Under the same lock End takes: one that has already ended is never left behind.
    replies(|m| {
        if !state.marks().ended {
            m.insert(task.id(), state.clone());
        }
    });
    (task, ReplyWatch(state))
}

/// The reply running in this task, until it ends.
pub fn reply_of(task: tokio::task::Id) -> Option<ReplyWatch> {
    replies(|m| m.get(&task).cloned()).map(ReplyWatch)
}

/// A run in progress, tied to the task it runs in until it finishes or is dropped (`run_begin`).
pub struct RunTask {
    run: i64,
    /// The reply it's part of, if it runs in one's task.
    reply: Option<Arc<ReplyState>>,
    /// It is that reply's own run (`message`): once it ends by itself, Stop has nothing to save.
    is_reply: bool,
    done: bool,
}

/// A run started in the current task (none outside one: nothing can stop it there). `is_reply` for a person's message
/// being answered, whose finishing saves what was asked and answered.
pub fn run_begin(run: i64, is_reply: bool) -> RunTask {
    if let Some(t) = tokio::task::try_id() {
        run_tasks(|m| m.insert(run, t));
    }
    RunTask { run, reply: REPLY.try_with(Arc::clone).ok(), is_reply, done: false }
}

impl RunTask {
    /// It ended on its own, finished or failed, and closed its run: nothing for Stop to close.
    pub fn finish(mut self) {
        self.done = true;
        if let (true, Some(r)) = (self.is_reply, &self.reply) {
            r.marks().saved = true;
        }
    }
}

impl Drop for RunTask {
    fn drop(&mut self) {
        run_tasks(|m| m.remove(&self.run));
        // Dropped unfinished: its reply's task was cut off (or crashed) mid-run. Only a reply's task keeps the note.
        if let (false, Some(r)) = (self.done, &self.reply) {
            r.marks().cut.push(self.run);
        }
    }
}

/// The task a run in progress runs in; None once it has ended (or for one no task can stop).
pub fn run_task(run: i64) -> Option<tokio::task::Id> {
    run_tasks(|m| m.get(&run).copied())
}

/// What the bot is doing right now ("Searching memory"), while a reply is in progress.
static STEPS: Mutex<Option<HashMap<(i64, i64), String>>> = Mutex::new(None);

pub fn set_step(bot: i64, chat: i64, step: Option<String>) {
    let mut g = STEPS.lock().unwrap_or_else(|e| e.into_inner());
    let m = g.get_or_insert_with(HashMap::new);
    match step {
        Some(s) => m.insert((bot, chat), s),
        None => m.remove(&(bot, chat)),
    };
}

pub fn step(bot: i64, chat: i64) -> Option<String> {
    STEPS.lock().unwrap_or_else(|e| e.into_inner()).as_ref()?.get(&(bot, chat)).cloned()
}

/// A tool name in words, for "what it's doing now", whichever name the model used (see tools::canonical).
pub fn step_label(tool: &str) -> String {
    let t = crate::tools::canonical(tool);
    match t.as_str() {
        "memory_search" => "Searching memory".into(),
        "memory_store" => "Saving to memory".into(),
        "memory_forget" => "Forgetting a memory".into(),
        "routine_create" => "Scheduling".into(),
        "routine_list" => "Looking at routines".into(),
        "routine_update" => "Changing a routine".into(),
        "routine_delete" => "Deleting a routine".into(),
        "web_fetch" => "Reading a web page".into(),
        "meeting_search" | "meeting_read" => "Looking at your meetings".into(),
        "chat_search" => "Looking through earlier chats".into(),
        "calendar_list" => "Looking at your calendar".into(),
        "calendar_add" => "Making a calendar link".into(),
        "calendar_create" => "Adding to your calendar".into(),
        "email_search" => "Looking through your email".into(),
        "email_read" => "Reading an email".into(),
        "email_draft" => "Writing an email draft".into(),
        "email_hand_over" => "Handing an email to you".into(),
        "email_send" => "Sending an email".into(),
        "file_list" | "file_read" => "Looking at the workspace".into(),
        "file_write" => "Writing a file".into(),
        "file_delete" => "Deleting a file".into(),
        "file_export" => "Copying files to your folder".into(),
        "shell_run" => "Running a command".into(),
        "mail_send" => "Sending an email from Mail".into(),
        "messages_send" => "Sending a message".into(),
        "app_open" => "Opening an app".into(),
        "send_file" => "Sending a file".into(),
        "card_read" => "Reading the pinned cards".into(),
        "card_write" => "Updating a pinned card".into(),
        "goal_set" => "Setting the goal".into(),
        "goal_update" => "Updating the goal".into(),
        "skill_save" => "Writing it down as a skill".into(),
        "skill_view" => "Reading a skill".into(),
        "plan_propose" => "Waiting for your OK on a plan".into(),
        "ask_bot" => "Asking another bot".into(),
        "ask_choice" => "Asking you a question".into(),
        "progress_set" => "Ticking off a step".into(),
        "bot_create" => "Creating a bot".into(),
        "web_search" =>"Searching the web".into(),
        "x_search" => "Searching X".into(),
        _ if t.starts_with("computer_") => "Using the computer".into(),
        _ => match t.split_once("__") {
            Some(("browser", _)) => "Using the browser".into(),
            Some((server, _)) => format!("Using {server}"),
            None => format!("Using {}", t.replace('_', " ")),
        },
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn drafts() {
        super::push(7, 1, "Hel");
        super::push(7, 1, "lo");
        assert_eq!(super::get(7, 1).as_deref(), Some("Hello"));
        super::reset(7, 1);
        assert_eq!(super::get(7, 1).as_deref(), Some(""));
        super::end(7, 1);
        assert_eq!(super::get(7, 1), None);
    }

    #[test]
    fn steering() {
        use super::*;
        assert!(!steer(8, 1, "nobody's writing"), "no reply in progress: a message of its own");
        listen(8, 1);
        push(8, 1, "Here's the month");
        assert!(steer(8, 1, "only this week"));
        turned(8, 1);
        assert_eq!(get(8, 1).as_deref(), Some("Here's the month\n\n_Changing course…_"));
        reset(8, 1);
        assert_eq!(get(8, 1).as_deref(), Some("_Changing course…_"), "said until the new answer starts");
        push(8, 1, "This week");
        assert_eq!(get(8, 1).as_deref(), Some("This week"));
        assert_eq!(steers(8, 1), ["only this week"]);
        assert!(steers(8, 1).is_empty(), "taken once");
        assert!(steer(8, 1, "and in French"));
        assert_eq!(last_call(8, 1), ["and in French"], "one that arrived as it finished is still taken in");
        assert!(last_call(8, 1).is_empty());
        assert!(!steer(8, 1, "too late"), "closed: waits its turn");
        assert_eq!(steered(8, 1), ["only this week", "and in French"]);
        end(8, 1);
        assert!(steered(8, 1).is_empty() && bell(8, 1).is_none());
    }

    #[tokio::test]
    async fn a_run_is_tied_to_its_own_task() {
        use super::*;
        // Finished on its own: gone, nothing left to close, and its reply not taken for one Stop cut off.
        let (done, cut_off) = (900_001, 900_002);
        let (t, watch) = spawn_reply(async move {
            let id = tokio::task::id();
            run_begin(done, true).finish();
            id
        });
        let id = t.await.unwrap();
        assert_eq!(run_task(done), None);
        assert_eq!(watch.ended().await, ReplyEnd { stopped: false, cut: vec![] });
        assert!(reply_of(id).is_none(), "an ended reply isn't kept");
        // Cut off mid-run: exactly that run (and the one it asked another bot, in the same task) was left unfinished.
        let (tx, rx) = tokio::sync::oneshot::channel();
        let (t, watch) = spawn_reply(async move {
            let _a = run_begin(cut_off, true);
            let _b = run_begin(cut_off + 1, false);
            tx.send(()).unwrap();
            std::future::pending::<()>().await
        });
        rx.await.unwrap();
        assert_eq!(run_task(cut_off), Some(t.id()));
        assert_eq!(run_task(cut_off + 1), Some(t.id()));
        let id = t.id();
        let found = reply_of(id).expect("found by its task while it runs");
        t.abort();
        // Stop's side waits for the cut to take effect, without the task's handle.
        assert_eq!(found.ended().await, ReplyEnd { stopped: true, cut: vec![cut_off, cut_off + 1] });
        assert!(t.await.unwrap_err().is_cancelled());
        assert_eq!(watch.ended().await, ReplyEnd { stopped: true, cut: vec![cut_off, cut_off + 1] }, "the same for every waiter");
        assert_eq!(run_task(cut_off), None, "a stopped run can't be stopped again");
        assert!(reply_of(id).is_none());
        // Cut off after its reply was saved (a step after the answer): nothing for Stop to save or close.
        let (tx, rx) = tokio::sync::oneshot::channel();
        let (t, watch) = spawn_reply(async move {
            run_begin(900_003, true).finish();
            tx.send(()).unwrap();
            std::future::pending::<()>().await
        });
        rx.await.unwrap();
        t.abort();
        assert_eq!(watch.ended().await, ReplyEnd { stopped: false, cut: vec![] });
        // A helper that ended on its own before the cut isn't closed again; the reply still is.
        let (tx, rx) = tokio::sync::oneshot::channel();
        let (t, watch) = spawn_reply(async move {
            let _a = run_begin(900_004, true);
            run_begin(900_005, false).finish();
            tx.send(()).unwrap();
            std::future::pending::<()>().await
        });
        rx.await.unwrap();
        t.abort();
        assert_eq!(watch.ended().await, ReplyEnd { stopped: true, cut: vec![900_004] });
        // Stop pressed as it finished: the abort comes too late, so nothing is taken for stopped.
        let (t, watch) = spawn_reply(async move {
            let _a = run_begin(900_006, true);
            7
        });
        let late = t.abort_handle();
        assert_eq!(t.await.unwrap(), 7);
        late.abort();
        assert_eq!(watch.ended().await, ReplyEnd { stopped: false, cut: vec![900_006] }, "dropped unfinished, but not by a Stop");
        // Cut off before it ever ran (this test's runtime runs it only once this yields): stopped, with no run to close.
        let (t, watch) = spawn_reply(async move { run_begin(900_007, true).finish() });
        t.abort();
        assert_eq!(watch.ended().await, ReplyEnd { stopped: true, cut: vec![] });
        assert!(t.await.unwrap_err().is_cancelled());
        assert_eq!(run_task(900_007), None);
        // A crash isn't a Stop.
        let (t, watch) = spawn_reply(async move {
            let _a = run_begin(900_008, true);
            panic!("boom")
        });
        assert!(t.await.unwrap_err().is_panic());
        assert_eq!(watch.ended().await, ReplyEnd { stopped: false, cut: vec![900_008] });
        // Outside a reply's task the run is tied to its task but nothing is kept once it's dropped.
        let t = tokio::spawn(async { drop(run_begin(900_010, false)) });
        t.await.unwrap();
        assert_eq!(run_task(900_010), None);
        // Outside a task nothing is recorded.
        let _r = std::thread::spawn(|| run_begin(900_009, false)).join().unwrap();
        assert_eq!(run_task(900_009), None);
    }
}
