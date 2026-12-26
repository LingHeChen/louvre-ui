//! An .lvpk is a bounded JSON object, never a set of extractable paths.
//! Only a selected executable is materialized, under a private fixed name.
use super::{Result, ensure_name, target};
use crate::{fail, project};
use base64::{Engine, engine::general_purpose::STANDARD as B64};
use louvre_ui::Bundle;
use semver::{Version, VersionReq};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Read,
    path::{Path, PathBuf},
};

pub const MAX_ARCHIVE: usize = 48 * 1024 * 1024;
pub const MAX_EXECUTABLE: usize = 16 * 1024 * 1024;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Metadata {
    pub name: String,
    pub version: String,
    pub entry: String,
    #[serde(default)]
    pub dependencies: BTreeMap<String, String>,
    pub native: Option<Native>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Native {
    pub protocol: u32,
    pub methods: BTreeSet<String>,
    #[serde(default)]
    pub binaries: BTreeMap<String, String>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Archive {
    pub format: u32,
    pub manifest: Metadata,
    pub files: BTreeMap<String, String>,
    pub license: String,
    pub types: Option<String>,
    pub executables: BTreeMap<String, String>,
}

pub(super) fn safe_path(path: &str) -> Result<()> {
    if path.len() > 220
        || path.contains(['\\', ':'])
        || path.chars().any(char::is_control)
        || path.split('/').any(|part| {
            let stem = part.split('.').next().unwrap_or("").to_ascii_lowercase();
            part.is_empty()
                || part.ends_with([' ', '.'])
                || part.contains(['<', '>', '"', '|', '?', '*'])
                || super::reserved_device(&stem)
        })
    {
        return Err(format!("invalid package path {path:?}").into());
    }
    Ok(())
}

pub fn read_file(file: &Path, limit: usize) -> Result<Vec<u8>> {
    let info = file.symlink_metadata().map_err(|e| fail(file, e))?;
    if !info.is_file() || info.len() > limit as u64 {
        return Err(fail(file, "expected regular file within package limits"));
    }
    let mut bytes = Vec::new();
    fs::File::open(file)?
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Err(fail(file, "file grew beyond package limit"));
    }
    Ok(bytes)
}

fn child(dir: &Path, rel: &str) -> Result<PathBuf> {
    safe_path(rel)?;
    let mut path = dir.to_owned();
    for part in rel.split('/') {
        project::directory(&path)?;
        path.push(part);
    }
    Ok(path)
}

fn normalized(path: &str) -> String {
    if path.ends_with(".lua") {
        format!("{path}u")
    } else {
        path.to_owned()
    }
}

fn walk(
    root: &Path,
    dir: &Path,
    files: &mut BTreeMap<String, String>,
    used: &mut usize,
    visited: &mut usize,
) -> Result<()> {
    project::directory(dir)?;
    for item in fs::read_dir(dir)? {
        *visited += 1;
        let file = item?.path();
        let relative = file.strip_prefix(root)?;
        if *visited > 1024 || relative.components().count() > 32 {
            return Err(fail(dir, "package file tree too large"));
        }
        let kind = file.symlink_metadata()?.file_type();
        if kind.is_dir() {
            walk(root, &file, files, used, visited)?;
        } else if !kind.is_file() {
            return Err(fail(&file, "no links or special files in package"));
        } else if matches!(
            file.extension().and_then(|s| s.to_str()),
            Some("luau" | "lua")
        ) {
            let name = normalized(
                &relative
                    .to_str()
                    .ok_or("non UTF-8 package path")?
                    .replace(std::path::MAIN_SEPARATOR, "/"),
            );
            let data = project::read(&file, Bundle::MAX_BYTES - *used)?;
            *used += data.len();
            if files.insert(name, data).is_some() {
                return Err(fail(&file, "duplicate normalized source"));
            }
        }
    }
    Ok(())
}

impl Archive {
    pub fn directory(root: &Path) -> Result<Self> {
        Self::read_directory(root, None)
    }

    /// A source snapshot contains the portable Luau adapter and protocol only.
    /// Never trust a binary found in a downloaded source tree.
    pub(super) fn source(root: &Path, repository: &Path) -> Result<Self> {
        Self::read_directory(root, Some(repository))
    }

    fn read_directory(root: &Path, repository: Option<&Path>) -> Result<Self> {
        project::directory(root)?;
        let mut manifest: Metadata =
            toml::from_str(&project::read(&root.join("package.toml"), 65536)?)?;
        manifest.entry = normalized(&manifest.entry);
        let mut files = BTreeMap::new();
        walk(root, &root.join("src"), &mut files, &mut 0, &mut 0)?;
        let mut executables = BTreeMap::new();
        let mut budget = MAX_ARCHIVE;
        if let Some(native) = &mut manifest.native {
            if repository.is_some() {
                native.binaries.clear();
            }
            for (platform, rel) in &native.binaries {
                let raw = read_file(&child(root, rel)?, MAX_EXECUTABLE.min(budget))?;
                let data = B64.encode(raw);
                budget = budget
                    .checked_sub(data.len())
                    .ok_or("native package too large")?;
                executables.insert(platform.clone(), data);
            }
        }
        let types = root.join("types.luau");
        let types = types
            .try_exists()?
            .then(|| project::read(&types, 256 * 1024))
            .transpose()?;
        let mut license_path = root.join("LICENSE");
        if !license_path.try_exists()?
            && let Some(repo) = repository
        {
            license_path = repo.join("LICENSE");
        }
        let license = project::read(&license_path, 512 * 1024)?;
        let package = Self {
            format: 1,
            manifest,
            files,
            license,
            types,
            executables,
        };
        package.validate(repository.is_some())?;
        package.syntax()?;
        Ok(package)
    }

    pub fn validate(&self, external_worker: bool) -> Result<()> {
        let m = &self.manifest;
        ensure_name(&m.name)?;
        Version::parse(&m.version)?;
        if self.format != 1
            || self.license.trim().is_empty()
            || self.license.len() > 512 * 1024
            || self.types.as_ref().is_some_and(|t| t.len() > 256 * 1024)
        {
            return Err("invalid archive version, license or type definitions".into());
        }
        if self.files.len() > Bundle::MAX_FILES
            || !self.files.contains_key(&m.entry)
            || self.files.values().map(String::len).sum::<usize>() > Bundle::MAX_BYTES
        {
            return Err(format!("invalid source bundle for {}", m.name).into());
        }
        for path in self.files.keys() {
            safe_path(path)?;
            if !path.starts_with("src/") || !path.ends_with(".luau") {
                return Err(format!("invalid source path {path}").into());
            }
        }
        for (name, req) in &m.dependencies {
            ensure_name(name)?;
            VersionReq::parse(req)?;
        }
        if let Some(native) = &m.native {
            if native.protocol != louvre_native::PROTOCOL
                || native.methods.is_empty()
                || native.methods.len() > 128
                || native.methods.iter().any(|s| {
                    s.is_empty()
                        || s.len() > 80
                        || !s
                            .bytes()
                            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'.'))
                })
                || native.binaries.keys().ne(self.executables.keys())
                || (self.executables.is_empty() != external_worker)
            {
                return Err(
                    format!("invalid native methods, targets or protocol for {}", m.name).into(),
                );
            }
            for (key, rel) in &native.binaries {
                safe_path(rel)?;
                if !matches!(
                    key.as_str(),
                    "macos-arm64"
                        | "macos-x64"
                        | "windows-x64"
                        | "linux-x64"
                        | "linux-arm64"
                        | "windows-arm64"
                ) {
                    return Err(format!("unknown native target {key}").into());
                }
                let raw = B64.decode(&self.executables[key])?;
                if raw.is_empty() || raw.len() > MAX_EXECUTABLE {
                    return Err("invalid worker size".into());
                }
            }
        } else if !self.executables.is_empty() {
            return Err("Lua package cannot contain native workers".into());
        }
        Ok(())
    }

    pub fn syntax(&self) -> Result<()> {
        Bundle::new(self.manifest.entry.clone(), self.files.clone())?.check_syntax()?;
        if let Some(types) = &self.types {
            Bundle::single(types)?.check_syntax()?;
        }
        Ok(())
    }

    pub fn bytes(&self) -> Result<Vec<u8>> {
        let bytes = serde_json::to_vec(self)?;
        if bytes.len() > MAX_ARCHIVE {
            return Err("archive exceeds 48 MiB".into());
        }
        Ok(bytes)
    }

    pub fn image(&self, stock: bool) -> Result<Option<crate::native::Image>> {
        let Some(spec) = &self.manifest.native else {
            return Ok(None);
        };
        let name = &self.manifest.name;
        let program = if stock && super::bundled::is_service(name) {
            crate::native::Program::Service(name.clone())
        } else if stock {
            if super::bundled::worker(name)?.is_empty() {
                return Err(format!(
                    "this CLI was compiled without {name}, use the prebuilt desktop CLI"
                )
                .into());
            }
            crate::native::Program::Bundled(name.clone())
        } else {
            let binary = self
                .executables
                .get(&target())
                .ok_or_else(|| format!("no {} executable for {name}", target()))?;
            crate::native::Program::External(binary.clone())
        };
        Ok(Some(crate::native::Image {
            program,
            methods: spec.methods.clone(),
            approval: None,
        }))
    }
}
