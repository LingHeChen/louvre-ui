use crate::{Version, VersionReq};
use louvre_ui::{Bundle, Error, Module, Result};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Contribution {
    pub id: String,
    pub point: String,
    pub entry: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub id: String,
    pub name: String,
    pub version: Version,
    pub api: VersionReq,
    pub contributes: Vec<Contribution>,
    #[serde(default)]
    pub dependencies: BTreeMap<String, VersionReq>,
    #[serde(default)]
    pub permissions: BTreeSet<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plugin {
    pub(crate) manifest: Manifest,
    pub(crate) sources: Bundle,
}

impl Plugin {
    pub fn from_json(
        json: &str,
        sources: impl IntoIterator<Item = (String, String)>,
    ) -> Result<Self> {
        if json.len() > 65536 {
            return Err(Error::new("plugin manifest too large"));
        }
        Self::new(serde_json::from_str(json)?, sources)
    }

    pub fn new(
        manifest: Manifest,
        sources: impl IntoIterator<Item = (String, String)>,
    ) -> Result<Self> {
        let id = &manifest.id;
        if !Module::valid_id(id)
            || manifest.name.trim().is_empty()
            || manifest.name.len() > 256
            || manifest.contributes.is_empty()
            || manifest.contributes.len() > Module::MAX_MODULES
            || manifest.dependencies.len() > Module::MAX_MODULES
            || manifest
                .dependencies
                .keys()
                .any(|name| !Module::valid_id(name))
            || manifest.permissions.len() > 64
            || manifest.permissions.iter().any(|n| !Module::valid_id(n))
        {
            return Err(Error::new(format!("invalid manifest for plugin {id:?}")));
        }
        let bundle = Bundle::new(&manifest.contributes[0].entry, sources)?;
        let mut seen = BTreeSet::new();
        for item in &manifest.contributes {
            // The last dot always separates the plugin id and contribution.
            if !Module::valid_id(&item.id)
                || item.id.contains('.')
                || !Module::valid_id(&item.point)
                || !Module::valid_id(&format!("{id}.{}", item.id))
                || !seen.insert(&item.id)
            {
                return Err(Error::new(format!(
                    "invalid or duplicate contribution: {id}.{}",
                    item.id
                )));
            }
            bundle.with_entry(&item.entry)?;
        }
        Ok(Self {
            manifest,
            sources: bundle,
        })
    }

    pub fn with_debug(mut self, enabled: bool) -> Self {
        self.sources = self.sources.with_debug(enabled);
        self
    }
    pub fn manifest(&self) -> &Manifest {
        &self.manifest
    }
    pub fn sources(&self) -> &Bundle {
        &self.sources
    }
}
