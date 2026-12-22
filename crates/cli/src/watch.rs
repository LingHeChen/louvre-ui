use super::{Project, Result};
use louvre_gpui::Desktop;
use louvre_ui::Error;
use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime},
};

#[derive(PartialEq, Eq)]
struct Stamp {
    modified: SystemTime,
    size: u64,
    kind: std::fs::FileType,
}

fn stamp(path: &Path) -> Option<Stamp> {
    let stat = std::fs::symlink_metadata(path).ok()?;
    Some(Stamp {
        modified: stat.modified().ok()?,
        size: stat.len(),
        kind: stat.file_type(),
    })
}

struct Files(Vec<(PathBuf, Option<Stamp>)>, Instant);
impl Files {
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
    let app = match initial
        .as_ref()
        .map_err(Clone::clone)
        .and_then(|p| p.start_with(&pool).map_err(|e| e.to_string()))
    {
        Ok(app) => app,
        Err(error) => {
            handle.update(move |_| Err(Error::new(error)))?;
            pool.bind(Project::host()?)?
                .load(r#"return require("ui").Text{"等待修复后保存…", style={padding=24}}"#)?
        }
    };
    eprintln!("Watching {} · {}", path.display(), app.frame().title);
    std::thread::Builder::new()
        .name("louvre-watch".into())
        .spawn(move || {
            let mut sent = initial;
            let mut previous = sent.clone();
            let mut files = sent.as_ref().ok().map(|p| Files::collect(p, &path));
            while !handle.is_closed() {
                // Two matching snapshots debounce partial saves and rename-on-write editors.
                std::thread::sleep(Duration::from_millis(180));
                if files.as_ref().is_some_and(Files::unchanged) {
                    continue;
                }
                let current = read();
                if current != sent && current == previous {
                    let settings_changed = match (&sent, &current) {
                        (Ok(old), Ok(new)) => old.settings != new.settings,
                        _ => true,
                    };
                    let next = current.clone();
                    let pool = pool.clone();
                    if handle
                        .update(move |app| {
                            // Permission revocation must outlive a failed reload.
                            pool.retire_revoked();
                            let project = next.map_err(Error::new)?;
                            let host = settings_changed
                                .then(|| project.configured_host(&pool))
                                .transpose()
                                .map_err(|err| Error::new(err.to_string()))?;
                            let warning = pool.stage(&project.installed.native, || {
                                if let Some(host) = host {
                                    app.reconfigure(
                                        host,
                                        project.app,
                                        project.plugins.modules().to_vec(),
                                    )
                                } else {
                                    project.plugins.apply(app, Some(project.app))
                                }
                            })?;
                            eprintln!("Reloaded · {}", app.frame().title);
                            Ok(warning)
                        })
                        .is_ok()
                    {
                        sent = current.clone();
                    }
                }
                files = if current == sent {
                    current.as_ref().ok().map(|p| Files::collect(p, &path))
                } else {
                    None
                };
                previous = current;
            }
        })?;
    Ok(desktop.run(app)?)
}

#[cfg(test)]
mod tests {
    use super::*;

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
