//! Build on the target OS using a version-matched precompiled runner.
//! Build outputs never need Cargo, a source tree, or an installed CLI.
use crate::optimize::{Mode, Plan};
use crate::{Project, Result, fail, inspect, project};
use louvre_gpui::Desktop;
use payload::Payload;
use serde::{Deserialize, Serialize};
use std::{
    ffi::OsString,
    fs,
    io::Cursor,
    path::{Path, PathBuf},
};

mod payload;
mod platform;
mod runners;
pub(crate) use runners::compact_core;
mod specialize;
#[cfg(test)]
pub(crate) use specialize::unpack_test_sources;
#[cfg(test)]
mod tests;

pub const LICENSES: &str = concat!(
    include_str!("../../../LICENSE"),
    "\n",
    include_str!("../../../NOTICE.md"),
    "\n",
    include_str!("../../../docs/GPUI-APACHE-2.0.txt")
);

#[derive(Serialize, Deserialize)]
struct Metadata {
    name: String,
    version: String,
    identifier: String,
}

#[derive(Default)]
struct Options {
    input: Option<PathBuf>,
    out: Option<PathBuf>,
    name: Option<String>,
    format: Option<String>,
    assets: Vec<String>,
    force: bool,
    optimize: Option<Mode>,
    links: Vec<String>,
    in_process: Vec<String>,
}

fn parse(mut args: impl Iterator<Item = OsString>) -> Result<Options> {
    let mut opts = Options::default();
    while let Some(arg) = args.next() {
        let key = arg.to_str().ok_or("expected a UTF-8 argument")?;
        let mut value = || {
            args.next()
                .ok_or_else(|| format!("missing value for {key}"))?
                .into_string()
                .map_err(|_| format!("{key} must be UTF-8"))
        };
        match key {
            "-o" | "--out" | "--output" if opts.out.is_none() => opts.out = Some(value()?.into()),
            "--name" if opts.name.is_none() => opts.name = Some(value()?),
            "--format" if opts.format.is_none() => opts.format = Some(value()?),
            "--asset" => opts.assets.push(value()?),
            "--force" if !opts.force => opts.force = true,
            "--link-native" => opts.links.push(value()?),
            "--in-process" => opts.in_process.push(value()?),
            s if s.starts_with("--in-process=") => opts.in_process.push(s[13..].to_owned()),
            s if s.starts_with("--link-native=") => opts.links.push(s[14..].to_owned()),
            "--optimize" if opts.optimize.is_none() => {
                opts.optimize = Some(Mode::parse(&value()?)?)
            }
            s if s.starts_with("--optimize=") && opts.optimize.is_none() => {
                opts.optimize = Some(Mode::parse(&s[11..])?)
            }
            s if !s.starts_with('-') && opts.input.is_none() => opts.input = Some(arg.into()),
            _ => return Err(format!("unexpected build argument: {key}").into()),
        }
    }
    Ok(opts)
}

fn validate_name(name: &str) -> Result<()> {
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "AUX" | "CON" | "NUL" | "PRN")
        || stem
            .strip_prefix("COM")
            .or_else(|| stem.strip_prefix("LPT"))
            .is_some_and(|n| matches!(n.parse::<u8>(), Ok(1..=9)));
    if name.trim() != name
        || name.is_empty()
        || name.len() > 160
        || name.ends_with('.')
        || name.starts_with('-')
        || name.chars().any(char::is_control)
        || name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
        || reserved
    {
        return Err(format!("invalid application name: {name:?}").into());
    }
    Ok(())
}

