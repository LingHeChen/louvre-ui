//! Workers own only Send data. Callbacks and the VM stay on the owning thread.
use crate::{
    Error, Result,
    resources::{Request, Resources},
};
use mlua::Function;
use std::{
    collections::{HashMap, VecDeque},
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
};

const PARALLELISM: usize = 4;
pub(crate) const CAPACITY: usize = 64;

#[derive(Clone)]
pub struct Cancellation(async_channel::Sender<()>, async_channel::Receiver<()>);

impl Default for Cancellation {
    fn default() -> Self {
        let (send, recv) = async_channel::bounded(1);
        Self(send, recv)
    }
}

impl Cancellation {
    /// Check between chunks of expensive or blocking work. Cancellation
    /// immediately discards callbacks even if the worker is still stopping.
    pub fn is_cancelled(&self) -> bool {
        self.0.is_closed()
    }
    /// Resolves on cancellation, including teardown and key replacement.
    pub async fn cancelled(&self) {
        let _ = self.1.recv().await;
    }

    fn cancel(&self) {
        self.0.close();
    }
}

/// A coalescing UI wakeup. One renderer should await it and then call Runtime::poll.
pub struct Updates(pub(crate) async_channel::Receiver<()>);

impl Updates {
    /// Consume a pending wakeup in an existing synchronous event loop.
    pub fn try_changed(&self) -> bool {
        self.0.try_recv().is_ok()
    }

    pub async fn changed(&self) -> bool {
        self.0.recv().await.is_ok()
    }
}

type Blocking = Box<dyn FnOnce(Cancellation) -> Result<serde_json::Value> + Send>;
pub(crate) enum Work {
    Blocking(Blocking),
    Deferred(Box<dyn FnOnce(Cancellation, Completion)>),
}

/// One response from a host-provided executor. Dropping an unanswered request
/// fails its task rather than leaving a suspended coroutine in the VM.
pub struct Completion {
    id: u64,
    send: Option<mpsc::Sender<Response>>,
    wake: async_channel::Sender<()>,
}
impl Completion {
    pub fn finish(mut self, value: Result<serde_json::Value>) {
        self.deliver(value);
    }
    fn deliver(&mut self, value: Result<serde_json::Value>) {
        if let Some(send) = self.send.take() {
            let _ = send.send((self.id, false, value));
            let _ = self.wake.try_send(());
        }
    }
}
impl Drop for Completion {
    fn drop(&mut self) {
        if self.send.is_some() {
            self.deliver(Err(Error::new("host dropped a pending request")));
        }
    }
}
pub(crate) type Owner = u64;

#[derive(Clone, Hash, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Key(pub Owner, pub String);

pub(crate) enum Command {
    Start(Key, Work, Function),
    Hold(Key, Request),
    Cancel(Key),
    Release(Owner),
    Effect(Box<dyn FnOnce()>),
}

struct Pending {
    key: Key,
    cancel: Cancellation,
    callback: Function,
}

type Response = (u64, bool, Result<serde_json::Value>);

/// The concurrency budget belongs to the whole window, including retired
/// generations whose cooperative jobs haven't stopped yet.
#[derive(Clone)]
pub(crate) struct Workers {
    running: Arc<AtomicUsize>,
    pub wake: async_channel::Sender<()>,
}

impl Workers {
    pub fn new(wake: async_channel::Sender<()>) -> Self {
        Self {
            running: Arc::default(),
            wake,
        }
    }
}

pub(crate) struct Scheduler {
    pub resources: Resources,
    serial: u64,
    workers: Workers,
    outstanding: usize,
    jobs: HashMap<u64, Pending>,
    queue: VecDeque<(u64, Blocking)>,
    deferred: usize,
    send: mpsc::Sender<Response>,
    receive: mpsc::Receiver<Response>,
}

impl Scheduler {
    pub(crate) fn new(workers: Workers) -> Self {
        let (send, receive) = mpsc::channel();
        Self {
            resources: Resources::default(),
            serial: 0,
            workers,
            outstanding: 0,
            deferred: 0,
            jobs: HashMap::new(),
            queue: VecDeque::new(),
            send,
            receive,
        }
    }

    pub(crate) fn len(&self) -> usize {
        self.jobs.len()
    }

