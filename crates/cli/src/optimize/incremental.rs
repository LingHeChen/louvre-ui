//! Cache the facts derived from a module's AST, never a pointer into a parse
//! tree. Resolve those imports again against the current sealed bundle, so an
//! added file, changed package pin or plugin grant never reuses a stale edge.
use super::{Demand, exports, syntax::Import};
use crate::{Result, cache};
use hmac::{Hmac, Mac};
use louvre_ui::Bundle;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    cell::Cell,
    collections::BTreeMap,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};

type Tag = Hmac<Sha256>;
const ABI: &[u8] = env!("LOUVRE_CACHE_ABI").as_bytes();
#[cfg(feature = "desktop")]
const LIMIT: usize = 64 * 1024 * 1024 + 56;
const MAC: usize = 32;

#[derive(Serialize, Deserialize)]
pub(super) struct Scan {
    pub imports: Vec<Import>,
    pub rewrite: Option<exports::Rewrite>,
    pub opaque_nodes: bool,
}

#[derive(Default, Serialize, Clone, Copy)]
pub(crate) struct Stats {
    pub analysis_hits: usize,
    pub analysis_misses: usize,
    pub bytecode_hits: usize,
    pub bytecode_misses: usize,
    pub payload_hits: usize,
    pub payload_misses: usize,
    pub measurement_hits: usize,
    pub measurement_misses: usize,
    pub worker_hits: usize,
    pub worker_misses: usize,
}

// The local authentication key is outside the disposable artifact directory.
// Neither project files, restored cache entries nor a remote package are
// allowed to supply bytecode. A missing key invalidates existing entries.
struct Store {
    path: PathBuf,
    key: [u8; 32],
}
impl Store {
    fn new(path: PathBuf, key_path: &Path) -> Result<Self> {
        if !key_path.try_exists()? {
            let mut secret = [0; 32];
            getrandom::fill(&mut secret).map_err(|_| "cache randomness unavailable")?;
            let mut tmp =
                tempfile::NamedTempFile::new_in(key_path.parent().ok_or("missing key parent")?)?;
            tmp.write_all(&secret)?;
            match tmp.persist_noclobber(key_path) {
                Ok(_) => (),
                Err(e) if e.error.kind() == std::io::ErrorKind::AlreadyExists => (),
                Err(e) => return Err(e.into()),
            }
        }
        if cache::regular(key_path, 32)? != 32 {
            return Err("invalid local cache key".into());
        }
        let mut key = [0; 32];
        fs::File::open(key_path)?.read_exact(&mut key)?;
        Ok(Self { path, key })
    }

    fn tag(&self, id: &str, body: &[u8]) -> Tag {
        let mut mac = Tag::new_from_slice(&self.key).expect("fixed key");
        mac.update(id.as_bytes());
        mac.update(body);
        mac
    }
    fn read(&self, id: &str, limit: usize) -> Option<Vec<u8>> {
        let path = self.path.join(id);
        let size = cache::regular(&path, (limit + MAC) as u64).ok()? as usize;
        if size <= MAC {
            return None;
        }
        let mut f = fs::File::open(path).ok()?;
        let mut tag = [0; MAC];
        f.read_exact(&mut tag).ok()?;
        let mut body = Vec::with_capacity(size - MAC);
        f.take(limit as u64 + 1).read_to_end(&mut body).ok()?;
        if body.len() != size - MAC {
            return None;
        }
        self.tag(id, &body).verify_slice(&tag).ok()?;
        Some(body)
    }
    fn write(&self, id: &str, bytes: &[u8]) {
        if bytes.len() > 128 * 1024 * 1024 || bytes.is_empty() {
            return;
        }
        let mut signed = Vec::with_capacity(MAC + bytes.len());
        signed.extend(self.tag(id, bytes).finalize().into_bytes());
        signed.extend_from_slice(bytes);
        let _ = cache::publish(&self.path.join(id), &signed, false);
    }
}

fn index(kind: &str, source: &[u8], options: &[u8]) -> String {
    let mut hash = Sha256::new();
    hash.update(ABI);
    hash.update((source.len() as u64).to_le_bytes());
    hash.update(source);
    hash.update(options);
    format!("{kind}-{:x}", hash.finalize())
}

