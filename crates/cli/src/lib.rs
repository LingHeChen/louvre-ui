#![forbid(unsafe_code)]
mod build_args;
mod cache;
mod catalog;
mod deps;
mod inspect;
#[cfg(feature = "desktop")]
mod linked;
mod manifest;
mod native;
mod optimize;
#[cfg(feature = "desktop")]
mod package;
mod project;
mod reference;
mod scripts;
mod stdlib;
mod toolchain;
#[cfg(feature = "desktop")]
mod watch;
#[cfg(not(louvre_template))]
mod web;

use project::Project;
use std::{
    path::{Path, PathBuf},
    process::ExitCode,
};

type Fail = Box<dyn std::error::Error + Send + Sync>;
type Result<T> = std::result::Result<T, Fail>;
fn fail(path: &Path, error: impl std::fmt::Display) -> Fail {
    format!("{}: {error}", path.display()).into()
}

const HELP: &str = "\
Louvre UI — Desktop and Web interfaces with Luau

Usage (louvre-ui remains available for compatibility)
  louvre new PATH [--plugin]                      Create a .luau file or a typed project
  louvre migrate [DIRECTORY]                      Create louvre.toml from ui.json
  louvre sdk [DIRECTORY]                          Install or refresh editor types
  louvre help TOPIC                              Browse modules, dependency commands or GitHub help
  louvre check [PATH] [--types]                   Validate a script, project or plugin
  louvre inspect [PATH] [--json] [--replay FILE]  Inspect the frame after optional input events
  louvre analyze [PATH] [--json]                  Explain dependencies, pruning and build sizes
  louvre cache stats [--json]                     Inspect local build and worker caches
  louvre cache prune [--dry-run] [--max-mib N]    Remove oldest entries up to a size limit
  louvre run [PATH]                               Run a .luau file or desktop project
  louvre dev [PATH]                               Watch and reload (Cmd/Ctrl+Shift+I to inspect)

Web applications
  louvre run [PATH] --web [--port PORT]          Serve a Web build on 127.0.0.1
  louvre dev [PATH] --web [--port PORT]          Reload successful edits in the browser
  louvre build [PATH] --web [-o DIR]             Export a static site (default dist/web)
    --format web  --target web                   Equivalent target selectors
    --single-file [-o FILE.html]                 Self-contained, opens offline
    --asset PATH  --force  --optimize=auto|none
  louvre check [PATH] --web [--types]            Check Web entry, dependencies and assets

Native applications
  louvre build [PATH] [-o OUTPUT]                 Create an independent desktop application
  louvre package [PATH] [--format FORMAT]         Same as build. Defaults to the native format
    --format app|dmg (macOS), exe (Windows), bin (Linux)
    --name NAME   --asset PATH (repeatable)   --force
    --optimize=auto|none|size|speed     size and speed use Cargo to specialize the runtime
    --link-native NAME           Link a reviewed source library (size/speed, repeatable)
    --in-process NAME            Run built-in sqlite or regex in the app (size/speed, repeatable)
  louvre licenses                                Print native runtime licenses

Project commands
  louvre scripts [DIRECTORY]                      List the [scripts] table
  louvre run NAME [--project DIR] [-- ARGS...]    Run a named script (paths win)
  louvre script NAME [--project DIR] [-- ARGS...] Force script lookup

Project dependencies
  louvre add NAME[@RANGE] [--native] [--path DIR|FILE.lvpk | --registry INDEX] [--sha256 HEX]
  louvre add github.com/OWNER/REPO[/SUBDIR][@TAG] [--native] [--prebuilt | --source]
  louvre add NAME[@RANGE] --github OWNER/REPO[@TAG] [--mode prebuilt|source] [--native]
    Use --tag TAG instead of @TAG. Omit the tag to search stable releases or tags.
    Prebuilt (default)  [--asset NAME.lvpk] [--sha256 ARCHIVE_HASH]
    Source             [--subdir DIR] [--rev COMMIT] [--sha256 TREE_HASH]
    Native source      [--bin NAME] [--features a,b] [--no-default-features]
    --native authorizes this dependency, including Cargo build scripts in source mode.
  louvre sync [DIR] [--locked] [--offline] [--allow-native]
  louvre lock [DIR] [--offline]                  Resolve and write only louvre.lock
  louvre tree [DIR] [--json]                     Show locked dependencies without installing
  louvre install [DIR] [OPTIONS]                 Alias for sync
  louvre update [NAME] [--allow-native] [--offline]  Refresh compatible dependency pins
  louvre remove NAME                             Remove a direct dependency
  louvre revoke NAME                             Revoke this native digest locally across projects
  louvre list [DIR]                              List locked packages and checksums
  louvre pack DIR [-o FILE.lvpk]                 Build a distributable library archive
  Use --project DIR to select another project. Native workers are trusted local programs.
  Bundled Lua packages include json and classic. Add sqlite, regex, http, ws, sse,
  tcp, udp and tray with --native. See 'louvre help http' for network grants.

