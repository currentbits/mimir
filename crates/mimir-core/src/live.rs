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
    stirred();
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
    stirred();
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
    /// When a message last reached it (unix ms): the person steering it is something happening.
    at: i64,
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
            i.at = now_ms();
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

/// When a message last steered the reply being written here (unix ms).
pub fn steered_at(bot: i64, chat: i64) -> Option<i64> {
    inbox(|m| m.get(&(bot, chat)).map(|i| i.at).filter(|t| *t > 0))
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
    /// Its own task, so its time limit (or nothing happening) can cut it off.
    abort: std::sync::OnceLock<tokio::task::AbortHandle>,
}

#[derive(Default)]
struct Marks {
    /// Its clock: when it started, its limits, when it stops unless Wait is pressed (all unix ms but the limits).
    clock: Clock,
    /// Cut off (or being cut off) by the person, or by Mimir for a reason: the first to say so is the one that did.
    claimed: Option<Option<Cut>>,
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
    /// Its own run (`message`), once started.
    run: Option<i64>,
}

/// Between two looks at a reply's clock (a second apart: `in_time`, `guard`), a gap this long means the computer slept or
/// its clock was set, not that the reply took that long.
const ASLEEP_MS: i64 = 30_000;

/// A reply's clock (unix ms), from `spawn_reply` to its end.
#[derive(Debug, Clone, Copy, Default)]
struct Clock {
    started: i64,
    limits: Limits,
    /// It's stopped at this time unless Wait is pressed: `limits.turn` from the start, moved by each Wait.
    deadline: i64,
    /// The last Wait holds off the stop for nothing happening until then.
    held: i64,
    /// How often Wait was pressed: a notice in a chat app puts up fresh buttons after each.
    waits: u32,
    /// The notice ("Still working…") shows from this time.
    notice: i64,
    /// The last sign of life seen in its own task: text, a step, a line from the AI's program.
    life: i64,
    /// A tool has been running since then (it has its own time limit).
    tool: Option<i64>,
    /// Waiting on something that gives no signs while it works (an answer that isn't streamed): never idle then.
    blind: bool,
    /// When the clock was last looked at.
    seen: i64,
}

impl Clock {
    /// The time now, for every use of this clock. Time the computer slept (a closed laptop) or its clock jumped is
    /// passed over, by moving the whole clock along: it counts neither towards the time limit nor as nothing happening.
    fn now(&mut self) -> i64 {
        self.look(now_ms())
    }

    fn look(&mut self, now: i64) -> i64 {
        let gap = now - self.seen;
        if self.seen > 0 && !(-ASLEEP_MS..=ASLEEP_MS).contains(&gap) {
            for t in [&mut self.started, &mut self.deadline, &mut self.notice, &mut self.life] {
                *t += gap;
            }
            if self.held > 0 {
                self.held += gap;
            }
            self.tool = self.tool.map(|t| t + gap);
        }
        self.seen = now;
        now
    }
}

/// Why Mimir cut a reply off, rather than the person.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cut {
    /// Nothing happened for this many seconds (the setting `stall_secs`).
    Idle(u64),
    /// It reached its time limit, this many seconds after it started.
    Limit(u64),
}

/// How long a reply may take, in seconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(default)]
pub struct Limits {
    /// With nobody pressing Wait: 10 minutes, as every run had before. Routines and other unattended runs always.
    pub turn: u64,
    /// Each Wait gives this much more, counted from the moment it's pressed...
    pub more: u64,
    /// ...but never past this from the start.
    pub most: u64,
    /// The notice shows after twice the bot's usual reply, but never before `notice_min` and at `notice_max` at the latest.
    pub notice_min: u64,
    pub notice_max: u64,
    /// How often a reply's watch looks, in milliseconds.
    pub tick_ms: u64,
}

impl Default for Limits {
    fn default() -> Limits {
        Limits { turn: 600, more: 600, most: 3600, notice_min: 120, notice_max: 300, tick_ms: 1000 }
    }
}

/// The setting a debug build (the tests, CI's end-to-end runs) reads shorter limits from, as JSON. Nothing in the app
/// sets it, and a release build never reads it.
pub const TEST_LIMITS: &str = "test:reply_limits";

