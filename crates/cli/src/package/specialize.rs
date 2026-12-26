//! Compile a smaller native runner from the exact sources of this CLI.
//! The source tree lives in a new private temporary directory. Cargo is
//! never invoked from a user's Luau project, even on a cache hit.
mod libraries;
use crate::{Result, native, optimize::Plan, project, toolchain};
use flate2::read::ZlibDecoder;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::Read,
    path::{Component, Path, PathBuf},
    process::Command,
};

const TARGET: &str = env!("LOUVRE_TARGET");
const KIT: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/runtime-kit.z"));
const PROFILE: &[(&str, &str)] = &[
    ("CARGO_PROFILE_RELEASE_STRIP", "symbols"),
    ("CARGO_PROFILE_RELEASE_LTO", "fat"),
    ("CARGO_PROFILE_RELEASE_CODEGEN_UNITS", "1"),
    ("CARGO_PROFILE_RELEASE_BUILD_OVERRIDE_STRIP", "none"),
];

fn unpack(kit: &[u8], dir: &Path) -> Result<()> {
    if kit.is_empty() {
        return Err("this executable does not contain the runtime sources".into());
    }
    let mut z = ZlibDecoder::new(kit).take(32 * 1024 * 1024);
    loop {
        let mut header = [0; 2];
        z.read_exact(&mut header)?;
        let n = u16::from_le_bytes(header) as usize;
        if n == 0 {
            break;
        }
        let mut len = [0; 4];
        z.read_exact(&mut len)?;
        let len = u32::from_le_bytes(len) as usize;
        if n > 1024 || len > 4 * 1024 * 1024 {
            return Err("invalid runtime source size".into());
        }
        let mut path = vec![0; n];
        z.read_exact(&mut path)?;
        let rel = std::str::from_utf8(&path)?;
        if rel.contains(['\\', ':'])
            || Path::new(rel)
                .components()
                .any(|p| !matches!(p, Component::Normal(_)))
        {
            return Err("invalid runtime source path".into());
        }
        let path = dir.join(rel);
        fs::create_dir_all(path.parent().ok_or("invalid target path")?)?;
        let mut file = File::create_new(path)?;
        if std::io::copy(&mut z.by_ref().take(len as u64), &mut file)? != len as u64 {
            return Err("truncated runtime sources".into());
        }
    }
    if z.read(&mut [0])? != 0 || !dir.join("Cargo.lock").is_file() {
        return Err("invalid runtime sources".into());
    }
    Ok(())
}

fn features(plan: &Plan) -> Result<Vec<&'static str>> {
    let mut names = vec!["desktop"];
    for (cap, feature) in [
        ("tray", "tray"),
        ("http", "net-http"),
        ("ws", "net-ws"),
        ("sse", "net-sse"),
        ("tcp", "net-tcp"),
        ("udp", "net-udp"),
    ] {
        if plan.capabilities.contains(cap) {
            names.push(feature)
        }
    }
    for name in plan.linked() {
        if plan.libraries.contains_key(name) {
            continue;
        }
        names.push(match name {
            "regex" if plan.in_process.contains(name) => "inline-regex",
            "sqlite" if plan.in_process.contains(name) => "inline-sqlite",
            "regex" => "linked-regex",
            "sqlite" => "linked-sqlite",
            _ => return Err(format!("unsupported linked worker {name}").into()),
        });
    }
    Ok(names)
}

fn compiler_root() -> Result<PathBuf> {
    let mut root = native::home()?;
    fs::create_dir_all(&root)?;
    project::directory(&root)?;
    for part in ["compiler", TARGET] {
        root.push(part);
        fs::create_dir_all(&root)?;
        project::directory(&root)?;
    }
    Ok(root)
}

