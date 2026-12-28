//! Dependency declarations and immutable installed snapshots. Run/check/build
//! are strictly local readers. Only explicit package commands resolve sources.
mod archive;
pub(crate) mod bundled;
mod commands;
mod github;
mod lockfile;
mod managed;
mod registry;
mod solve;
mod tree;

use crate::{Result, fail, manifest::Manifest, native, project};
use archive::{Archive, MAX_ARCHIVE};
pub(super) use commands::run;
pub(crate) use github::link::{Library, LinkCheckouts};
use semver::{Version, VersionReq};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::Arc,
};

const LOCK: &str = "louvre.lock";
const CACHE: &str = ".louvre";
const MAX_PACKAGES: usize = 64;
const MAX_TOTAL: usize = 80 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum Dependency {
    Range(String),
    Github(Box<github::Spec>),
    Detail {
        version: Option<String>,
        path: Option<String>,
        registry: Option<String>,
    },
}
impl Dependency {
    fn parts(&self) -> Result<(VersionReq, Source)> {
        let (version, source) = match self {
            Self::Github(spec) => return spec.parts(),
            Self::Range(v) => (v.as_str(), Source::Bundled),
            Self::Detail {
                version,
                path,
                registry,
            } => (
                version.as_deref().unwrap_or("*"),
                match (path, registry) {
                    (Some(p), None) if !p.is_empty() => Source::Path(p.clone()),
                    (None, Some(r)) if !r.is_empty() => Source::Registry(r.clone()),
                    (None, None) => Source::Bundled,
                    _ => return Err("set one non-empty package path or registry".into()),
                },
            ),
        };
        Ok((VersionReq::parse(version)?, source))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, PartialOrd, Ord)]
#[serde(rename_all = "lowercase")]
enum Source {
    Bundled,
    Path(String),
    Registry(String),
    Github(Box<github::Spec>),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Pin {
    version: String,
    source: Source,
    sha256: String,
    native: bool,
    artifact: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    github: Option<github::Resolved>,
}
impl Pin {
    fn approval(&self) -> Result<Option<PathBuf>> {
        // Source builds are approved separately, by recipe and executable digest.
        if self.native && self.source != Source::Bundled && !self.builds_worker() {
            return Ok(Some(native::home()?.join("approved").join(&self.sha256)));
        }
        Ok(None)
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
struct Lock {
    format: u32,
    manifest_sha256: String,
    packages: BTreeMap<String, Pin>,
    edges: BTreeMap<String, Vec<String>>,
}
impl Lock {
    fn read(root: &Path) -> Result<Option<Self>> {
        let path = root.join(LOCK);
        if !path.try_exists()? {
            return Ok(None);
        }
        let lock = Self::decode(&project::read(&path, 1024 * 1024)?).map_err(|e| fail(&path, e))?;
        check_digest(&lock.manifest_sha256)?;
        if lock.packages.len() > MAX_PACKAGES {
            return Err("unsupported or oversized louvre.lock".into());
        }
        for (name, pin) in &lock.packages {
            ensure_name(name)?;
            Version::parse(&pin.version)?;
            check_digest(&pin.sha256)?;
            match &pin.source {
                Source::Github(spec) => spec.validate_pin(pin)?,
                _ if pin.github.is_some() => {
                    return Err("GitHub resolution on a non-GitHub package".into());
                }
                Source::Registry(_) if pin.artifact.is_none() => {
                    return Err(format!("missing registry artifact for {name}").into());
                }
                Source::Path(_) | Source::Bundled if pin.artifact.is_some() => {
                    return Err(format!("unexpected lockfile artifact for {name}").into());
                }
                _ => {}
            }
            if let Some(file) = &pin.artifact {
                registry::filename(file)?;
            }
        }
        Ok(Some(lock))
    }
    fn fingerprint(manifest: &Manifest) -> Result<String> {
        Ok(digest(&serde_json::to_vec(&(
            &manifest.dependencies,
            &manifest.native_dependencies,
        ))?))
    }
}

fn reserved_device(name: &str) -> bool {
    matches!(name, "con" | "nul" | "aux" | "prn" | "conin$" | "conout$")
        || matches!(
            name.as_bytes(),
            [b'c', b'o', b'm', b'1'..=b'9'] | [b'l', b'p', b't', b'1'..=b'9']
        )
}

pub(crate) fn ensure_name(name: &str) -> Result<()> {
    if name.is_empty()
        || name.len() > 64
        || matches!(name, "ui" | "host")
        || reserved_device(name)
        || !name.as_bytes()[0].is_ascii_lowercase()
        || !name
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'-' | b'_'))
    {
        return Err(format!("invalid or reserved package name {name:?}").into());
    }
    Ok(())
}
fn digest(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}
fn check_digest(value: &str) -> Result<()> {
    if value.len() != 64
        || !value
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    {
        return Err("invalid package SHA-256".into());
    }
    Ok(())
}
pub(crate) fn target() -> String {
    let arch = match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        other => other,
    };
    format!("{}-{arch}", std::env::consts::OS)
}
fn cache_path(root: &Path, sha: &str) -> PathBuf {
    root.join(CACHE)
        .join("packages")
        .join(format!("{sha}.lvpk"))
}
fn cached(root: &Path, sha: &str) -> Result<Option<Vec<u8>>> {
    check_digest(sha)?;
    let path = cache_path(root, sha);
    if !path.try_exists()? {
        return Ok(None);
    }
    project::directory(&root.join(CACHE))?;
    project::directory(&root.join(CACHE).join("packages"))?;
    let data = archive::read_file(&path, MAX_ARCHIVE)?;
    if digest(&data) != sha {
        return Err(fail(
            &path,
            "package checksum mismatch, remove this cache file and reinstall",
        ));
    }
    Ok(Some(data))
}

