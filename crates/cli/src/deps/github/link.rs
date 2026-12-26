//! A source install still authorizes only its standalone worker. Linking
//! that crate into an application requires a separate named build option.
use super::{Source, Tree, Worker, build::crate_dir};
use crate::{
    Result,
    deps::{Lock, MAX_ARCHIVE, archive::read_file, digest, ensure_name},
    native::{Image, Program},
    project,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    sync::Arc,
};

/// Cargo identifies path dependencies by their physical paths. Two workers
/// from one monorepo must resolve a shared crate to the same directory.
/// Keep this cache local to a single plan, never across builds or approvals.
#[derive(Default)]
pub(crate) struct LinkCheckouts {
    archives: BTreeMap<(String, String), Arc<Tree>>,
    trees: BTreeMap<(String, String, String), Arc<Tree>>,
}

impl LinkCheckouts {
    pub(super) fn unpack(&mut self, repo: &str, data: &[u8]) -> Result<Arc<Tree>> {
        let archive = (repo.to_ascii_lowercase(), digest(data));
        if let Some(tree) = self.archives.get(&archive) {
            return Ok(Arc::clone(tree));
        }
        // GitHub may repackage a commit with different compression or a
        // different top-level directory. Validate each distinct ZIP first.
        let tree = Tree::unpack(data)?;
        let key = (archive.0.clone(), tree.commit.clone(), tree.sha256.clone());
        let shared = self.trees.entry(key).or_insert_with(|| Arc::new(tree));
        self.archives.insert(archive, Arc::clone(shared));
        Ok(Arc::clone(shared))
    }
}

pub(super) fn library_name(dir: &Path) -> Result<Option<String>> {
    let cargo: toml::Table = toml::from_str(&project::read(&dir.join("Cargo.toml"), 512 * 1024)?)?;
    let Some(package) = cargo.get("package") else {
        return Ok(None);
    };
    if package
        .get("metadata")
        .and_then(|t| t.get("louvre"))
        .and_then(|t| t.get("link"))
        .and_then(toml::Value::as_str)
        != Some("worker-v1")
    {
        return Ok(None);
    }
    let name = package
        .get("name")
        .and_then(toml::Value::as_str)
        .ok_or("missing Cargo package name")?;
    Ok(Some(name.to_owned()))
}

pub(crate) struct Library {
    // Keep the validated checkout alive while Cargo reads the path dependency.
    _tree: Arc<Tree>,
    #[cfg(feature = "desktop")]
    pub dir: std::path::PathBuf,
    #[cfg(feature = "desktop")]
    pub lock: std::path::PathBuf,
    pub package: String,
    pub features: BTreeSet<String>,
    pub default_features: bool,
    pub identity: String,
}

impl Library {
    #[cfg(feature = "desktop")]
    pub fn root(&self) -> &Path {
        self._tree.root.path()
    }

    pub fn read(
        root: &Path,
        name: &str,
        image: &Image,
        checkouts: &mut LinkCheckouts,
    ) -> Result<Self> {
        ensure_name(name)?;
        let lock = Lock::read(root)?.ok_or("missing dependency lock")?;
        let pin = lock.packages.get(name).ok_or("missing native dependency")?;
        let Source::Github(spec) = &pin.source else {
            return Err(format!("{name} is not installed from GitHub source").into());
        };
        if !pin.builds_worker() || !matches!(image.program, Program::External(_)) {
            return Err(format!("{name} requires a native GitHub source installation").into());
        }
        let worker = Worker::read(root, name, pin)?.ok_or("missing trusted worker")?;
        worker.trusted(name)?;
        if image.approval.as_ref() != Some(&worker.approval) {
            return Err("worker approval changed during analysis".into());
        }
        let source = worker.path.with_extension("source");
        let data = read_file(&source, MAX_ARCHIVE).map_err(|e|
            format!("{name} has no cached worker-v1 library. Install a compatible source package first ({e})"))?;
        let tree = checkouts.unpack(&spec.github, &data)?;
        // The approved worker and package digest are specific to this
        // dependency even when the underlying checkout is shared.
        let git = pin.github.as_ref().ok_or("missing GitHub pin")?;
        if git.commit.as_ref() != Some(&tree.commit)
            || git.tree_sha256.as_ref() != Some(&tree.sha256)
            || digest(&tree.archive(spec, name)?.bytes()?) != pin.sha256
        {
            return Err(format!("linked source of {name} differs from the approved pin").into());
        }
        let dir = crate_dir(&tree, name, spec)?;
        let package = library_name(&dir)?
            .ok_or_else(|| format!("{name} does not expose a worker-v1 library"))?;
        #[cfg(feature = "desktop")]
        let lock = dir
            .ancestors()
            .take_while(|path| path.starts_with(tree.root.path()))
            .map(|p| p.join("Cargo.lock"))
            .find(|p| p.is_file())
            .ok_or("missing linked Cargo.lock")?;
        Ok(Self {
            _tree: tree,
            #[cfg(feature = "desktop")]
            dir,
            #[cfg(feature = "desktop")]
            lock,
            package,
            features: spec.features.clone(),
            default_features: spec.default_features.unwrap_or(true),
            identity: digest(&serde_json::to_vec(&(pin, digest(&worker.bytes)))?),
        })
    }
}
