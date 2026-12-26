//! Compose compatible, explicitly requested worker libraries in the private
//! compiler workspace. Cargo unifies their common crates and features. Refuse
//! resolution of a registry or git dependency outside the approved locks.
use super::{Path, Plan, Result, TARGET, fs, project, toolchain};
use std::{collections::BTreeSet, process::Stdio};
use toml_edit::{Array, DocumentMut, InlineTable, Value, value};

#[derive(serde::Deserialize, Eq, PartialEq, PartialOrd, Ord)]
struct Locked {
    name: String,
    version: String,
    source: Option<String>,
    checksum: Option<String>,
}

fn dependencies(file: &Path) -> Result<BTreeSet<Locked>> {
    #[derive(serde::Deserialize)]
    struct Lock {
        package: Vec<Locked>,
    }
    let lock: Lock = toml::from_str(&project::read(file, 8 * 1024 * 1024)?)?;
    Ok(lock
        .package
        .into_iter()
        .filter(|p| p.source.is_some())
        .collect())
}

mod sdk;

pub(super) fn configure(plan: &Plan, dir: &Path, features: &str) -> Result<()> {
    if plan.libraries.is_empty() {
        return Ok(());
    }
    // Keep only the runtime and its dependency closure. The full workspace
    // also contains example programs (including CSV) that an application may
    // select from a different, pinned checkout of the same repository.
    let workspace = dir.join("Cargo.toml");
    let mut root: DocumentMut = fs::read_to_string(&workspace)?.parse()?;
    root["workspace"]["members"] = value(["crates/cli"].into_iter().collect::<Array>());
    root["workspace"]
        .as_table_mut()
        .ok_or("invalid runtime workspace")?
        .remove("default-members");
    fs::write(workspace, root.to_string())?;

    let lock = dir.join("Cargo.lock");
    let mut allowed = dependencies(&lock)?;
    let manifest = dir.join("crates/cli/Cargo.toml");
    let mut doc: DocumentMut = fs::read_to_string(&manifest)?.parse()?;
    let mut entries = String::new();
    for (index, (name, library)) in plan.libraries.iter().enumerate() {
        crate::deps::ensure_name(name)?;
        allowed.extend(dependencies(&library.lock)?);
        sdk::share(dir, library.root(), &library.dir)?;
        let alias = format!("louvre_worker_{index}");
        let mut dep = InlineTable::new();
        dep.insert("package", Value::from(library.package.as_str()));
        dep.insert(
            "path",
            Value::from(
                library
                    .dir
                    .to_str()
                    .ok_or("expected UTF-8 temporary path")?,
            ),
        );
        dep.insert(
            "features",
            Value::Array(
                library
                    .features
                    .iter()
                    .map(String::as_str)
                    .collect::<Array>(),
            ),
        );
        dep.insert("default-features", Value::from(library.default_features));
        doc["dependencies"][&alias] = value(dep);
        entries.push_str(&format!("    ({name:?}, {alias}::serve),\n"));
    }
    fs::write(manifest, doc.to_string())?;
    let registry = dir.join("crates/cli/src/linked.rs");
    let source = fs::read_to_string(&registry)?;
    let marker = "    // LOUVRE_LINKED_LIBRARIES";
    if source.matches(marker).count() != 1 {
        return Err("missing runtime worker registry".into());
    }
    fs::write(registry, source.replace(marker, &entries))?;

    // Resolve only: no build scripts or code generation. Cargo updates
    // the copy of the runtime lock to include the new local path edges.
    let status = toolchain::cargo(dir)
        .args([
            "tree",
            "--quiet",
            "--depth",
            "0",
            "--target",
            TARGET,
            "--no-default-features",
            "-p",
            "louvre-cli",
            "--features",
            features,
        ])
        .stdout(Stdio::null())
        .status()?;
    if !status.success() {
        return Err(
            "incompatible Cargo dependency graph. Omit --link-native to keep the standalone worker"
                .into(),
        );
    }
    if let Some(dep) = dependencies(&lock)?.difference(&allowed).next() {
        return Err(format!("linking would introduce an unpinned dependency {} {}. Omit --link-native for an independent worker", dep.name, dep.version).into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lock_checks_include_registry_version_and_checksum() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("Cargo.lock");
        let lock =
            "[[package]]\nname='crate'\nversion='1.0.0'\nsource='registry+test'\nchecksum='abc'\n";
        fs::write(&path, lock)?;
        let allowed = dependencies(&path)?;
        for value in [
            lock.replace("1.0.0", "2.0.0"),
            lock.replace("abc", "def"),
            lock.replace("test", "other"),
        ] {
            fs::write(&path, value)?;
            assert!(!dependencies(&path)?.is_subset(&allowed));
        }
        Ok(())
    }
}
