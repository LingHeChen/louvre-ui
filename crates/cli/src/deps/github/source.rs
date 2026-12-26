//! Download public GitHub ZIPs by exact commit after first resolution. GitHub
//! can change compression and the top-level directory, so hash the file tree.
use super::{Client, Resolved, Spec, commit, release::version, tag};
use crate::{
    Result,
    deps::{Archive, Pin, Source, archive, digest},
};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, OpenOptions},
    io::{Cursor, Read, Write},
    path::PathBuf,
};

const MAX_ZIP: usize = 48 * 1024 * 1024;
const MAX_TREE: u64 = 128 * 1024 * 1024;
const MAX_ENTRIES: usize = 8192;

#[derive(Deserialize, Clone, Debug)]
pub(in crate::deps) struct Tag {
    pub name: String,
    pub commit: Revision,
}

#[derive(Deserialize, Clone, Debug)]
pub(in crate::deps) struct Revision {
    pub sha: String,
}

pub(in crate::deps) struct Tree {
    pub root: tempfile::TempDir,
    pub commit: String,
    pub sha256: String,
}

impl Tree {
    pub(super) fn unpack(data: &[u8]) -> Result<Self> {
        let mut zip = zip::ZipArchive::new(Cursor::new(data))?;
        let revision = std::str::from_utf8(zip.comment())?.to_string();
        if !commit(&revision) || zip.len() > MAX_ENTRIES || zip.is_empty() {
            return Err("invalid GitHub commit or oversized source archive".into());
        }
        let root = tempfile::tempdir()?;
        let mut top = None;
        let mut budget = MAX_TREE;
        let mut files = BTreeMap::new();
        let mut seen = BTreeSet::new();
        for i in 0..zip.len() {
            let mut file = zip.by_index(i)?;
            let path = std::str::from_utf8(file.name_raw())?.to_owned();
            let (prefix, relative) = path.split_once('/').ok_or("missing GitHub archive root")?;
            archive::safe_path(prefix)?;
            if top.get_or_insert_with(|| prefix.to_owned()) != prefix
                || file.encrypted()
                || file.is_symlink()
                || !matches!(
                    file.unix_mode().unwrap_or(0) & 0o170000,
                    0 | 0o100000 | 0o040000
                )
            {
                return Err("multiple roots, links or special files in GitHub source".into());
            }
            if relative.is_empty() {
                continue;
            }
            let rel = relative.strip_suffix('/').unwrap_or(relative);
            archive::safe_path(rel)?;
            if rel.split('/').any(|s| s.eq_ignore_ascii_case(".git"))
                || rel.split('/').count() > 48
                || !seen.insert(rel.to_lowercase())
            {
                return Err(format!("ambiguous or unsafe GitHub archive path {rel}").into());
            }
            if file.is_dir() {
                continue;
            }
            if file.size() > budget || file.size() > MAX_ZIP as u64 {
                return Err("GitHub source exceeds unpacked size limit".into());
            }
            let mut bytes = Vec::new();
            let size = file.size();
            file.by_ref().take(size + 1).read_to_end(&mut bytes)?;
            if bytes.len() as u64 != size {
                return Err("GitHub file size mismatch".into());
            }
            budget -= size;
            let path = root.path().join(rel);
            fs::create_dir_all(path.parent().ok_or("invalid source directory")?)?;
            let mut out = OpenOptions::new().write(true).create_new(true).open(path)?;
            out.write_all(&bytes)?;
            files.insert(rel.to_owned(), Sha256::digest(&bytes));
        }
        // Length prefix makes the canonical encoding unambiguous. Modes, empty
        // directories, ZIP timestamps and compression never enter the build.
        let mut hash = Sha256::new();
        for (path, digest) in files {
            hash.update((path.len() as u64).to_be_bytes());
            hash.update(path.as_bytes());
            hash.update(digest);
        }
        Ok(Self {
            root,
            commit: revision,
            sha256: format!("{:x}", hash.finalize()),
        })
    }

    fn find_package(&self, spec: &Spec, name: &str) -> Option<PathBuf> {
        let root = self.root.path();
        let base = spec
            .subdir
            .as_ref()
            .map_or_else(|| root.to_owned(), |s| root.join(s));
        let mut dirs = vec![base.clone(), base.join("package")];
        if spec.subdir.is_none() {
            dirs.push(root.join("packages").join(name));
            dirs.push(root.join("extensions").join(name).join("package"));
        }
        dirs.into_iter().find(|p| p.join("package.toml").is_file())
    }

