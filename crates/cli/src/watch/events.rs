//! Filesystem notifications accelerate the existing two-snapshot transaction.
//! Never interpret a notification as authority to load an additional path.
use super::Files;
use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::{
    collections::BTreeSet,
    sync::mpsc::{self, Receiver},
    time::Duration,
};

pub(super) struct Events {
    _watcher: RecommendedWatcher,
    pending: Receiver<()>,
}

impl Events {
    pub(super) fn subscribe(files: &Files) -> Option<Self> {
        let mut paths = BTreeSet::new();
        for (path, mark) in &files.0 {
            // kqueue watches individual vnodes. On Windows and Linux watch
            // their containing directories to survive an editor's rename.
            if cfg!(target_os = "macos") {
                if mark.as_ref().is_some_and(|stamp| stamp.kind.is_file()) {
                    paths.insert(path.clone());
                }
            } else if mark.as_ref().is_some_and(|stamp| stamp.kind.is_dir()) {
                paths.insert(path.clone());
            } else if let Some(dir) = path.parent() {
                paths.insert(dir.to_owned());
            }
        }
        if paths.is_empty() {
            return None;
        }
        // Bound both kernel resources and queued events on large workspaces.
        // Metadata and content polls continue to cover every path.
        let known: BTreeSet<_> = files.0.iter().map(|(path, _)| path.clone()).collect();
        let (sender, pending) = mpsc::sync_channel(1);
        let mut watcher =
            notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
                if let Ok(e) = &event {
                    if matches!(e.kind, EventKind::Access(_)) {
                        return;
                    }
                    if !e.need_rescan()
                        && !e.paths.is_empty()
                        && !e.paths.iter().any(|path| {
                            known.contains(path)
                                || path.parent().is_some_and(|dir| known.contains(dir))
                        })
                    {
                        return;
                    }
                }
                let _ = sender.try_send(());
            })
            .ok()?;
        let mut active = false;
        for path in paths.iter().take(256) {
            if watcher.watch(path, RecursiveMode::NonRecursive).is_ok() {
                active = true;
            }
        }
        active.then_some(Self {
            _watcher: watcher,
            pending,
        })
    }

    /// Wait for either a notification or the next metadata scan. When a
    /// candidate exists, always allow a short quiet period before re-reading.
    pub(super) fn wait(events: Option<&Self>, confirming: bool, count: usize) -> bool {
        if confirming {
            std::thread::sleep(Duration::from_millis(10));
            return true;
        }
        if let Some(events) = events {
            match events.pending.recv_timeout(Duration::from_millis(180)) {
                Ok(()) => return true,
                Err(mpsc::RecvTimeoutError::Timeout) => return false,
                Err(mpsc::RecvTimeoutError::Disconnected) => {}
            }
        }
        let ms = match count {
            0 => 100,
            1..=32 => 22,
            33..=128 => 60,
            _ => 180,
        };
        std::thread::sleep(Duration::from_millis(ms));
        false
    }
}
