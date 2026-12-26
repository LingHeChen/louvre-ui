//! The digest locates a candidate. Compare its complete contents against
//! the approved image on every use, including after concurrent publication.
use crate::{Result, cache};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
};

fn matches(path: &Path, expected: &[u8]) -> bool {
    if cache::regular(path, expected.len() as u64).ok() != Some(expected.len() as u64) {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if !path
            .symlink_metadata()
            .is_ok_and(|m| m.permissions().mode() & 0o7777 == 0o500)
        {
            return false;
        }
    }
    let Ok(mut file) = fs::File::open(path) else {
        return false;
    };
    let mut buf = [0u8; 16384];
    for part in expected.chunks(buf.len()) {
        if file.read_exact(&mut buf[..part.len()]).is_err() || &buf[..part.len()] != part {
            return false;
        }
    }
    file.read(&mut buf[..1]).ok() == Some(0)
}

fn install_worker(file: &Path, bytes: &[u8]) -> Result<()> {
    // Another process can install and start this exact worker after our
    // cache miss. Never try to replace its live executable on a cold race.
    let staged = cache::stage(file, bytes, true)?;
    let published = match staged.persist_noclobber(file) {
        Err(e) if e.error.kind() == std::io::ErrorKind::AlreadyExists => {
            if matches(file, bytes) {
                return Ok(());
            }
            // Only a stale or invalid entry needs atomic replacement.
            e.path.persist(file)
        }
        result => result,
    };
    // Windows may report AccessDenied for an in-use destination, including
    // one just repaired by a peer. Only accept a fully verified winner.
    if matches(file, bytes) {
        return Ok(());
    }
    published?;
    Err("native worker verification failed".into())
}

fn cached(root: &Path, bytes: &[u8]) -> Result<PathBuf> {
    let dir = root.join(format!("{:x}", Sha256::digest(bytes)));
    cache::private(&dir)?;
    let file = dir.join(format!("worker{}", std::env::consts::EXE_SUFFIX));
    if !matches(&file, bytes) {
        install_worker(&file, bytes)?;
    }
    Ok(file)
}

pub(super) fn launch<T>(
    bytes: &[u8],
    private: &Path,
    mut spawn: impl FnMut(&Path) -> std::io::Result<T>,
) -> Result<T> {
    if let Ok(path) = cache::directory("workers").and_then(|dir| cached(&dir, bytes)) {
        match spawn(&path) {
            Ok(child) => return Ok(child),
            // A concurrent prune may have removed this image, or the
            // cache directory may be on a volume without execute support.
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::NotFound | std::io::ErrorKind::PermissionDenied
                ) => {}
            Err(e) => return Err(e.into()),
        }
    }
    let file = private.join(format!("worker{}", std::env::consts::EXE_SUFFIX));
    cache::publish(&file, bytes, true)?;
    Ok(spawn(&file)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cache_reuses_only_identical_worker_bytes() -> Result<()> {
        let root = tempfile::tempdir()?;
        let file = cached(root.path(), b"first")?;
        let inode = file.metadata()?.modified()?;
        assert_eq!(cached(root.path(), b"first")?, file);
        assert_eq!(file.metadata()?.modified()?, inode);
        assert_ne!(cached(root.path(), b"other")?, file);
        cache::publish(&file, b"wrong", true)?;
        assert_eq!(fs::read(cached(root.path(), b"first")?)?, b"first");
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn refuses_links_or_shared_worker_directories() -> Result<()> {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let root = tempfile::tempdir()?;
        let file = cached(root.path(), b"expected")?;
        let elsewhere = root.path().join("victim");
        fs::write(&elsewhere, b"different")?;
        fs::remove_file(&file)?;
        symlink(&elsewhere, &file)?;
        assert!(!matches(&file, b"expected"));
        let path = cached(root.path(), b"expected")?;
        assert_eq!(fs::read(&path)?, b"expected");
        assert_eq!(fs::read(&elsewhere)?, b"different");
        let dir = file.parent().unwrap();
        fs::set_permissions(dir, fs::Permissions::from_mode(0o755))?;
        assert!(cached(root.path(), b"expected").is_err());
        fs::remove_dir_all(dir)?;
        symlink(root.path(), dir)?;
        assert!(cached(root.path(), b"expected").is_err());
        Ok(())
    }

    #[test]
    fn late_publisher_preserves_verified_winner() -> Result<()> {
        let root = tempfile::tempdir()?;
        let file = cached(root.path(), b"expected")?;
        let mut reader = fs::File::options();
        reader.read(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            reader.share_mode(1); // FILE_SHARE_READ: deny replacement while open.
        }
        let held = reader.open(&file)?;
        // Model a process which missed the cache before the first install.
        install_worker(&file, b"expected")?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            assert_eq!(held.metadata()?.ino(), file.metadata()?.ino());
        }
        #[cfg(windows)]
        assert!(install_worker(&file, b"tampered").is_err());
        drop(held);
        assert!(matches(&file, b"expected"));
        assert_eq!(fs::read_dir(file.parent().unwrap())?.count(), 1);
        Ok(())
    }

    #[test]
    fn failed_publication_never_accepts_an_invalid_entry() -> Result<()> {
        let root = tempfile::tempdir()?;
        let file = root.path().join("worker");
        fs::create_dir(&file)?;
        assert!(install_worker(&file, b"expected").is_err());
        assert!(file.is_dir());
        assert_eq!(fs::read_dir(root.path())?.count(), 1);
        Ok(())
    }

    #[test]
    fn racing_publishers_always_read_complete_images() {
        let root = tempfile::tempdir().unwrap();
        let barrier = std::sync::Barrier::new(8);
        std::thread::scope(|scope| {
            let dir = root.path();
            let barrier = &barrier;
            for _ in 0..8 {
                scope.spawn(move || {
                    let input = vec![42; 70001];
                    barrier.wait();
                    let path = cached(dir, &input).unwrap();
                    assert!(matches(&path, &input));
                });
            }
        });
    }
}
