use super::{
    Archive, CACHE, Graph, LOCK, Lock, Manifest, Result, cache_path, digest, ensure_name, fail,
    project, roots, solve,
};
use crate::manifest;
use std::{
    ffi::OsString,
    fs,
    io::Write,
    path::{Path, PathBuf},
};
use toml_edit::{DocumentMut, InlineTable, Item, Table, Value};

#[derive(Default)]
struct Options {
    name: Option<String>,
    root: Option<PathBuf>,
    registry: Option<String>,
    sha256: Option<String>,
    path: Option<String>,
    native: bool,
    allow_native: bool,
    locked: bool,
    offline: bool,
    out: Option<PathBuf>,
}

fn parse(cmd: &str, mut args: impl Iterator<Item = OsString>) -> Result<Options> {
    let mut opt = Options::default();
    while let Some(arg) = args.next() {
        let arg = arg.to_str().ok_or("expected UTF-8 argument")?;
        let mut value = || -> Result<String> {
            Ok(args
                .next()
                .ok_or_else(|| format!("missing value after {arg}"))?
                .into_string()
                .map_err(|_| "expected UTF-8 value")?)
        };
        match arg {
            "--project" if opt.root.is_none() => opt.root = Some(value()?.into()),
            "--sha256" if cmd == "add" && opt.sha256.is_none() => {
                let digest = value()?;
                super::check_digest(&digest)?;
                opt.sha256 = Some(digest);
            }
            "--native" if cmd == "add" && !opt.native => opt.native = true,
            "--path" if cmd == "add" && opt.path.is_none() && opt.registry.is_none() => {
                opt.path = Some(value()?)
            }
            "--registry" if cmd == "add" && opt.registry.is_none() && opt.path.is_none() => {
                opt.registry = Some(value()?)
            }
            "--locked" if cmd == "install" && !opt.locked => opt.locked = true,
            "--offline" if !matches!(cmd, "pack" | "list" | "revoke") && !opt.offline => {
                opt.offline = true
            }
            "--allow-native"
                if matches!(cmd, "install" | "add" | "update") && !opt.allow_native =>
            {
                opt.allow_native = true
            }
            "-o" | "--out" if cmd == "pack" && opt.out.is_none() => opt.out = Some(value()?.into()),
            s if !s.starts_with('-')
                && matches!(cmd, "install" | "list" | "pack")
                && opt.root.is_none() =>
            {
                opt.root = Some(s.into())
            }
            s if !s.starts_with('-')
                && !matches!(cmd, "install" | "list" | "pack")
                && opt.name.is_none() =>
            {
                opt.name = Some(s.to_owned())
            }
            _ => return Err(format!("unexpected {cmd} argument: {arg}").into()),
        }
    }
    Ok(opt)
}

fn regular_file(file: &Path) -> Result<Option<fs::Metadata>> {
    match file.symlink_metadata() {
        Ok(attr) if attr.is_file() => Ok(Some(attr)),
        Ok(_) => Err(fail(file, "refusing to replace special file")),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(fail(file, err)),
    }
}

fn persist(file: &Path, bytes: &[u8]) -> Result<()> {
    let parent = file
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let previous = regular_file(file)?;
    let mut staged = tempfile::NamedTempFile::new_in(parent)?;
    staged.write_all(bytes)?;
    if let Some(attr) = previous {
        staged.as_file().set_permissions(attr.permissions())?;
    }
    staged.as_file().sync_all()?;
    staged.persist(file).map_err(|e| fail(file, e))?;
    Ok(())
}

fn pack(dir: &Path, out: Option<PathBuf>) -> Result<()> {
    let package = Archive::directory(dir)?;
    let name = &package.manifest.name;
    let version = &package.manifest.version;
    let out = out.unwrap_or_else(|| PathBuf::from(format!("{name}-{version}.lvpk")));
    let file = out
        .file_name()
        .and_then(|p| p.to_str())
        .ok_or("expected .lvpk filename")?;
    super::registry::filename(file)?;
    if out.try_exists()? {
        return Err(fail(&out, "archive already exists"));
    }
    let bytes = package.bytes()?;
    persist(&out, &bytes)?;
    println!(
        "[[package]]\nname = {name:?}\nversion = {version:?}\nfile = {file:?}\nsha256 = {:?}\nnative = {}",
        digest(&bytes),
        package.manifest.native.is_some()
    );
    Ok(())
}