/// Explicit public downloads use the same checked archive as installation.
#[cfg(not(louvre_template))]
pub(crate) fn public_archive(root: &Path, name: &str) -> Result<Vec<u8>> {
    let lock = Lock::read(root)?.ok_or("missing louvre.lock")?;
    let pin = lock
        .packages
        .get(name)
        .ok_or_else(|| format!("missing dependency {name}"))?;
    let bytes = cached(root, &pin.sha256)?.ok_or("run louvre sync --locked")?;
    if pin.native {
        return Err("native package downloads are not supported".into());
    }
    Ok(bytes)
}

fn roots(m: &Manifest) -> Result<BTreeMap<String, (VersionReq, Source, bool)>> {
    let mut result = BTreeMap::new();
    for (native, packages) in [(false, &m.dependencies), (true, &m.native_dependencies)] {
        for (name, d) in packages {
            ensure_name(name)?;
            let (req, source) = d.parts()?;
            if !native && matches!(&source, Source::Github(s) if s.cargo_options()) {
                return Err("Cargo options require a native dependency".into());
            }
            if result.insert(name.clone(), (req, source, native)).is_some() {
                return Err(format!("{name} is declared both as Luau and native").into());
            }
        }
    }
    if result.len() > MAX_PACKAGES {
        return Err("too many direct dependencies".into());
    }
    Ok(result)
}

#[derive(Debug)]
struct Selected {
    pin: Pin,
    archive: Archive,
    bytes: Vec<u8>,
}
type Graph = BTreeMap<String, Arc<Selected>>;