#[derive(Default)]
pub(crate) struct BuildCache {
    store: Option<Store>,
    stats: Cell<Stats>,
}
impl BuildCache {
    pub fn open() -> Self {
        let store = (|| -> Result<Store> {
            let dir = cache::directory("build")?;
            let key = crate::native::home()?.join(".cache-key-v1");
            Store::new(dir, &key)
        })()
        .ok();
        Self {
            store,
            ..Default::default()
        }
    }

    pub fn stats(&self) -> Stats {
        self.stats.get()
    }

    #[cfg(feature = "desktop")]
    pub(crate) fn runner(&self, key: &[u8]) -> Option<Vec<u8>> {
        self.store
            .as_ref()?
            .read(&index("runner", key, &[]), 128 * 1024 * 1024)
    }

    #[cfg(feature = "desktop")]
    pub(crate) fn save_runner(&self, key: &[u8], bytes: &[u8]) {
        if let Some(store) = &self.store {
            store.write(&index("runner", key, &[]), bytes);
        }
    }

    pub(super) fn scan(
        &self,
        code: &str,
        demand: &Demand,
        declared: &[String],
        parse: impl FnOnce() -> std::result::Result<Scan, String>,
    ) -> std::result::Result<Scan, String> {
        let options = serde_json::to_vec(&(demand, declared)).map_err(|e| e.to_string())?;
        let key = index("analysis", code.as_bytes(), &options);
        let mut stats = self.stats();
        if let Some(scan) = self
            .store
            .as_ref()
            .and_then(|s| s.read(&key, 8 * 1024 * 1024))
            .and_then(|v| serde_json::from_slice(&v).ok())
        {
            stats.analysis_hits += 1;
            self.stats.set(stats);
            return Ok(scan);
        }
        stats.analysis_misses += 1;
        self.stats.set(stats);
        let scan = parse()?;
        if let Some(store) = &self.store
            && let Ok(bytes) = serde_json::to_vec(&scan)
        {
            store.write(&key, &bytes);
        }
        Ok(scan)
    }

    pub(super) fn compile(&self, bundle: &Bundle, name: &str) -> Result<Vec<u8>> {
        let key = index("luau", bundle.files()[name].as_bytes(), &[]);
        let mut stats = self.stats();
        if let Some(bytes) = self
            .store
            .as_ref()
            .and_then(|s| s.read(&key, Bundle::MAX_BYTES * 8))
        {
            stats.bytecode_hits += 1;
            self.stats.set(stats);
            return Ok(bytes);
        }
        stats.bytecode_misses += 1;
        self.stats.set(stats);
        let bytes = bundle.compile_native_file(name)?;
        if let Some(s) = &self.store {
            s.write(&key, &bytes);
        }
        Ok(bytes)
    }

    pub(super) fn originals(&self, bundle: &Bundle) -> Result<BTreeMap<String, Vec<u8>>> {
        bundle
            .files()
            .keys()
            .map(|name| Ok((name.clone(), self.compile(bundle, name)?)))
            .collect()
    }

    #[cfg(feature = "desktop")]
    pub(crate) fn worker(
        &self,
        compressed: &[u8],
        encode: impl FnOnce() -> Result<String>,
    ) -> Result<String> {
        let id = index("worker", compressed, &[]);
        let mut stats = self.stats();
        if let Some(value) = self
            .store
            .as_ref()
            .and_then(|store| store.read(&id, 24 * 1024 * 1024))
            .and_then(|bytes| String::from_utf8(bytes).ok())
        {
            stats.worker_hits += 1;
            self.stats.set(stats);
            return Ok(value);
        }
        stats.worker_misses += 1;
        self.stats.set(stats);
        let value = encode()?;
        if let Some(store) = &self.store {
            store.write(&id, value.as_bytes());
        }
        Ok(value)
    }

    #[cfg(feature = "desktop")]
    pub(crate) fn measurement(
        &self,
        input: &[u8],
        measure: impl FnOnce() -> Result<(usize, usize)>,
    ) -> Result<(usize, usize)> {
        let images = concat!(env!("LOUVRE_SQLITE_IMAGE"), env!("LOUVRE_REGEX_IMAGE"));
        let id = index("measurement", input, images.as_bytes());
        let mut stats = self.stats();
        if let Some(sizes) = self
            .store
            .as_ref()
            .and_then(|s| s.read(&id, 64))
            .and_then(|bytes| serde_json::from_slice::<(usize, usize)>(&bytes).ok())
        {
            stats.measurement_hits += 1;
            self.stats.set(stats);
            return Ok(sizes);
        }
        stats.measurement_misses += 1;
        self.stats.set(stats);
        let sizes = measure()?;
        if let Some(store) = &self.store {
            store.write(&id, &serde_json::to_vec(&sizes)?);
        }
        Ok(sizes)
    }

