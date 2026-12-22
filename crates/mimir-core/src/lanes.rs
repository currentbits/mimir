//! One lane per chat for a listener's messages: each chat's are handled one at a time, in the order they came, while
//! other chats go on (a long voice note or a scanned PDF in one chat doesn't hold up the rest). A lane's task ends once
//! its chat has nothing waiting, so a bot in many chats keeps no idle workers; the next message starts a new one.

use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};

/// Chat → what's waiting in it. A chat is in the map exactly while its lane's task runs.
#[derive(Clone, Default)]
pub(crate) struct Lanes(Arc<Mutex<HashMap<String, VecDeque<BoxFuture<'static, ()>>>>>);

impl Lanes {
    /// `job` runs after everything already waiting in `chat`.
    pub(crate) fn push(&self, chat: &str, job: impl Future<Output = ()> + Send + 'static) {
        let mut lanes = self.0.lock().unwrap();
        if let Some(q) = lanes.get_mut(chat) {
            q.push_back(job.boxed());
            return;
        }
        lanes.insert(chat.to_string(), VecDeque::from([job.boxed()]));
        let (all, chat) = (self.0.clone(), chat.to_string());
        tokio::spawn(async move {
            loop {
                // Taken and, when there's none, let go of under one lock, so a push never lands in a lane that's ending.
                let job = {
                    let mut lanes = all.lock().unwrap();
                    match lanes.get_mut(&chat).and_then(VecDeque::pop_front) {
                        Some(job) => job,
                        None => {
                            lanes.remove(&chat);
                            return;
                        }
                    }
                };
                // A panic in one message mustn't leave the chat stuck behind it.
                if std::panic::AssertUnwindSafe(job).catch_unwind().await.is_err() {
                    eprintln!("a message in {chat} failed unexpectedly");
                }
            }
        });
    }

    /// The chats whose lane is running.
    #[cfg(test)]
    pub(crate) fn busy(&self) -> usize {
        self.0.lock().unwrap().len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[tokio::test]
    async fn a_chat_keeps_its_order_and_others_dont_wait() {
        let lanes = Lanes::default();
        let log: Arc<Mutex<Vec<String>>> = Default::default();
        let (release, held) = tokio::sync::oneshot::channel::<()>();
        // Chat a: a slow first message (a voice note being transcribed), then two quick ones.
        let l = log.clone();
        lanes.push("a", async move {
            let _ = held.await;
            l.lock().unwrap().push("a1".into());
        });
        for n in ["a2", "a3"] {
            let l = log.clone();
            lanes.push("a", async move { l.lock().unwrap().push(n.into()) });
        }
        // Chat b isn't held up by it.
        let l = log.clone();
        lanes.push("b", async move { l.lock().unwrap().push("b1".into()) });
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(*log.lock().unwrap(), ["b1"], "chat b went on; chat a's later messages wait for its first");
        release.send(()).unwrap();
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(*log.lock().unwrap(), ["b1", "a1", "a2", "a3"]);
        assert_eq!(lanes.busy(), 0, "no idle workers left behind");
        // A new message after that starts a lane again.
        let l = log.clone();
        lanes.push("a", async move { l.lock().unwrap().push("a4".into()) });
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert_eq!(log.lock().unwrap().last().map(String::as_str), Some("a4"));
        assert_eq!(lanes.busy(), 0);
    }

    #[tokio::test]
    async fn a_panic_doesnt_stall_the_chat() {
        let lanes = Lanes::default();
        let done = Arc::new(std::sync::atomic::AtomicBool::new(false));
        lanes.push("a", async { panic!("boom") });
        let d = done.clone();
        lanes.push("a", async move { d.store(true, std::sync::atomic::Ordering::SeqCst) });
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(done.load(std::sync::atomic::Ordering::SeqCst));
        assert_eq!(lanes.busy(), 0);
    }
}
