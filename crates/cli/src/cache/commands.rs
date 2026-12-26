//! Manage only disposable entries this CLI owns. Never traverse arbitrary
//! directories, approvals, packages, application data or Cargo workspaces.
use super::{check, regular};
use crate::{Result, native};
use serde::Serialize;
use std::{
    collections::BTreeMap,
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    time::SystemTime,
};

#[derive(Default, Serialize, Clone, Copy)]
struct Count {
    files: u64,
    bytes: u64,
}
impl Count {
    fn add(&mut self, n: u64) {
        self.files += 1;
        self.bytes += n;
    }
}

#[derive(Default, Serialize)]
struct Summary {
    by_kind: BTreeMap<&'static str, Count>,
    total: Count,
    selected: Count,
    removed: Count,
}

struct Entry {
    kind: &'static str,
    path: PathBuf,
    modified: SystemTime,
    size: u64,
}

fn digest(name: &str) -> bool {
    name.len() == 64 && name.bytes().all(|b| b.is_ascii_hexdigit())
}

fn entries(home: &Path) -> Result<Vec<Entry>> {
    let mut entries = vec![];
    let root = home.join("cache-v1");
    if !home.try_exists()? {
        return Ok(entries);
    }
    check(home, false)?;
    if !root.try_exists()? {
        return Ok(entries);
    }
    check(&root, true)?;
    for kind in ["build", "runners", "workers"] {
        let dir = root.join(kind);
        if !dir.try_exists()? {
            continue;
        }
        check(&dir, true)?;
        for item in fs::read_dir(dir)? {
            let file = item?;
            let Some(name) = file.file_name().to_str().map(str::to_string) else {
                continue;
            };
            let mut path = file.path();
            match kind {
                "build"
                    if [
                        "analysis-",
                        "luau-",
                        "payload-",
                        "runner-",
                        "worker-",
                        "measurement-",
                    ]
                    .iter()
                    .any(|prefix| name.strip_prefix(prefix).is_some_and(digest)) => {}
                "runners" if digest(&name) => {}
                "workers" if digest(&name) && check(&path, true).is_ok() => {
                    path.push(format!("worker{}", std::env::consts::EXE_SUFFIX));
                }
                _ => continue,
            }
            let Ok(size) = regular(&path, 128 * 1024 * 1024 + 32) else {
                continue;
            };
            let Ok(modified) = path.symlink_metadata().and_then(|m| m.modified()) else {
                continue;
            };
            entries.push(Entry {
                kind,
                path,
                size,
                modified,
            });
        }
    }
    Ok(entries)
}

fn inspect(home: &Path, limit: Option<u64>, dry_run: bool) -> Result<Summary> {
    let mut report = Summary::default();
    let mut items = entries(home)?;
    for entry in &items {
        report
            .by_kind
            .entry(entry.kind)
            .or_default()
            .add(entry.size);
        report.total.add(entry.size);
    }
    if let Some(limit) = limit {
        items.sort_by_key(|item| item.modified);
        for item in items {
            if report.total.bytes.saturating_sub(report.selected.bytes) <= limit {
                break;
            }
            report.selected.add(item.size);
            if dry_run {
                continue;
            }
            // A racing build or a running Windows worker may hold this file.
            let parent = item.path.parent().expect("entry in cache");
            if check(parent, true).is_ok()
                && regular(&item.path, item.size).ok() == Some(item.size)
                && fs::remove_file(&item.path).is_ok()
            {
                report.removed.add(item.size);
                if item.kind == "workers" {
                    let _ = fs::remove_dir(parent);
                }
            }
        }
    }
    Ok(report)
}

pub(crate) fn command(mut args: impl Iterator<Item = OsString>) -> Result<()> {
    let prune = match args.next().as_deref().and_then(|s| s.to_str()) {
        Some("stats") => false,
        Some("prune") => true,
        _ => return Err("expected louvre cache stats or louvre cache prune".into()),
    };
    let mut json = false;
    let mut dry_run = false;
    let mut limit = None;
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--json") if !json => json = true,
            Some("--dry-run") if prune && !dry_run => dry_run = true,
            Some("--max-mib") if prune && limit.is_none() => {
                let mib = args
                    .next()
                    .and_then(|v| v.to_str()?.parse::<u64>().ok())
                    .ok_or("expected integer MiB")?;
                limit = Some(
                    mib.checked_mul(1024 * 1024)
                        .ok_or("cache limit too large")?,
                );
            }
            _ => return Err(format!("unexpected cache argument {arg:?}").into()),
        }
    }
    let report = inspect(
        &native::home()?,
        prune.then_some(limit.unwrap_or(0)),
        dry_run,
    )?;
    if json {
        println!("{}", serde_json::to_string(&report)?);
    } else {
        for (kind, c) in &report.by_kind {
            println!("{kind}  {} files  {} B", c.files, c.bytes);
        }
        println!(
            "Total  {} files  {} B",
            report.total.files, report.total.bytes
        );
        if prune {
            println!(
                "Selected  {} files  {} B",
                report.selected.files, report.selected.bytes
            );
            if !dry_run {
                println!(
                    "Removed  {} files  {} B",
                    report.removed.files, report.removed.bytes
                );
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cache::{private, publish};
    #[test]
    fn prune_keeps_unrelated_files_and_never_recurses() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().join("cache-v1");
        private(&root)?;
        let build = root.join("build");
        private(&build)?;
        let name = format!("luau-{}", "e".repeat(64));
        publish(&build.join(&name), b"discard", false)?;
        publish(&build.join("user.file"), b"keep", false)?;
        publish(&temp.path().join(".cache-key-v1"), b"keep", false)?;
        let nested = build.join("unknown");
        private(&nested)?;
        publish(&nested.join(&name), b"keep", false)?;
        #[cfg(unix)]
        std::os::unix::fs::symlink(
            build.join("user.file"),
            build.join(format!("analysis-{}", "f".repeat(64))),
        )?;
        let summary = inspect(temp.path(), Some(0), true)?;
        assert_eq!((summary.selected.bytes, summary.removed.bytes), (7, 0));
        assert_eq!(inspect(temp.path(), Some(10), false)?.removed.files, 0);
        assert_eq!(inspect(temp.path(), Some(0), false)?.removed.files, 1);
        assert!(nested.join(name).is_file() && build.join("user.file").is_file());
        assert!(temp.path().join(".cache-key-v1").is_file());
        Ok(())
    }
}