fn compiler_version(dir: &Path, binary: &str) -> Result<String> {
    let output = toolchain::command(binary, dir).arg("-vV")
        .stdout(std::process::Stdio::piped()).output()
        .map_err(|e| format!("--optimize=size or speed requires Rust and Cargo on PATH ({binary}: {e}). Use --optimize=auto for prebuilt runners."))?;
    if !output.status.success() {
        return Err(format!(
            "could not run {binary}: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )
        .into());
    }
    Ok(String::from_utf8(output.stdout)?)
}

pub(super) fn compile(plan: &Plan) -> Result<Vec<u8>> {
    let features = features(plan)?.join(",");
    let level = if plan.mode == crate::optimize::Mode::Speed {
        "3"
    } else {
        "z"
    };
    let caps = plan
        .capabilities
        .iter()
        .map(String::as_str)
        .chain(plan.renderers.iter().copied())
        .collect::<Vec<_>>()
        .join(",");
    let source = tempfile::Builder::new()
        .prefix("louvre-runtime-")
        .tempdir()?;
    let dir = source.path();
    let cargo = compiler_version(dir, "cargo")?;
    let rustc = compiler_version(dir, "rustc")?;
    let linked = plan
        .libraries
        .iter()
        .map(|(name, lib)| (name, &lib.identity))
        .collect::<Vec<_>>();
    let kit_id = Sha256::digest(KIT);
    let key = Sha256::digest(serde_json::to_vec(&(
        "louvre-runner-v1",
        TARGET,
        &kit_id[..],
        PROFILE,
        level,
        &caps,
        &features,
        &linked,
        cargo,
        rustc,
        std::env::var("MACOSX_DEPLOYMENT_TARGET").ok(),
    ))?);
    let root = compiler_root()?;
    // Cache entries are atomically published. An unrelated cache miss may
    // be compiling for several minutes, so hits must not wait behind it.
    let hit = || {
        plan.cache
            .runner(&key)
            .inspect(|_| eprintln!("Using cached {TARGET} runner ({features})"))
    };
    if let Some(bytes) = hit() {
        return Ok(bytes);
    }
    // Multiple concurrent builds share release/louvre until we copy its
    // bytes. Cargo's own lock only lasts to the end of the subprocess.
    let lock = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(root.join("compile.lock"))?;
    lock.lock()?;
    if let Some(bytes) = hit() {
        return Ok(bytes);
    }
    unpack(KIT, dir)?;
    libraries::configure(plan, dir, &features)?;
    let target = root.join(if linked.is_empty() {
        "target"
    } else {
        "linked-target"
    });
    fs::create_dir_all(&target)?;
    project::directory(&target)?;
    eprintln!("Compiling {TARGET} runner ({features}) with Cargo");
    let mut cargo = toolchain::cargo(dir);
    if TARGET.ends_with("-windows-msvc") {
        let platform = TARGET.to_ascii_uppercase().replace('-', "_");
        cargo.env(
            format!("CARGO_TARGET_{platform}_RUSTFLAGS"),
            "-C target-feature=+crt-static",
        );
    }
    let status = cargo
        .args([
            "build",
            "--quiet",
            "--locked",
            "--release",
            "--no-default-features",
            "-p",
            "louvre-cli",
            "--bin",
            "louvre",
            "--target",
            TARGET,
            "--features",
            &features,
        ])
        .arg("--target-dir")
        .arg(&target)
        .envs(PROFILE.iter().copied())
        .env("CARGO_PROFILE_RELEASE_OPT_LEVEL", level)
        .env("LOUVRE_TEMPLATE", "1")
        .env("LOUVRE_BUILD_INPUT", format!("{kit_id:x}"))
        .env("LOUVRE_CAPS", &caps)
        .status()?;
    if !status.success() {
        return Err(format!("Cargo could not build the custom runtime ({status})").into());
    }
    let exe = target
        .join(TARGET)
        .join("release")
        .join(format!("louvre{}", std::env::consts::EXE_SUFFIX));
    let check = Command::new(&exe)
        .current_dir(dir)
        .arg("--louvre-capabilities")
        .output()?;
    if !check.status.success() || std::str::from_utf8(&check.stdout)?.trim() != caps {
        return Err("compiled runtime capabilities did not match the build plan".into());
    }
    let check = Command::new(&exe)
        .current_dir(dir)
        .arg("--louvre-renderers")
        .output()?;
    let expected = plan.renderers.iter().copied().collect::<Vec<_>>().join(",");
    if !check.status.success() || std::str::from_utf8(&check.stdout)?.trim() != expected {
        return Err("compiled GPUI renderers did not match the build plan".into());
    }
    let bytes = fs::read(exe)?;
    if bytes.is_empty() || bytes.len() as u64 > super::runners::LIMIT {
        return Err("unexpected runtime image size".into());
    }
    plan.cache.save_runner(&key, &bytes);
    Ok(bytes)
}

#[cfg(test)]
pub(crate) fn unpack_test_sources(dir: &Path) -> Result<()> {
    unpack(KIT, dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runtime_source_kit_is_self_contained_and_excludes_local_state() -> Result<()> {
        let temp = tempfile::tempdir()?;
        unpack(KIT, temp.path())?;
        for name in [
            "Cargo.lock",
            "crates/cli/src/main.rs",
            "crates/cli/build.rs",
            "crates/gpui/src/lib.rs",
            "extensions/regex/src/lib.rs",
            "extensions/sqlite/src/lib.rs",
        ] {
            assert!(temp.path().join(name).is_file(), "{name}");
        }
        for path in [".cargo", ".git", ".louvre", "target", "dist"] {
            assert!(!temp.path().join(path).exists());
        }
        assert!(unpack(&KIT[..KIT.len() / 2], tempfile::tempdir()?.path()).is_err());
        Ok(())
    }
}
