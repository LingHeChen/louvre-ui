//! Optional per-window text channels. Reads, writes and subscriptions are
//! separate host grants. Intermediate writes coalesce until the renderer polls.
use crate::{Error, Result};
use std::{cell::RefCell, collections::BTreeMap, rc::Rc};

#[derive(Clone)]
pub(crate) struct Channels {
    states: Rc<RefCell<BTreeMap<String, State>>>,
    wake: async_channel::Sender<()>,
}

struct State {
    text: String,
    changed: bool,
}

impl Channels {
    pub fn new(wake: async_channel::Sender<()>) -> Self {
        Self {
            states: Rc::default(),
            wake,
        }
    }

    pub fn init(&self, name: &str, initial: &str) {
        self.states
            .borrow_mut()
            .entry(name.to_owned())
            .or_insert_with(|| State {
                text: initial.to_owned(),
                changed: false,
            });
    }
    pub fn read(&self, name: &str) -> String {
        self.states.borrow()[name].text.clone()
    }

    pub fn write(&self, name: &str, value: String) {
        let mut states = self.states.borrow_mut();
        let state = states.get_mut(name).expect("registered channel");
        if state.text != value {
            state.text = value;
            state.changed = true;
            let _ = self.wake.try_send(());
        }
    }

    pub fn take(&self) -> Vec<(String, String)> {
        self.states
            .borrow_mut()
            .iter_mut()
            .filter(|(_, s)| s.changed)
            .map(|(k, s)| {
                s.changed = false;
                (format!("{k}.changed"), s.text.clone())
            })
            .collect()
    }

    pub fn pending(&self) -> usize {
        self.states.borrow().values().filter(|s| s.changed).count()
    }

    pub fn check(value: &str) -> Result<()> {
        if value.len() > 65536 {
            Err(Error::new("channel content exceeds 64 KiB"))
        } else {
            Ok(())
        }
    }
}
