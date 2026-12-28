//! Filesystem operations stay in the CLI. Only sealed source bundles enter core.
use super::{
    Result,
    catalog::{self, Policy},
    fail,
    manifest::{self, Package},
};
pub(crate) mod analysis;
#[cfg(test)]
mod tests;
use louvre_plugins::{API_VERSION, Plan, Plugin, Registry};
use louvre_ui::{Bundle, Host, Runtime};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    process::Command,
};

pub(crate) const SDK: [(&str, &str); 34] = [
    ("app.luau", include_str!("../sdk/app.luau")),
    ("base64.luau", include_str!("../sdk/base64.luau")),
    ("clipboard.luau", include_str!("../sdk/clipboard.luau")),
    ("collection.luau", include_str!("../sdk/collection.luau")),
    ("desktop.luau", include_str!("../sdk/desktop.luau")),
    ("dialog.luau", include_str!("../sdk/dialog.luau")),
    ("dirs.luau", include_str!("../sdk/dirs.luau")),
    ("env.luau", include_str!("../sdk/env.luau")),
    ("event.luau", include_str!("../sdk/event.luau")),
    ("fs.luau", include_str!("../sdk/fs.luau")),
    ("globals.luau", include_str!("../sdk/globals.luau")),
    ("host.luau", include_str!("../sdk/host.luau")),
    ("i18n.luau", include_str!("../sdk/i18n.luau")),
    ("log.luau", include_str!("../sdk/log.luau")),
    ("menu.luau", include_str!("../sdk/menu.luau")),
    (
        "notification.luau",
        include_str!("../sdk/notification.luau"),
    ),
    ("path.luau", include_str!("../sdk/path.luau")),
    ("process.luau", include_str!("../sdk/process.luau")),
    ("router.luau", include_str!("../sdk/router.luau")),
    ("screen.luau", include_str!("../sdk/screen.luau")),
    ("shell.luau", include_str!("../sdk/shell.luau")),
    ("shortcut.luau", include_str!("../sdk/shortcut.luau")),
    ("state.luau", include_str!("../sdk/state.luau")),
    ("store.luau", include_str!("../sdk/store.luau")),
    ("system.luau", include_str!("../sdk/system.luau")),
    ("task.luau", include_str!("../sdk/task.luau")),
    ("time.luau", include_str!("../sdk/time.luau")),
    ("timer.luau", include_str!("../sdk/timer.luau")),
    ("toml.luau", include_str!("../sdk/toml.luau")),
    ("ui.luau", include_str!("../sdk/ui.luau")),
    ("url.luau", include_str!("../sdk/url.luau")),
    ("uuid.luau", include_str!("../sdk/uuid.luau")),
    ("web.luau", include_str!("../sdk/web.luau")),
    ("window.luau", include_str!("../sdk/window.luau")),
];

pub(super) fn directory(path: &Path) -> Result<()> {
    let meta = fs::symlink_metadata(path).map_err(|e| fail(path, e))?;
    if !meta.is_dir() {
        return Err(fail(path, "expected an ordinary directory"));
    }
    Ok(())
}

pub(super) fn read(path: &Path, limit: usize) -> Result<String> {
    let meta = fs::symlink_metadata(path).map_err(|e| fail(path, e))?;
    if !meta.is_file() || meta.len() > limit as u64 {
        return Err(fail(path, "expected a regular file within the size limit"));
    }
    let mut s = String::new();
    File::open(path)
        .and_then(|f| f.take(limit as u64 + 1).read_to_string(&mut s))
        .map_err(|e| fail(path, e))?;
    if s.len() > limit {
        return Err(fail(path, "file too large"));
    }
    Ok(s)
}