fn edit(doc: &mut DocumentMut, cmd: &str, opts: &Options, pinned: Option<&str>) -> Result<String> {
    let raw = opts.name.as_deref().ok_or("provide a package name")?;
    let (name, range) = raw
        .split_once('@')
        .map_or((raw, None), |(n, v)| (n, Some(v)));
    ensure_name(name)?;
    let table = if opts.native {
        "native-dependencies"
    } else {
        "dependencies"
    };
    if cmd == "remove" {
        if range.is_some() {
            return Err("remove expects a name, without a version".into());
        }
        for key in ["dependencies", "native-dependencies"] {
            if let Some(t) = doc.get_mut(key).and_then(Item::as_table_like_mut)
                && t.remove(name).is_some()
            {
                return Ok(name.into());
            }
        }
        return Err(format!("{name} is not a direct dependency").into());
    }
    let section = doc
        .entry(table)
        .or_insert(Item::Table(Table::new()))
        .as_table_like_mut()
        .ok_or("expected dependency table")?;
    let range = range
        .map(str::to_string)
        .unwrap_or_else(|| pinned.map_or("*".into(), |v| format!("^{v}")));
    let value = if opts.path.is_some() || opts.registry.is_some() {
        let mut rule = InlineTable::new();
        rule.insert("version", range.into());
        if let Some(path) = &opts.path {
            rule.insert("path", path.as_str().into());
        }
        if let Some(url) = &opts.registry {
            rule.insert("registry", url.as_str().into());
        }
        Value::InlineTable(rule)
    } else {
        Value::from(range)
    };
    section.insert(name, Item::Value(value));
    Ok(name.into())
}

fn folder(path: &Path) -> Result<()> {
    if !path.try_exists()? {
        fs::create_dir(path)?
    }
    project::directory(path)
}

fn stage(root: &Path, graph: &Graph, opts: &Options) -> Result<()> {
    for (name, p) in graph {
        p.archive.syntax()?;
        p.archive.image(p.pin.source == super::Source::Bundled)?;
        if p.pin.approval()?.is_some()
            && !opts.allow_native
            && !(opts.native
                && opts
                    .name
                    .as_ref()
                    .is_some_and(|s| s.split('@').next() == Some(name)))
        {
            p.trusted()?;
        }
    }
    let cache = root.join(CACHE);
    folder(&cache)?;
    folder(&cache.join("packages"))?;
    let types = cache.join("types");
    folder(&types)?;
    for (name, p) in graph {
        let path = cache_path(root, &p.pin.sha256);
        if !path.try_exists()? || super::cached(root, &p.pin.sha256)?.is_none() {
            persist(&path, &p.bytes)?;
        }
        let pkg = &p.archive;
        let definitions = project::analysis::definitions(
            name,
            &pkg.manifest.entry,
            pkg.types.as_deref(),
            pkg.files.iter().map(|(k, v)| (k.as_str(), v.as_str())),
            &pkg.manifest.dependencies,
        )?;
        for (relative, text) in definitions {
            let mut path = types.clone();
            for part in relative.split('/') {
                folder(&path)?;
                path.push(part);
            }
            persist(&path, text.as_bytes())?;
        }
        if let Some(approval) = p.pin.approval()?
            && p.trusted().is_err()
        {
            let dir = approval.parent().ok_or("no approval directory")?;
            fs::create_dir_all(dir)?;
            project::directory(dir)?;
            persist(&approval, p.pin.sha256.as_bytes())?;
            eprintln!("Trusted native package {name} at {}", p.pin.sha256);
        }
    }
    Ok(())
}

fn show(lock: &Lock) {
    for (name, p) in &lock.packages {
        println!(
            "{name}@{}  {}  {}",
            p.version,
            if p.native { "native" } else { "luau" },
            p.sha256
        );
    }
}

