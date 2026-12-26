use super::{
    Archive, CACHE, Graph, LOCK, Lock, Manifest, Result, cache_path, digest, ensure_name, fail,
    github, project, roots, solve,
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
    github: github::Add,
    sha256: Option<String>,
    path: Option<String>,
    native: bool,
    allow_native: bool,
    locked: bool,
    json: bool,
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
            _ if cmd == "add" && opt.github.option(arg, &mut value)? => {}
            "--locked" if cmd == "sync" && !opt.locked => opt.locked = true,
            "--json" if cmd == "tree" && !opt.json => opt.json = true,
            "--offline" if !matches!(cmd, "pack" | "list" | "revoke") && !opt.offline => {
                opt.offline = true
            }
            "--allow-native" if matches!(cmd, "sync" | "add" | "update") && !opt.allow_native => {
                opt.allow_native = true
            }
            "-o" | "--out" if cmd == "pack" && opt.out.is_none() => opt.out = Some(value()?.into()),
            s if !s.starts_with('-')
                && matches!(cmd, "sync" | "lock" | "tree" | "list" | "pack")
                && opt.root.is_none() =>
            {
                opt.root = Some(s.into())
            }
            s if !s.starts_with('-')
                && !matches!(cmd, "sync" | "lock" | "tree" | "list" | "pack")
                && opt.name.is_none() =>
            {
                opt.name = Some(s.to_owned())
            }
            _ => return Err(format!("unexpected {cmd} argument: {arg}").into()),
        }
    }
    if cmd == "add" {
        opt.github
            .normalize(&mut opt.name, opt.registry.is_some() || opt.path.is_some())?;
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

pub(super) fn persist(file: &Path, bytes: &[u8]) -> Result<()> {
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
    let value = if opts.path.is_some() || opts.registry.is_some() || opts.github.enabled() {
        let mut rule = InlineTable::new();
        rule.insert("version", range.into());
        if opts.github.enabled() {
            opts.github.insert(&mut rule);
        }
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

fn approve(approval: &Path, name: &str) -> Result<()> {
    let dir = approval.parent().ok_or("no approval directory")?;
    fs::create_dir_all(dir)?;
    project::directory(dir)?;
    let identity = approval
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or("invalid approval")?;
    persist(approval, identity.as_bytes())?;
    eprintln!("Trusted native package {name} at {identity}");
    Ok(())
}

#[derive(Default)]
struct Prepared<'a> {
    files: super::managed::Files,
    workers: Vec<(&'a str, github::Worker)>,
    approvals: Vec<(&'a str, PathBuf)>,
}

fn prepare<'a>(
    root: &Path,
    graph: &'a Graph,
    opts: &Options,
    github: &mut github::Client,
) -> Result<Prepared<'a>> {
    let mut prepared = Prepared::default();
    let mut builds = Vec::new();
    let mut total = graph.values().map(|p| p.bytes.len()).sum::<usize>();
    // Validate every package and all grants before the first Cargo invocation.
    for (name, p) in graph {
        p.archive.syntax()?;
        let allowed = opts.allow_native
            || opts.native
                && opts
                    .name
                    .as_ref()
                    .is_some_and(|s| s.split('@').next() == Some(name));
        if p.pin.builds_worker() {
            if let Some(worker) = github::Worker::read(root, name, &p.pin)?
                && worker.trusted(name).is_ok()
            {
                prepared.files.worker(&worker)?;
                total += worker.bytes.len();
            } else if allowed {
                builds.push((name, &p.pin));
            } else {
                return Err(format!("building {name} runs third-party Cargo code; review its source and run louvre sync --allow-native").into());
            }
        } else {
            p.archive.image(p.pin.source == super::Source::Bundled)?;
            if !allowed {
                p.trusted()?;
            } else if let Some(path) = p.pin.approval()?
                && !crate::native::approved(&path)
            {
                prepared.approvals.push((name, path));
            }
        }
    }
    for (name, pin) in builds {
        if total >= super::MAX_TOTAL {
            return Err("installed dependency budget exceeded".into());
        }
        let worker = github.build(root, name, pin)?;
        prepared.files.worker(&worker)?;
        total += worker.bytes.len() + worker.link_source.as_ref().map_or(0, Vec::len);
        prepared.workers.push((name, worker));
    }
    if total > super::MAX_TOTAL {
        return Err("installed dependency budget exceeded".into());
    }
    Ok(prepared)
}

fn stage(root: &Path, graph: &Graph, mut prepared: Prepared<'_>) -> Result<super::managed::Files> {
    let cache = root.join(CACHE);
    folder(&cache)?;
    folder(&cache.join("packages"))?;
    let types = cache.join("types");
    folder(&types)?;
    for (name, p) in graph {
        prepared.files.package(&p.pin.sha256);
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
            prepared.files.definitions(&relative, &text);
            let mut path = types.clone();
            for part in relative.split('/') {
                folder(&path)?;
                path.push(part);
            }
            if project::read(&path, text.len()).as_deref().ok() != Some(text.as_str()) {
                persist(&path, text.as_bytes())?;
            }
        }
    }
    if !prepared.workers.is_empty() {
        folder(&cache.join("builds"))?;
    }
    for (name, worker) in prepared.workers {
        persist(&worker.path, &worker.bytes)?;
        if let Some(data) = &worker.link_source {
            persist(&worker.path.with_extension("source"), data)?;
        }
        approve(&worker.approval, name)?;
    }
    // Only grant explicit approvals. A revocation while Cargo ran remains effective.
    for (name, approval) in prepared.approvals {
        approve(&approval, name)?;
    }
    Ok(prepared.files)
}

fn show(lock: &Lock) {
    for (name, p) in &lock.packages {
        println!(
            "{name}@{}  {}  {}",
            p.version,
            if p.native { "native" } else { "luau" },
            p.sha256
        );
        if let super::Source::Github(s) = &p.source
            && let Some(git) = &p.github
        {
            let reference = git
                .tag
                .as_deref()
                .or(git.commit.as_deref())
                .unwrap_or_default();
            println!(
                "  github.com/{}@{reference} ({})",
                s.github,
                match s.mode {
                    github::Mode::Source => "source",
                    github::Mode::Prebuilt => "prebuilt",
                }
            );
            if let Some(commit) = &git.commit {
                println!("  commit {commit}  tree {}", p.input_digest());
            }
            if let Some(file) = &p.artifact {
                println!("  asset {file}");
            }
        }
    }
}

pub(crate) fn run(cmd: &str, args: impl Iterator<Item = OsString>) -> Result<()> {
    let cmd = if cmd == "install" { "sync" } else { cmd };
    let opts = parse(cmd, args)?;
    let root = opts.root.as_deref().unwrap_or(Path::new("."));
    if cmd == "pack" {
        return pack(root, opts.out);
    }
    let file = root.join(manifest::TOML);
    if !file.try_exists()? {
        return Err(fail(&file, "use louvre new or migrate first"));
    }
    let previous = Lock::read(root)?;
    let existing = manifest::load(root)?;
    if cmd == "tree" {
        return super::tree::show(root, &existing, previous, opts.json);
    }
    if cmd == "revoke" {
        let name = opts
            .name
            .as_deref()
            .ok_or("provide an external native package name")?;
        let pin = previous
            .as_ref()
            .and_then(|lock| lock.packages.get(name))
            .ok_or("package not locked")?;
        let path = if pin.builds_worker() {
            github::Worker::read(root, name, pin)?
                .ok_or("local native build is missing")?
                .approval
        } else {
            pin.approval()?
                .ok_or("only external native executables require local consent")?
        };
        if crate::native::approved(&path) {
            fs::remove_file(&path)?;
        }
        println!(
            "Revoked local approval for {name} at {} across all projects",
            path.file_name().unwrap_or_default().to_string_lossy()
        );
        return Ok(());
    }
    if cmd == "list" {
        if let Some(lock) = previous {
            if lock.manifest_sha256 != Lock::fingerprint(&existing)? {
                return Err("stale lockfile, run louvre sync".into());
            }
            show(&lock);
        } else if !roots(&existing)?.is_empty() {
            return Err("run louvre sync".into());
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
    let mut github = github::Client::new(opts.offline);
    github.expected = name.clone().zip(opts.sha256.clone());
    let (mut lock, graph) = solve::resolve(
        root,
        &config,
        previous.as_ref(),
        refresh,
        opts.locked,
        opts.offline,
        &mut github,
    )?;
    if cmd == "add"
        && let Some(pkg) = name.as_deref()
    {
        let pin = &lock.packages[pkg];
        if let Some(expected) = &opts.sha256
            && expected != pin.input_digest()
        {
            return Err(format!(
                "checksum mismatch for {pkg}, expected {expected}, got {}",
                pin.input_digest()
            )
            .into());
        }
        edit(&mut doc, cmd, &opts, Some(&pin.version))?;
        config = toml::from_str::<Manifest>(&doc.to_string())?;
        solve::validate(&config, &graph)?;
        lock.manifest_sha256 = Lock::fingerprint(&config)?;
    }
    let next = doc.to_string();
    let serialized = lock.encode()?;
    if next.len() > 65536 || serialized.len() > 1024 * 1024 {
        return Err("manifest or lockfile too large".into());
    }
    let cache = root.join(CACHE);
    let path = root.join(LOCK);
    let lock_only = cmd == "lock";
    regular_file(&path)?;
    // A lock-only pass may share an existing guard but never creates install state.
    let guard_path = cache.join("install.lock");
    let _guard = if !lock_only || guard_path.try_exists()? {
        if lock_only {
            project::directory(&cache)?;
        } else {
            folder(&cache)?;
            regular_file(&cache.join(super::managed::FILE))?;
        }
        regular_file(&guard_path)?;
        let guard = fs::OpenOptions::new()
            .create(!lock_only)
            .read(true)
            .write(!lock_only)
            .truncate(false)
            .open(guard_path)?;
        guard
            .try_lock()
            .map_err(|_| "another install is in progress")?;
        Some(guard)
    } else {
        None
    };
    let unchanged = || -> Result<()> {
        if project::read(&file, 65536)? != text || Lock::read(root)? != previous {
            return Err("project changed during resolution, retry installation".into());
        }
        Ok(())
    };
    unchanged()?;
    if lock_only {
        for package in graph.values() {
            package.archive.syntax()?;
        }
        if Some(&lock) != previous.as_ref() {
            unchanged()?;
            persist(&path, serialized.as_bytes())?;
        }
        show(&lock);
        println!("Locked {} packages in louvre.lock", graph.len());
        return Ok(());
    }
    let prepared = prepare(root, &graph, &opts, &mut github)?;
    // Cargo can take minutes. Preserve any concurrent edits made during a build.
    unchanged()?;
    let installed = stage(root, &graph, prepared)?;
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
    // The project is already committed. A failed cache receipt only prevents
    // subsequent pruning and must not report a failed dependency transaction.
    if let Err(error) = installed.commit(&cache) {
        eprintln!("warning: skipping cache cleanup: {error}");
    }
    show(&lock);
    println!("Installed {} packages for {}", graph.len(), super::target());
    Ok(())
}