impl Metadata {
    fn new(input: &Path, project: &Project, name: Option<String>) -> Result<Self> {
        let package = &project.package;
        let name = match name.or_else(|| package.name.clone()) {
            Some(name) => name,
            None => {
                let resolved = input.canonicalize()?;
                let stem = if project::is_script(input) {
                    resolved.file_stem()
                } else {
                    resolved.file_name()
                };
                stem.and_then(|s| s.to_str())
                    .ok_or("supply --name for this input")?
                    .to_owned()
            }
        };
        validate_name(&name)?;
        let version = package.version.clone().unwrap_or_else(|| "0.1.0".into());
        louvre_plugins::Version::parse(&version)?;
        let identifier = package.identifier.clone().unwrap_or_else(|| {
            use sha2::{Digest, Sha256};
            let hash = format!("{:x}", Sha256::digest(name.as_bytes()));
            format!("local.louvre.app-{}", &hash[..16])
        });
        if identifier.len() > 255
            || identifier.split('.').any(|part| {
                part.is_empty() || !part.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
            })
        {
            return Err(
                "invalid package.identifier, use reverse DNS form such as org.example.demo".into(),
            );
        }
        Ok(Self {
            name,
            version,
            identifier,
        })
    }
}

pub(crate) fn measure(input: &Path, project: &Project, plan: &Plan) -> Result<serde_json::Value> {
    let base = if project.single {
        input.parent().ok_or("missing source folder")?
    } else {
        input
    };
    let payload = Payload::from_plan(
        project,
        plan,
        Metadata::new(input, project, None)?,
        base,
        &project.package.assets,
    )?;
    let runner = runners::length(plan)?;
    let mut output = payload.breakdown(&plan.cache)?;
    output["runner_bytes"] = serde_json::json!(runner);
    if cfg!(louvre_runners) && !plan.mode.custom() {
        output["template"] = serde_json::json!(runners::template(plan));
    }
    output["runner_source"] = serde_json::json!(if plan.mode.custom() {
        "cargo"
    } else if cfg!(louvre_runners) {
        "prebuilt"
    } else {
        "development-cli"
    });
    Ok(output)
}

