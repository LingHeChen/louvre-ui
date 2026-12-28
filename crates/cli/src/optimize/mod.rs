//! One plan for analysis, bytecode generation and target runtime selection.
//! Development, sync and the portable lock always keep the complete graph.
#[path = "../../../capabilities.rs"]
pub(crate) mod caps;
mod exports;
pub(crate) mod graph;
mod incremental;
pub(crate) use incremental::BuildCache;
mod report;
mod strings;
mod syntax;
#[cfg(test)]
mod tests;

use crate::{
    Project, Result,
    native::{Images, Program},
};
use graph::Reduction;
pub(crate) use report::analyze;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default, Debug, Clone, Copy, serde::Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Mode {
    None,
    #[default]
    Auto,
    Size,
    Speed,
}

impl Mode {
    pub fn custom(self) -> bool {
        matches!(self, Self::Size | Self::Speed)
    }

    pub fn parse(s: &str) -> Result<Self> {
        match s {
            "auto" => Ok(Self::Auto),
            "none" => Ok(Self::None),
            "size" => Ok(Self::Size),
            "speed" => Ok(Self::Speed),
            _ => Err("expected --optimize=auto, none, size or speed".into()),
        }
    }
}

#[derive(Clone, Debug, serde::Serialize)]
enum Demand {
    All,
    Fields(BTreeSet<String>),
}

pub(crate) struct Plan {
    pub mode: Mode,
    /// Archive slot and name of an exact core template, including its workers.
    pub compact: Option<(usize, &'static str)>,
    pub cache: BuildCache,
    pub app: Reduction,
    pub plugins: BTreeMap<String, Reduction>,
    pub native: Images,
    pub shared: BTreeMap<String, String>,
    pub libraries: BTreeMap<String, crate::deps::Library>,
    pub in_process: BTreeSet<String>,
    pub packages: BTreeSet<String>,
    pub capabilities: BTreeSet<String>,
    pub renderers: BTreeSet<&'static str>,
}

pub(crate) fn renderer(kind: &str) -> Option<&'static str> {
    match kind {
        "Image" => Some("image"),
        "Table" | "VirtualList" => Some("grid"),
        "Canvas" | "Group" | "Path" | "Rect" | "Circle" => Some("canvas"),
        _ => None,
    }
}

impl Plan {
    pub fn new(project: &Project, mode: Mode) -> Result<Self> {
        let enabled = mode != Mode::None;
        let cache = BuildCache::open();
        let app = graph::reduce_cached(
            &project.app,
            &BTreeSet::from([project.app.entry().into()]),
            enabled,
            &project.installed.native,
            &project.package.dynamic_imports,
            &cache,
        )?;
        let packages: BTreeSet<_> = app
            .bundle
            .imports()
            .keys()
            .filter(|k| !k.is_empty())
            .cloned()
            .collect();
        let native: Images = project
            .installed
            .native
            .iter()
            .filter(|(name, _)| packages.contains(*name))
            .map(|(n, i)| (n.clone(), i.clone()))
            .collect();
        let mut roots: BTreeMap<&str, (_, BTreeSet<String>)> = BTreeMap::new();
        for module in project.plugins.modules() {
            let id = module
                .id()
                .rsplit_once('.')
                .ok_or("invalid contribution")?
                .0;
            let group = roots
                .entry(id)
                .or_insert_with(|| (module.bundle(), BTreeSet::new()));
            group.1.insert(module.bundle().entry().into());
        }
        let mut plugins = BTreeMap::new();
        let mut sdk = app.sdk.clone();
        let mut renderers = app.renderers.clone();
        if !app.sdk.contains("ui") {
            renderers.extend(caps::RENDERERS);
        }
        if !project.package.assets.is_empty() {
            renderers.insert("image");
        }
        for name in &project.package.keep_renderers {
            let value = caps::RENDERERS.iter().find(|v| **v == name)
                .ok_or_else(|| format!("unknown package.keep-renderers entry {name:?}, expected image, grid or canvas"))?;
            renderers.insert(*value);
        }
        for (id, (bundle, entries)) in roots {
            let reduced = graph::reduce_cached(
                bundle,
                &entries,
                enabled,
                &Images::new(),
                &BTreeMap::new(),
                &cache,
            )?;
            sdk.extend(reduced.sdk.iter().cloned());
            renderers.extend(&reduced.renderers);
            if !reduced.sdk.contains("ui") {
                renderers.extend(caps::RENDERERS);
            }
            plugins.insert(id.to_owned(), reduced);
        }
        let capabilities = capabilities(&sdk, &native);
        let shared = if enabled {
            identical_workers(native.iter())
        } else {
            BTreeMap::new()
        };
        let mut plan = Self {
            mode,
            compact: None,
            cache,
            app,
            plugins,
            native,
            shared,
            libraries: BTreeMap::new(),
            in_process: BTreeSet::new(),
            packages,
            capabilities,
            renderers,
        };
        if !mode.custom() {
            #[cfg(feature = "desktop")]
            {
                plan.compact = crate::package::compact_core(&plan)?;
            }
            if plan.compact.is_none() {
                plan.renderers.extend(caps::RENDERERS);
            }
        }
        Ok(plan)
    }

