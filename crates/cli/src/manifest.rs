//! One configuration per project. Commands are data until explicitly invoked.
use super::{Result, fail, project};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::Path};

pub const TOML: &str = "louvre.toml";
pub const LEGACY: &str = "ui.json";
const LIMIT: usize = 65_536;

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Package {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub identifier: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub assets: Vec<String>,
    /// Additional GPUI elements kept for data-driven user interfaces.
    #[serde(rename = "keep-renderers", skip_serializing_if = "Vec::is_empty")]
    pub keep_renderers: Vec<String>,
    /// Exhaustive module candidates for computed imports, by caller.
    #[serde(rename = "dynamic-imports", skip_serializing_if = "BTreeMap::is_empty")]
    pub dynamic_imports: BTreeMap<String, Vec<String>>,
}

/// Browser-only entry and public metadata. Paths stay relative to the project.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Web {
    pub entry: Option<String>,
    pub title: Option<String>,
    pub description: Option<String>,
    pub lang: Option<String>,
    pub icon: Option<String>,
    pub assets: Vec<String>,
    pub files: BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(untagged)]
pub enum Script {
    Shell(String),
    Argv(Vec<String>),
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    #[serde(default = "default_entry")]
    pub entry: String,
    #[serde(default)]
    pub package: Package,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub web: Option<Web>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub env: Option<crate::stdlib::Environment>,
    #[serde(default, skip_serializing_if = "permissions_empty")]
    pub permissions: crate::stdlib::Permissions,
    #[serde(default)]
    pub extensions: BTreeMap<String, String>,
    #[serde(default)]
    pub scripts: BTreeMap<String, Script>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub dependencies: BTreeMap<String, crate::deps::Dependency>,
    #[serde(
        default,
        rename = "native-dependencies",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    pub native_dependencies: BTreeMap<String, crate::deps::Dependency>,
}

fn permissions_empty(e: &crate::stdlib::Permissions) -> bool {
    *e == Default::default()
}

fn default_entry() -> String {
    "src/main.luau".into()
}

pub fn exists(dir: &Path) -> Result<bool> {
    Ok(dir.join(TOML).try_exists()? || dir.join(LEGACY).try_exists()?)
}

pub fn load(root: &Path) -> Result<Manifest> {
    project::directory(root)?;
    let path = root.join(TOML);
    let manifest: Manifest = if path.try_exists()? || !root.join(LEGACY).try_exists()? {
        toml::from_str(&project::read(&path, LIMIT)?).map_err(|e| fail(&path, e))?
    } else {
        let path = root.join(LEGACY);
        serde_json::from_str(&project::read(&path, LIMIT)?).map_err(|e| fail(&path, e))?
    };
    if !manifest.entry.starts_with("src/") || !manifest.entry.ends_with(".luau") {
        return Err("entry must be a .luau file inside src/".into());
    }
    for (name, cmd) in &manifest.scripts {
        if name.is_empty()
            || name.starts_with('-')
            || name.contains(['/', '\\', '='])
            || name.chars().any(char::is_control)
            || name.trim() != name
        {
            return Err(format!("invalid script name {name:?}").into());
        }
        match cmd {
            Script::Shell(s) if !s.trim().is_empty() && !s.contains('\0') => (),
            Script::Argv(a)
                if a.first().is_some_and(|s| !s.trim().is_empty())
                    && !a.iter().any(|s| s.contains('\0')) => {}
            _ => return Err(format!("empty or invalid command for script {name:?}").into()),
        }
    }
    Ok(manifest)
}

pub fn migrate(root: &Path) -> Result<()> {
    project::directory(root)?;
    let out = root.join(TOML);
    if out.try_exists()? {
        return Err(fail(&out, "already exists, refusing to overwrite"));
    }
    let original = load(root)?;
    let text = toml::to_string_pretty(&original)?;
    if text.len() > LIMIT || toml::from_str::<Manifest>(&text)? != original {
        return Err("manifest cannot be migrated without changes".into());
    }
    project::create(&out, &text)?;
    println!("Created {}. Original ui.json kept.", out.display());
    Ok(())
}
