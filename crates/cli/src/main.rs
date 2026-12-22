#![forbid(unsafe_code)]
mod catalog;
mod inspect;
mod project;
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
  louvre-ui new DIRECTORY [--plugin]                  Create a typed project
  louvre-ui sdk [DIRECTORY]                          Install or refresh editor types
  louvre-ui check [DIRECTORY] [--types]              Validate a project or plugin
  louvre-ui inspect [DIRECTORY] [--json]             Inspect the first headless frame
  louvre-ui run [DIRECTORY]                          Run a desktop app
  louvre-ui dev [DIRECTORY]                          Watch and reload (Cmd/Ctrl+Shift+I to inspect)

Local plugins
  louvre-ui plugin list [--project DIR]
  louvre-ui plugin add SOURCE [--grant NAME ...] [--project DIR]
  louvre-ui plugin enable|disable|remove ID [--project DIR]
  louvre-ui plugin grant|revoke ID NAME [--project DIR]

Options
  -h, --help     Print this help
  -V, --version  Print version";

fn run() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    let command = args.next().unwrap_or_default();
    let command = command.to_str().ok_or("expected UTF-8 command")?;
    #[cfg(all(feature = "desktop", target_os = "macos"))]
    if command.is_empty() {
        let exe = std::env::current_exe()?;
        if let Some(contents) = exe.parent().and_then(Path::parent)
            && contents.ends_with("Contents")
            && contents.join("Resources/app/ui.json").is_file()
        {
            return watch::open(contents.join("Resources/app"), true);
        }
    }
    if matches!(command, "" | "-h" | "--help" | "help") {
        println!("{HELP}");
        return Ok(());
    }
    if matches!(command, "--version" | "-V") {
        println!("{} {}", env!("CARGO_BIN_NAME"), env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if command == "plugin" {
        return catalog::run(args);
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
        return Err("new needs a fresh directory".into());
    }
    let path = path.unwrap_or_else(|| ".".into());
    match command {
        "new" if flag => catalog::scaffold(&path)?,
        "new" => {
            project::scaffold(&path)?;
            println!("Created {}. Run louvre-ui dev {:?}", path.display(), path);
        }
        "sdk" => project::sdk(&path)?,
        "check"
            if !path.join("ui.json").try_exists()? && path.join("plugin.json").try_exists()? =>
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
                "desktop support requires cargo build --locked -p louvre-cli --features desktop"
                    .into(),
            );
        }
        _ => return Err(format!("unknown command: {command}\n{HELP}").into()),
    }
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