    pub fn with_links(mut self, input: &std::path::Path, names: &[String]) -> Result<Self> {
        if names.is_empty() {
            return Ok(self);
        }
        if !self.mode.custom() {
            return Err("--link-native requires --optimize=size or speed".into());
        }
        let mut checkouts = crate::deps::LinkCheckouts::default();
        for name in names {
            crate::deps::ensure_name(name)?;
            if self.libraries.contains_key(name) {
                return Err(format!("duplicate --link-native {name}").into());
            }
            let image = self.native.get(name).ok_or_else(|| {
                format!("--link-native {name} requires a reachable native package")
            })?;
            if !matches!(image.program, Program::External(_)) {
                return Err(format!("{name} is already handled by the built-in runtime").into());
            }
            let library = crate::deps::Library::read(input, name, image, &mut checkouts)?;
            self.libraries.insert(name.clone(), library);
        }
        self.shared = identical_workers(
            self.native
                .iter()
                .filter(|(name, _)| !self.libraries.contains_key(*name)),
        );
        Ok(self)
    }

    pub fn with_in_process(mut self, names: &[String]) -> Result<Self> {
        for name in names {
            if !self.mode.custom() {
                return Err("--in-process requires --optimize=size or speed".into());
            }
            if !matches!(name.as_str(), "sqlite" | "regex")
                || !matches!(self.native.get(name).map(|i|&i.program),Some(Program::Bundled(key)) if key==name)
            {
                return Err(format!(
                    "--in-process {name} requires a reachable built-in sqlite or regex package"
                )
                .into());
            }
            if !self.in_process.insert(name.clone()) {
                return Err(format!("duplicate --in-process {name}").into());
            }
        }
        Ok(self)
    }

    pub fn profile(&self) -> &'static str {
        if self.mode != Mode::None {
            for name in ["core", "light", "files", "http"] {
                let preset = caps::preset(name).expect("known preset");
                if self
                    .capabilities
                    .iter()
                    .all(|cap| preset.contains(&cap.as_str()))
                {
                    return name;
                }
            }
        }
        let tray = self.capabilities.contains("tray");
        let net = caps::SERVICES
            .iter()
            .any(|s| *s != "tray" && self.capabilities.contains(*s));
        match (net, tray) {
            (true, true) => "network+tray",
            (true, false) => "network",
            (false, true) => "tray",
            _ => "base",
        }
    }

    pub fn linked(&self) -> BTreeSet<&str> {
        self.native
            .values()
            .filter_map(|image| match &image.program {
                Program::Bundled(name) if self.mode.custom() || self.compact.is_some() => {
                    Some(name.as_str())
                }
                _ => None,
            })
            .chain(self.libraries.keys().map(String::as_str))
            .collect()
    }

    pub fn warnings(&self) -> Vec<String> {
        let mut warnings: Vec<_> = self.app.fallback.iter().cloned().collect();
        for (name, plugin) in &self.plugins {
            if let Some(reason) = &plugin.fallback {
                warnings.push(format!("plugin {name}: {reason}"));
            }
        }
        warnings
    }
}

// Prebuilt packages can use the same executable with distinct methods.
// Deduplicate only exactly equal bytes, never package identity or grants.
fn identical_workers<'a>(
    images: impl Iterator<Item = (&'a String, &'a crate::native::Image)>,
) -> BTreeMap<String, String> {
    let mut primary = BTreeMap::new();
    let mut shared = BTreeMap::new();
    for (key, image) in images {
        if let Program::External(bytes) = &image.program {
            let first = primary.entry(bytes.as_str()).or_insert(key);
            if *first != key {
                shared.insert(key.clone(), (*first).clone());
            }
        }
    }
    shared
}

// Dependencies of the trusted standard modules. No user manifest can grant
// a service by requesting it here. Only installed service images enable it.
fn capabilities(uses: &BTreeSet<String>, native: &Images) -> BTreeSet<String> {
    let mut result: BTreeSet<String> = caps::LIBRARIES
        .iter()
        .filter(|n| uses.contains("*") || uses.contains(**n))
        .map(|s| s.to_string())
        .collect();
    for img in native.values() {
        if let Program::Service(name) = &img.program {
            result.insert(name.clone());
        }
    }
    if result.contains("tray") {
        result.extend(["base64".to_owned(), "desktop".to_owned()]);
    }
    if result.is_empty() || uses.contains("*") {
        return result;
    }
    let mut pending: Vec<_> = result.iter().cloned().collect();
    while let Some(module) = pending.pop() {
        if let Some(requires) = SDK_DEPS.get(module.as_str()) {
            for dep in requires {
                if result.insert(dep.clone()) {
                    pending.push(dep.clone());
                }
            }
        }
    }
    result
}

// Use the actual registered library sources for transitive capabilities.
// A grammar change can only increase the selected set, never lose a module.
static SDK_DEPS: std::sync::LazyLock<BTreeMap<&'static str, BTreeSet<String>>> =
    std::sync::LazyLock::new(|| {
        let mut parser = tree_sitter::Parser::new();
        let _ = parser.set_language(&tree_sitter_luau::LANGUAGE.into());
        crate::stdlib::library_sources()
            .iter()
            .map(|&(name, source)| {
                let deps = parser
                    .parse(source, None)
                    .and_then(|tree| {
                        syntax::Syntax::new(source, tree.root_node())
                            .ok()?
                            .imports()
                            .ok()
                    })
                    .map(|imports| {
                        imports
                            .into_iter()
                            .filter_map(|import| {
                                let key = import.name.strip_prefix("@sdk/").unwrap_or(&import.name);
                                caps::LIBRARIES.contains(&key).then(|| key.to_owned())
                            })
                            .collect()
                    })
                    .unwrap_or_else(|| caps::LIBRARIES.iter().copied().map(String::from).collect());
                (name, deps)
            })
            .collect()
    });
