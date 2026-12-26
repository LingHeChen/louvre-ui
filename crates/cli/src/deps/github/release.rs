//! Only assets of the selected public GitHub release may be fetched.
//! Construct URLs from validated components, never follow a URL from package metadata.
use super::{Client, Resolved, Spec, tag};
use crate::{
    Result,
    deps::{self, Pin, Source, archive::MAX_ARCHIVE, check_digest, digest, registry},
};
use semver::Version;
use serde::Deserialize;
use std::collections::BTreeSet;

#[derive(Deserialize, Clone)]
pub(in crate::deps) struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}

#[derive(Deserialize, Clone)]
struct Asset {
    name: String,
    size: u64,
    digest: Option<String>,
}

impl Asset {
    fn sha(&self) -> Result<Option<&str>> {
        self.digest
            .as_deref()
            .map(|s| {
                let value = s
                    .strip_prefix("sha256:")
                    .ok_or("unsupported GitHub asset digest")?;
                check_digest(value)?;
                Ok(value)
            })
            .transpose()
    }
}

fn url(repo: &str, tag: &str, file: &str) -> String {
    let tag = tag.replace('/', "%2F");
    format!("https://github.com/{repo}/releases/download/{tag}/{file}")
}

pub(super) fn version(tag: &str) -> Option<Version> {
    Version::parse(tag.strip_prefix('v').unwrap_or(tag)).ok()
}

fn pin_source(spec: &Spec, release: &Release, pin: &mut Pin) {
    pin.source = Source::Github(Box::new(spec.clone()));
    pin.github = Some(Resolved {
        tag: Some(release.tag_name.clone()),
        commit: None,
        tree_sha256: None,
    });
}

impl Release {
    fn check(&self, spec: &Spec) -> Result<()> {
        if self.draft
            || !tag(&self.tag_name)
            || spec
                .tag
                .as_ref()
                .is_some_and(|expected| expected != &self.tag_name)
        {
            return Err("incorrect or unpublished GitHub release".into());
        }
        let mut seen = BTreeSet::new();
        for asset in &self.assets {
            if !seen.insert(&asset.name) {
                return Err(format!("duplicate GitHub asset {}", asset.name).into());
            }
        }
        Ok(())
    }

    fn file(&self, name: &str) -> Option<&Asset> {
        self.assets.iter().find(|a| a.name == name)
    }
    // Without an index, a release can offer either one portable .lvpk or
    // one per host. Only infer a package version from an unambiguous name.
    fn candidates(&self, name: &str, spec: &Spec) -> Result<Vec<(Option<Version>, &Asset)>> {
        if let Some(file) = &spec.asset {
            if self.file(file).is_none() && spec.tag.is_none() {
                return Ok(Vec::new());
            }
            let asset = self
                .file(file)
                .ok_or_else(|| format!("missing {file} on release {}", self.tag_name))?;
            return Ok(vec![(None, asset)]);
        }
        let suffix = format!("-{}", deps::target());
        let mut matches = Vec::new();
        for asset in &self.assets {
            let Some(stem) = asset.name.strip_suffix(".lvpk") else {
                continue;
            };
            let bare = stem.strip_suffix(&suffix).unwrap_or(stem);
            if bare == stem
                && ["macos", "windows", "linux"].into_iter().any(|os| {
                    ["x64", "arm64"]
                        .into_iter()
                        .any(|arch| stem.ends_with(&format!("-{os}-{arch}")))
                })
            {
                continue;
            }
            let v = if bare == name {
                // A workspace release tag need not match this package's version.
                None
            } else if let Some(v) = bare.strip_prefix(&format!("{name}-")).and_then(version) {
                Some(v)
            } else {
                continue;
            };
            matches.push((v, bare != stem, asset));
        }
        // Prefer a portable lock when the release has both variants.
        matches.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        matches.dedup_by(|a, b| a.0 == b.0);
        Ok(matches
            .into_iter()
            .map(|(v, _, asset)| (v, asset))
            .collect())
    }
}

