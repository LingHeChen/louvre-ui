//! On-disk lock formats are independent of the resolver's pin representation.
//! In particular, changing the TOML layout must not invalidate native approvals.
use super::{Graph, Lock, MAX_PACKAGES, Pin, Result, Source, ensure_name, github};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

const FORMAT: u32 = 2;

#[derive(Deserialize)]
struct Header {
    format: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Legacy {
    format: u32,
    manifest_sha256: String,
    packages: BTreeMap<String, Pin>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    format: u32,
    manifest_sha256: String,
    #[serde(default)]
    package: Vec<Record>,
}

#[derive(Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(deny_unknown_fields)]
struct Record {
    name: String,
    version: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    native: bool,
    source: String,
    mode: Option<github::Mode>,
    tag: Option<String>,
    // Only needed when following stable releases or choosing a custom asset.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    auto_tag: bool,
    commit: Option<String>,
    subdir: Option<String>,
    artifact: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    explicit_asset: bool,
    bin: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    features: BTreeSet<String>,
    #[serde(rename = "default-features")]
    default_features: Option<bool>,
    sha256: String,
    tree_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    dependencies: Vec<String>,
}

impl Record {
    fn from_pin(name: &str, pin: &Pin, dependencies: &[String]) -> Self {
        let mut record = Self {
            name: name.to_owned(),
            version: pin.version.clone(),
            native: pin.native,
            artifact: pin.artifact.clone(),
            sha256: pin.sha256.clone(),
            dependencies: dependencies.to_vec(),
            ..Default::default()
        };
        record.source = match &pin.source {
            Source::Bundled => "bundled".into(),
            Source::Path(path) => format!("path+{path}"),
            Source::Registry(index) => format!("registry+{index}"),
            Source::Github(spec) => {
                record.mode = Some(spec.mode);
                record.subdir = spec.subdir.clone();
                record.bin = spec.bin.clone();
                record.default_features = spec.default_features;
                record.features = spec.features.clone();
                record.explicit_asset = spec.asset.is_some();
                if let Some(resolved) = &pin.github {
                    record.auto_tag = spec.tag.is_none() && resolved.tag.is_some();
                    record.tag = resolved.tag.clone();
                    record.commit = resolved.commit.clone();
                    record.tree_sha256 = resolved.tree_sha256.clone();
                }
                format!("github.com/{}", spec.github)
            }
        };
        record
    }

    fn pin(&self) -> Result<Pin> {
        let mut resolved = None;
        let source = if self.source == "bundled" {
            Source::Bundled
        } else if let Some(path) = self.source.strip_prefix("path+").filter(|s| !s.is_empty()) {
            Source::Path(path.to_owned())
        } else if let Some(index) = self
            .source
            .strip_prefix("registry+")
            .filter(|s| !s.is_empty())
        {
            Source::Registry(index.to_owned())
        } else if let Some(repo) = self.source.strip_prefix("github.com/") {
            resolved = Some(github::Resolved {
                tag: self.tag.clone(),
                commit: self.commit.clone(),
                tree_sha256: self.tree_sha256.clone(),
            });
            Source::Github(Box::new(github::Spec {
                github: repo.to_owned(),
                mode: self.mode.ok_or("missing GitHub mode in louvre.lock")?,
                tag: self.tag.clone().filter(|_| !self.auto_tag),
                rev: self.commit.clone().filter(|_| self.tag.is_none()),
                subdir: self.subdir.clone(),
                asset: self.artifact.clone().filter(|_| self.explicit_asset),
                bin: self.bin.clone(),
                features: self.features.clone(),
                default_features: self.default_features,
                ..Default::default()
            }))
        } else {
            return Err(format!("unknown lockfile source for {}", self.name).into());
        };
        let pin = Pin {
            version: self.version.clone(),
            native: self.native,
            sha256: self.sha256.clone(),
            artifact: self.artifact.clone(),
            source,
            github: resolved,
        };
        // Reject cross-source fields instead of dropping them in a round trip.
        if Self::from_pin(&self.name, &pin, &self.dependencies) != *self {
            return Err(format!("inconsistent lockfile fields for {}", self.name).into());
        }
        Ok(pin)
    }
}

fn edges(graph: &Graph) -> BTreeMap<String, Vec<String>> {
    graph
        .iter()
        .filter_map(|(name, p)| {
            let deps = &p.archive.manifest.dependencies;
            (!deps.is_empty()).then(|| (name.clone(), deps.keys().cloned().collect()))
        })
        .collect()
}

impl Lock {
    pub(super) fn from_graph(manifest_sha256: String, graph: &Graph) -> Self {
        Self {
            format: FORMAT,
            manifest_sha256,
            packages: graph
                .iter()
                .map(|(n, p)| (n.clone(), p.pin.clone()))
                .collect(),
            edges: edges(graph),
        }
    }