    pub(super) fn package_dir(&self, spec: &Spec, name: &str) -> Result<PathBuf> {
        self.find_package(spec, name).ok_or_else(|| {
            format!(
                "no package.toml for {name} in {}, specify --subdir",
                spec.github
            )
            .into()
        })
    }

    pub(super) fn archive(&self, spec: &Spec, name: &str) -> Result<Archive> {
        Archive::source(&self.package_dir(spec, name)?, self.root.path())
    }
}

impl Client {
    pub(in crate::deps) fn source_refs(
        &mut self,
        spec: &Spec,
    ) -> Result<Vec<(Option<String>, Option<String>)>> {
        if spec.tag.is_some() || spec.rev.is_some() {
            return Ok(vec![(spec.tag.clone(), spec.rev.clone())]);
        }
        if !self.tags.contains_key(&spec.github) {
            let url = format!(
                "https://api.github.com/repos/{}/tags?per_page=100",
                spec.github
            );
            let mut tags: Vec<Tag> = serde_json::from_slice(&self.read(&url, 1024 * 1024)?)?;
            tags.retain(|t| {
                tag(&t.name)
                    && version(&t.name).is_some_and(|v| v.pre.is_empty())
                    && commit(&t.commit.sha)
            });
            tags.sort_by_cached_key(|t| std::cmp::Reverse(version(&t.name)));
            tags.truncate(100);
            self.tags.insert(spec.github.clone(), tags);
        }
        // Monorepo tags and package versions are independent. Apply version
        // ranges to the actual package.toml in the resolver.
        Ok(self.tags[&spec.github]
            .iter()
            .map(|t| (Some(t.name.clone()), Some(t.commit.sha.clone())))
            .collect())
    }

    fn checkout(&mut self, spec: &Spec, tag: Option<&str>, rev: Option<&str>) -> Result<Tree> {
        let reference = match (tag, rev) {
            (_, Some(sha)) if commit(sha) => sha.to_owned(),
            (Some(tag), None) if super::tag(tag) => format!("refs/tags/{tag}"),
            _ => return Err("invalid GitHub reference".into()),
        };
        let key = (spec.github.clone(), reference.clone());
        let canonical = self
            .aliases
            .get(&key)
            .map(|revision| (spec.github.clone(), revision.clone()));
        if let Some(data) = self.trees.get(canonical.as_ref().unwrap_or(&key)) {
            return Tree::unpack(data);
        }
        let url = format!(
            "https://codeload.github.com/{}/zip/{reference}",
            spec.github
        );
        let data = self.read(&url, MAX_ZIP)?;
        let tree = Tree::unpack(&data)?;
        if rev.is_some_and(|s| s != tree.commit) {
            return Err("GitHub source does not match the locked commit".into());
        }
        if rev.is_none() {
            self.aliases.insert(key, tree.commit.clone());
        }
        self.trees
            .entry((spec.github.clone(), tree.commit.clone()))
            .or_insert(data);
        Ok(tree)
    }

    pub(in crate::deps) fn source_package(
        &mut self,
        name: &str,
        spec: &Spec,
        tag: Option<String>,
        rev: Option<&str>,
    ) -> Result<Option<(Pin, Vec<u8>)>> {
        let tree = self.checkout(spec, tag.as_deref(), rev)?;
        if spec.rev.is_none() && spec.tag.is_none() && tree.find_package(spec, name).is_none() {
            return Ok(None);
        }
        let package = tree.archive(spec, name)?;
        let bytes = package.bytes()?;
        let pin = Pin {
            version: package.manifest.version,
            source: Source::Github(Box::new(spec.clone())),
            native: package.manifest.native.is_some(),
            artifact: None,
            sha256: digest(&bytes),
            github: Some(Resolved {
                tag,
                commit: Some(tree.commit),
                tree_sha256: Some(tree.sha256),
            }),
        };
        Ok(Some((pin, bytes)))
    }

    pub(super) fn pinned_tree(&mut self, spec: &Spec, pin: &Pin) -> Result<Tree> {
        spec.validate_pin(pin)?;
        let git = pin.github.as_ref().ok_or("missing GitHub source pin")?;
        let tree = self.checkout(spec, git.tag.as_deref(), git.commit.as_deref())?;
        if Some(&tree.sha256) != git.tree_sha256.as_ref() {
            return Err("source tree checksum mismatch for locked GitHub commit".into());
        }
        Ok(tree)
    }

    pub(in crate::deps) fn source_bytes(
        &mut self,
        spec: &Spec,
        pin: &Pin,
        name: &str,
    ) -> Result<Vec<u8>> {
        self.pinned_tree(spec, pin)?.archive(spec, name)?.bytes()
    }
}