    #[cfg(feature = "desktop")]
    pub(crate) fn payload(
        &self,
        raw: &[u8],
        compress: impl FnOnce() -> Result<Vec<u8>>,
    ) -> Result<Vec<u8>> {
        // A disk round trip costs more than compressing a small UI script.
        if raw.len() < 32 * 1024 {
            return compress();
        }
        let key = index("payload", raw, b"deflate-sync-v1");
        let mut stats = self.stats();
        if let Some(bytes) = self.store.as_ref().and_then(|s| s.read(&key, LIMIT)) {
            stats.payload_hits += 1;
            self.stats.set(stats);
            return Ok(bytes);
        }
        stats.payload_misses += 1;
        self.stats.set(stats);
        let bytes = compress()?;
        if let Some(s) = &self.store {
            s.write(&key, &bytes);
        }
        Ok(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{native::Images, optimize::graph};
    use std::collections::BTreeSet;

    fn cache(root: &Path) -> BuildCache {
        let path = root.join("items");
        cache::private(&path).unwrap();
        BuildCache {
            store: Some(Store::new(path, &root.join("key")).unwrap()),
            ..Default::default()
        }
    }

    #[cfg(feature = "desktop")]
    #[test]
    fn measured_lengths_follow_the_payload_and_reject_corrupt_entries() -> Result<()> {
        let root = tempfile::tempdir()?;
        let c = cache(root.path());
        let sample = (1_000, 2_000);
        assert_eq!(c.measurement(b"first", || Ok(sample))?, sample);
        assert_eq!(c.measurement(b"first", || panic!("cached"))?, sample);
        assert_eq!(c.measurement(b"edited", || Ok((800, 1_600)))?, (800, 1_600));
        for f in fs::read_dir(root.path().join("items"))? {
            fs::write(f?.path(), b"broken")?;
        }
        assert_eq!(c.measurement(b"first", || Ok(sample))?, sample);
        assert_eq!(c.stats().measurement_hits, 1);
        assert_eq!(c.stats().measurement_misses, 3);
        Ok(())
    }

    #[cfg(feature = "desktop")]
    #[test]
    fn worker_reuse_follows_the_embedded_program_not_the_package_name() -> Result<()> {
        let root = tempfile::tempdir()?;
        let c = cache(root.path());
        assert_eq!(c.worker(b"one", || Ok("a".into()))?, "a");
        assert_eq!(c.worker(b"one", || panic!("worker decoded twice"))?, "a");
        assert_eq!(c.worker(b"two", || Ok("b".into()))?, "b");
        assert_eq!((c.stats().worker_hits, c.stats().worker_misses), (1, 2));
        Ok(())
    }

    #[cfg(feature = "desktop")]
    #[test]
    fn damaged_or_truncated_runtime_images_are_cache_misses() -> Result<()> {
        let root = tempfile::tempdir()?;
        let c = cache(root.path());
        let path = c
            .store
            .as_ref()
            .unwrap()
            .path
            .join(index("runner", b"key", &[]));
        c.save_runner(b"key", b"runner");
        assert_eq!(c.runner(b"key").as_deref(), Some(b"runner".as_slice()));
        assert!(c.runner(b"other").is_none());
        let mut entry = fs::read(&path)?;
        entry[MAC] ^= 1;
        fs::write(&path, &entry)?;
        assert!(c.runner(b"key").is_none());
        fs::write(&path, &entry[..MAC])?;
        assert!(c.runner(b"key").is_none());
        Ok(())
    }

    #[test]
    fn local_authentication_binds_kind_input_and_contents() -> Result<()> {
        let root = tempfile::tempdir()?;
        let id = index("luau", b"one", b"");
        let other = index("luau", b"two", b"");
        let store = cache(root.path()).store.unwrap();
        store.write(&id, b"abc");
        assert_eq!(store.read(&id, 3).unwrap(), b"abc");
        assert!(store.read(&id, 2).is_none());
        let file = store.path.join(&id);
        fs::copy(&file, store.path.join(&other))?;
        assert!(store.read(&other, 3).is_none());
        let mut content = fs::read(&file)?;
        content[MAC] ^= 17;
        fs::write(&file, content)?;
        assert!(store.read(&id, 3).is_none());
        store.write(&id, b"abc");
        fs::remove_file(root.path().join("key"))?;
        let renewed = cache(root.path()).store.unwrap();
        assert!(renewed.read(&id, 3).is_none());
        Ok(())
    }

    #[test]
    fn incremental_build_invalidates_only_changed_input_and_member_demands() -> Result<()> {
        let root = tempfile::tempdir()?;
        let inputs = |name: &str, body: &str| {
            Bundle::new("src/main.luau",[
            ("src/main.luau".into(),format!("return require('./lib').{name}()")),
            ("src/lib.luau".into(),"return {a=function() return require('./a') end,b=function() return require('./b') end}".into()),
            ("src/a.luau".into(),body.to_owned()),
            ("src/b.luau".into(),"return 2".into()),
        ]).unwrap()
        };
        let run = |app: &Bundle| -> Result<_> {
            let c = cache(root.path());
            let r = graph::reduce_cached(
                app,
                &BTreeSet::from(["src/main.luau".into()]),
                true,
                &Images::new(),
                &BTreeMap::new(),
                &c,
            )?;
            assert_eq!(r.code, r.bundle.compile_native()?);
            Ok((r, c.stats()))
        };
        let base = inputs("a", "return 1");
        let (first, s) = run(&base)?;
        assert_eq!((s.bytecode_misses, s.analysis_misses), (5, 3));
        let (again, s) = run(&base)?;
        assert_eq!(first.code, again.code);
        assert_eq!(
            (
                s.bytecode_hits,
                s.analysis_hits,
                s.bytecode_misses,
                s.analysis_misses
            ),
            (5, 3, 0, 0)
        );
        let (changed, s) = run(&inputs("a", "return 42"))?;
        assert_eq!((s.bytecode_misses, s.analysis_misses), (1, 1));
        assert_ne!(changed.code, first.code);
        let (second, s) = run(&inputs("b", "return 42"))?;
        assert_eq!((s.bytecode_misses, s.analysis_misses), (2, 3));
        assert!(second.code.contains_key("src/b.luau") && !second.code.contains_key("src/a.luau"));
        // An unreachable file remains syntax checked even with a hot plan.
        assert!(run(&inputs("b", "local x = )")).is_err());
        Ok(())
    }

    #[test]
    fn warm_module_summary_re_resolves_missing_files_and_dynamic_declarations() -> Result<()> {
        let root = tempfile::tempdir()?;
        let run = |extra: bool, choice: &str| -> Result<_> {
            let mut files = vec![
                (
                    "src/main.luau".to_string(),
                    "local x=require('./maybe');return require(variable)".to_string(),
                ),
                ("src/a.luau".into(), "return 1".into()),
                ("src/b.luau".into(), "return 2".into()),
            ];
            if extra {
                files.push(("src/maybe.luau".into(), "return true".into()));
            }
            let app = Bundle::new("src/main.luau", files)?;
            graph::reduce_cached(
                &app,
                &BTreeSet::from(["src/main.luau".into()]),
                true,
                &Images::new(),
                &BTreeMap::from([("src/main.luau".into(), vec![choice.into()])]),
                &cache(root.path()),
            )
        };
        assert_eq!(run(false, "./a")?.code.len(), 2);
        assert_eq!(run(true, "./a")?.code.len(), 3);
        let next = run(false, "./b")?;
        assert_eq!(next.code.len(), 2);
        assert!(next.code.contains_key("src/b.luau"));
        Ok(())
    }

    #[cfg(feature = "desktop")]
    #[test]
    fn compression_is_reused_only_for_identical_raw_payloads() -> Result<()> {
        let root = tempfile::tempdir()?;
        let raw = vec![1; 100000];
        let c = cache(root.path());
        c.payload(&raw, || Ok(vec![42]))?;
        assert_eq!(
            cache(root.path()).payload(&raw, || panic!("not cached"))?,
            vec![42]
        );
        assert_eq!(c.payload(&vec![2; 100000], || Ok(vec![88]))?, vec![88]);
        Ok(())
    }
}
