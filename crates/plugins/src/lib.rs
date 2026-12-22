//! Host-defined extension points and deterministic resolution of local Louvre UI plugins.
//! Manifests can request registered capabilities but cannot grant themselves any.
#![forbid(unsafe_code)]
mod manifest;
mod resolve;
pub use manifest::{Contribution, Manifest, Plugin};
pub use resolve::Plan;
pub use semver::{Version, VersionReq};

use louvre_ui::{Bundle, Error, Host, Module, Result, Runtime};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// The plugin API follows this crate's semver, separately from plugin versions.
pub const API_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Catalog policy is persisted by the host, separately from plugin files.
#[derive(Clone, Default, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Access {
    pub enabled: bool,
    #[serde(default)]
    pub grants: BTreeSet<String>,
}

impl Access {
    pub fn enabled() -> Self {
        Self {
            enabled: true,
            ..Self::default()
        }
    }
    pub fn grant(mut self, name: impl Into<String>) -> Self {
        self.grants.insert(name.into());
        self
    }
}

#[derive(Clone)]
struct Installed {
    plugin: Plugin,
    access: Access,
}

#[derive(Clone)]
pub struct Registry {
    api: Version,
    points: BTreeMap<String, String>,
    installed: BTreeMap<String, Installed>,
}

impl Default for Registry {
    fn default() -> Self {
        Self::new()
    }
}

impl Registry {
    pub fn new() -> Self {
        Self::with_api(Version::parse(API_VERSION).expect("crate version is semver"))
    }

    pub fn with_api(api: Version) -> Self {
        Self {
            api,
            points: BTreeMap::new(),
            installed: BTreeMap::new(),
        }
    }

    /// Bind a stable manifest point to a physical slot chosen by the host.
    pub fn point(&mut self, point: &str, slot: &str) -> Result<()> {
        if !Module::valid_id(point) || slot.trim().is_empty() || self.points.contains_key(point) {
            return Err(Error::new(format!(
                "invalid or duplicate extension point: {point}"
            )));
        }
        self.points.insert(point.to_owned(), slot.to_owned());
        Ok(())
    }

    pub fn register(&mut self, plugin: Plugin, access: Access) -> Result<()> {
        let id = &plugin.manifest.id;
        if self.installed.contains_key(id) {
            return Err(Error::new(format!("duplicate plugin: {id}")));
        }
        if self.installed.len() >= Module::MAX_MODULES {
            return Err(Error::new("plugin catalog limit exceeded"));
        }
        self.installed
            .insert(id.clone(), Installed { plugin, access });
        Ok(())
    }

    pub fn list(&self) -> impl Iterator<Item = (&Manifest, &Access)> {
        self.installed
            .values()
            .map(|i| (&i.plugin.manifest, &i.access))
    }

    fn installed_mut(&mut self, id: &str) -> Result<&mut Installed> {
        self.installed
            .get_mut(id)
            .ok_or_else(|| Error::new(format!("unknown plugin: {id}")))
    }

    pub fn set_access(&mut self, id: &str, access: Access) -> Result<()> {
        self.installed_mut(id)?.access = access;
        Ok(())
    }
    pub fn enable(&mut self, id: &str, enabled: bool) -> Result<()> {
        self.installed_mut(id)?.access.enabled = enabled;
        Ok(())
    }
    pub fn replace(&mut self, plugin: Plugin) -> Result<()> {
        let entry = self.installed_mut(&plugin.manifest.id)?;
        entry.plugin = plugin;
        Ok(())
    }
    pub fn remove(&mut self, id: &str) -> Result<Plugin> {
        self.installed
            .remove(id)
            .map(|i| i.plugin)
            .ok_or_else(|| Error::new(format!("unknown plugin: {id}")))
    }

    pub fn start(&self, host: &Host, app: Bundle) -> Result<Runtime> {
        host.load_project(app, self.resolve()?.modules)
    }

    /// Apply edits as a unit. A resolution or VM error preserves both the
    /// installed set and the live frame. Successful disposal can warn.
    pub fn update(
        &mut self,
        runtime: &mut Runtime,
        edit: impl FnOnce(&mut Self) -> Result<()>,
    ) -> Result<Option<Error>> {
        let mut candidate = self.clone();
        edit(&mut candidate)?;
        // The registry owns only its contributions. Preserve unrelated modules
        // mounted directly by the embedding application and their live VMs.
        let owned = self
            .installed
            .values()
            .filter(|i| i.access.enabled)
            .flat_map(|i| {
                i.plugin
                    .manifest
                    .contributes
                    .iter()
                    .map(|c| format!("{}.{}", i.plugin.manifest.id, c.id))
            })
            .collect::<BTreeSet<_>>();
        let mut changes = candidate.resolve()?.into_modules();
        let mut desired = Vec::new();
        for module in runtime.modules() {
            if owned.contains(module.id()) {
                desired.append(&mut changes);
            } else {
                desired.push(module.clone());
            }
        }
        desired.append(&mut changes);
        let warning = runtime.reconcile(None, desired)?;
        *self = candidate;
        Ok(warning)
    }
}
