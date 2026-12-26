//! Run Cargo from a controlled directory with a small inherited environment.
//! Respect offline mode and toolchain settings without inheriting project
//! build overrides, target paths or credentials.
use std::{
    env,
    path::Path,
    process::{Command, Stdio},
};

pub(crate) fn cargo(working_dir: &Path) -> Command {
    command("cargo", working_dir)
}

pub(crate) fn command(name: &str, working_dir: &Path) -> Command {
    let mut cargo = Command::new(name);
    cargo
        .current_dir(working_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::inherit())
        .env_clear();
    for var in [
        "HOME",
        "PATH",
        "USERPROFILE",
        "SYSTEMROOT",
        "WINDIR",
        "SystemRoot",
        "PATHEXT",
        "LOCALAPPDATA",
        "APPDATA",
        "ProgramFiles",
        "ProgramFiles(x86)",
        "ProgramData",
        "TEMP",
        "TMP",
        "TMPDIR",
        "LANG",
        "RUSTUP_HOME",
        "CARGO_HOME",
        "RUSTUP_TOOLCHAIN",
        "CARGO_NET_OFFLINE",
        "CARGO_BUILD_JOBS",
        "CARGO_HTTP_CAINFO",
        "SSL_CERT_FILE",
        "HTTPS_PROXY",
        "HTTP_PROXY",
        "NO_PROXY",
        "https_proxy",
        "http_proxy",
        "no_proxy",
        "DEVELOPER_DIR",
        "SDKROOT",
        "MACOSX_DEPLOYMENT_TARGET",
        "INCLUDE",
        "LIB",
        "LIBPATH",
        "VCToolsInstallDir",
        "WindowsSdkDir",
        "WindowsSDKVersion",
    ] {
        if let Some(value) = env::var_os(var) {
            cargo.env(var, value);
        }
    }
    cargo
}