Local plugins
  louvre plugin list [--project DIR]
  louvre plugin add SOURCE [--grant NAME ...] [--project DIR]
  louvre plugin enable|disable|remove ID [--project DIR]
  louvre plugin grant|revoke ID NAME [--project DIR]

Options
  -h, --help     Print this help
  -V, --version  Print version";

fn run(binary_name: &str) -> Result<ExitCode> {
    // Dispatch before parsing application data. Each linked extension runs
    // with the same isolated stdin/stdout protocol as a standalone worker.
    #[cfg(all(louvre_template, feature = "desktop"))]
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == "--louvre-worker")
    {
        let run = std::env::args_os()
            .nth(2)
            .as_deref()
            .and_then(std::ffi::OsStr::to_str)
            .and_then(linked::find)
            .ok_or("unknown linked worker")?;
        run()?;
        return Ok(ExitCode::SUCCESS);
    }
    #[cfg(feature = "desktop")]
    if package::launch()? {
        return Ok(ExitCode::SUCCESS);
    }
    // Release builds compile this entry point again for each runtime profile.
    // A constant branch lets the linker discard the command parser, SDK type
    // stubs, dependency resolver and builder from deployed applications.
    if cfg!(louvre_template) {
        #[cfg(feature = "desktop")]
        if std::env::args_os()
            .nth(1)
            .is_some_and(|s| s == "--louvre-renderers")
        {
            println!("{}", louvre_gpui::compiled_renderers().join(","));
            return Ok(ExitCode::SUCCESS);
        }
        if std::env::args_os()
            .nth(1)
            .is_some_and(|s| s == "--louvre-capabilities")
        {
            println!("{}", env!("LOUVRE_COMPILED_CAPS"));
            return Ok(ExitCode::SUCCESS);
        }
        if std::env::args_os()
            .nth(1)
            .is_some_and(|s| s == "--louvre-template")
        {
            println!(
                "{} {} {}",
                env!("CARGO_PKG_VERSION"),
                u8::from(cfg!(louvre_network)),
                u8::from(cfg!(feature = "tray"))
            );
            return Ok(ExitCode::SUCCESS);
        }
        return Err("application data missing from Louvre UI runtime".into());
    }
    let mut args = std::env::args_os().skip(1).peekable();
    let command = args.next().unwrap_or_default();
    let command = command.to_str().ok_or("expected UTF-8 command")?;
    #[cfg(all(feature = "desktop", target_os = "macos"))]
    if command.is_empty() {
        let exe = std::env::current_exe()?;
        if let Some(contents) = exe.parent().and_then(Path::parent)
            && contents.ends_with("Contents")
            && manifest::exists(&contents.join("Resources/app"))?
        {
            watch::open(contents.join("Resources/app"), true)?;
            return Ok(ExitCode::SUCCESS);
        }
    }
    if command == "help"
        && let Some(name) = args.peek().and_then(|s| s.to_str())
        && !matches!(name, "-h" | "--help")
    {
        let topic = reference::lookup(name)?;
        if args.nth(1).is_some() {
            return Err("expected a single help topic".into());
        }
        println!("{topic}");
        return Ok(ExitCode::SUCCESS);
    }
    if matches!(command, "" | "-h" | "--help" | "help")
        || args
            .peek()
            .is_some_and(|arg| arg == "-h" || arg == "--help")
    {
        println!("{}", reference::dependency_help(command).unwrap_or(HELP));
        return Ok(ExitCode::SUCCESS);
    }
    if matches!(command, "--version" | "-V") {
        println!("{binary_name} {}", env!("CARGO_PKG_VERSION"));
        return Ok(ExitCode::SUCCESS);
    }
    if command == "cache" {
        cache::command(args)?;
        return Ok(ExitCode::SUCCESS);
    }
    if command == "analyze" {
        optimize::analyze(args)?;
        return Ok(ExitCode::SUCCESS);
    }
    if matches!(command, "package" | "build") {
        let opts = build_args::parse(args)?;
        #[cfg(not(louvre_template))]
        if opts.format.as_deref() == Some("web") {
            web::build(opts)?;
            return Ok(ExitCode::SUCCESS);
        }
        #[cfg(feature = "desktop")]
        {
            package::build(opts)?;
            return Ok(ExitCode::SUCCESS);
        }
        #[cfg(not(feature = "desktop"))]
        return Err("native builds require the prebuilt desktop CLI or --features desktop".into());
    }
    #[cfg(feature = "desktop")]
    if command == "licenses" {
        println!("{}", package::LICENSES);
        return Ok(ExitCode::SUCCESS);
    }
    if matches!(
        command,
        "add"
            | "sync"
            | "install"
            | "lock"
            | "tree"
            | "update"
            | "remove"
            | "list"
            | "pack"
            | "revoke"
    ) {
        deps::run(command, args)?;
        return Ok(ExitCode::SUCCESS);
    }
    if command == "plugin" {
        catalog::run(args)?;
        return Ok(ExitCode::SUCCESS);
    }
    if command == "script" || (command == "run" && args.peek().is_some_and(|s| scripts::is_task(s)))
    {
        return scripts::run(args);
    }
    let mut path: Option<PathBuf> = None;
    let mut flag = false;
    let mut replay = None;
    let mut browser = false;
    let mut port: Option<u16> = None;
    while let Some(arg) = args.next() {
        if matches!(command, "check" | "run" | "dev") && arg == "--web" && !browser {
            browser = true;
        } else if matches!(command, "dev" | "run") && arg == "--port" && port.is_none() {
            port = Some(
                args.next()
                    .and_then(|s| s.to_str()?.parse().ok())
                    .ok_or("--port expects 0..65535")?,
            );
        } else if command == "inspect" && arg == "--replay" && replay.is_none() {
            let file = args.next().ok_or("--replay expects a JSON file")?;
            replay = Some(inspect::Replay::read(Path::new(&file))?);
        } else if !flag
            && ((command == "check" && arg == "--types")
                || (command == "inspect" && arg == "--json")
                || (command == "new" && arg == "--plugin"))
        {
            flag = true;
        } else if path.is_none() && !arg.to_string_lossy().starts_with('-') {
            path = Some(arg.into());
        } else {
            return Err(format!("unexpected argument: {arg:?}\n{HELP}").into());
        }
    }
    if command == "new" && path.is_none() {
        return Err("new needs a fresh directory or .luau file".into());
    }
    let path = path.unwrap_or_else(|| ".".into());
    if port.is_some() && !browser {
        return Err("--port requires --web".into());
    }
    #[cfg(not(louvre_template))]
    if browser {
        if command == "check" {
            web::check(&path, flag)?;
        } else {
            web::serve(&path, command == "dev", port.unwrap_or(0))?;
        }
        return Ok(ExitCode::SUCCESS);
    }
    match command {
        "new" if flag => catalog::scaffold(&path)?,
        "new" if project::is_script(&path) => {
            project::create(&path, include_str!("../../../examples/hello.luau"))?;
            println!("Created {}. Run louvre dev {:?}", path.display(), path);
        }
        "new" => {
            project::scaffold(&path)?;
            println!("Created {}. Run louvre dev {:?}", path.display(), path);
        }
        "sdk" => project::sdk(&path)?,
        "scripts" => scripts::list(&path)?,
        "migrate" => manifest::migrate(&path)?,
        "check"
            if path.is_dir()
                && !manifest::exists(&path)?
                && path.join("plugin.json").try_exists()? =>
        {
            let plugin = catalog::load(&path)?;
            let api = louvre_plugins::Version::parse(louvre_plugins::API_VERSION)?;
            if !plugin.manifest().api.matches(&api) {
                return Err(
                    format!("requires API {}, host is {api}", plugin.manifest().api).into(),
                );
            }
            plugin.sources().check_syntax()?;
            if flag {
                project::analyze(&path, plugin.sources())?;
            }
            println!(
                "OK · {} · static plugin checks only (install in a host to resolve grants and dependencies)",
                plugin.manifest().id
            );
        }
        "check" | "inspect" => {
            let project = Project::read(&path, true)?;
            project.check(&path, command == "check" && flag)?;
            let mut runtime = if command == "inspect" && flag {
                project.start_with(&native::Pool::for_json_inspection())?
            } else {
                project.start()?
            };
            runtime.poll()?;
            if command == "inspect" {
                if let Some(replay) = replay
                    && let Err(error) = replay.run(&mut runtime)
                {
                    let _ = runtime.unmount();
                    return Err(error);
                }
                inspect::inspect(&runtime, flag);
            } else {
                println!(
                    "OK · {} nodes · {} KiB",
                    runtime.frame().stats.nodes,
                    runtime.memory_bytes() / 1024
                );
            }
            runtime.unmount()?;
        }
        #[cfg(feature = "desktop")]
        "dev" | "run" => watch::open(path, command == "dev")?,
        #[cfg(not(feature = "desktop"))]
        "dev" | "run" => {
            return Err(
                "install the prebuilt desktop CLI, or build louvre-cli with --features desktop"
                    .into(),
            );
        }
        _ => return Err(format!("unknown command: {command}\n{HELP}").into()),
    }
    Ok(ExitCode::SUCCESS)
}

pub fn entry(binary_name: &str) -> ExitCode {
    match run(binary_name) {
        Ok(status) => status,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
