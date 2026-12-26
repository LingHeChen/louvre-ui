mod events;
use super::{Project, Result};
use crate::{native::Pool, stdlib::Settings};
use events::Events;
use louvre_gpui::{ChildRefresh, Desktop};
use louvre_ui::{Error, Runtime};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime},
};

#[derive(PartialEq, Eq)]
struct Stamp {
    #[cfg(unix)]
    inode: u64,
    modified: SystemTime,
    size: u64,
    kind: std::fs::FileType,
}

fn stamp(path: &Path) -> Option<Stamp> {
    let stat = std::fs::symlink_metadata(path).ok()?;
    Some(Stamp {
        #[cfg(unix)]
        inode: std::os::unix::fs::MetadataExt::ino(&stat),
        modified: stat.modified().ok()?,
        size: stat.len(),
        kind: stat.file_type(),
    })
}

struct Files(Vec<(PathBuf, Option<Stamp>)>, Instant);
impl Files {
    fn same_targets(&self, next: &Self) -> bool {
        self.0.len() == next.0.len()
            && self.0.iter().zip(&next.0).all(|((a, old), (b, new))| {
                a == b
                    && match (old, new) {
                        (Some(old), Some(new)) => {
                            #[cfg(unix)]
                            if old.inode != new.inode {
                                return false;
                            }
                            old.kind == new.kind
                        }
                        (None, None) => true,
                        _ => false,
                    }
            })
    }
    fn collect(project: &Project, root: &Path) -> Self {
        Self(
            project
                .watch_paths(root)
                .into_iter()
                .map(|path| {
                    let mark = stamp(&path);
                    (path, mark)
                })
                .collect(),
            Instant::now(),
        )
    }
    fn unchanged(&self) -> bool {
        // Periodic content comparison also handles coarse timestamps.
        self.1.elapsed() < Duration::from_secs(4)
            && self.0.iter().all(|(path, mark)| stamp(path) == *mark)
    }
}

// Only a successful VM transaction changes the configuration baseline.
// The last project read on the file watcher thread may have failed at runtime.
fn apply_project(
    project: Project,
    pool: &Pool,
    app: &mut Runtime,
    committed: &mut Option<Settings>,
) -> louvre_ui::Result<(Option<Error>, Option<ChildRefresh>)> {
    let changed = committed.as_ref() != Some(&project.settings);
    let bundle = project.app.clone();
    let settings = project.settings;
    let warning = pool.stage(&project.installed.native, || {
        if changed {
            let host = settings.host(pool).map_err(|e| Error::new(e.to_string()))?;
            app.reconfigure(host, project.app, project.plugins.into_modules())
        } else {
            project.plugins.apply(app, Some(project.app))
        }
    })?;
    *committed = Some(settings.clone());
    let pool = pool.clone();
    let children = ChildRefresh::new(changed, move |runtime, handle| {
        let child = bundle.with_entry(runtime.bundle().entry())?;
        if changed {
            let pool = pool.clone().with_desktop(handle);
            let host = settings
                .host(&pool)
                .map_err(|e| Error::new(e.to_string()))?;
            runtime.reconfigure(host, child, vec![])
        } else {
            runtime.reconcile(Some(child), vec![])
        }
    });
    Ok((warning, Some(children)))
}