impl Limits {
    pub fn of(db: &crate::db::Db) -> Limits {
        if !cfg!(debug_assertions) {
            return Limits::default();
        }
        db.setting(TEST_LIMITS).ok().flatten().and_then(|v| serde_json::from_str(&v).ok()).unwrap_or_default()
    }

    /// When the notice shows, in seconds from the start: twice the bot's usual reply, within its floor and ceiling; the
    /// ceiling for a bot without enough replies to tell.
    pub fn notice_after(&self, usual: Option<i64>) -> u64 {
        usual.map_or(self.notice_max, |u| (2 * u.max(0) as u64).clamp(self.notice_min, self.notice_max))
    }
}

/// Unix time in milliseconds: a reply's clock, comparable with the run log's seconds.
pub fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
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
    /// Mimir cut it off, not the person, and why: whoever waits on it says so and saves what was written.
    pub why: Option<Cut>,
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
        let stopped = !m.completed && !m.crashed && !m.saved;
        ReplyEnd { stopped, cut, why: m.claimed.flatten().filter(|_| stopped) }
    }

    /// The person stops it (a Stop button, /stop): true unless Mimir is cutting it off already, which then says why.
    pub fn claim(&self) -> bool {
        self.0.claim(None)
    }

    /// Where its clock is (unix seconds).
    pub fn clock(&self) -> ReplyClock {
        let mut m = self.0.marks();
        m.clock.now();
        let c = &m.clock;
        let most = c.started + c.limits.most as i64 * 1000;
        ReplyClock {
            started_at: c.started / 1000,
            notice_at: c.notice / 1000,
            stops_at: c.deadline / 1000,
            held_until: (c.held > 0).then_some(c.held / 1000),
            waits: c.waits,
            can_wait: c.deadline < most,
            more: c.limits.more,
            most: c.limits.most,
            run: m.run,
        }
    }

    /// Wait: `Limits::more` from now, to the deadline and before the stop for nothing happening, never past `most`
    /// from the start. The minutes it now has left; None once it has ended (or is being cut off).
    pub fn wait(&self) -> Option<u64> {
        let mut m = self.0.marks();
        if m.ended || m.claimed.is_some() {
            return None;
        }
        let c = &mut m.clock;
        let now = c.now();
        let until = (now + c.limits.more as i64 * 1000).min(c.started + c.limits.most as i64 * 1000);
        c.deadline = c.deadline.max(until);
        c.held = c.held.max(until);
        c.waits += 1;
        Some(((c.deadline - now).max(0) as u64).div_ceil(60_000))
    }

    /// Its own run, once it has started.
    pub fn run(&self) -> Option<i64> {
        self.0.marks().run
    }
}

/// A reply's clock as a UI shows it (unix seconds).
#[derive(Debug, Clone, serde::Serialize)]
pub struct ReplyClock {
    pub started_at: i64,
    /// The notice ("Still working…") shows from then.
    pub notice_at: i64,
    /// It's stopped then, unless Wait is pressed.
    pub stops_at: i64,
    /// The last Wait holds off the stop for nothing happening until then.
    pub held_until: Option<i64>,
    pub waits: u32,
    /// Wait can still buy time (it isn't at the longest a reply may take).
    pub can_wait: bool,
    /// What each Wait gives, and the longest a reply may take, in seconds.
    pub more: u64,
    pub most: u64,
    pub run: Option<i64>,
}