pub(super) fn sources(project: &Path) -> Result<Vec<(String, String)>> {
    fn walk(
        base: &Path,
        dir: &Path,
        files: &mut Vec<(String, String)>,
        budget: &mut usize,
        entries: &mut usize,
    ) -> Result<()> {
        directory(dir)?;
        for entry in fs::read_dir(dir).map_err(|e| fail(dir, e))? {
            let entry = entry?;
            let path = entry.path();
            let ty = entry.file_type()?;
            *entries += 1;
            let relative = path.strip_prefix(base)?;
            if *entries > 1024 || relative.components().count() > 32 {
                return Err(fail(&path, "too many directory entries or too deep"));
            }
            if ty.is_symlink() {
                return Err(fail(&path, "symbolic links are not supported"));
            }
            if ty.is_dir() {
                walk(base, &path, files, budget, entries)?;
            } else if path.extension().is_some_and(|ext| ext == "luau") {
                if files.len() >= Bundle::MAX_FILES {
                    return Err(fail(dir, "too many source files"));
                }
                let name = relative
                    .to_str()
                    .ok_or_else(|| fail(&path, "path must be UTF-8"))?;
                #[cfg(windows)]
                let name = name.replace('\\', "/");
                let text = read(&path, *budget)?;
                *budget -= text.len();
                files.push((name.to_owned(), text));
            }
        }
        Ok(())
    }
    let mut files = Vec::new();
    let mut budget = Bundle::MAX_BYTES;
    walk(
        project,
        &project.join("src"),
        &mut files,
        &mut budget,
        &mut 0,
    )?;
    Ok(files)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Project {
    pub app: Bundle,
    pub plugins: Plan,
    pub package: Package,
    pub installed: crate::deps::Installed,
    pub settings: crate::stdlib::Settings,
    pub(super) single: bool,
}

pub(super) fn is_script(path: &Path) -> bool {
    !path.is_dir() && path.extension().is_some_and(|ext| ext == "luau")
}

impl Project {
    pub fn read(root: &Path, debug: bool) -> Result<Self> {
        if is_script(root) {
            let entry = root
                .file_name()
                .and_then(|n| n.to_str())
                .ok_or("expected a UTF-8 file name")?;
            let code = read(root, Bundle::MAX_BYTES)?;
            return Ok(Self {
                app: Bundle::new(entry, [(entry.to_owned(), code)])?.with_debug(debug),
                plugins: Registry::new().resolve()?,
                package: Package::default(),
                installed: Default::default(),
                settings: crate::stdlib::Settings::read(root, None, false)?,
                single: true,
            });
        }
        Self::candidate(root, debug, &catalog::policy(root)?, None)
    }

    pub fn candidate(
        root: &Path,
        debug: bool,
        catalog: &Policy,
        addition: Option<&Plugin>,
    ) -> Result<Self> {
        let config = manifest::load(root)?;
        let settings = crate::stdlib::Settings::read(root, Some(&config), false)?;
        let mut sources = sources(root)?;
        let (installed, imports) = crate::deps::load(root, &config, &mut sources)?;
        let app = Bundle::new(config.entry, sources)?
            .with_imports(imports)?
            .with_debug(debug);
        let mut registry = Registry::new();
        for (name, slot) in &config.extensions {
            registry.point(name, slot)?;
        }
        for (id, access) in catalog {
            if !access.enabled {
                continue;
            }
            if access
                .grants
                .iter()
                .any(|s| s.starts_with("native.") || s.starts_with("std."))
            {
                return Err("native package calls are reserved for the root application".into());
            }
            let plugin = if let Some(plugin) = addition.filter(|p| p.manifest().id == *id) {
                plugin.clone()
            } else {
                let folder = root.join("plugins");
                directory(&folder)?;
                catalog::load(&folder.join(id))?
            };
            if &plugin.manifest().id != id {
                return Err(format!("installed plugin id mismatch: {id}").into());
            }
            registry.register(plugin.with_debug(debug), access.clone())?;
        }
        Ok(Self {
            app,
            plugins: registry.resolve()?,
            package: config.package,
            settings,
            installed,
            single: false,
        })
    }

    pub fn host() -> Result<Host> {
        let mut host = Host::new();
        host.register("app.info", |_: ()| {
            Ok(serde_json::json!({"api":API_VERSION,"platform":std::env::consts::OS}))
        })?;
        host.register_channel("workspace.text", "")?;
        host.register_channel("workspace.result", "")?;
        Ok(host)
    }

    pub fn start(&self) -> Result<Runtime> {
        self.start_with(&crate::native::Pool::default())
    }

    pub fn configured_host(&self, pool: &crate::native::Pool) -> Result<Host> {
        self.settings.host(pool)
    }
    pub fn start_with(&self, pool: &crate::native::Pool) -> Result<Runtime> {
        pool.stage(&self.installed.native, || {
            Ok(self
                .configured_host(pool)?
                .load_project(self.app.clone(), self.plugins.modules().to_vec())?)
        })
    }

    #[cfg(test)]
    pub fn reload(self, runtime: &mut Runtime) -> louvre_ui::Result<Option<louvre_ui::Error>> {
        self.plugins.apply(runtime, Some(self.app))
    }

    pub fn watch_paths(&self, root: &Path) -> std::collections::BTreeSet<PathBuf> {
        if self.single {
            return std::collections::BTreeSet::from([root.to_path_buf()]);
        }
        let mut paths = std::collections::BTreeSet::from([
            root.join(manifest::TOML),
            root.join(manifest::LEGACY),
            root.join("plugins.json"),
            root.join("louvre.lock"),
        ]);
        paths.extend(self.installed.watched.iter().cloned());
        paths.extend(crate::stdlib::DEV_FILES.map(|path| root.join(path)));
        let mut add = |folder: &Path, bundle: &Bundle| {
            for file in bundle.files().keys() {
                if file.starts_with("packages/") {
                    continue;
                }
                let file = folder.join(file);
                for path in file.ancestors().take_while(|p| *p != root) {
                    if !paths.insert(path.to_owned()) {
                        break;
                    }
                }
            }
        };
        add(root, &self.app);
        for module in self.plugins.modules() {
            let (name, _) = module
                .id()
                .rsplit_once('.')
                .expect("validated contribution");
            add(&root.join("plugins").join(name), module.bundle());
        }
        for plugin in self.plugins.order() {
            paths.insert(root.join("plugins").join(plugin).join("plugin.json"));
        }
        paths
    }

    pub fn check(&self, root: &Path, types: bool) -> Result<()> {
        self.app.check_syntax()?;
        if types {
            analyze_packages(root, &self.app, &self.installed)?;
        }
        for id in self.plugins.order() {
            let plugin = self
                .plugins
                .modules()
                .iter()
                .find(|m| {
                    m.id()
                        .rsplit_once('.')
                        .is_some_and(|(prefix, _)| prefix == id)
                })
                .expect("validated contribution");
            let dir = root.join("plugins").join(id);
            plugin.bundle().check_syntax().map_err(|e| fail(&dir, e))?;
            if types {
                analyze(&dir, plugin.bundle())?;
            }
        }
        Ok(())
    }
}

pub(super) fn analyze(root: &Path, bundle: &Bundle) -> Result<()> {
    analyze_packages(root, bundle, &crate::deps::Installed::default())
}

fn analyze_packages(
    root: &Path,
    bundle: &Bundle,
    installed: &crate::deps::Installed,
) -> Result<()> {
    // Luau resolves a sibling "notes.luau" before the "notes/" directory.
    // Analyze standalone files and shadowed default projects in isolation.
    // Without packages, keep custom editor aliases in the original workspace.
    let standalone = is_script(root);
    let shadowed = if standalone {
        false
    } else {
        let mut sibling = root.canonicalize()?.into_os_string();
        sibling.push(".luau");
        PathBuf::from(sibling).is_file()
    };
    let temp;
    let working = if !bundle.imports().is_empty() || analysis::needs_sdk(bundle) {
        temp = tempfile::tempdir()?;
        analysis::mirror(temp.path(), bundle, installed)?;
        temp.path()
    } else if standalone || (shadowed && generated_config(root)?) {
        temp = tempfile::tempdir()?;
        sdk(temp.path())?;
        for (name, source) in bundle.files() {
            let dest = temp.path().join(name);
            fs::create_dir_all(dest.parent().ok_or("missing source directory")?)?;
            create(&dest, source)?;
        }
        temp.path()
    } else {
        root
    };
    let exe = std::env::var_os("LUAU_ANALYZE").unwrap_or_else(|| "luau-analyze".into());
    let status = Command::new(exe)
        .current_dir(working)
        .args(
            bundle
                .files()
                .keys()
                .filter(|file| bundle.imports().is_empty() || file.starts_with("src/"))
                .map(|file| Path::new(".").join(file)),
        )
        .status()
        .map_err(|e| {
            fail(
                root,
                format!("could not run luau-analyze, set LUAU_ANALYZE ({e})"),
            )
        })?;
    if !status.success() {
        return Err(fail(root, "Luau type checking failed"));
    }
    Ok(())
}

pub(super) fn create(path: &Path, text: &str) -> Result<()> {
    OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(path)
        .and_then(|mut file| file.write_all(text.as_bytes()))
        .map_err(|e| fail(path, e))
}

pub(super) fn scaffold(root: &Path) -> Result<()> {
    fs::create_dir(root).map_err(|e| fail(root, e))?;
    fs::create_dir(root.join("src"))?;
    create(
        &root.join(manifest::TOML),
        include_str!("../templates/louvre.toml"),
    )?;
    create(
        &root.join(".gitignore"),
        "/dist/\n/.louvre/\n.env\n.env.*\n!.env.example\n",
    )?;
    create(
        &root.join("src/main.luau"),
        include_str!("../templates/main.luau"),
    )?;
    create(
        &root.join("src/counter.luau"),
        include_str!("../templates/counter.luau"),
    )?;
    sdk(root)
}

const SDK_ALIAS: &str = "./.louvre-ui";
const PKG_ALIAS: &str = "./.louvre/types";
// Only upgrade the exact default file produced by the previous scaffolder.
// Custom aliases and other editor settings stay under the user's control.
const PREVIOUS_SDK_CONFIG: &str = r#"{"aliases":{"sdk":"./.luau-ui"}}"#;

fn generated_config(root: &Path) -> Result<bool> {
    let path = root.join(".luaurc");
    if !path.try_exists()? {
        return Ok(true);
    }
    let text = read(&path, 65536)?;
    let parsed = serde_json::from_str::<serde_json::Value>(&text).ok();
    Ok(
        parsed == Some(serde_json::json!({"aliases":{"sdk":SDK_ALIAS}}))
            || parsed == Some(serde_json::json!({"aliases":{"sdk":SDK_ALIAS,"pkg":PKG_ALIAS}})),
    )
}

pub(super) fn sdk(root: &Path) -> Result<()> {
    directory(root)?;
    let rc = root.join(".luaurc");
    let existing = rc.try_exists()?.then(|| read(&rc, 65536)).transpose()?;
    let upgrade = existing.as_deref().map(str::trim) == Some(PREVIOUS_SDK_CONFIG)
        || existing
            .as_ref()
            .and_then(|s| serde_json::from_str::<serde_json::Value>(s).ok())
            == Some(serde_json::json!({"aliases":{"sdk":SDK_ALIAS}}));
    if let Some(text) = &existing
        && !upgrade
    {
        let config: serde_json::Value = serde_json::from_str(text)?;
        if config["aliases"]["sdk"] != SDK_ALIAS {
            return Err(fail(
                &rc,
                format!("preserving existing config, add sdk alias '{SDK_ALIAS}' under aliases"),
            ));
        }
    }
    let dest = root.join(SDK_ALIAS);
    if !dest.try_exists()? {
        fs::create_dir(&dest)?;
    }
    directory(&dest)?;
    let mut writes: Vec<(PathBuf, &str)> = Vec::new();
    for (name, text) in SDK {
        let path = dest.join(name);
        if path.try_exists()? {
            let old = read(&path, 1024 * 1024)?;
            if old == text {
                continue;
            }
            if !old.starts_with("--!strict\n-- Generated by louvre-ui sdk.") {
                return Err(fail(&path, "refusing to overwrite a non-generated file"));
            }
        }
        writes.push((path, text));
    }
    for (path, text) in writes {
        if path.try_exists()? {
            fs::write(&path, text)?;
        } else {
            create(&path, text)?;
        }
    }
    // Install the alias last, after validating and writing all SDK files.
    if existing.is_none() || upgrade {
        let config = serde_json::json!({"aliases": {"sdk": SDK_ALIAS, "pkg":PKG_ALIAS}});
        let mut file = tempfile::NamedTempFile::new_in(root)?;
        writeln!(file, "{config}")?;
        if let Some(before) = existing {
            if read(&rc, 65536)? != before {
                return Err(fail(&rc, "configuration changed while installing SDK"));
            }
            file.persist(&rc)?;
        } else {
            file.persist_noclobber(&rc)?;
        }
    }
    Ok(())
}

/// Only explicitly listed files can enter an application payload.
pub(crate) fn assets(
    base: &Path,
    assets: &[String],
) -> Result<std::collections::BTreeMap<String, Vec<u8>>> {
    const MAX_IMAGES: usize = 32 * 1024 * 1024;
    if assets.len() > 512 {
        return Err("at most 512 image files can be packaged".into());
    }
    let mut budget = MAX_IMAGES;
    let mut images = std::collections::BTreeMap::new();
    for name in assets {
        if name.contains(['\\', ':'])
            || name.chars().any(char::is_control)
            || name.split('/').any(|p| matches!(p, "" | "." | ".."))
        {
            return Err(format!("asset must be a relative slash path: {name}").into());
        }
        let mut file = base.to_path_buf();
        let mut parts = name.split('/').peekable();
        while let Some(part) = parts.next() {
            file.push(part);
            if parts.peek().is_some() {
                directory(&file)?;
            }
        }
        let attr = file.symlink_metadata().map_err(|e| fail(&file, e))?;
        if !attr.is_file() || attr.len() > budget as u64 {
            return Err(fail(
                &file,
                "expected a regular image file within the 32 MiB total limit",
            ));
        }
        let mut bytes = Vec::new();
        File::open(&file)?
            .take(budget as u64 + 1)
            .read_to_end(&mut bytes)?;
        budget = budget
            .checked_sub(bytes.len())
            .ok_or("image limit exceeded")?;
        if images.insert(name.clone(), bytes).is_some() {
            return Err(fail(&file, "duplicate asset"));
        }
    }
    Ok(images)
}
