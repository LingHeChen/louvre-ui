//! Non-worker resources live on the UI thread. The optional timer driver sees
//! only the next deadline and a coalescing wakeup, never an application value.
use crate::tasks::{Key, Owner};
use mlua::Function;
use std::{
    any::Any,
    collections::BTreeMap,
    sync::mpsc::{self, RecvTimeoutError},
    time::{Duration, Instant},
};

pub(crate) type Acquire = Box<dyn FnOnce() -> Box<dyn Any>>;
pub(crate) enum Request {
    After(Duration, Function),
    Listen(String, Function),
    Acquire(Acquire),
}
enum Live {
    Timer(Instant, Function),
    Listener(String, Function),
    Guard { _value: Box<dyn Any> },
}

/// Committed, owner-scoped registrations across the application.
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct ResourceCounts {
    pub tasks: usize,
    pub timers: usize,
    pub listeners: usize,
    pub guards: usize,
}

#[derive(Default)]
pub(crate) struct Resources {
    active: BTreeMap<Key, Live>,
    driver: Option<mpsc::Sender<Option<Instant>>>,
    armed: Option<Instant>,
}

impl Resources {
    pub fn keys(&self) -> impl Iterator<Item = &Key> {
        self.active.keys()
    }

    pub fn counts(&self, tasks: usize) -> ResourceCounts {
        let mut counts = ResourceCounts {
            tasks,
            ..Default::default()
        };
        for lease in self.active.values() {
            match lease {
                Live::Timer(..) => counts.timers += 1,
                Live::Listener(..) => counts.listeners += 1,
                Live::Guard { .. } => counts.guards += 1,
            }
        }
        counts
    }

    pub fn acquire(&mut self, key: Key, request: Request) {
        let value = match request {
            Request::Listen(topic, cb) => Live::Listener(topic, cb),
            Request::After(delay, cb) => Live::Timer(Instant::now() + delay, cb),
            Request::Acquire(create) => Live::Guard { _value: create() },
        };
        self.active.insert(key, value);
    }

    pub fn cancel(&mut self, matches: impl Fn(&Key) -> bool) {
        self.active.retain(|k, _| !matches(k));
    }

    pub fn listeners(&self, name: &str) -> Vec<(Owner, Function)> {
        self.active
            .iter()
            .filter_map(|(key, lease)| match lease {
                Live::Listener(topic, cb) if topic == name => Some((key.0, cb.clone())),
                _ => None,
            })
            .collect()
    }

    fn next(&self) -> Option<(&Key, Instant)> {
        self.active
            .iter()
            .filter_map(|(key, lease)| match lease {
                Live::Timer(at, _) => Some((key, *at)),
                _ => None,
            })
            .min_by_key(|(_, at)| *at)
    }

    pub fn due(&mut self) -> Option<(Owner, Function)> {
        let (key, at) = self.next()?;
        if at > Instant::now() {
            return None;
        }
        let key = key.clone();
        let Live::Timer(_, cb) = self.active.remove(&key)? else {
            unreachable!()
        };
        self.arm();
        Some((key.0, cb))
    }

    // Spawn at validation time, before the first timer transaction commits.
    // Disconnecting this channel wakes a sleeping thread on teardown.
    pub fn prepare(&mut self, wake: &async_channel::Sender<()>) -> mlua::Result<()> {
        if self.driver.is_some() {
            return Ok(());
        }
        let (send, receive) = mpsc::channel::<Option<Instant>>();
        let wake = wake.clone();
        std::thread::Builder::new()
            .name("louvre-timers".into())
            .spawn(move || {
                let mut deadline: Option<Instant> = None;
                loop {
                    if let Some(at) = deadline {
                        match receive.recv_timeout(at.saturating_duration_since(Instant::now())) {
                            Ok(next) => deadline = next,
                            Err(RecvTimeoutError::Disconnected) => break,
                            Err(RecvTimeoutError::Timeout) => {
                                let _ = wake.try_send(());
                                deadline = None;
                            }
                        }
                    } else if let Ok(next) = receive.recv() {
                        deadline = next;
                    } else {
                        break;
                    }
                }
            })
            .map_err(mlua::Error::external)?;
        self.driver = Some(send);
        Ok(())
    }

    pub fn arm(&mut self) {
        let next = self.next().map(|(_, at)| at);
        if next != self.armed {
            if let Some(sender) = &self.driver {
                let _ = sender.send(next);
            }
            self.armed = next;
        }
    }
}