impl ReplyState {
    /// Cut off by the person (None) or by Mimir (why): only the first claim counts, and Mimir aborts its task.
    fn claim(&self, why: Option<Cut>) -> bool {
        {
            let mut m = self.marks();
            if m.ended || m.claimed.is_some() {
                return false;
            }
            m.claimed = Some(why);
        }
        if why.is_some()
            && let Some(a) = self.abort.get()
        {
            a.abort();
        }
        true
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
    let now = now_ms();
    let limits = Limits::default();
    let clock = Clock { started: now, limits, deadline: now + limits.turn as i64 * 1000, notice: now + limits.notice_max as i64 * 1000, life: now, seen: now, ..Default::default() };
    let state = Arc::new(ReplyState { marks: Mutex::new(Marks { clock, ..Default::default() }), ended: rx, abort: Default::default() });
    let tracked = Tracked { fut: Box::pin(fut), end: End { state: state.clone(), _tx: tx } };
    let task = tokio::spawn(REPLY.scope(state.clone(), tracked));
    let _ = state.abort.set(task.abort_handle());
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
    let reply = REPLY.try_with(Arc::clone).ok();
    if let (true, Some(r)) = (is_reply, &reply) {
        r.marks().run.get_or_insert(run);
    }
    RunTask { run, reply, is_reply, done: false }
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

fn this_reply(f: impl FnOnce(&mut Clock)) {
    let _ = REPLY.try_with(|r| f(&mut r.marks().clock));
}

/// Something happened in the reply running in this task: text or thinking streamed in, a step, a line from the AI's
/// program. Outside a reply's task, nothing.
pub fn stirred() {
    this_reply(|c| c.life = c.now());
}

/// A tool starts (true) or is done (false) in the reply running in this task. While one runs within its own time limit
/// the reply isn't taken for stuck: it may be waiting on a page, a command or your OK.
pub fn tool(running: bool) {
    this_reply(|c| {
        c.life = c.now();
        c.tool = running.then_some(c.life);
    });
}

/// The reply running in this task waits on something that gives no signs while it works (an AI answer that isn't
/// streamed), or no longer does: nothing happening can't be told from working then, so it isn't stopped for it.
pub fn blind(on: bool) {
    this_reply(|c| {
        c.life = c.now();
        c.blind = on;
    });
}

/// A provider call within its reply's time limit. A person's reply (`attended`, in its own task: `spawn_reply`) runs
/// until its deadline, which each Wait moves; reaching it cuts the reply off as stopped at its limit, so then this never
/// returns. Anything else (a routine, a helper bot's part, a guest mode reply) gets `Limits::turn` from now, as before:
/// None when that ran out. Boxed: a bot asking another nests replies, and a debug build's stack is small.
pub fn in_time<'a, F>(db: &crate::db::Db, attended: bool, fut: F) -> std::pin::Pin<Box<dyn std::future::Future<Output = Option<F::Output>> + Send + 'a>>
where
    F: std::future::Future + Send + 'a,
    F::Output: Send,
{
    let turn = std::time::Duration::from_secs(Limits::of(db).turn);
    Box::pin(async move {
        let reply = if attended { REPLY.try_with(Arc::clone).ok() } else { None };
        let Some(r) = reply else { return tokio::time::timeout(turn, fut).await.ok() };
        tokio::pin!(fut);
        loop {
            let (c, now) = {
                let mut m = r.marks();
                let now = m.clock.now();
                (m.clock, now)
            };
            let left = c.deadline - now;
            if left <= 0 {
                r.claim(Some(Cut::Limit(((c.deadline - c.started) / 1000) as u64)));
                // Cut off: its task goes at this await.
                return std::future::pending().await;
            }
            tokio::select! {
                out = &mut fut => return Some(out),
                _ = tokio::time::sleep(std::time::Duration::from_millis(left.min(1000) as u64)) => {}
            }
        }
    })
}

/// How long before a reply's limit it's looked at whether it waits for your OK (`verdict`).
const ASK_LEAD_MS: i64 = 5_000;

/// Seconds of nothing happening after which a reply is stopped (setting `stall_secs`; 0 = never).
pub const STALL_SECS: u64 = 300;
/// Unix seconds, noted now and then while a reply runs: after a crash it says about when replies were cut off.
pub const ALIVE_AT: &str = "alive_at";

pub fn stall_secs(db: &crate::db::Db) -> u64 {
    db.setting("stall_secs").ok().flatten().and_then(|v| v.parse().ok()).unwrap_or(STALL_SECS)
}

/// Watch a reply in its own task (`spawn_reply`) until it ends: set when its notice shows (from the bot's usual reply
/// time), and cut it off at its time limit, or when nothing has happened for `stall_secs`. Wait holds both off. While
/// it runs it also notes the time (`ALIVE_AT`) every half minute, so a note on a reply a restart cut off can say when.
pub fn guard(db: crate::db::Db, bot: i64, chat: i64, watch: &ReplyWatch) {
    let state = watch.0.clone();
    let limits = Limits::of(&db);
    let usual = db.usual_secs(bot).ok().flatten();
    {
        let mut m = state.marks();
        let c = &mut m.clock;
        c.limits = limits;
        // A Wait pressed before this (`held`) still counts.
        c.deadline = (c.started + limits.turn as i64 * 1000).max(c.held).min(c.started + limits.most as i64 * 1000);
        c.notice = c.started + limits.notice_after(usual) as i64 * 1000;
    }
    let mut ended = state.ended.clone();
    tokio::spawn(async move {
        let mut beat = 0;
        loop {
            tokio::select! {
                r = ended.changed() => if r.is_err() { return },
                _ = tokio::time::sleep(std::time::Duration::from_millis(limits.tick_ms.max(50))) => {}
            }
            let now = state.marks().clock.now();
            if now - beat >= 30_000 {
                beat = now;
                if let Err(e) = db.set_setting(ALIVE_AT, &(now / 1000).to_string()) {
                    eprintln!("reply watch: {e:#}");
                }
            }
            if let Some(why) = verdict(&db, bot, chat, &state, now) {
                state.claim(Some(why));
            }
        }
    });
}

/// Whether to cut a reply off now, and why: its time limit (later while it waits for your OK), or nothing happening for
/// `stall_secs`. The latter never while it waits for your OK, a tool runs within its own time limit, a helper bot works on its part, the AI gives no signs while it
/// works, or a Wait holds.
fn verdict(db: &crate::db::Db, bot: i64, chat: i64, state: &ReplyState, now: i64) -> Option<Cut> {
    let (c, run) = {
        let m = state.marks();
        if m.ended || m.claimed.is_some() {
            return None;
        }
        (m.clock, m.run)
    };
    // Coming up to its limit while it waits for your OK: it gets until that runs out, and a minute to finish (never past
    // the longest a reply may take). Else the OK you give on time, from your phone say, would come too late.
    if now + ASK_LEAD_MS >= c.deadline
        && let Some(until) = db.run_asks_until(run, bot, chat).ok().flatten()
    {
        let mut m = state.marks();
        let c = &mut m.clock;
        c.deadline = c.deadline.max((until * 1000 + 60_000).min(c.started + c.limits.most as i64 * 1000));
        if now < c.deadline {
            return None;
        }
    }
    if now >= c.deadline {
        return Some(Cut::Limit(((c.deadline - c.started) / 1000) as u64));
    }
    let stall = stall_secs(db);
    // A tool's own limit is the 10 minutes the AI's programs give each (provider.rs TOOL_TIMEOUT).
    if stall == 0 || c.blind || now < c.held || c.tool.is_some_and(|t| now - t < c.limits.turn as i64 * 1000) {
        return None;
    }
    let life = db.run_life(run, bot, chat).ok()?;
    let own = state.abort.get().map(|a| a.id());
    // A helper still at its part, in this task or another process; not a hand-off that runs on its own (ask_bot later).
    if life.waiting || life.helpers.iter().any(|h| run_task(*h).is_none_or(|t| Some(t) == own)) {
        return None;
    }
    let last = [Some(c.life), steered_at(bot, chat), life.last.map(|t| t * 1000)].into_iter().flatten().max().unwrap_or(c.started);
    (now - last >= stall as i64 * 1000).then_some(Cut::Idle(stall))
}

/// What the bot is doing right now ("Searching memory"), while a reply is in progress.
static STEPS: Mutex<Option<HashMap<(i64, i64), String>>> = Mutex::new(None);

pub fn set_step(bot: i64, chat: i64, step: Option<String>) {
    stirred();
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
        assert_eq!(watch.ended().await, ReplyEnd { stopped: false, cut: vec![], why: None });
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
        assert_eq!(found.ended().await, ReplyEnd { stopped: true, cut: vec![cut_off, cut_off + 1], why: None });
        assert!(t.await.unwrap_err().is_cancelled());
        assert_eq!(watch.ended().await, ReplyEnd { stopped: true, cut: vec![cut_off, cut_off + 1], why: None }, "the same for every waiter");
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
        assert_eq!(watch.ended().await, ReplyEnd { stopped: false, cut: vec![], why: None });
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
        assert_eq!(watch.ended().await, ReplyEnd { stopped: true, cut: vec![900_004], why: None });
        // Stop pressed as it finished: the abort comes too late, so nothing is taken for stopped.
        let (t, watch) = spawn_reply(async move {
            let _a = run_begin(900_006, true);
            7
        });
        let late = t.abort_handle();
        assert_eq!(t.await.unwrap(), 7);
        late.abort();
        assert_eq!(watch.ended().await, ReplyEnd { stopped: false, cut: vec![900_006], why: None }, "dropped unfinished, but not by a Stop");
        // Cut off before it ever ran (this test's runtime runs it only once this yields): stopped, with no run to close.
        let (t, watch) = spawn_reply(async move { run_begin(900_007, true).finish() });
        t.abort();
        assert_eq!(watch.ended().await, ReplyEnd { stopped: true, cut: vec![], why: None });
        assert!(t.await.unwrap_err().is_cancelled());
        assert_eq!(run_task(900_007), None);
        // A crash isn't a Stop.
        let (t, watch) = spawn_reply(async move {
            let _a = run_begin(900_008, true);
            panic!("boom")
        });
        assert!(t.await.unwrap_err().is_panic());
        assert_eq!(watch.ended().await, ReplyEnd { stopped: false, cut: vec![900_008], why: None });
        // Outside a reply's task the run is tied to its task but nothing is kept once it's dropped.
        let t = tokio::spawn(async { drop(run_begin(900_010, false)) });
        t.await.unwrap();
        assert_eq!(run_task(900_010), None);
        // Outside a task nothing is recorded.
        let _r = std::thread::spawn(|| run_begin(900_009, false)).join().unwrap();
        assert_eq!(run_task(900_009), None);
    }

    fn db(limits: &str) -> crate::db::Db {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let p = std::env::temp_dir().join(format!("mimir-live-{}-{n}.db", std::process::id()));
        let _ = std::fs::remove_file(&p);
        let db = crate::db::Db::open(&p).unwrap();
        db.set_setting(super::TEST_LIMITS, limits).unwrap();
        // Run ids of their own: runs in progress are kept by id for the whole process, other tests' too.
        let start = 960_000 + n as i64 * 1000;
        db.c().execute("INSERT INTO runs(id, bot_id, chat_id, trigger, provider, started_at, ended_at, status) VALUES (?1, 0, 0, 'message', 'test', 0, 0, 'ok')", [start]).unwrap();
        db
    }

    /// Whether a reply has ended by now, and why Mimir cut it off.
    fn gone(w: &super::ReplyWatch) -> Option<Option<super::Cut>> {
        let m = w.0.marks();
        m.ended.then_some(m.claimed.flatten())
    }

    #[tokio::test]
    async fn wait_buys_time_up_to_the_longest_but_never_for_what_runs_unattended() {
        use super::*;
        let db = db(r#"{"turn":2,"more":3,"most":6,"notice_min":1,"notice_max":3,"tick_ms":50}"#);
        assert_eq!(Limits::of(&db), Limits { turn: 2, more: 3, most: 6, notice_min: 1, notice_max: 3, tick_ms: 50 }, "a debug build reads the test limits");
        // The notice: twice the usual, within its floor and ceiling; the ceiling with too few replies to tell.
        let l = Limits::default();
        assert_eq!((l.notice_after(None), l.notice_after(Some(10)), l.notice_after(Some(100)), l.notice_after(Some(1000))), (300, 120, 200, 300));
        let ms = |n| tokio::time::sleep(std::time::Duration::from_millis(n));

        // Nobody presses Wait: cut off at the limit, as stopped by Mimir for that reason, not by the person.
        let d = db.clone();
        let (t, w) = spawn_reply(async move { in_time(&d, true, std::future::pending::<()>()).await });
        guard(db.clone(), 70, 1, &w);
        let c = w.clock();
        assert_eq!(c.stops_at - c.started_at, 2);
        assert!(c.can_wait && c.waits == 0);
        assert_eq!(w.ended().await, ReplyEnd { stopped: true, cut: vec![], why: Some(Cut::Limit(2)) });
        assert!(t.await.unwrap_err().is_cancelled());
        assert_eq!(w.wait(), None, "too late to wait");
        assert!(!w.claim(), "nor to stop");

        // Wait before the limit: it runs past it, to `more` from the press, and then stops at its new limit.
        let d = db.clone();
        let (t, w) = spawn_reply(async move { in_time(&d, true, std::future::pending::<()>()).await });
        guard(db.clone(), 70, 2, &w);
        ms(700).await;
        assert_eq!(w.wait(), Some(1), "about 3 s left: up to a minute more, as said");
        let c = w.clock();
        assert!(c.stops_at - c.started_at >= 3 && c.waits == 1 && c.held_until.is_some());
        while now_ms() / 1000 < c.started_at + 3 {
            ms(50).await;
        }
        assert_eq!(gone(&w), None, "still going past its old limit");
        assert_eq!(w.ended().await.why, Some(Cut::Limit(3)));
        assert!(t.await.unwrap_err().is_cancelled());

        // Wait again later: never past `most` from the start, and it says so.
        let capped = super::tests::db(r#"{"turn":3,"more":3,"most":4,"tick_ms":50}"#);
        let (t, w) = spawn_reply(std::future::pending::<()>());
        guard(capped, 70, 3, &w);
        w.wait();
        ms(1200).await;
        assert_eq!(w.wait(), Some(1));
        w.wait();
        let c = w.clock();
        assert_eq!((c.stops_at - c.started_at, c.waits, c.can_wait), (4, 3, false));
        t.abort();

        // A routine, a helper's part: `turn` from its start, whatever Wait says about the reply it runs in.
        let d = db.clone();
        let (t, w) = spawn_reply(async move { in_time(&d, false, tokio::time::sleep(std::time::Duration::from_secs(8))).await });
        w.wait();
        let start = std::time::Instant::now();
        assert_eq!(t.await.unwrap(), None, "ran out at its own limit");
        assert!(start.elapsed() < std::time::Duration::from_secs(5));
        // Outside a reply's task (guest mode), the same.
        assert_eq!(in_time(&db, true, async { 5 }).await, Some(5));
        assert_eq!(in_time(&db, true, tokio::time::sleep(std::time::Duration::from_secs(8))).await, None);
    }

    /// A closed laptop, or a clock set forward or back: the whole clock moves along, so none of it counts as the reply's time.
    #[test]
    fn time_asleep_doesnt_count() {
        use super::*;
        let mut c = Clock { started: 100_000, deadline: 700_000, notice: 400_000, life: 460_000, tool: Some(450_000), seen: 460_000, ..Default::default() };
        assert_eq!(c.look(461_000), 461_000);
        assert_eq!((c.started, c.deadline, c.life), (100_000, 700_000, 460_000), "a second is a second");
        c.look(461_000 + 3_600_000);
        assert_eq!((c.started, c.deadline, c.notice, c.life, c.tool), (3_700_000, 4_300_000, 4_000_000, 4_060_000, Some(4_050_000)));
        assert_eq!(c.held, 0, "no Wait, still none");
        c.look(461_000);
        assert_eq!((c.started, c.deadline), (100_000, 700_000), "and back");
    }

    /// It waits for your OK when its time is up: it gets until the ask runs out, and a minute; answered, the minute to
    /// finish. Never past the longest a reply may take.
    #[tokio::test]
    async fn an_ask_waiting_at_the_limit_is_not_cut_off() {
        use super::*;
        let db = db(r#"{"turn":2,"more":3,"most":600,"tick_ms":50}"#);
        let start = |bot: i64, asks: bool, d: crate::db::Db| {
            let (t, w) = spawn_reply(async move {
                let run = d.run_start(bot, 1, "message", None, "test").unwrap();
                let _r = run_begin(run, true);
                if asks {
                    d.approval_for_run(bot, 1, "calendar_create", "Add it", 120, "rule", None, Some(run)).unwrap();
                }
                in_time(&d, true, std::future::pending::<()>()).await
            });
            guard(db.clone(), bot, 1, &w);
            (t, w)
        };
        let (asks, plain) = (start(92, true, db.clone()), start(93, false, db.clone()));
        tokio::time::sleep(std::time::Duration::from_millis(3000)).await;
        assert_eq!(gone(&plain.1), Some(Some(Cut::Limit(2))));
        assert_eq!(gone(&asks.1), None, "an OK given now still counts");
        let c = asks.1.clock();
        assert!((178..=182).contains(&(c.stops_at - c.started_at)), "{c:?}");
        asks.0.abort();

        let capped = tests::db(r#"{"turn":2,"more":3,"most":3,"tick_ms":50}"#);
        let (t, w) = start(94, true, capped.clone());
        guard(capped, 94, 1, &w);
        assert_eq!(w.ended().await.why, Some(Cut::Limit(3)), "never past the longest");
        assert!(t.await.unwrap_err().is_cancelled());
    }

    #[tokio::test]
    async fn nothing_happening_stops_a_reply_but_waiting_for_you_or_a_tool_never_does() {
        use super::*;
        let db = db(r#"{"turn":30,"more":20,"most":60,"notice_min":1,"notice_max":3,"tick_ms":50}"#);
        db.set_setting("stall_secs", "2").unwrap();
        let reply = |bot: i64, f: Box<dyn FnOnce(crate::db::Db, i64) + Send>| {
            let d = db.clone();
            let (t, w) = spawn_reply(async move {
                let run = d.run_start(bot, 1, "message", None, "test").unwrap();
                let _r = run_begin(run, true);
                f(d, run);
                std::future::pending::<()>().await
            });
            guard(db.clone(), bot, 1, &w);
            (t, w)
        };
        let idle = reply(80, Box::new(|_, _| {}));
        let tool = reply(81, Box::new(|_, _| super::tool(true)));
        let asks = reply(82, Box::new(|d, run| drop(d.approval_for_run(82, 1, "email_send", "Send it?", 600, "tool", None, Some(run)))));
        // An older tool process notes no run: its ask goes by chat.
        let asks_by_chat = reply(83, Box::new(|d, _| drop(d.approval_create(83, 1, "email_send", "Send it?", 600, "tool", None))));
        let helper = reply(84, Box::new(|d, run| {
            let child = d.run_start(85, 1, "delegated", None, "test").unwrap();
            d.run_set_parent(child, run).unwrap();
        }));
        let blind = reply(86, Box::new(|_, _| super::blind(true)));
        let held = reply(87, Box::new(|_, _| {}));
        held.1.wait();
        let steered = reply(88, Box::new(|_, _| {}));
        listen(88, 1);
        let streams = reply(89, Box::new(|_, _| {}));
        // An ask in another chat, or one parked for later, is no reason to keep this one going.
        let elsewhere = reply(90, Box::new(|d, _| drop(d.approval_create(90, 2, "email_send", "Send it?", 600, "tool", None))));
        for _ in 0..11 {
            tokio::time::sleep(std::time::Duration::from_millis(300)).await;
            steer(88, 1, "and Friday?");
            REPLY.sync_scope(streams.1.0.clone(), stirred);
        }
        assert_eq!(gone(&idle.1), Some(Some(Cut::Idle(2))), "nothing happened for two seconds");
        assert_eq!(idle.1.ended().await, ReplyEnd { stopped: true, cut: vec![idle.1.run().unwrap()], why: Some(Cut::Idle(2)) });
        assert_eq!(gone(&elsewhere.1), Some(Some(Cut::Idle(2))));
        for (name, (_, w)) in [("tool", &tool), ("asks", &asks), ("asks by chat", &asks_by_chat), ("helper", &helper), ("blind", &blind), ("held", &held), ("steered", &steered), ("streams", &streams)] {
            assert_eq!(gone(w), None, "{name}: never idle");
        }
        // The setting off: never.
        db.set_setting("stall_secs", "0").unwrap();
        let off = reply(91, Box::new(|_, _| {}));
        tokio::time::sleep(std::time::Duration::from_millis(2500)).await;
        assert_eq!(gone(&off.1), None);
        for (t, _) in [tool, asks, asks_by_chat, helper, blind, held, steered, streams, off] {
            t.abort();
        }
        end(88, 1);
    }
}
