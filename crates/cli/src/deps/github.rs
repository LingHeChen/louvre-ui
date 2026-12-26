//! A GitHub dependency names a public repository, never a command or an arbitrary URL.
//! The portable lock describes the input. Cargo only runs after resolution and consent.
mod build;
mod input;
pub(super) mod link;
pub(super) use input::Add;
mod release;
mod source;

use super::{Pin, Result, Source, Version, VersionReq, check_digest, registry};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub(super) use build::Worker;
#[cfg(test)]
use build::worker_path;
pub(super) use source::Tree;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Mode {
    #[default]
    Prebuilt,
    Source,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub(crate) struct Spec {
    pub github: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default)]
    pub mode: Mode,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tag: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rev: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subdir: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bin: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub features: BTreeSet<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_features: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Resolved {
    pub tag: Option<String>,
    pub commit: Option<String>,
    pub tree_sha256: Option<String>,
}

pub(super) fn segment(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s != "."
        && s != ".."
        && !s.starts_with('-')
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'.' | b'-'))
}

pub(super) fn commit(s: &str) -> bool {
    s.len() == 40
        && s.bytes()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
}

fn tag(s: &str) -> bool {
    s.len() <= 128
        && !s.starts_with(['.', '-'])
        && !s.ends_with(['.', '/'])
        && !s.contains("..")
        && !s.ends_with(".lock")
        && s.split('/').all(|p| {
            !p.is_empty()
                && p.bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'.' | b'-' | b'+'))
        })
}

impl Spec {
    pub(super) fn parts(&self) -> Result<(VersionReq, Source)> {
        let mut spec = self.clone();
        let req = VersionReq::parse(spec.version.take().as_deref().unwrap_or("*"))?;
        spec.check()?;
        Ok((req, Source::Github(Box::new(spec))))
    }

    pub fn check(&self) -> Result<()> {
        let Some((owner, repo)) = self.github.split_once('/') else {
            return Err("github expects an owner/repository pair".into());
        };
        if !segment(owner)
            || !segment(repo)
            || self.github.ends_with(".git")
            || self.version.is_some()
        {
            return Err(
                "github expects owner/repository without a URL, credentials or .git suffix".into(),
            );
        }
        if self.tag.as_deref().is_some_and(|s| !tag(s))
            || self.rev.as_deref().is_some_and(|s| !commit(s))
            || (self.rev.is_some() && self.tag.is_some())
        {
            return Err("choose a GitHub tag or a full 40-character lowercase commit SHA".into());
        }
        if let Some(asset) = &self.asset {
            registry::filename(asset)?;
        }
        if let Some(path) = &self.subdir {
            super::archive::safe_path(path)?;
            if !path.split('/').all(segment) {
                return Err("invalid GitHub package subdirectory".into());
            }
        }
        if self.bin.as_deref().is_some_and(|s| !segment(s))
            || self.features.len() > 64
            || self.features.iter().any(|s| !segment(s))
        {
            return Err("invalid Cargo binary name or feature".into());
        }
        match self.mode {
            Mode::Prebuilt
                if self.rev.is_some() || self.subdir.is_some() || self.cargo_options() =>
            {
                Err("rev, subdir, bin and Cargo features require GitHub source mode".into())
            }
            Mode::Source if self.asset.is_some() => {
                Err("asset requires GitHub prebuilt mode".into())
            }
            _ => Ok(()),
        }
    }

    pub fn cargo_options(&self) -> bool {
        self.bin.is_some() || !self.features.is_empty() || self.default_features.is_some()
    }

    pub(super) fn validate_pin(&self, pin: &Pin) -> Result<()> {
        self.check()?;
        let git = pin
            .github
            .as_ref()
            .ok_or("missing GitHub resolution in lockfile")?;
        if git.tag.as_deref().is_some_and(|s| !tag(s))
            || self.tag.is_some() && self.tag != git.tag
            || self.rev.is_none() && git.tag.is_none()
            || self.rev.is_some() && (self.rev != git.commit || git.tag.is_some())
            || (!pin.native && self.cargo_options())
        {
            return Err("invalid GitHub resolution in lockfile".into());
        }
        match self.mode {
            Mode::Prebuilt
                if git.tag.is_some()
                    && git.commit.is_none()
                    && git.tree_sha256.is_none()
                    && pin.artifact.is_some()
                    && (self.asset.is_none() || self.asset == pin.artifact) =>
            {
                Ok(())
            }
            Mode::Source if pin.artifact.is_none() && git.commit.as_deref().is_some_and(commit) => {
                check_digest(
                    git.tree_sha256
                        .as_deref()
                        .ok_or("missing source tree checksum")?,
                )
            }
            _ => Err("inconsistent GitHub mode, tag or artifact in lockfile".into()),
        }
    }
}