    // Check the final set, not the number of active workers. A replacement
    // at capacity must still be allowed, and failure must not cancel old work.
    pub(crate) fn validate(&mut self, commands: &[Command]) -> mlua::Result<()> {
        if commands.is_empty() {
            return Ok(());
        }
        if commands
            .iter()
            .any(|c| matches!(c, Command::Hold(_, Request::After(..))))
        {
            self.resources.prepare(&self.workers.wake)?;
        }
        let mut keys: std::collections::HashSet<_> = self
            .jobs
            .values()
            .map(|p| &p.key)
            .chain(self.resources.keys())
            .collect();
        for command in commands {
            match command {
                Command::Start(key, ..) | Command::Hold(key, ..) => {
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
            return Err(mlua::Error::runtime("too many pending tasks or resources"));
        }
        Ok(())
    }

    fn cancel(&mut self, matches: impl Fn(&Key) -> bool) {
        self.resources.cancel(&matches);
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
        // A superseded preparation must never create a guard or start work.
        let mut released = std::collections::HashSet::new();
        let mut replaced = std::collections::HashSet::new();
        let mut live = vec![true; commands.len()];
        for (index, command) in commands.iter().enumerate().rev() {
            match command {
                Command::Start(k, ..) | Command::Hold(k, ..) => {
                    live[index] = !released.contains(&k.0) && replaced.insert(k)
                }
                Command::Cancel(k) => {
                    replaced.insert(k);
                }
                Command::Release(owner) => {
                    released.insert(*owner);
                }
                Command::Effect(_) => {}
            }
        }
        let mut deferred = Vec::new();
        for (command, keep) in commands.into_iter().zip(live) {
            if !keep {
                continue;
            }
            match command {
                Command::Hold(key, request) => {
                    self.cancel(|old| *old == key);
                    self.resources.acquire(key, request);
                }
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
                    match job {
                        Work::Blocking(work) => self.queue.push_back((self.serial, work)),
                        Work::Deferred(start) => deferred.push((self.serial, start)),
                    }
                }
                Command::Cancel(key) => self.cancel(|old| *old == key),
                Command::Release(owner) => self.cancel(|key| key.0 == owner),
                Command::Effect(effect) => effect(),
            }
        }
        self.resources.arm();
        // Start I/O after every lease has been acquired. A waiting socket or
        // system dialog never occupies a CPU worker. Also bound undrained replies.
        for (id, start) in deferred {
            let Some(pending) = self.jobs.get(&id) else {
                continue;
            };
            let token = pending.cancel.clone();
            if self.deferred >= CAPACITY {
                // Preserve the bound even if a host rewrites the same key many
                // times before polling completions.
                self.queue.push_back((
                    id,
                    Box::new(|_| Err(Error::new("too many undrained I/O requests"))),
                ));
                continue;
            }
            self.deferred += 1;
            let done = Completion {
                id,
                send: Some(self.send.clone()),
                wake: self.workers.wake.clone(),
            };
            let _ = catch_unwind(AssertUnwindSafe(|| start(token, done)));
        }
        self.queue.retain(|(id, _)| self.jobs.contains_key(id));
        self.launch();
    }

    fn launch(&mut self) {
        // Only the owning UI thread increments running. Workers decrement it.
        // Also bound completed but undrained results when the UI keeps
        // superseding requests without polling between dispatches.
        while self.outstanding < PARALLELISM
            && self.workers.running.load(Ordering::Acquire) < PARALLELISM
        {
            let Some((id, work)) = self.queue.pop_front() else {
                break;
            };
            let token = self.jobs[&id].cancel.clone();
            let send = self.send.clone();
            let workers = self.workers.clone();
            self.outstanding += 1;
            workers.running.fetch_add(1, Ordering::AcqRel);
            let spawn = std::thread::Builder::new()
                .name("louvre-worker".into())
                .spawn(move || {
                    let result = catch_unwind(AssertUnwindSafe(|| work(token)))
                        .unwrap_or_else(|_| Err(Error::new("host task panicked")));
                    workers.running.fetch_sub(1, Ordering::AcqRel);
                    let _ = send.send((id, true, result));
                    // Even when this VM is gone, another VM may have queued work.
                    let _ = workers.wake.try_send(());
                });
            if let Err(error) = spawn {
                self.workers.running.fetch_sub(1, Ordering::AcqRel);
                let _ = self
                    .send
                    .send((id, true, Err(Error::new(error.to_string()))));
                let _ = self.workers.wake.try_send(());
            }
        }
    }

    pub(crate) fn take_ready(&mut self) -> Option<(Owner, Function, Result<serde_json::Value>)> {
        self.launch();
        while let Ok((id, blocking, result)) = self.receive.try_recv() {
            if blocking {
                self.outstanding -= 1;
            } else {
                self.deferred -= 1;
            }
            self.launch();
            if let Some(job) = self.jobs.remove(&id) {
                return Some((job.key.0, job.callback, result));
            }
        }
        self.resources
            .due()
            .map(|(owner, callback)| (owner, callback, Ok(serde_json::Value::Null)))
    }

    pub(crate) fn clear(&mut self) {
        self.cancel(|_| true);
        self.queue.clear();
        self.resources.arm();
    }
}

impl Drop for Scheduler {
    fn drop(&mut self) {
        self.clear();
    }
}
