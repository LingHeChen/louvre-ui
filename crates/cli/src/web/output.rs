//! Publish a complete build at once. --force must never remove an unrelated
//! project directory, even if it happens to contain an index.html.
use super::{Files, Result, fail, fs};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, io::Write, path::Path};

const RECORD: &str = "louvre-build.json";

fn check(dest: &Path, force: bool) -> Result<bool> {
    let exists = dest.try_exists()?;
    if dest
        .symlink_metadata()
        .is_ok_and(|m| m.file_type().is_symlink())
    {
        return Err(fail(dest, "refusing to replace a symbolic link"));
    }
    if exists && !force {
        return Err(fail(
            dest,
            "already exists, use --force to replace this build",
        ));
    }
    Ok(exists)
}

pub(super) fn file(dest: &Path, data: Vec<u8>, force: bool) -> Result<()> {
    if dest
        .extension()
        .is_none_or(|ext| !ext.eq_ignore_ascii_case("html"))
    {
        return Err("expected an .html file for --single-file".into());
    }
    let dir = dest.parent().ok_or("missing output directory")?;
    let exists = check(dest, force)?;
    fs::create_dir_all(dir)?;
    let mut staged = tempfile::NamedTempFile::new_in(dir)?;
    staged.write_all(&data)?;
    if exists {
        staged.persist(dest)?;
    } else {
        staged.persist_noclobber(dest)?;
    }
    Ok(())
}

fn digest(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}

fn owned(dir: &Path) -> Result<()> {
    crate::project::directory(dir)?;
    let mut entries = fs::read_dir(dir)?.peekable();
    if entries.peek().is_none() {
        return Ok(());
    }
    let manifest = crate::project::read(&dir.join(RECORD), 256 * 1024).map_err(|_| {
        fail(
            dir,
            "not a Louvre Web output directory; choose another path",
        )
    })?;
    let names: BTreeMap<String, String> = serde_json::from_str(&manifest)?;
    if !names.contains_key("index.html") {
        return Err(fail(dir, "invalid Web build manifest"));
    }
    for entry in entries {
        let entry = entry?;
        if entry.file_name() == RECORD {
            continue;
        }
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| fail(dir, "non-UTF8 file in Web output"))?;
        if !entry.file_type()?.is_file()
            || !names.contains_key(&name)
            || entry.metadata()?.len() > 64 * 1024 * 1024
            || names[&name] != digest(&fs::read(entry.path())?)
        {
            return Err(fail(
                &entry.path(),
                "untracked or changed Web output; choose a new directory",
            ));
        }
    }
    Ok(())
}

pub(super) fn site(dest: &Path, files: Files, force: bool) -> Result<()> {
    let exists = check(dest, force)?;
    if exists {
        owned(dest)?;
    }
    let dir = dest.parent().ok_or("missing output directory")?;
    fs::create_dir_all(dir)?;
    let tmp = tempfile::tempdir_in(dir)?;
    let stage = tmp.path().join("site");
    fs::create_dir(&stage)?;
    let mut names = BTreeMap::new();
    for (name, bytes) in files {
        fs::write(stage.join(&name), &bytes)?;
        names.insert(name, digest(&bytes));
    }
    fs::write(stage.join(RECORD), serde_json::to_vec_pretty(&names)?)?;
    let backup = tmp.path().join("previous");
    if exists {
        fs::rename(dest, &backup)?;
    }
    if let Err(error) = fs::rename(stage, dest) {
        if exists && fs::rename(&backup, dest).is_err() {
            return Err(fail(
                dest,
                format!(
                    "{error}; previous build retained in {}",
                    tmp.keep().display()
                ),
            ));
        }
        return Err(fail(dest, error));
    }
    Ok(())
}
