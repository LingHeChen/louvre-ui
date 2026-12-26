//! Resolve paths relative to directory handles. The permission check is also
//! used by HTTP uploads and downloads, not just the public fs module.
use super::{Host, Result, Settings, Value, error, json, string};
use base64::{Engine, engine::general_purpose::STANDARD as B64};
use cap_std::{
    ambient_authority,
    fs::{Dir, OpenOptions},
};
use std::{
    collections::BTreeMap,
    fs,
    io::{ErrorKind, Read, Write},
    path::{Component, Path, PathBuf},
    sync::{Arc, Mutex},
};
const MAX: usize = 8 * 1024 * 1024;

struct Root {
    absolute: PathBuf,
    dir: Arc<Dir>,
    writable: bool,
}
struct Selection {
    dir: Arc<Dir>,
    directory: bool,
    save: bool,
}
pub struct Storage {
    pub data: PathBuf,
    roots: Vec<Root>,
    selected: Mutex<BTreeMap<PathBuf, Selection>>,
    dirs: BTreeMap<String, PathBuf>,
    settings: Dir,
    _preview: Option<tempfile::TempDir>,
}

fn root_handle(path: &Path) -> Result<Dir> {
    crate::project::directory(path)?;
    Ok(Dir::open_ambient_dir(path, ambient_authority())?)
}
fn regular(dir: &Dir, path: &Path) -> Result<bool> {
    match dir.symlink_metadata(path) {
        Ok(m) if m.is_file() => Ok(true),
        Ok(_) => Err("expected regular file".into()),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}
fn read_file(dir: &Dir, path: &Path) -> Result<Vec<u8>> {
    if !regular(dir, path)? {
        return Err("file not found".into());
    }
    let mut out = Vec::new();
    dir.open(path)?.take(MAX as u64 + 1).read_to_end(&mut out)?;
    if out.len() > MAX {
        return Err("file exceeds 8 MiB".into());
    }
    Ok(out)
}
fn safe_write(dir: &Dir, path: &Path, data: &[u8], active: impl FnOnce() -> bool) -> Result<()> {
    if data.len() > MAX {
        return Err("file exceeds 8 MiB".into());
    }
    let name = Path::new(path.file_name().ok_or("missing file name")?);
    let parent = path
        .parent()
        .filter(|x| !x.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let dest = dir.open_dir(parent)?;
    regular(&dest, name)?;
    let temp = format!(".louvre-{}.tmp", uuid::Uuid::new_v4());
    let mut file = dest.open_with(&temp, OpenOptions::new().write(true).create_new(true))?;
    let result = (|| -> Result<()> {
        file.write_all(data)?;
        file.sync_all()?;
        drop(file);
        // Cancellation can arrive while a blocking worker writes or syncs.
        // Check at the commit point even if the awaiting future has gone away.
        if !active() {
            return Err("write cancelled or timed out".into());
        }
        dest.rename(&temp, &dest, name)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = dest.remove_file(temp);
    }
    result
}

impl Storage {
    pub fn new(config: &Settings, base: Option<&Path>) -> Result<Self> {
        let preview = if base.is_none() {
            Some(tempfile::tempdir()?)
        } else {
            None
        };
        let root = match base {
            Some(dir) => dir.to_owned(),
            None => preview.as_ref().unwrap().path().canonicalize()?,
        };
        fs::create_dir_all(&root)?;
        let rootdir = root_handle(&root)?;
        let mut dirs = BTreeMap::new();
        let mut roots = Vec::new();
        for (name, folder) in [("appData", "files"), ("cache", "cache"), ("temp", "temp")] {
            rootdir.create_dir_all(folder)?;
            let path = root.join(folder);
            dirs.insert(name.to_owned(), path.clone());
            roots.push(Root {
                absolute: path,
                dir: Arc::new(rootdir.open_dir(folder)?),
                writable: true,
            });
        }
        let data = root.join("files");
        rootdir.create_dir_all("settings")?;
        let settings = rootdir.open_dir("settings")?;
        for (name, path) in [
            ("home", dirs::home_dir()),
            ("desktop", dirs::desktop_dir()),
            ("documents", dirs::document_dir()),
            ("downloads", dirs::download_dir()),
            ("pictures", dirs::picture_dir()),
            ("project", config.project.clone()),
        ] {
            if let Some(dir) = path {
                dirs.insert(name.to_owned(), dir);
            }
        }
        for key in config.permissions.read.union(&config.permissions.write) {
            if !matches!(
                key.as_str(),
                "desktop" | "documents" | "downloads" | "pictures" | "project"
            ) {
                return Err(format!("unsupported directory permission {key}").into());
            }
            if key == "project" && config.permissions.write.contains(key) {
                return Err("project directory is read-only".into());
            }
            if key != "project" && preview.is_some() {
                continue;
            }
            if let Some(dir) = dirs.get(key).filter(|d| d.is_dir()) {
                roots.push(Root {
                    absolute: dir.clone(),
                    dir: Arc::new(root_handle(dir)?),
                    writable: config.permissions.write.contains(key),
                });
            }
        }
        roots.sort_by_key(|r| std::cmp::Reverse(r.absolute.components().count()));
        Ok(Self {
            data,
            roots,
            dirs,
            settings,
            _preview: preview,
            selected: Mutex::default(),
        })
    }
    // Only the result of a native picker can add a selection. Holding a
    // directory handle never implies permission for a selected file's siblings.
    #[cfg(any(feature = "desktop", test))]
    pub fn grant(&self, path: &Path, save: bool) -> Result<()> {
        if !path.is_absolute() || path.components().any(|c| matches!(c, Component::ParentDir)) {
            return Err("invalid file dialog result".into());
        }
        let directory = !save && path.is_dir();
        let root = if directory {
            path
        } else {
            path.parent().ok_or("no parent for selected file")?
        };
        let dir = Arc::new(root_handle(root)?);
        if !directory {
            let name = Path::new(path.file_name().ok_or("missing file name")?);
            if name.to_string_lossy().contains(':') || (!regular(&dir, name)? && !save) {
                return Err("invalid file selection".into());
            }
        }
        let mut selected = self.selected.lock().map_err(|_| "picker unavailable")?;
        if selected.len() >= 512 && !selected.contains_key(path) {
            return Err("too many selected paths".into());
        }
        let save = save || selected.get(path).is_some_and(|s| s.save);
        selected.insert(
            path.into(),
            Selection {
                dir,
                directory,
                save,
            },
        );
        Ok(())
    }
    #[cfg(any(feature = "desktop", test))]
    pub fn shell_path(&self, path: &str) -> Result<PathBuf> {
        let (dir, rel) = self.resolve(path, false)?;
        let raw = Path::new(path);
        let absolute = if raw.is_absolute() {
            raw.to_owned()
        } else {
            self.data.join(raw)
        };
        let meta = dir.symlink_metadata(rel)?;
        if !meta.is_file() && !meta.is_dir() {
            return Err("cannot open a link or special file".into());
        }
        Ok(absolute)
    }
    fn resolve(&self, path: &str, write: bool) -> Result<(Arc<Dir>, PathBuf)> {
        let raw = Path::new(path);
        if path.is_empty()
            || path.contains('\0')
            || raw.components().any(|p| matches!(p, Component::ParentDir))
        {
            return Err("invalid path or parent component".into());
        }
        let absolute = if raw.is_absolute() {
            raw.to_owned()
        } else {
            self.data.join(raw)
        };
        {
            let selected = self.selected.lock().map_err(|_| "picker unavailable")?;
            if let Some(item) = selected.get(&absolute)
                && !item.directory
                && (!write || item.save)
            {
                let file = absolute.file_name().ok_or("missing file name")?;
                return Ok((item.dir.clone(), PathBuf::from(file)));
            }
            if !write {
                for (path, item) in selected.iter().filter(|(_, s)| s.directory) {
                    if let Ok(rel) = absolute.strip_prefix(path)
                        && !rel.to_string_lossy().contains(':')
                        && rel
                            .components()
                            .all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
                    {
                        let rel = if rel.as_os_str().is_empty() {
                            PathBuf::from(".")
                        } else {
                            rel.into()
                        };
                        return Ok((item.dir.clone(), rel));
                    }
                }
            }
        }
        for root in &self.roots {
            if let Ok(rel) = absolute.strip_prefix(&root.absolute) {
                if write && !root.writable {
                    return Err("directory is read-only".into());
                }
                if rel
                    .components()
                    .any(|p| !matches!(p, Component::Normal(_) | Component::CurDir))
                    || rel.to_string_lossy().contains(':')
                {
                    return Err("invalid relative path".into());
                }
                return Ok((
                    root.dir.clone(),
                    if rel.as_os_str().is_empty() {
                        PathBuf::from(".")
                    } else {
                        rel.to_owned()
                    },
                ));
            }
        }
        Err("path is outside granted directories".into())
    }
    pub fn read(&self, path: &str) -> Result<Vec<u8>> {
        let (dir, rel) = self.resolve(path, false)?;
        read_file(&dir, &rel)
    }
    pub fn write(&self, path: &str, bytes: &[u8], active: impl Fn() -> bool) -> Result<()> {
        if !active() {
            return Err("write cancelled or timed out".into());
        }
        let (dir, rel) = self.resolve(path, true)?;
        safe_write(&dir, &rel, bytes, active)
    }
    fn operation(&self, req: Value, token: &louvre_ui::Cancellation) -> Result<Value> {
        let path = string(&req, "path")?;
        let op = string(&req, "op")?;
        match op {
            "read" => return Ok(B64.encode(self.read(path)?).into()),
            "write" => {
                let bytes = B64.decode(string(&req, "bytes")?)?;
                self.write(path, &bytes, || !token.is_cancelled())?;
                return Ok(bytes.len().into());
            }
            _ => {}
        }
        let (dir, rel) = self.resolve(path, matches!(op, "mkdir" | "remove" | "rename"))?;
        match op {
            "list" => {
                let mut names = Vec::new();
                for entry in dir.read_dir(rel)? {
                    if names.len() >= 10000 {
                        return Err("directory exceeds 10000 entries".into());
                    }
                    names.push(
                        entry?
                            .file_name()
                            .into_string()
                            .map_err(|_| "non-UTF-8 file name")?,
                    );
                }
                names.sort();
                return Ok(json!(names));
            }
            "stat" => {
                let meta = match dir.symlink_metadata(rel) {
                    Ok(m) => m,
                    Err(e) if e.kind() == ErrorKind::NotFound => {
                        return Ok(json!({"exists":false}));
                    }
                    Err(e) => return Err(e.into()),
                };
                let modified = meta
                    .modified()?
                    .into_std()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default();
                return Ok(
                    json!({"exists":true,"size":meta.len(),"isDir":meta.is_dir(),"isFile":meta.is_file(),
                    "modified":modified.as_millis() as u64,"stamp":format!("{}-{}",meta.len(),modified.as_nanos())}),
                );
            }
            "mkdir" => dir.create_dir_all(rel)?,
            "remove" => {
                if !regular(&dir, &rel)? {
                    return Ok(false.into());
                }
                dir.remove_file(rel)?;
            }
            "rename" => {
                let (dest, next) = self.resolve(string(&req, "to")?, true)?;
                if !regular(&dir, &rel)? || dest.symlink_metadata(&next).is_ok() {
                    return Err("missing source or destination already exists".into());
                }
                dir.rename(rel, &dest, next)?;
            }
            _ => return Err("unknown file operation".into()),
        }
        Ok(true.into())
    }
    fn store(&self, req: Value, token: &louvre_ui::Cancellation) -> Result<Value> {
        // Every window has its own set of file-picker grants and Storage.
        // Lock a stable sibling: the data file itself is replaced atomically.
        static LOCAL_STORE: Mutex<()> = Mutex::new(());
        let _local = LOCAL_STORE.lock().map_err(|_| "store lock unavailable")?;
        let lock = self
            .settings
            .open_with(
                "store.lock",
                OpenOptions::new().read(true).write(true).create(true),
            )?
            .into_std();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        loop {
            if token.is_cancelled() {
                return Err("store operation cancelled".into());
            }
            match lock.try_lock() {
                Ok(()) => break,
                Err(std::fs::TryLockError::WouldBlock) if std::time::Instant::now() < deadline => {
                    std::thread::sleep(std::time::Duration::from_millis(5))
                }
                Err(e) => return Err(format!("cannot lock application store: {e}").into()),
            }
        }
        let key = string(&req, "key")?;
        if key.is_empty() || key.len() > 256 {
            return Err("invalid store key".into());
        }
        let name = Path::new("store.json");
        let mut data: BTreeMap<String, Value> = if regular(&self.settings, name)? {
            serde_json::from_slice(&read_file(&self.settings, name)?)?
        } else {
            BTreeMap::new()
        };
        match string(&req, "op")? {
            "get" => return Ok(json!({"found":data.contains_key(key),"value":data.get(key)})),
            "set" => {
                data.insert(
                    key.to_owned(),
                    req.get("value").ok_or("store value required")?.clone(),
                );
            }
            "delete" => {
                if data.remove(key).is_none() {
                    return Ok(false.into());
                }
            }
            _ => return Err("unknown store operation".into()),
        }
        safe_write(&self.settings, name, &serde_json::to_vec(&data)?, || {
            !token.is_cancelled()
        })?;
        Ok(true.into())
    }
}
pub fn install(host: &mut Host, storage: Arc<Storage>) -> Result<()> {
    if cfg!(louvre_cap = "dirs") {
        let dirs = storage.dirs.clone();
        host.register("std.dirs", move |_: ()| Ok(dirs.clone()))?;
    }
    if cfg!(louvre_cap = "fs") {
        let files = storage.clone();
        host.register_task("std.fs", move |req, token| {
            if token.is_cancelled() {
                return Err(error("cancelled"));
            }
            files.operation(req, &token).map_err(error)
        })?;
    }
    if cfg!(louvre_cap = "store") {
        host.register_task("std.store", move |req, token| {
            if token.is_cancelled() {
                return Err(error("cancelled"));
            }
            storage.store(req, &token).map_err(error)
        })?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancelled_writes_do_not_commit_or_leave_temporary_files() -> Result<()> {
        let storage = Storage::new(&Settings::default(), None)?;
        storage.write("note", b"original", || true)?;
        let calls = std::cell::Cell::new(0);
        let result = storage.write("note", b"replacement", || {
            calls.set(calls.get() + 1);
            // First check passes. The second simulates cancellation during sync.
            calls.get() == 1
        });
        assert!(result.is_err());
        assert_eq!(calls.get(), 2);
        assert_eq!(storage.read("note")?, b"original");
        assert!(storage.write("new", b"data", || false).is_err());
        assert_eq!(fs::read_dir(storage.data)?.count(), 1);
        Ok(())
    }

    #[test]
    fn independent_windows_do_not_overwrite_each_others_store_keys() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().canonicalize()?;
        let windows: Vec<_> = (0..4)
            .map(|_| Storage::new(&Settings::default(), Some(&root)))
            .collect::<Result<_>>()?;
        let gate = std::sync::Barrier::new(windows.len());
        std::thread::scope(|scope| {
            for (window, store) in windows.iter().enumerate() {
                let gate = &gate;
                scope.spawn(move || {
                    gate.wait();
                    for i in 0..6 {
                        store
                            .store(
                                json!({"op":"set","key":format!("{window}-{i}"),"value":window}),
                                &Default::default(),
                            )
                            .unwrap();
                    }
                });
            }
        });
        for window in 0..windows.len() {
            for i in 0..6 {
                let data = windows[0].store(
                    json!({"op":"get","key":format!("{window}-{i}")}),
                    &Default::default(),
                )?;
                assert_eq!(data["value"], window);
            }
        }
        Ok(())
    }
}
