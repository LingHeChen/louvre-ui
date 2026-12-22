//! Local installation is source-only. The host owns plugins.json. No scripts
//! or installer commands from a package are executed by the filesystem layer.
use crate::{
    HELP, Project, Result, fail,
    project::{create, directory, read, sdk, sources},
};
use louvre_plugins::{Access, Plugin};
use louvre_ui::Module;
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsString,
    fs,
    io::Write,
    path::{Path, PathBuf},
};

pub(super) type Policy = BTreeMap<String, Access>;

pub(super) fn policy(root: &Path) -> Result<Policy> {
    directory(root)?;
    let file = root.join("plugins.json");
    let map: Policy = if file.try_exists()? {
        serde_json::from_str(&read(&file, 65536)?).map_err(|e| fail(&file, e))?
    } else {
        Policy::new()
    };
    if map.len() > Module::MAX_MODULES || map.keys().any(|id| !valid_id(id)) {
        return Err(fail(&file, "invalid plugin id or too many plugins"));
    }
    Ok(map)
}

fn valid_id(name: &str) -> bool {
    Module::valid_id(name) && !name.ends_with('.') && !name.chars().any(|c| c.is_ascii_uppercase())
}

pub(super) fn load(dir: &Path) -> Result<Plugin> {
    directory(dir)?;
    let file = dir.join("plugin.json");
    let plugin =
        Plugin::from_json(&read(&file, 65536)?, sources(dir)?).map_err(|e| fail(&file, e))?;
    if !valid_id(&plugin.manifest().id) {
        return Err(fail(&file, "plugin id must be lowercase and path-safe"));
    }
    Ok(plugin)
}

pub(super) fn scaffold(dir: &Path) -> Result<()> {
    let id = dir
        .file_name()
        .and_then(|s| s.to_str())
        .filter(|s| valid_id(s) && s.len() <= 75)
        .unwrap_or("sample");
    fs::create_dir(dir).map_err(|e| fail(dir, e))?;
    fs::create_dir(dir.join("src"))?;
    let manifest = serde_json::json!({
        "id":id,"name":id,"api":"^0.1","version":"0.1.0","permissions":[],"dependencies":{},
        "contributes":[{"id":"main","point":"panel","entry":"src/main.luau"}]
    });
    create(
        &dir.join("plugin.json"),
        &format!("{}\n", serde_json::to_string_pretty(&manifest)?),
    )?;
    create(
        &dir.join("src/main.luau"),
        include_str!("../templates/plugin.luau"),
    )?;
    sdk(dir)?;
    println!("Created {id}. Run louvre-ui plugin add {dir:?} --project APP");
    Ok(())
}

fn install(root: &Path, plugin: &Plugin) -> Result<()> {
    let parent = root.join("plugins");
    if !parent.try_exists()? {
        fs::create_dir(&parent)?;
    }
    directory(&parent)?;
    let dest = parent.join(&plugin.manifest().id);
    if dest.try_exists()? {
        if &load(&dest)? == plugin {
            return Ok(());
        }
        return Err(fail(
            &dest,
            "different sources already exist, refusing to overwrite",
        ));
    }
    let stage = tempfile::Builder::new()
        .prefix(".install-")
        .tempdir_in(&parent)?;
    let manifest = serde_json::to_string_pretty(plugin.manifest())?;
    create(&stage.path().join("plugin.json"), &format!("{manifest}\n"))?;
    for (name, text) in plugin.sources().files() {
        let path = stage.path().join(name);
        fs::create_dir_all(path.parent().unwrap())?;
        create(&path, text)?;
    }
    sdk(stage.path())?;
    if load(stage.path())? != *plugin {
        return Err(fail(&dest, "staging check failed"));
    }
    fs::rename(stage.path(), dest)?;
    Ok(())
}

fn list(root: &Path, map: &Policy) -> Result<()> {
    if map.is_empty() {
        println!("No installed plugins");
        return Ok(());
    }
    for (name, access) in map {
        let state = if access.enabled {
            "enabled"
        } else {
            "disabled"
        };
        let parent = root.join("plugins");
        let details = match directory(&parent).and_then(|()| load(&parent.join(name))) {
            Ok(p) => {
                let m = p.manifest();
                let deps = m
                    .dependencies
                    .iter()
                    .map(|(id, v)| format!("{id} {v}"))
                    .collect::<Vec<_>>()
                    .join(", ");
                format!("{}  {}  dependencies=[{}]", m.version, m.name, deps)
            }
            Err(error) => format!("invalid ({error})"),
        };
        println!("{name}  {state}  {details}  grants={:?}", access.grants);
    }
    Ok(())
}

