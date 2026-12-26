//! Shell commands are trusted host operations, never run during project loading.
use super::{
    Result, fail,
    manifest::{self, Script},
};
use std::{
    env,
    ffi::{OsStr, OsString},
    path::{Path, PathBuf},
    process::{Command, ExitCode},
};

pub fn list(root: &Path) -> Result<()> {
    let scripts = manifest::load(root)?.scripts;
    if scripts.is_empty() {
        println!("No scripts. Add a [scripts] table to louvre.toml.");
    }
    for (name, script) in scripts {
        let body = match script {
            Script::Shell(s) => s,
            Script::Argv(v) => serde_json::to_string(&v)?,
        };
        println!("{name}  {body}");
    }
    Ok(())
}

pub fn is_task(first: &OsStr) -> bool {
    let path = Path::new(first);
    !first.is_empty()
        && !first.to_string_lossy().starts_with('-')
        && !first.to_string_lossy().contains(['/', '\\'])
        && !first.to_string_lossy().ends_with(".luau")
        && !path.exists()
}

#[cfg(not(windows))]
fn shell(body: &str, args: &[OsString]) -> Result<Command> {
    let mut cmd = Command::new("/bin/sh");
    // Pass user arguments as positional parameters rather than shell source.
    if args.is_empty() {
        cmd.arg("-c").arg(body);
    } else {
        cmd.arg("-c")
            .arg(format!(r#"{body} "$@""#))
            .arg("louvre")
            .args(args);
    }
    Ok(cmd)
}

#[cfg(windows)]
fn shell(body: &str, args: &[OsString]) -> Result<Command> {
    use std::os::windows::process::CommandExt;
    let mut line = body.to_owned();
    for value in args {
        let s = value.to_str().ok_or("expected a Unicode argument")?;
        // cmd.exe expands %variables% inside quotes. Use argv form for values
        // that cannot be represented literally in a quoted cmd.exe argument.
        if s.contains(['"', '%', '\r', '\n']) {
            return Err(
                "use an argv array in [scripts] for %, quotes or multiline arguments on Windows"
                    .into(),
            );
        }
        line.push_str(" \"");
        line.push_str(s);
        for _ in s.chars().rev().take_while(|c| *c == '\\') {
            line.push('\\');
        }
        line.push('"');
    }
    let mut cmd = Command::new("cmd.exe");
    cmd.args(["/D", "/V:OFF", "/S", "/C"])
        .raw_arg(format!("\"{line}\""));
    Ok(cmd)
}

fn command(script: &Script, args: &[OsString], cli: &Path) -> Result<Command> {
    match script {
        Script::Shell(s) => {
            // A developer may have copied just one binary. Resolve either
            // leading CLI spelling to this executable, even with an empty PATH.
            let body = s.trim_start();
            for name in ["louvre", "louvre-ui"] {
                if let Some(rest) = body.strip_prefix(name)
                    && (rest.is_empty() || rest.starts_with(char::is_whitespace))
                {
                    #[cfg(windows)]
                    let exe = r#""%LOUVRE_UI%""#;
                    #[cfg(not(windows))]
                    let exe = r#""$LOUVRE_UI""#;
                    return shell(&format!("{exe}{rest}"), args);
                }
            }
            shell(s, args)
        }
        Script::Argv(a) => {
            let mut cmd = Command::new(if matches!(a[0].as_str(), "louvre" | "louvre-ui") {
                cli
            } else {
                Path::new(&a[0])
            });
            cmd.args(&a[1..]).args(args);
            Ok(cmd)
        }
    }
}

pub fn run(mut args: impl Iterator<Item = OsString>) -> Result<ExitCode> {
    let name = args
        .next()
        .ok_or("expected a script name")?
        .into_string()
        .map_err(|_| "expected a UTF-8 name")?;
    let mut project = None;
    let mut extra = Vec::new();
    while let Some(arg) = args.next() {
        if arg == "--project" && project.is_none() {
            project = Some(PathBuf::from(
                args.next().ok_or("missing --project directory")?,
            ));
        } else if arg == "--" {
            extra.extend(args);
            break;
        } else {
            return Err(format!("unexpected {arg:?}, pass script arguments after --").into());
        }
    }
    let dir = project.unwrap_or_else(|| PathBuf::from("."));
    let scripts = manifest::load(&dir)?.scripts;
    if !scripts.contains_key(&name) {
        return Err(
            format!("unknown script {name:?}. Use louvre scripts to list commands.").into(),
        );
    }
    let depth = env::var("LOUVRE_SCRIPT_DEPTH")
        .ok()
        .and_then(|s| s.parse::<u8>().ok())
        .unwrap_or(0);
    if depth >= 16 {
        return Err("script nesting limit exceeded, check for recursive commands".into());
    }
    let cli = env::current_exe()?;
    let cwd = env::current_dir()?;
    let path = env::join_paths(
        std::iter::once(cli.parent().ok_or("no CLI folder")?.to_owned()).chain(
            env::split_paths(&env::var_os("PATH").unwrap_or_default())
                .map(|p| if p.is_relative() { cwd.join(p) } else { p }),
        ),
    )?;
    for task in [format!("pre{name}"), name.clone(), format!("post{name}")] {
        let Some(script) = scripts.get(&task) else {
            continue;
        };
        let mut cmd = command(script, if task == name { &extra } else { &[] }, &cli)?;
        eprintln!("> {task}");
        let status = cmd
            .current_dir(&dir)
            .env("PATH", &path)
            .env("LOUVRE_UI", &cli)
            .env("LOUVRE_SCRIPT", &task)
            .env("LOUVRE_SCRIPT_DEPTH", (depth + 1).to_string())
            .env("INIT_CWD", &cwd)
            .status()
            .map_err(|e| fail(&dir, format!("script {task}: {e}")))?;
        if !status.success() {
            return Ok(ExitCode::from(
                status
                    .code()
                    .and_then(|c| u8::try_from(c).ok())
                    .unwrap_or(1),
            ));
        }
    }
    Ok(ExitCode::SUCCESS)
}