impl Pin {
    pub(super) fn builds_worker(&self) -> bool {
        self.native && matches!(&self.source, Source::Github(s) if s.mode == Mode::Source)
    }

    pub(super) fn input_digest(&self) -> &str {
        self.github
            .as_ref()
            .and_then(|r| r.tree_sha256.as_deref())
            .unwrap_or(&self.sha256)
    }
}

type Fetch = fn(&str, usize) -> Result<Vec<u8>>;

// One per solve. Reuse a downloaded workspace across packages and keep the
// exact, validated files until after the resolver has committed to a graph.
#[derive(Default)]
pub(super) struct Client {
    releases: BTreeMap<(String, Option<String>), Vec<release::Release>>,
    indexes: BTreeMap<String, Vec<(String, Version, Pin)>>,
    prefetched: Option<(String, Vec<u8>)>,
    trees: BTreeMap<(String, String), Vec<u8>>,
    aliases: BTreeMap<(String, String), String>,
    tags: BTreeMap<String, Vec<source::Tag>>,
    // Optional independent SHA-256 for the one direct package being added.
    pub(super) expected: Option<(String, String)>,
    fetch: Option<Fetch>,
    downloaded: usize,
}

impl Client {
    pub fn new(offline: bool) -> Self {
        Self {
            fetch: (!offline).then_some(registry::https),
            ..Self::default()
        }
    }
    fn read(&mut self, url: &str, max: usize) -> Result<Vec<u8>> {
        let fetch = self
            .fetch
            .ok_or("offline mode, GitHub dependency is not cached")?;
        let remaining = 2 * super::MAX_TOTAL - self.downloaded;
        if remaining == 0 {
            return Err("GitHub download budget exceeded, select a tag or commit".into());
        }
        let limit = remaining.min(max);
        let bytes = fetch(url, limit)?;
        if bytes.len() > limit {
            return Err("GitHub response exceeds download limit".into());
        }
        self.downloaded += bytes.len();
        Ok(bytes)
    }
}

#[cfg(test)]
mod tests;

pub(super) enum Choice {
    Release(release::Release),
    Checkout {
        tag: Option<String>,
        commit: Option<String>,
    },
}

impl Client {
    pub(super) fn choices(&mut self, spec: &Spec) -> Result<Vec<Choice>> {
        Ok(match spec.mode {
            Mode::Prebuilt => self
                .releases(spec)?
                .into_iter()
                .map(Choice::Release)
                .collect(),
            Mode::Source => self
                .source_refs(spec)?
                .into_iter()
                .map(|(tag, commit)| Choice::Checkout { tag, commit })
                .collect(),
        })
    }

    pub(super) fn candidates(
        &mut self,
        choice: Choice,
        spec: &Spec,
        name: &str,
        native: bool,
    ) -> Result<Vec<Pin>> {
        match choice {
            Choice::Release(release) => self.release_pins(&release, spec, name, native),
            Choice::Checkout { tag, commit } => {
                let Some((pin, bytes)) = self.source_package(name, spec, tag, commit.as_deref())?
                else {
                    return Ok(vec![]);
                };
                self.prefetched = Some((pin.sha256.clone(), bytes));
                Ok(vec![pin])
            }
        }
    }

    pub(super) fn bytes(&mut self, spec: &Spec, pin: &Pin, name: &str) -> Result<Vec<u8>> {
        if let Some((sha, bytes)) = self.prefetched.take()
            && sha == pin.sha256
        {
            return Ok(bytes);
        }
        match spec.mode {
            Mode::Prebuilt => self.release_bytes(spec, pin),
            Mode::Source => self.source_bytes(spec, pin, name),
        }
    }
}
