#![forbid(unsafe_code)]
mod catalog;
mod deps;
mod inspect;
mod manifest;
mod native;
#[cfg(feature = "desktop")]
mod package;
mod project;
mod reference;
mod scripts;
mod stdlib;
#[cfg(feature = "desktop")]
mod watch;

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
Louvre UI — Native desktop interfaces with Rust and Luau

Usage
  louvre-ui new PATH [--plugin]                       Create a .luau file or a typed project
  louvre-ui migrate [DIRECTORY]                      Create louvre.toml from ui.json
  louvre-ui sdk [DIRECTORY]                          Install or refresh editor types
  louvre-ui help stdlib|MODULE                       Browse available Luau modules offline
  louvre-ui check [PATH] [--types]                   Validate a script, project or plugin
  louvre-ui inspect [PATH] [--json]                  Inspect the first headless frame
  louvre-ui run [PATH]                               Run a .luau file or desktop project
  louvre-ui dev [PATH]                               Watch and reload (Cmd/Ctrl+Shift+I to inspect)

Native applications
  louvre-ui build [PATH] [-o OUTPUT]                 Create an independent desktop application
  louvre-ui package [PATH] [--format FORMAT]         Same as build. Defaults to the native format
    --format app|dmg (macOS), exe (Windows), bin (Linux)
    --name NAME   --asset PATH (repeatable)   --force
  louvre-ui licenses                                Print native runtime licenses

Project commands
  louvre-ui scripts [DIRECTORY]                      List the [scripts] table
  louvre-ui run NAME [--project DIR] [-- ARGS...]    Run a named script (paths win)
  louvre-ui script NAME [--project DIR] [-- ARGS...] Force script lookup

Project dependencies
  louvre-ui add NAME[@RANGE] [--native] [--path DIR|FILE.lvpk | --registry INDEX] [--sha256 HEX]
  louvre-ui install [DIR] [--locked] [--offline] [--allow-native]
  louvre-ui update [NAME] [--allow-native]          Refresh compatible dependency pins
  louvre-ui remove NAME                             Remove a direct dependency
  louvre-ui revoke NAME                             Revoke this native digest locally across projects
  louvre-ui list [DIR]                              List locked packages and checksums
  louvre-ui pack DIR [-o FILE.lvpk]                 Build a distributable library archive
  Use --project DIR to select another project. Native workers are trusted local programs.
  Bundled Lua packages include json and classic. Add sqlite, regex, http, ws, sse,
  tcp, udp and tray with --native. See 'louvre-ui help http' for network grants.

Local plugins
  louvre-ui plugin list [--project DIR]
  louvre-ui plugin add SOURCE [--grant NAME ...] [--project DIR]
  louvre-ui plugin enable|disable|remove ID [--project DIR]
  louvre-ui plugin grant|revoke ID NAME [--project DIR]

Options
  -h, --help     Print this help
  -V, --version  Print version";

fn run() -> Result<ExitCode> {
    #[cfg(feature = "desktop")]
    if package::launch()? {
        return Ok(ExitCode::SUCCESS);
    }
    // Release builds compile this entry point again for each runtime profile.
    // A constant branch lets the linker discard the command parser, SDK type
    // stubs, dependency resolver and builder from deployed applications.
    if option_env!("LOUVRE_TEMPLATE").is_some() {
        if std::env::args_os()
            .nth(1)
            .is_some_and(|s| s == "--louvre-template")
        {
            println!(
                "{} {} {}",
                env!("CARGO_PKG_VERSION"),
                u8::from(cfg!(feature = "network")),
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
            return Err("expected a single module name".into());
        }
        println!("{topic}");
        return Ok(ExitCode::SUCCESS);
    }
    if matches!(command, "" | "-h" | "--help" | "help")
        || args
            .peek()
            .is_some_and(|arg| arg == "-h" || arg == "--help")
    {
        println!("{HELP}");
        return Ok(ExitCode::SUCCESS);
    }
    if matches!(command, "--version" | "-V") {
        println!("{} {}", env!("CARGO_BIN_NAME"), env!("CARGO_PKG_VERSION"));
        return Ok(ExitCode::SUCCESS);
    }
    if matches!(command, "package" | "build" | "licenses") {
        #[cfg(feature = "desktop")]
        {
            if command == "licenses" {
                println!("{}", package::LICENSES);
            } else {
                package::build(args)?;
            }
            return Ok(ExitCode::SUCCESS);
        }
        #[cfg(not(feature = "desktop"))]
        return Err(
            "install the prebuilt desktop CLI, or build louvre-cli with --features desktop".into(),
        );
    }
    if matches!(
        command,
        "add" | "install" | "update" | "remove" | "list" | "pack" | "revoke"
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
    for arg in args {
        if !flag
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
    match command {
        "new" if flag => catalog::scaffold(&path)?,
        "new" if project::is_script(&path) => {
            project::create(&path, include_str!("../../../examples/hello.luau"))?;
            println!("Created {}. Run louvre-ui dev {:?}", path.display(), path);
        }
        "new" => {
            project::scaffold(&path)?;
            println!("Created {}. Run louvre-ui dev {:?}", path.display(), path);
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
            let mut runtime = project.start()?;
            runtime.poll()?;
            if command == "inspect" {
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

fn main() -> ExitCode {
    match run() {
        Ok(status) => status,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