pub(crate) fn run(cmd: &str, args: impl Iterator<Item = OsString>) -> Result<()> {
    let opts = parse(cmd, args)?;
    let root = opts.root.as_deref().unwrap_or(Path::new("."));
    if cmd == "pack" {
        return pack(root, opts.out);
    }
    let file = root.join(manifest::TOML);
    if !file.try_exists()? {
        return Err(fail(&file, "use louvre-ui new or migrate first"));
    }
    let previous = Lock::read(root)?;
    let existing = manifest::load(root)?;
    if cmd == "revoke" {
        let name = opts
            .name
            .as_deref()
            .ok_or("provide an external native package name")?;
        let pin = previous
            .as_ref()
            .and_then(|lock| lock.packages.get(name))
            .ok_or("package not locked")?;
        let path = pin
            .approval()?
            .ok_or("only external native executables require local consent")?;
        if crate::native::approved(&path) {
            fs::remove_file(&path)?;
        }
        println!(
            "Revoked local approval for {name} at {} across all projects",
            pin.sha256
        );
        return Ok(());
    }
    if cmd == "list" {
        if let Some(lock) = previous {
            if lock.manifest_sha256 != Lock::fingerprint(&existing)? {
                return Err("stale lockfile, run louvre-ui install".into());
            }
            show(&lock);
        } else if !roots(&existing)?.is_empty() {
            return Err("run louvre-ui install".into());
        } else {
            println!("No dependencies.")
        }
        return Ok(());
    }

    let text = project::read(&file, 65536)?;
    let mut doc = text.parse::<DocumentMut>()?;
    let mut config = existing;
    let edited = matches!(cmd, "add" | "remove");
    let mut name = None;
    if edited {
        name = Some(edit(&mut doc, cmd, &opts, None)?);
        config = toml::from_str(&doc.to_string())?;
    }
    let refresh = match cmd {
        "update" => {
            if let Some(pkg) = &opts.name
                && !roots(&config)?.contains_key(pkg)
                && !previous
                    .as_ref()
                    .is_some_and(|lock| lock.packages.contains_key(pkg))
            {
                return Err(format!("unknown dependency {pkg}").into());
            }
            Some(opts.name.as_deref().unwrap_or(""))
        }
        "add" => name.as_deref(),
        _ => None,
    };
    let (mut lock, graph) = solve::resolve(
        root,
        &config,
        previous.as_ref(),
        refresh,
        opts.locked,
        opts.offline,
    )?;
    if cmd == "add"
        && let Some(pkg) = name.as_deref()
    {
        let pin = &lock.packages[pkg];
        if let Some(expected) = &opts.sha256
            && *expected != pin.sha256
        {
            return Err(format!(
                "checksum mismatch for {pkg}, expected {expected}, got {}",
                pin.sha256
            )
            .into());
        }
        edit(&mut doc, cmd, &opts, Some(&pin.version))?;
        config = toml::from_str::<Manifest>(&doc.to_string())?;
        solve::validate(&config, &graph)?;
        lock.manifest_sha256 = Lock::fingerprint(&config)?;
    }
    let next = doc.to_string();
    let serialized = toml::to_string_pretty(&lock)?;
    if next.len() > 65536 || serialized.len() > 1024 * 1024 {
        return Err("manifest or lockfile too large".into());
    }
    let cache = root.join(CACHE);
    folder(&cache)?;
    let guard_path = cache.join("install.lock");
    regular_file(&guard_path)?;
    let guard = fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(guard_path)?;
    guard
        .try_lock()
        .map_err(|_| "another install is in progress")?;
    if project::read(&file, 65536)? != text || Lock::read(root)? != previous {
        return Err("project changed during resolution, retry installation".into());
    }
    stage(root, &graph, &opts)?;
    let path = root.join(LOCK);
    if edited {
        persist(&file, next.as_bytes())?;
    }
    if !opts.locked
        && Some(&lock) != previous.as_ref()
        && let Err(error) = persist(&path, serialized.as_bytes())
    {
        if edited {
            persist(&file, text.as_bytes())?;
        }
        return Err(error);
    }
    if let Some(old) = previous {
        for (name, p) in &old.packages {
            if !lock.packages.contains_key(name) {
                let _ = fs::remove_file(cache.join("types").join(format!("{name}.luau")));
            }
            if !lock.packages.values().any(|pin| pin.sha256 == p.sha256) {
                let _ = fs::remove_file(cache_path(root, &p.sha256));
            }
        }
    }
    show(&lock);
    println!("Installed {} packages for {}", graph.len(), super::target());
    Ok(())
}