pub(super) fn run(mut args: impl Iterator<Item = OsString>) -> Result<()> {
    let cmd = args.next().ok_or(HELP)?;
    let cmd = cmd.to_str().ok_or(HELP)?;
    let mut root = None;
    let mut grants = BTreeSet::new();
    let mut pos = Vec::new();
    while let Some(arg) = args.next() {
        if arg == "--project" && root.is_none() {
            root = Some(PathBuf::from(args.next().ok_or(HELP)?));
        } else if arg == "--grant" && cmd == "add" {
            grants.insert(args.next().ok_or(HELP)?.into_string().map_err(|_| HELP)?);
        } else if arg.to_string_lossy().starts_with('-') {
            return Err(HELP.into());
        } else {
            pos.push(arg);
        }
    }
    let root = root.unwrap_or_else(|| ".".into());
    let original = policy(&root)?;
    let mut map = original.clone();
    let mut addition = None;
    let id;
    match (cmd, pos.as_slice()) {
        ("list", []) => return list(&root, &map),
        ("add", [source]) => {
            let plugin = load(Path::new(source))?;
            id = plugin.manifest().id.clone();
            if map.contains_key(&id) {
                return Err(format!("plugin already registered: {id}").into());
            }
            if map.len() >= Module::MAX_MODULES {
                return Err("plugin catalog limit exceeded".into());
            }
            if grants
                .iter()
                .any(|s| s.starts_with("native.") || s.starts_with("std."))
            {
                return Err(
                    "system and native capabilities are reserved for the application".into(),
                );
            }
            if !grants.is_subset(&plugin.manifest().permissions) {
                return Err("only requested permissions may be granted".into());
            }
            addition = Some(plugin);
            map.insert(
                id.clone(),
                Access {
                    enabled: true,
                    grants,
                },
            );
        }
        ("enable" | "disable" | "remove", [name]) => {
            id = name.to_str().ok_or(HELP)?.to_owned();
            let entry = map
                .get_mut(&id)
                .ok_or_else(|| format!("unknown plugin: {id}"))?;
            if cmd == "remove" {
                map.remove(&id);
            } else {
                entry.enabled = cmd == "enable";
            }
        }
        ("grant" | "revoke", [name, cap]) => {
            id = name.to_str().ok_or(HELP)?.to_owned();
            let entry = map
                .get_mut(&id)
                .ok_or_else(|| format!("unknown plugin: {id}"))?;
            let cap = cap.to_str().ok_or(HELP)?;
            if cmd == "grant" {
                if cap.starts_with("native.") || cap.starts_with("std.") {
                    return Err(
                        "system and native capabilities are reserved for the application".into(),
                    );
                }
                let parent = root.join("plugins");
                directory(&parent)?;
                if !load(&parent.join(&id))?
                    .manifest()
                    .permissions
                    .contains(cap)
                {
                    return Err(format!("{id} did not request {cap}").into());
                }
                entry.grants.insert(cap.to_owned());
            } else {
                entry.grants.remove(cap);
                // A revoked capability must not keep an old VM alive.
                entry.enabled = false;
            }
        }
        _ => return Err(HELP.into()),
    }
    let candidate = Project::candidate(&root, true, &map, addition.as_ref())?;
    candidate.check(&root, false)?;
    let mut runtime = candidate.start()?;
    runtime.poll()?;
    runtime.unmount()?;
    let mut file = tempfile::NamedTempFile::new_in(&root)?;
    let text = serde_json::to_string_pretty(&map)?;
    if text.len() >= 65536 {
        return Err("catalog too large".into());
    }
    writeln!(file, "{text}")?;
    file.as_file().sync_all()?;
    if policy(&root)? != original {
        return Err("plugins.json changed while editing".into());
    }
    if let Some(plugin) = addition {
        install(&root, &plugin)?;
    }
    file.persist(root.join("plugins.json"))?;
    println!("{cmd} {id} · {} registered", map.len());
    if cmd == "remove" {
        println!(
            "Sources kept in {}",
            root.join("plugins").join(id).display()
        );
    }
    Ok(())
}