pub fn build(args: impl Iterator<Item = OsString>) -> Result<()> {
    let opts = parse(args)?;
    let input = std::path::absolute(opts.input.unwrap_or_else(|| ".".into()))?;
    let base = if project::is_script(&input) {
        input.parent().ok_or("missing script directory")?
    } else {
        &input
    };
    let mut project = Project::read(&input, false)?;
    let info = Metadata::new(&input, &project, opts.name)?;
    project.package.assets.extend(opts.assets);
    let assets = &project.package.assets;
    let format = platform::format(opts.format.as_deref(), opts.out.as_deref())?;
    let suffix = if format == "bin" {
        String::new()
    } else {
        format!(".{format}")
    };
    let out = opts
        .out
        .unwrap_or_else(|| base.join("dist").join(format!("{}{suffix}", info.name)));
    let out = std::path::absolute(out)?;
    let filename = out
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or("expected an output file name")?;
    if !filename.to_ascii_lowercase().ends_with(&suffix) {
        return Err(format!("expected a {suffix} output path").into());
    }
    validate_name(&filename[..filename.len() - suffix.len()])?;
    let dir = out.parent().ok_or("missing output directory")?;
    if out.symlink_metadata().is_ok() && !opts.force {
        return Err(fail(
            &out,
            "already exists, use --force to replace this build",
        ));
    }

    let mut plan = Plan::new(&project, opts.optimize.unwrap_or_default())?
        .with_links(&input, &opts.links)?
        .with_in_process(&opts.in_process)?;
    for why in plan.warnings() {
        eprintln!("Keeping full bundle: {why}");
    }
    let mut payload = Payload::from_plan(&project, &plan, info, base, assets)?;
    let (mut bytes, _) = payload.encoded(&plan.cache)?;
    // Round trip the bytecode and the resolved grant plan before publishing.
    let loaded = Payload::read(&mut Cursor::new(&bytes))?.ok_or("invalid build")?;
    let (mut runtime, images) = loaded.preview(&plan)?;
    Desktop::new().with_images(images)?;
    runtime.poll()?;
    if plan.mode.custom() || plan.compact.is_some() {
        let mut missing = None;
        runtime.frame().root.walk(&mut |node| {
            if let Some(cap) = crate::optimize::renderer(&node.kind)
                && !plan.renderers.contains(cap)
            {
                missing = Some(cap);
            }
        });
        if let Some(cap) = missing {
            if plan.compact.take().is_none() {
                return Err(format!("dynamic UI requires {cap:?}, add it to package.keep-renderers or use --optimize=auto").into());
            }
            // A raw node can come from data rather than a Luau constructor.
            // Widen both UI and worker delivery without running user code twice.
            eprintln!("Dynamic UI requires {cap:?}, using the full core template");
            plan.renderers.extend(crate::optimize::caps::RENDERERS);
            payload = Payload::from_plan(&project, &plan, payload.metadata, base, assets)?;
            bytes = payload.encoded(&plan.cache)?.0;
            Payload::read(&mut Cursor::new(&bytes))?.ok_or("invalid full core build")?;
        }
    }
    let nodes = runtime.frame().stats.nodes;
    runtime.unmount()?;

    fs::create_dir_all(dir)?;
    let stage = tempfile::Builder::new()
        .prefix(".louvre-")
        .tempdir_in(dir)?;
    let staged = stage.path().join(filename);
    let runner = runners::resolve(&plan)?;
    platform::write(&staged, format, &payload.metadata, &bytes, &runner)?;
    if plan.mode.custom() {
        platform::verify(&staged, format, &payload.metadata)?;
    }
    if let Ok(attr) = out.symlink_metadata() {
        if !opts.force || attr.is_symlink() || !platform::replaceable(&out, format)? {
            return Err(fail(
                &out,
                "refusing to replace an unrelated file or directory",
            ));
        }
        let previous = stage.path().join(".previous").join(filename);
        fs::create_dir(stage.path().join(".previous"))?;
        fs::rename(&out, &previous)?;
        if let Err(e) = fs::rename(&staged, &out) {
            if fs::rename(&previous, &out).is_err() {
                let backup = stage.keep();
                return Err(fail(
                    &out,
                    format!("{e}; previous build kept in {}", backup.display()),
                ));
            }
            return Err(e.into());
        }
    } else {
        fs::rename(&staged, &out)?;
    }
    println!(
        "Built {} · {nodes} nodes · {} plugins · {} images",
        out.display(),
        project.plugins.order().len(),
        assets.len()
    );
    println!(
        "{} runtime · {} B runner · {} B payload · {} files · {} packages · {} linked workers ({} in-process)",
        runners::template(&plan),
        runner.len(),
        bytes.len(),
        plan.app.bundle.files().len(),
        plan.packages.len(),
        plan.linked().len(),
        plan.in_process.len()
    );
    Ok(())
}

/// Only the running application can use its own compiled data. There is
/// deliberately no CLI option for reading an arbitrary bytecode file.
pub fn launch() -> Result<bool> {
    let Some(payload) = platform::embedded()? else {
        return Ok(false);
    };
    let command = std::env::args_os().nth(1).unwrap_or_default();
    if command == "--louvre-licenses" {
        println!("{LICENSES}");
        for (name, license) in payload.licenses {
            println!("\n{name}\n{license}");
        }
        return Ok(true);
    }
    let desktop = Desktop::new();
    let (mut runtime, images) = if command == "--louvre-inspect" {
        payload.with_pool(&crate::native::Pool::for_json_inspection())?
    } else if command == "--louvre-check" {
        payload.into_app()?
    } else {
        let pool = crate::native::Pool::persistent(&payload.metadata.identifier)?
            .with_desktop(desktop.handle());
        payload.with_pool(&pool)?
    };
    let count = images.len();
    let desktop = desktop.with_images(images)?;
    if command == "--louvre-check" || command == "--louvre-inspect" {
        runtime.poll()?;
        if command == "--louvre-inspect" {
            inspect::inspect(&runtime, true);
        } else {
            println!(
                "OK · {} nodes · {} modules · {count} images",
                runtime.frame().stats.nodes,
                runtime.modules().count()
            );
        }
        runtime.unmount()?;
    } else {
        desktop.run(runtime)?;
    }
    Ok(true)
}
