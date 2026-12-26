#![forbid(unsafe_code)]

// A single-bin source build must work even without its sibling.
#[cfg(not(louvre_runners))]
fn main() -> std::process::ExitCode {
    louvre_cli::entry(env!("CARGO_BIN_NAME"))
}

// Distributions contain the full desktop runtime set only once. Resolve the
// sibling explicitly so PATH and the project cannot substitute another CLI.
#[cfg(louvre_runners)]
fn main() -> std::io::Result<()> {
    use std::{env, process::Command};
    let mut args = env::args_os().skip(1).peekable();
    if args.peek().is_some_and(|a| a == "--version" || a == "-V") {
        println!("louvre-ui {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    let exe = env::current_exe()?.with_file_name(format!("louvre{}", env::consts::EXE_SUFFIX));
    if !exe.is_file() {
        eprintln!(
            "louvre-ui requires {} in the same directory. Keep both CLI files together.",
            exe.display()
        );
        std::process::exit(1);
    }
    let mut primary = Command::new(exe);
    primary.args(args);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        Err(primary.exec())
    }
    #[cfg(not(unix))]
    std::process::exit(primary.status()?.code().unwrap_or(1))
}
