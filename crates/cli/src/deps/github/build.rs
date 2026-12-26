//! Cargo is a trusted build step, never a side effect of solving a graph,
//! inspecting a project or trying a missing prebuilt release.
use super::{Client, Spec, Tree, segment};
use crate::{
    Result,
    deps::{
        Archive, CACHE, Pin, Source,
        archive::{MAX_EXECUTABLE, read_file},
        digest,
    },
    native, project,
};
use base64::{Engine, engine::general_purpose::STANDARD as B64};
use std::{
    env,
    path::{Path, PathBuf},
};

const TARGET: &str = env!("LOUVRE_TARGET");

fn build_key(name: &str, pin: &Pin) -> Result<String> {
    Ok(digest(&serde_json::to_vec(&(
        "cargo-v1", TARGET, name, pin,
    ))?))
}
pub(in crate::deps) fn worker_path(root: &Path, name: &str, pin: &Pin) -> Result<PathBuf> {
    Ok(root
        .join(CACHE)
        .join("builds")
        .join(format!("{}.worker", build_key(name, pin)?)))
}

pub(in crate::deps) struct Worker {
    pub bytes: Vec<u8>,
    pub path: PathBuf,
    pub approval: PathBuf,
    /// Original, pinned ZIP only for packages advertising the worker library ABI.
    pub link_source: Option<Vec<u8>>,
}
impl Worker {
    fn new(root: &Path, name: &str, pin: &Pin, bytes: Vec<u8>) -> Result<Self> {
        if bytes.is_empty() || bytes.len() > MAX_EXECUTABLE {
            return Err("invalid local GitHub worker size".into());
        }
        // An approval binds both the portable source identity and these exact
        // executable bytes. A different compiler output has a different approval.
        let identity = digest(&serde_json::to_vec(&(
            build_key(name, pin)?,
            digest(&bytes),
        ))?);
        Ok(Self {
            bytes,
            link_source: None,
            path: worker_path(root, name, pin)?,
            approval: native::home()?.join("approved").join(identity),
        })
    }

    pub fn read(root: &Path, name: &str, pin: &Pin) -> Result<Option<Self>> {
        let path = worker_path(root, name, pin)?;
        if !path.try_exists()? {
            return Ok(None);
        }
        project::directory(&root.join(CACHE))?;
        project::directory(&root.join(CACHE).join("builds"))?;
        Self::new(root, name, pin, read_file(&path, MAX_EXECUTABLE)?).map(Some)
    }

    pub fn trusted(&self, name: &str) -> Result<()> {
        if !native::approved(&self.approval) {
            return Err(format!("unapproved or changed local build of {name}, review the source then run louvre sync --allow-native").into());
        }
        Ok(())
    }

    pub fn image(&self, archive: &Archive) -> Result<native::Image> {
        let spec = archive
            .manifest
            .native
            .as_ref()
            .ok_or("missing native interface")?;
        Ok(native::Image {
            program: native::Program::External(B64.encode(&self.bytes)),
            methods: spec.methods.clone(),
            approval: Some(self.approval.clone()),
        })
    }
}

fn binary_name(manifest: &Path, spec: &Spec) -> Result<String> {
    let cargo: toml::Table = toml::from_str(&project::read(manifest, 512 * 1024)?)?;
    let package = cargo
        .get("package")
        .ok_or("expected a Cargo package, specify its --subdir")?;
    let bin = spec
        .bin
        .as_deref()
        .or_else(|| package.get("default-run")?.as_str())
        .or_else(|| {
            let bins = cargo.get("bin")?.as_array()?;
            if bins.len() != 1 {
                return None;
            }
            bins[0].get("name")?.as_str()
        })
        .or_else(|| package.get("name")?.as_str())
        .filter(|s| segment(s))
        .ok_or("unknown Cargo binary, specify --bin")?;
    Ok(bin.to_owned())
}

pub(super) fn crate_dir(tree: &Tree, name: &str, spec: &Spec) -> Result<PathBuf> {
    let mut dir = tree.package_dir(spec, name)?;
    if !dir.join("Cargo.toml").is_file() && dir != tree.root.path() && dir.ends_with("package") {
        dir.pop();
    }
    Ok(dir)
}

fn compile(tree: &Tree, name: &str, spec: &Spec) -> Result<Vec<u8>> {
    let dir = crate_dir(tree, name, spec)?;
    let manifest = dir.join("Cargo.toml");
    let bin = binary_name(&manifest, spec)?;
    if !dir
        .ancestors()
        .take_while(|p| p.starts_with(tree.root.path()))
        .any(|p| p.join("Cargo.lock").is_file())
    {
        return Err(format!("GitHub native package {name} must commit a Cargo.lock").into());
    }
    let stage = tempfile::tempdir()?;
    let output = stage.path().join("target");
    // Work outside the checkout: do not discover its .cargo/config or
    // rust-toolchain override. This is not a sandbox: build.rs is executable.
    let mut cargo = crate::toolchain::cargo(stage.path());
    // A dependency's release profile may strip host proc macros, which
    // newer macOS linkers can then reject at load time. Keep the package's
    // strip policy for its shipped binary and override only build tools.
    #[cfg(target_os = "macos")]
    cargo.env("CARGO_PROFILE_RELEASE_BUILD_OVERRIDE_STRIP", "none");
    cargo
        .args([
            "build",
            "--release",
            "--locked",
            "--target",
            TARGET,
            "--bin",
            &bin,
        ])
        .arg("--manifest-path")
        .arg(&manifest)
        .arg("--target-dir")
        .arg(&output);
    if spec.default_features == Some(false) {
        cargo.arg("--no-default-features");
    }
    if !spec.features.is_empty() {
        cargo
            .arg("--features")
            .arg(spec.features.iter().cloned().collect::<Vec<_>>().join(","));
    }
    eprintln!(
        "Building {name} from {} at {} for {TARGET} (Cargo, trusted native code)",
        spec.github, tree.commit
    );
    let status = cargo.status().map_err(|e| {
        format!("GitHub source mode needs Rust and Cargo on PATH to build {name}: {e}")
    })?;
    if !status.success() {
        return Err(format!("Cargo build failed for {name}: {status}").into());
    }
    let dest = output
        .join(TARGET)
        .join("release")
        .join(format!("{bin}{}", env::consts::EXE_SUFFIX));
    read_file(&dest, MAX_EXECUTABLE)
}

impl Client {
    pub(in crate::deps) fn build(&mut self, root: &Path, name: &str, pin: &Pin) -> Result<Worker> {
        let Source::Github(spec) = &pin.source else {
            return Err("expected GitHub source".into());
        };
        let tree = self.pinned_tree(spec, pin)?;
        let archive = tree.archive(spec, name)?;
        if !pin.builds_worker() || digest(&archive.bytes()?) != pin.sha256 {
            return Err("locked Luau adapter does not match GitHub source".into());
        }
        let compatible = super::link::library_name(&crate_dir(&tree, name, spec)?)?.is_some();
        let mut worker = Worker::new(root, name, pin, compile(&tree, name, spec)?)?;
        if compatible {
            worker.link_source = Some(
                self.trees
                    .get(&(spec.github.clone(), tree.commit))
                    .ok_or("missing verified library sources")?
                    .clone(),
            );
        }
        Ok(worker)
    }
}
