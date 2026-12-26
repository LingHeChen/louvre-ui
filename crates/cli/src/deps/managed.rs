//! The public lock can change before sync (git checkout, or louvre lock).
//! Remember generated files locally so pruning doesn't depend on the old lock.
//! The receipt is untrusted and never used to authorize or load code.
use super::{Result, archive, check_digest, digest, github::Worker, project};
use std::{collections::BTreeMap, fs, path::Path};

pub(super) const FILE: &str = "managed.json";

#[derive(Default)]
pub(super) struct Files(BTreeMap<String, String>);

impl Files {
    pub fn package(&mut self, sha: &str) {
        self.0
            .insert(format!("packages/{sha}.lvpk"), sha.to_owned());
    }

    pub fn worker(&mut self, worker: &Worker) -> Result<()> {
        let name = worker
            .path
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or("invalid worker path")?;
        self.0
            .insert(format!("builds/{name}"), digest(&worker.bytes));
        let source = worker.path.with_extension("source");
        let hash = if let Some(data) = &worker.link_source {
            Some(digest(data))
        } else if source.try_exists()? {
            Some(digest(&archive::read_file(&source, archive::MAX_ARCHIVE)?))
        } else {
            None
        };
        if let Some(hash) = hash {
            self.0.insert(
                format!("builds/{}.source", name.trim_end_matches(".worker")),
                hash,
            );
        }
        Ok(())
    }

    pub fn definitions(&mut self, file: &str, text: &str) {
        self.0
            .insert(format!("types/{file}"), digest(text.as_bytes()));
    }

    pub fn commit(self, cache: &Path) -> Result<()> {
        let path = cache.join(FILE);
        let data = serde_json::to_vec(&self.0)?;
        let old = archive::read_file(&path, 8 * 1024 * 1024).ok();
        if old.as_ref() == Some(&data) {
            return Ok(());
        }
        super::commands::persist(&path, &data)?;
        let Some(previous) =
            old.and_then(|b| serde_json::from_slice::<BTreeMap<String, String>>(&b).ok())
        else {
            return Ok(());
        };
        for (relative, sha) in previous {
            if !self.0.contains_key(&relative) {
                // Cache garbage collection is best-effort. Preserve modified
                // files, symlinks, and anything outside the three known shapes.
                let _ = prune(cache, &relative, &sha);
            }
        }
        Ok(())
    }
}

fn prune(cache: &Path, relative: &str, sha: &str) -> Result<()> {
    check_digest(sha)?;
    let (folder, file) = relative.split_once('/').ok_or("invalid cache key")?;
    match folder {
        "packages" if file == format!("{sha}.lvpk") => {}
        "builds" => check_digest(
            file.strip_suffix(".worker")
                .or_else(|| file.strip_suffix(".source"))
                .ok_or("invalid worker")?,
        )?,
        "types" if file.ends_with(".luau") => {
            archive::safe_path(file)?;
            if !file.starts_with("__src/") {
                super::ensure_name(file.trim_end_matches(".luau"))?;
            }
        }
        _ => return Ok(()),
    }
    let mut path = cache.to_owned();
    for part in relative.split('/') {
        project::directory(&path)?;
        path.push(part);
    }
    if digest(&archive::read_file(&path, archive::MAX_ARCHIVE)?) == sha {
        fs::remove_file(&path)?;
    }
    Ok(())
}
