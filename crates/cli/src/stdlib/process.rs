//! Explicit executables and argv. A task owns its child until the child is
//! reaped, including cancellation, unmount and timeout.
use super::{Host, Result, Settings, Value, error, files::Storage, json};
use louvre_ui::Cancellation;
use serde::Deserialize;
use std::{
    io::{Read, Seek},
    path::Path,
    process::{Child, Command, Stdio},
    sync::Arc,
    time::{Duration, Instant},
};
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    program: String,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default)]
    timeout: Option<u64>,
}
const LIMIT: u64 = 1024 * 1024;
struct Running(Child);
impl Drop for Running {
    fn drop(&mut self) {
        if !matches!(self.0.try_wait(), Ok(Some(_))) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}
fn read(mut file: std::fs::File) -> Result<String> {
    file.rewind()?;
    let mut bytes = Vec::new();
    file.take(LIMIT + 1).read_to_end(&mut bytes)?;
    if bytes.len() > LIMIT as usize {
        return Err("process output over 1 MiB".into());
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

fn execute(req: Request, storage: &Storage, token: Cancellation) -> Result<Value> {
    let timeout = req.timeout.unwrap_or(30000);
    if !(1..=3600000).contains(&timeout)
        || req.args.len() > 256
        || req.args.iter().map(String::len).sum::<usize>() > 65536
    {
        return Err("invalid arguments or process timeout".into());
    }
    let program = Path::new(&req.program);
    if !program.is_absolute() || !program.is_file() {
        return Err("process requires an absolute executable path".into());
    }
    #[cfg(windows)]
    if !program
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
    {
        return Err("only .exe process targets are supported".into());
    }
    let out = tempfile::tempfile()?;
    let err = tempfile::tempfile()?;
    let mut command = Command::new(program);
    command
        .current_dir(&storage.data)
        .env_clear()
        .stdin(Stdio::null())
        .stdout(out.try_clone()?)
        .stderr(err.try_clone()?)
        .args(req.args);
    for key in ["SystemRoot", "WINDIR", "TEMP", "TMP", "TMPDIR", "LANG"] {
        if let Some(v) = std::env::var_os(key) {
            command.env(key, v);
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    if token.is_cancelled() {
        return Err("cancelled".into());
    }
    let mut child = Running(command.spawn()?);
    let started = Instant::now();
    loop {
        if let Some(status) = child.0.try_wait()? {
            return Ok(
                json!({"code":status.code().unwrap_or(-1),"success":status.success(),"stdout":read(out)?,"stderr":read(err)?}),
            );
        }
        if token.is_cancelled() {
            return Err("cancelled".into());
        }
        if started.elapsed() >= Duration::from_millis(timeout) {
            return Err("process timed out".into());
        }
        if out.metadata()?.len() > LIMIT || err.metadata()?.len() > LIMIT {
            return Err("process output over 1 MiB".into());
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}
pub fn install(
    host: &mut Host,
    settings: &Settings,
    storage: Arc<Storage>,
    live: bool,
) -> Result<()> {
    let allowed = settings.permissions.process.clone();
    host.register_task("std.process", move |req: Request, token| {
        if !live || !allowed.contains(&req.program) {
            return Err(error("process permission denied or running in preview"));
        }
        execute(req, &storage, token).map_err(error)
    })?;
    Ok(())
}