impl Client {
    pub(in crate::deps) fn releases(&mut self, spec: &Spec) -> Result<Vec<Release>> {
        let key = (spec.github.clone(), spec.tag.clone());
        if let Some(cached) = self.releases.get(&key) {
            return Ok(cached.clone());
        }
        let prefix = format!("https://api.github.com/repos/{}/releases", spec.github);
        let mut releases = if let Some(tag) = &spec.tag {
            let url = format!("{prefix}/tags/{}", tag.replace('/', "%2F"));
            vec![serde_json::from_slice::<Release>(
                &self.read(&url, 8 * 1024 * 1024)?,
            )?]
        } else {
            let url = format!("{prefix}?per_page=100");
            let mut releases: Vec<Release> =
                serde_json::from_slice(&self.read(&url, 8 * 1024 * 1024)?)?;
            releases.retain(|r| {
                !r.draft && !r.prerelease && version(&r.tag_name).is_some_and(|v| v.pre.is_empty())
            });
            releases.sort_by_cached_key(|r| std::cmp::Reverse(version(&r.tag_name)));
            releases
        };
        releases.truncate(100);
        for release in &releases {
            release.check(spec)?;
        }
        self.releases.insert(key, releases.clone());
        Ok(releases)
    }

    pub(in crate::deps) fn release_pins(
        &mut self,
        release: &Release,
        spec: &Spec,
        name: &str,
        native: bool,
    ) -> Result<Vec<Pin>> {
        let tag = &release.tag_name;
        if spec.asset.is_none()
            && let Some(index) = release.file("registry.toml")
        {
            let address = url(&spec.github, tag, &index.name);
            if !self.indexes.contains_key(&address) {
                let data = self.read(&address, 1024 * 1024)?;
                if data.len() as u64 != index.size
                    || index.sha()?.is_some_and(|s| digest(&data) != s)
                {
                    return Err("GitHub registry checksum or size mismatch".into());
                }
                let records = registry::records(&address, &data)?;
                self.indexes.insert(address.clone(), records);
            }
            let mut pins = Vec::new();
            for (key, _, entry) in &self.indexes[&address] {
                if key != name {
                    continue;
                }
                let asset = release
                    .file(entry.artifact.as_deref().unwrap())
                    .ok_or("GitHub registry references a missing release asset")?;
                if asset.size > MAX_ARCHIVE as u64
                    || asset.sha()?.is_some_and(|s| s != entry.sha256)
                {
                    return Err(format!(
                        "GitHub release metadata disagrees with registry for {name}"
                    )
                    .into());
                }
                let mut pin = entry.clone();
                pin_source(spec, release, &mut pin);
                pins.push(pin);
            }
            return Ok(pins);
        }

        let mut pins = Vec::new();
        for (v, asset) in release.candidates(name, spec)? {
            registry::filename(&asset.name)?;
            if asset.size > MAX_ARCHIVE as u64 {
                return Err("GitHub archive too large".into());
            }
            let sha = asset.sha()?.map(str::to_owned)
                .or_else(|| self.expected.as_ref().filter(|(key, _)| key == name).map(|(_, sha)| sha.clone()))
                .ok_or("missing GitHub asset SHA-256, supply --sha256 from a trusted source or publish registry.toml")?;
            let mut pin = Pin {
                version: v.as_ref().map(ToString::to_string).unwrap_or_default(),
                sha256: sha,
                native,
                artifact: Some(asset.name.clone()),
                source: Source::Bundled,
                github: None,
            };
            pin_source(spec, release, &mut pin);
            if v.is_none() {
                let bytes = self.release_bytes(spec, &pin)?;
                if bytes.len() as u64 != asset.size || digest(&bytes) != pin.sha256 {
                    return Err("GitHub asset checksum or size mismatch".into());
                }
                let archive: deps::Archive = serde_json::from_slice(&bytes)?;
                pin.native = archive.manifest.native.is_some();
                pin.version = archive.manifest.version;
                self.prefetched = Some((pin.sha256.clone(), bytes));
            }
            pins.push(pin);
        }
        Ok(pins)
    }

    pub(in crate::deps) fn release_bytes(&mut self, spec: &Spec, pin: &Pin) -> Result<Vec<u8>> {
        spec.validate_pin(pin)?;
        let file = pin.artifact.as_deref().ok_or("missing GitHub filename")?;
        registry::filename(file)?;
        let tag = pin
            .github
            .as_ref()
            .and_then(|git| git.tag.as_deref())
            .ok_or("missing release tag")?;
        self.read(&url(&spec.github, tag, file), MAX_ARCHIVE)
    }
}
