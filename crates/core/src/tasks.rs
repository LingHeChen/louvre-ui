//! Workers own only Send data. Callbacks and the VM stay on the owning thread.
use crate::{Error, Result};
use mlua::Function;
use std::{
    collections::{HashMap, VecDeque},
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
};

const PARALLELISM: usize = 4;
pub(crate) const CAPACITY: usize = 64;

#[derive(Clone, Default)]
pub struct Cancellation(Arc<AtomicBool>);

impl Cancellation {
    /// Check between chunks of expensive or blocking work. Cancellation
    /// immediately discards callbacks even if the worker is still stopping.
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
    fn cancel(&self) {
        self.0.store(true, Ordering::Release);
    }
}

/// A coalescing UI wakeup. One renderer should await it and then call Runtime::poll.
pub struct Updates(pub(crate) async_channel::Receiver<()>);

impl Updates {
    pub async fn changed(&self) -> bool {
        self.0.recv().await.is_ok()
    }
}

pub(crate) type Work = Box<dyn FnOnce(Cancellation) -> Result<serde_json::Value> + Send>;
pub(crate) type Owner = u64;

#[derive(Clone, Hash, PartialEq, Eq)]
pub(crate) struct Key(pub Owner, pub String);

pub(crate) enum Command {
    Start(Key, Work, Function),
    Cancel(Key),
    Release(Owner),
    Effect(Box<dyn FnOnce()>),
}

struct Pending {
    key: Key,
    cancel: Cancellation,
    callback: Function,
}

type Response = (u64, Result<serde_json::Value>);

pub(crate) struct Scheduler {
    serial: u64,
    running: usize,
    jobs: HashMap<u64, Pending>,
    queue: VecDeque<(u64, Work)>,
    send: mpsc::Sender<Response>,
    receive: mpsc::Receiver<Response>,
    wake: async_channel::Sender<()>,
}

impl Scheduler {
    pub(crate) fn new(wake: async_channel::Sender<()>) -> Self {
        let (send, receive) = mpsc::channel();
        Self {
            serial: 0,
            running: 0,
            jobs: HashMap::new(),
            queue: VecDeque::new(),
            send,
            receive,
            wake,
        }
    }

    pub(crate) fn len(&self) -> usize {
        self.jobs.len()
    }

    // Check the final set, not the number of active workers. A replacement
    // at capacity must still be allowed, and failure must not cancel old work.
    pub(crate) fn validate(&self, commands: &[Command]) -> mlua::Result<()> {
        if self.jobs.len() + commands.len() <= CAPACITY {
            return Ok(());
        }
        let mut keys: std::collections::HashSet<_> = self.jobs.values().map(|p| &p.key).collect();
        for command in commands {
            match command {
                Command::Start(key, ..) => {
                    keys.insert(key);
                }
                Command::Cancel(key) => {
                    keys.remove(key);
                }
                Command::Release(owner) => keys.retain(|key| key.0 != *owner),
                Command::Effect(_) => {}
            }
        }
        if keys.len() > CAPACITY {
            return Err(mlua::Error::runtime("too many pending tasks"));
        }
        Ok(())
    }

    fn cancel(&mut self, matches: impl Fn(&Key) -> bool) {
        self.jobs.retain(|_, pending| {
            if matches(&pending.key) {
                pending.cancel.cancel();
                false
            } else {
                true
            }
        });
    }

    pub(crate) fn commit(&mut self, commands: Vec<Command>) {
        if commands.is_empty() {
            return;
        }
        for command in commands {
            match command {
                Command::Start(key, job, callback) => {
                    self.cancel(|old| *old == key);
                    self.serial += 1;
                    self.jobs.insert(
                        self.serial,
                        Pending {
                            key,
                            cancel: Cancellation::default(),
                            callback,
                        },
                    );
                    self.queue.push_back((self.serial, job));
                }
                Command::Cancel(key) => self.cancel(|old| *old == key),
                Command::Release(owner) => self.cancel(|key| key.0 == owner),
                Command::Effect(effect) => effect(),
            }
        }
        self.queue.retain(|(id, _)| self.jobs.contains_key(id));
        self.launch();
    }

    fn launch(&mut self) {
        while self.running < PARALLELISM {
            let Some((id, work)) = self.queue.pop_front() else {
                break;
            };
            let token = self.jobs[&id].cancel.clone();
            let send = self.send.clone();
            let wake = self.wake.clone();
            self.running += 1;
            let spawn = std::thread::Builder::new()
                .name("ui-worker".into())
                .spawn(move || {
                    let result = catch_unwind(AssertUnwindSafe(|| work(token)))
                        .unwrap_or_else(|_| Err(Error::new("host task panicked")));
                    if send.send((id, result)).is_ok() {
                        let _ = wake.try_send(());
                    }
                });
            if let Err(error) = spawn {
                let _ = self.send.send((id, Err(Error::new(error.to_string()))));
                let _ = self.wake.try_send(());
            }
        }
    }

    pub(crate) fn take_ready(&mut self) -> Option<(Owner, Function, Result<serde_json::Value>)> {
        while let Ok((id, result)) = self.receive.try_recv() {
            self.running -= 1;
            self.launch();
            if let Some(job) = self.jobs.remove(&id) {
                return Some((job.key.0, job.callback, result));
            }
        }
        None
    }

    pub(crate) fn clear(&mut self) {
        self.cancel(|_| true);
        self.queue.clear();
    }
}

impl Drop for Scheduler {
    fn drop(&mut self) {
        self.clear();
    }
}
