//! Disposable, per-user build data. Never look for a cache inside a project.
//! Failure to establish a private directory disables reuse, not the build.
use crate::{Result, native};
mod commands;
pub(crate) use commands::command;
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

pub fn enabled() -> bool {
    !std::env::var("LOUVRE_CACHE").is_ok_and(|s| matches!(s.as_str(), "0" | "off"))
}

pub fn private(dir: &Path) -> Result<()> {
    #[cfg(unix)]
    let result = {
        use std::os::unix::fs::DirBuilderExt;
        fs::DirBuilder::new().mode(0o700).create(dir)
    };
    #[cfg(not(unix))]
    let result = fs::create_dir(dir);
    match result {
        Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => return Err(e.into()),
        _ => {}
    }
    check(dir, true)
}

fn check(path: &Path, private: bool) -> Result<()> {
    let meta = path.symlink_metadata()?;
    if !meta.is_dir() {
        return Err("cache directory must be an ordinary directory".into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if meta.uid() != rustix::process::geteuid().as_raw()
            || meta.mode() & if private { 0o077 } else { 0o022 } != 0
        {
            return Err("cache directory permissions are unsafe".into());
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return Err("cache reparse point".into());
        }
    }
    let _ = private;
    Ok(())
}

pub fn directory(kind: &str) -> Result<PathBuf> {
    if !enabled() {
        return Err("cache disabled".into());
    }
    let home = native::home()?;
    fs::create_dir_all(&home)?;
    check(&home, false)?;
    let dir = home.join("cache-v1");
    private(&dir)?;
    let dir = dir.join(kind);
    private(&dir)?;
    Ok(dir)
}

/// Stage a complete file next to its destination. Close the write handle
/// before another process can see (and possibly execute) the final name.
pub fn stage(path: &Path, bytes: &[u8], executable: bool) -> Result<tempfile::TempPath> {
    let mut tmp = tempfile::NamedTempFile::new_in(path.parent().ok_or("missing cache directory")?)?;
    tmp.write_all(bytes)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        tmp.as_file()
            .set_permissions(fs::Permissions::from_mode(if executable {
                0o500
            } else {
                0o600
            }))?;
    }
    let _ = executable;
    Ok(tmp.into_temp_path())
}

/// Publish from a fresh inode. Never open an existing cache file for writing.
pub fn publish(path: &Path, bytes: &[u8], executable: bool) -> Result<()> {
    stage(path, bytes, executable)?.persist(path)?;
    Ok(())
}

pub fn regular(path: &Path, limit: u64) -> Result<u64> {
    let meta = path.symlink_metadata()?;
    if !meta.is_file() || meta.len() > limit {
        return Err("invalid cache entry".into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if meta.uid() != rustix::process::geteuid().as_raw()
            || meta.mode() & 0o077 != 0
            || meta.nlink() != 1
        {
            return Err("cache file permissions are unsafe".into());
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return Err("cache reparse point".into());
        }
    }
    Ok(meta.len())
}