impl Selected {
    fn verify(name: &str, pin: Pin, bytes: Vec<u8>) -> Result<Arc<Self>> {
        if digest(&bytes) != pin.sha256 {
            return Err(format!("checksum mismatch for {name}, expected {}", pin.sha256).into());
        }
        let builtin = pin.source == Source::Bundled;
        if builtin && bytes != bundled::package(name)?.bytes()? {
            return Err(format!(
                "{name} differs from this CLI's built-in catalog, run louvre update"
            )
            .into());
        }
        let archive: Archive = serde_json::from_slice(&bytes)?;
        archive.validate(builtin || pin.builds_worker())?;
        let m = &archive.manifest;
        if m.name != name || m.version != pin.version || m.native.is_some() != pin.native {
            return Err(format!("package identity or kind mismatch for {name}").into());
        }
        Ok(Arc::new(Selected {
            pin,
            archive,
            bytes,
        }))
    }
    fn trusted(&self) -> Result<()> {
        if let Some(path) = self.pin.approval()?
            && !native::approved(&path)
        {
            return Err(format!(
                "unapproved native executable in {} ({}). Review the package, then run louvre sync --allow-native",
                self.archive.manifest.name, self.pin.sha256
            ).into());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Installed {
    pub native: native::Images,
    pub licenses: BTreeMap<String, String>,
    pub types: BTreeMap<String, String>,
    pub watched: BTreeSet<PathBuf>,
}

impl Installed {
    // Notices keep the version in their heading, while the resolved graph uses bare names.
    pub(crate) fn licenses_for(&self, keep: impl Fn(&str) -> bool) -> BTreeMap<String, String> {
        self.licenses
            .iter()
            .filter(|(id, _)| id.split_once(' ').is_some_and(|(name, _)| keep(name)))
            .map(|(id, text)| (id.clone(), text.clone()))
            .collect()
    }
}

pub fn load(
    root: &Path,
    config: &Manifest,
    sources: &mut Vec<(String, String)>,
) -> Result<(Installed, louvre_ui::Imports)> {
    let mut installed = Installed::default();
    let direct = roots(config)?;
    if direct.is_empty() {
        return Ok((installed, BTreeMap::new()));
    }
    let lock = Lock::read(root)?.ok_or("missing louvre.lock, run louvre sync")?;
    if lock.manifest_sha256 != Lock::fingerprint(config)? {
        return Err("dependencies changed, run louvre sync".into());
    }
    let mut graph = Graph::new();
    let mut size = 0;
    for (name, pin) in &lock.packages {
        let file = cache_path(root, &pin.sha256);
        let bytes = cached(root, &pin.sha256)?
            .ok_or_else(|| format!("missing installed package {name}, run louvre sync"))?;
        size += bytes.len();
        if size > MAX_TOTAL {
            return Err("installed dependency budget exceeded".into());
        }
        let selected = Selected::verify(name, pin.clone(), bytes)?;
        selected.trusted()?;
        if let Some(approval) = selected.pin.approval()? {
            installed.watched.insert(approval);
        }
        installed.watched.insert(file);
        graph.insert(name.clone(), selected);
    }
    solve::validate(config, &graph)?;
    lock.verify_edges(&graph)?;
    let entry = |name: &str| {
        (
            name.to_owned(),
            format!("packages/{name}/{}", graph[name].archive.manifest.entry),
        )
    };
    let mut imports = louvre_ui::Imports::new();
    imports.insert(String::new(), direct.keys().map(|k| entry(k)).collect());
    for (name, p) in &graph {
        let a = &p.archive;
        if p.pin.builds_worker() {
            let worker = github::Worker::read(root, name, &p.pin)?.ok_or_else(|| {
                format!("missing local build for {name}, run louvre sync --allow-native")
            })?;
            worker.trusted(name)?;
            size += worker.bytes.len();
            if size > MAX_TOTAL {
                return Err("installed dependency budget exceeded".into());
            }
            installed.watched.insert(worker.path.clone());
            installed.watched.insert(worker.approval.clone());
            installed.native.insert(name.clone(), worker.image(a)?);
        } else if let Some(mut image) = a.image(p.pin.source == Source::Bundled)? {
            image.approval = p.pin.approval()?;
            installed.native.insert(name.clone(), image);
        }
        installed
            .licenses
            .insert(format!("{name} {}", p.pin.version), a.license.clone());
        imports.insert(
            name.clone(),
            a.manifest.dependencies.keys().map(|n| entry(n)).collect(),
        );
        if let Some(types) = &a.types {
            installed.types.insert(name.clone(), types.clone());
        }
        for (relative, text) in &a.files {
            sources.push((format!("packages/{name}/{relative}"), text.clone()));
        }
    }
    Ok((installed, imports))
}