pub(super) fn open(path: PathBuf, dev: bool) -> Result<()> {
    let path = std::path::absolute(path)?;
    let base = if super::project::is_script(&path) {
        path.parent().ok_or("script has no parent directory")?
    } else {
        path.as_path()
    };
    let desktop = Desktop::new().with_image_root(base);
    let pool = crate::native::Pool::persistent(
        &path
            .canonicalize()
            .unwrap_or_else(|_| path.clone())
            .to_string_lossy(),
    )?
    .with_desktop(desktop.handle());
    if !dev {
        return Ok(desktop.run(Project::read(&path, false)?.start_with(&pool)?)?);
    }
    let desktop = desktop.with_inspector();
    let handle = desktop.handle();
    let location = path.clone();
    let read = move || Project::read(&location, true).map_err(|e| e.to_string());
    let initial = read();
    let (app, committed) = match initial
        .as_ref()
        .map_err(Clone::clone)
        .and_then(|p| p.start_with(&pool).map_err(|e| e.to_string()))
    {
        Ok(app) => (app, initial.as_ref().ok().map(|p| p.settings.clone())),
        Err(error) => {
            handle.update(move |_| Err(Error::new(error)))?;
            let fallback = pool
                .bind(Project::host()?)?
                .load(r#"return require("ui").Text{"等待修复后保存…", style={padding=24}}"#)?;
            (fallback, None)
        }
    };
    let committed = Arc::new(Mutex::new(committed));
    let title = app.frame().title.clone();
    std::thread::Builder::new()
        .name("louvre-watch".into())
        .spawn(move || {
            let mut sent = initial;
            let mut previous = sent.clone();
            let mut files = sent.as_ref().ok().map(|p| Files::collect(p, &path));
            let mut events = files.as_ref().and_then(Events::subscribe);
            eprintln!("Watching {} · {}", path.display(), title);
            while !handle.is_closed() {
                let count = files.as_ref().map_or(0, |f| f.0.len());
                let wake = Events::wait(events.as_ref(), previous != sent, count);
                if handle.is_closed() {
                    break;
                }
                if !wake && files.as_ref().is_some_and(Files::unchanged) {
                    continue;
                }
                let current = read();
                let stable = current == previous;
                // Refresh watches before committing. A replace-by-rename
                // editor may swap the inode even when the text is unchanged.
                if stable || current == sent {
                    let next = current.as_ref().ok().map(|p| Files::collect(p, &path));
                    if let Some(fresh) = &next
                        && files.as_ref().is_none_or(|old| !old.same_targets(fresh))
                    {
                        events = Events::subscribe(fresh);
                    }
                    files = next;
                }
                if current != sent && stable {
                    let next = current.clone();
                    let pool = pool.clone();
                    let committed = committed.clone();
                    if handle
                        .update_project(move |app| {
                            // Permission revocation must outlive a failed reload.
                            pool.retire_revoked();
                            let project = next.map_err(Error::new)?;
                            let mut applied = committed.lock().expect("watcher settings");
                            let result = apply_project(project, &pool, app, &mut applied)?;
                            eprintln!("Reloaded · {}", app.frame().title);
                            Ok(result)
                        })
                        .is_ok()
                    {
                        sent = current.clone();
                    }
                }
                previous = current;
            }
        })?;
    Ok(desktop.run(app)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retry_applies_the_last_successful_settings_after_invalid_initial_and_later_edits()
    -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().join("app");
        crate::project::scaffold(&root)?;
        let source = root.join("src/main.luau");
        let pool = Pool::default();
        let mut app = Project::host()?.load("return require('ui').Text{'fallback'}")?;
        let mut committed = None;
        for (old, version) in [("", "one"), ("one", "two")] {
            std::fs::write(&source, "error('render rejected')")?;
            let mut project = Project::read(&root, true)?;
            project
                .settings
                .values
                .insert("ROUND".into(), version.into());
            assert!(apply_project(project, &pool, &mut app, &mut committed).is_err());
            assert_eq!(
                committed
                    .as_ref()
                    .map_or("", |cfg| cfg.values["ROUND"].as_str()),
                old
            );
            std::fs::write(
                &source,
                "local ui=require('ui') return ui.app{title=assert(require('env').get('ROUND')),root=ui.Text{'ok'}}",
            )?;
            let mut repaired = Project::read(&root, true)?;
            repaired
                .settings
                .values
                .insert("ROUND".into(), version.into());
            apply_project(repaired, &pool, &mut app, &mut committed)?;
            assert_eq!(app.frame().title, version);
        }
        Ok(())
    }

    #[test]
    fn idle_watcher_notices_plugins_imports_and_catalog_edits() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().join("app");
        crate::project::scaffold(&root)?;
        let p = Project::read(&root, true)?;
        let files = Files::collect(&p, &root);
        assert!(files.unchanged());
        std::fs::write(root.join("src/counter.luau"), "--changed")?;
        assert!(!files.unchanged());
        let files = Files::collect(&p, &root);
        std::fs::write(root.join("plugins.json"), "{}")?;
        assert!(!files.unchanged());
        assert!(p.watch_paths(&root).contains(&root.join("louvre.toml")));
        let file = root.join("standalone.luau");
        std::fs::write(&file, "return require('ui').Text{'one'}")?;
        let single = Project::read(&file, true)?;
        let paths = Files::collect(&single, &file);
        std::fs::write(root.join("unrelated.luau"), "broken()")?;
        assert!(paths.unchanged());
        std::fs::write(&file, "return require('ui').Text{'updated'}")?;
        assert!(!paths.unchanged());
        let changed = Files::collect(&single, &file);
        assert!(
            paths.same_targets(&changed),
            "in-place saves can reuse subscriptions"
        );
        let replacement = root.join("replacement");
        std::fs::write(&replacement, "return require('ui').Text{'updated'}")?;
        std::fs::rename(&replacement, &file)?;
        #[cfg(unix)]
        assert!(
            !changed.same_targets(&Files::collect(&single, &file)),
            "rename must rearm the vnode"
        );
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/workbench");
        let p = Project::read(&base, true)?;
        for rel in [
            "src/articles.luau",
            "plugins/goal/plugin.json",
            "plugins/statistics/src/metrics.luau",
        ] {
            assert!(p.watch_paths(&base).contains(&base.join(rel)), "{rel}");
        }
        Ok(())
    }
}
