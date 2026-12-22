//! Environment files are plain data. Never evaluate commands, substitute variables
//! or copy the builder's process environment into the distribution payload.
use crate::{
    Result,
    manifest::{Manifest, Package},
    project,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Environment {
    pub allow: BTreeSet<String>,
    pub public: BTreeSet<String>,
    pub defaults: BTreeMap<String, String>,
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Permissions {
    pub read: BTreeSet<String>,
    pub write: BTreeSet<String>,
    pub process: BTreeSet<String>,
    pub network: BTreeSet<String>,
    pub clipboard: bool,
    pub dialog: bool,
    pub shell: bool,
    pub notification: bool,
    pub shortcut: bool,
    pub tray: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    pub permissions: Permissions,
    pub values: BTreeMap<String, String>,
    pub allow: BTreeSet<String>,
    pub name: String,
    pub version: String,
    pub identifier: String,
    pub packaged: bool,
    #[serde(skip)]
    pub project: Option<std::path::PathBuf>,
}

fn valid(name: &str) -> bool {
    name.len() <= 128
        && name
            .as_bytes()
            .first()
            .is_some_and(|c| c.is_ascii_alphabetic() || *c == b'_')
        && name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
}
fn value_of(text: &str) -> Option<String> {
    let text = text.trim();
    if text.starts_with('"') {
        let mut input = serde_json::Deserializer::from_str(text).into_iter::<String>();
        let value = input.next()?.ok()?;
        let rest = text[input.byte_offset()..].trim_start();
        return (rest.is_empty() || rest.starts_with('#')).then_some(value);
    }
    if let Some(single) = text.strip_prefix('\'') {
        let (value, tail) = single.split_once('\'')?;
        let rest = tail.trim_start();
        return (rest.is_empty() || rest.starts_with('#')).then(|| value.into());
    }
    let end = text
        .char_indices()
        .find_map(|(at, c)| {
            (c == '#' && (at == 0 || text[..at].ends_with(char::is_whitespace))).then_some(at)
        })
        .unwrap_or(text.len());
    Some(text[..end].trim_end().to_owned())
}

fn apply_file(root: &Path, name: &str, values: &mut BTreeMap<String, String>) -> Result<()> {
    let file = root.join(name);
    if !file.try_exists()? {
        return Ok(());
    }
    for (i, line) in project::read(&file, 64 * 1024)?
        .trim_start_matches('\u{feff}')
        .lines()
        .enumerate()
    {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line.strip_prefix("export ").unwrap_or(line).trim_start();
        let malformed = || format!("{name}:{}: invalid environment assignment", i + 1);
        let (key, value) = line.split_once('=').ok_or_else(malformed)?;
        let key = key.trim();
        if !valid(key) {
            return Err(malformed().into());
        }
        let value = value_of(value)
            .filter(|v| !v.contains('\0'))
            .ok_or_else(malformed)?;
        values.insert(key.to_owned(), value);
    }
    Ok(())
}

pub const DEV_FILES: [&str; 4] = [
    ".env",
    ".env.local",
    ".env.development",
    ".env.development.local",
];
impl Settings {
    pub fn read(root: &Path, manifest: Option<&Manifest>, packaged: bool) -> Result<Self> {
        let base = root.canonicalize()?;
        let app = manifest.map(|m| m.package.clone()).unwrap_or_default();
        let Package {
            name,
            version,
            identifier,
            ..
        } = app;
        let fallback = if manifest.is_none() {
            base.file_stem()
        } else {
            base.file_name()
        };
        let name =
            name.unwrap_or_else(|| fallback.unwrap_or_default().to_string_lossy().into_owned());
        let mut out = Self {
            name,
            version: version.unwrap_or_else(|| "0.1.0".into()),
            identifier: identifier.unwrap_or_default(),
            packaged,
            project: if packaged {
                None
            } else if manifest.is_none() {
                base.parent().map(Path::to_owned)
            } else {
                Some(base)
            },
            ..Self::default()
        };
        let Some(m) = manifest else { return Ok(out) };
        out.permissions = m.permissions.clone();
        // Existing apps may keep unrelated credentials in .env. Only app
        // manifests with an explicit [env] table opt into these files.
        let Some(env) = &m.env else { return Ok(out) };
        if !env
            .allow
            .iter()
            .chain(&env.public)
            .chain(env.defaults.keys())
            .all(|n| valid(n))
        {
            return Err("invalid key in [env]".into());
        }
        out.values = env.defaults.clone();
        if packaged {
            for name in [".env", ".env.production"] {
                apply_file(root, name, &mut out.values)?;
            }
            out.values.retain(|key, _| env.public.contains(key));
        } else {
            for name in DEV_FILES {
                apply_file(root, name, &mut out.values)?;
            }
        }
        out.allow = env.allow.clone();
        Ok(out)
    }
    pub fn environment(&self, live: bool) -> serde_json::Value {
        let mut values = self.values.clone();
        if live {
            for name in &self.allow {
                if let Ok(value) = std::env::var(name) {
                    values.insert(name.clone(), value);
                }
            }
        }
        let arch = match std::env::consts::ARCH {
            "aarch64" => "arm64",
            "x86_64" => "x64",
            arch => arch,
        };
        serde_json::json!({
            "platform":std::env::consts::OS, "arch":arch,
            "mode":if self.packaged{"production"}else{"development"},
            "isDev":!self.packaged, "isPackaged":self.packaged,"isPreview":!live,
            "locale":sys_locale::get_locale().unwrap_or_else(||"en".into()),
            "values":values
        })
    }
}