    pub(super) fn matches_resolution(&self, resolved: &Self) -> bool {
        self.manifest_sha256 == resolved.manifest_sha256
            && self.packages == resolved.packages
            && (self.format == 1 || self.edges == resolved.edges)
    }

    pub(super) fn verify_edges(&self, graph: &Graph) -> Result<()> {
        if self.format == FORMAT && self.edges != edges(graph) {
            return Err("locked dependencies disagree with package contents".into());
        }
        Ok(())
    }

    pub(super) fn as_tree_json(&self, roots: &[String]) -> Result<String> {
        let mut packages = Vec::new();
        for (name, pin) in &self.packages {
            let deps = self.edges.get(name).map_or(&[][..], Vec::as_slice);
            let mut value = serde_json::to_value(Record::from_pin(name, pin, deps))?;
            if let Some(fields) = value.as_object_mut() {
                fields.retain(|_, v| !v.is_null());
            }
            value["native"] = pin.native.into();
            value["dependencies"] = serde_json::to_value(deps)?;
            packages.push(value);
        }
        Ok(serde_json::json!({ "roots": roots, "packages": packages }).to_string())
    }

    pub(super) fn encode(&self) -> Result<String> {
        if self.format != FORMAT {
            return Err("resolve a legacy lockfile before rewriting it".into());
        }
        let package = self
            .packages
            .iter()
            .map(|(name, pin)| {
                Record::from_pin(name, pin, self.edges.get(name).map_or(&[], Vec::as_slice))
            })
            .collect();
        Ok(toml::to_string(&Document {
            format: FORMAT,
            manifest_sha256: self.manifest_sha256.clone(),
            package,
        })?)
    }

    pub(super) fn decode(text: &str) -> Result<Self> {
        match toml::from_str::<Header>(text)?.format {
            1 => {
                let old: Legacy = toml::from_str(text)?;
                return Ok(Self {
                    format: old.format,
                    manifest_sha256: old.manifest_sha256,
                    packages: old.packages,
                    edges: BTreeMap::new(),
                });
            }
            FORMAT => {}
            n => return Err(format!("unsupported louvre.lock format {n}").into()),
        }
        let doc: Document = toml::from_str(text)?;
        if doc.package.len() > MAX_PACKAGES {
            return Err("too many packages in louvre.lock".into());
        }
        let mut packages = BTreeMap::new();
        let mut edges = BTreeMap::new();
        for mut record in doc.package {
            let pin = record.pin()?;
            let name = record.name;
            if packages.insert(name.clone(), pin).is_some() {
                return Err(format!("duplicate locked package {name}").into());
            }
            let deps = &mut record.dependencies;
            if !deps.is_empty() {
                for dep in deps.iter() {
                    ensure_name(dep)?;
                }
                deps.sort_unstable();
                if deps.len() > MAX_PACKAGES || deps.windows(2).any(|w| w[0] == w[1]) {
                    return Err(format!("invalid dependency list for {name}").into());
                }
                edges.insert(name, record.dependencies);
            }
        }
        Ok(Self {
            format: doc.format,
            manifest_sha256: doc.manifest_sha256,
            packages,
            edges,
        })
    }
}
