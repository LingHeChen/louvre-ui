//! Two separate copies of a path dependency with identical name and version
//! cannot coexist in Cargo.lock. Coalesce the Louvre SDK only after checking
//! its actual implementation, manifest and inherited build inputs.
use super::{DocumentMut, Path, Result, fs, project, value};

fn inherited(root: &Path) -> Result<Vec<Option<toml::Value>>> {
    let doc: toml::Table = toml::from_str(&project::read(&root.join("Cargo.toml"), 512 * 1024)?)?;
    Ok([
        ("package", "version"),
        ("package", "edition"),
        ("dependencies", "serde"),
        ("dependencies", "serde_json"),
    ]
    .iter()
    .map(|(group, field)| doc.get("workspace")?.get(*group)?.get(*field).cloned())
    .collect())
}

fn matches_sdk(kit: &Path, root: &Path, sdk: &Path) -> Result<bool> {
    let built_in = kit.join("crates/native-sdk");
    if !sdk.starts_with(root) || sdk.join("build.rs").try_exists()? {
        return Ok(false);
    }
    for file in ["Cargo.toml", "src/lib.rs"] {
        if !sdk.join(file).is_file() || fs::read(sdk.join(file))? != fs::read(built_in.join(file))?
        {
            return Ok(false);
        }
    }
    // The stock SDK inherits its package and dependency versions from its
    // workspace. Resolve the nearest enclosing workspace, not an outer one.
    for dir in sdk.ancestors().skip(1).take_while(|p| p.starts_with(root)) {
        if dir.join("Cargo.toml").is_file() {
            let spec = inherited(dir)?;
            if spec.iter().any(Option::is_some) {
                return Ok(spec == inherited(kit)?);
            }
        }
    }
    Ok(false)
}

pub(super) fn share(kit: &Path, checkout: &Path, worker: &Path) -> Result<()> {
    let path = worker.join("Cargo.toml");
    let mut doc: DocumentMut = fs::read_to_string(&path)?.parse()?;
    let Some(sdk) = doc
        .get_mut("dependencies")
        .and_then(|deps| deps.get_mut("louvre-native"))
        .and_then(|dep| dep.as_table_like_mut())
    else {
        return Ok(());
    };
    let Some(relative) = sdk.get("path").and_then(|p| p.as_str()) else {
        return Ok(());
    };
    let resolved = worker.join(relative).canonicalize()?;
    if matches_sdk(kit, &checkout.canonicalize()?, &resolved)? {
        // Cargo resolves workspace-relative paths against its physical cwd.
        // Mirror that path on Unix (/var and /private/var can name the same
        // directory on macOS). Do not introduce Windows verbatim prefixes.
        let shared = kit.join("crates/native-sdk");
        #[cfg(unix)]
        let shared = shared.canonicalize()?;
        sdk.insert(
            "path",
            value(shared.to_str().ok_or("expected UTF-8 SDK path")?),
        );
        // Only the compiler's private copy is edited. The original ZIP and
        // the installed worker remain covered by their original approval.
        fs::write(path, doc.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
