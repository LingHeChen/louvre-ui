//! One serialized request stream per package. Read concurrently with writes:
//! a large response to request one can fill a pipe before the last request
//! in a batch has been written. All responses share a deadline.
use super::{Call, Image, Program, TIMEOUT, executable};
use crate::Result;
use louvre_native::{MAX_FRAME, Outcome, PROTOCOL, Request, Response};
use louvre_ui::Cancellation;
use std::{
    fs,
    io::{BufReader, Write},
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::mpsc,
    time::{Duration, Instant},
};

pub(super) struct Worker {
    pub(super) child: Option<Child>,
    pub(super) _private: tempfile::TempDir,
    #[cfg(any(feature = "inline-sqlite", feature = "inline-regex"))]
    stop: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    send: mpsc::Sender<Vec<u8>>,
    recv: mpsc::Receiver<std::result::Result<Response, String>>,
    next: u64,
}

/// A concurrent fork can briefly inherit a writable descriptor for a
/// freshly extracted executable, even when close-on-exec is set. Retry
/// ETXTBSY only: a failed spawn has not delivered a request to any worker.
pub(super) fn spawn_worker<T>(mut spawn: impl FnMut() -> std::io::Result<T>) -> std::io::Result<T> {
    let mut delay = 2;
    loop {
        match spawn() {
            Err(e) if e.kind() == std::io::ErrorKind::ExecutableFileBusy && delay <= 256 => {
                std::thread::sleep(Duration::from_millis(delay));
                delay *= 2;
            }
            result => return result,
        }
    }
}

impl Worker {
    pub(super) fn start(image: &Image, persistent: Option<&PathBuf>) -> Result<Self> {
        let private = tempfile::Builder::new().prefix("louvre-rpc-").tempdir()?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(private.path(), fs::Permissions::from_mode(0o700))?;
        }
        let data = persistent
            .cloned()
            .unwrap_or_else(|| private.path().join("data"));
        fs::create_dir_all(&data)?;
        crate::project::directory(&data)?;
        #[cfg(any(feature = "inline-sqlite", feature = "inline-regex"))]
        if let Program::InProcess(name) = &image.program {
            return Self::in_process(name, data, private);
        }
        let launch = |cmd: &mut Command| {
            cmd.current_dir(private.path())
                .env_clear()
                .env("LOUVRE_DATA_DIR", &data)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null());
            for key in ["SystemRoot", "WINDIR", "TEMP", "TMP", "TMPDIR", "LANG"] {
                if let Some(value) = std::env::var_os(key) {
                    cmd.env(key, value);
                }
            }
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                cmd.creation_flags(0x08000000);
            }
            spawn_worker(|| {
                if !image.allowed() {
                    return Err(std::io::Error::other("native approval was revoked"));
                }
                cmd.spawn()
            })
        };
        let mut child = if let Program::Linked(name) = &image.program {
            launch(
                Command::new(std::env::current_exe()?)
                    .arg("--louvre-worker")
                    .arg(name),
            )?
        } else {
            executable::launch(&image.binary()?, private.path(), |path| {
                launch(&mut Command::new(path))
            })?
        };
        let mut stdin = child.stdin.take().expect("piped worker input");
        let mut stdout = BufReader::new(child.stdout.take().expect("piped worker output"));
        let (send, inbox) = mpsc::channel::<Vec<u8>>();
        let (reply, recv) = mpsc::sync_channel(1);
        let worker = Self {
            child: Some(child),
            #[cfg(any(feature = "inline-sqlite", feature = "inline-regex"))]
            stop: None,
            _private: private,
            send,
            recv,
            next: 0,
        };
        std::thread::Builder::new()
            .name("louvre-native-write".into())
            .spawn(move || {
                while let Ok(bytes) = inbox.recv() {
                    if stdin
                        .write_all(&bytes)
                        .and_then(|()| stdin.flush())
                        .is_err()
                    {
                        break;
                    }
                }
            })?;
        std::thread::Builder::new()
            .name("louvre-native-read".into())
            .spawn(move || {
                loop {
                    let result = (|| -> Result<Response> {
                        let data = louvre_native::read_frame(&mut stdout)?
                            .ok_or("native process closed its pipe")?;
                        Ok(serde_json::from_slice(&data)?)
                    })()
                    .map_err(|e| e.to_string());
                    let failed = result.is_err();
                    if reply.send(result).is_err() || failed {
                        break;
                    }
                }
            })?;
        Ok(worker)
    }

    #[cfg(any(feature = "inline-sqlite", feature = "inline-regex"))]
    fn in_process(name: &str, _data: PathBuf, private: tempfile::TempDir) -> Result<Self> {
        use std::sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        };
        let stop = Arc::new(AtomicBool::new(false));
        let mut handler: Box<dyn FnMut(Request) -> std::io::Result<Vec<u8>> + Send> = match name {
            #[cfg(feature = "inline-sqlite")]
            "sqlite" => Box::new(louvre_sqlite::embedded(_data, stop.clone())),
            #[cfg(feature = "inline-regex")]
            "regex" => Box::new(louvre_regex::embedded()),
            _ => return Err("unsupported in-process worker".into()),
        };
        let (send, inbox) = mpsc::channel::<Vec<u8>>();
        let (reply, recv) = mpsc::sync_channel(1);
        let cancelled = stop.clone();
        std::thread::Builder::new()
            .name(format!("louvre-{name}"))
            .spawn(move || {
                while let Ok(bytes) = inbox.recv() {
                    let mut input = bytes.as_slice();
                    while !input.is_empty() && !cancelled.load(Ordering::Relaxed) {
                        let result = (|| -> Result<Response> {
                            let req = louvre_native::read_frame(&mut input)?
                                .ok_or("missing embedded RPC frame")?;
                            let encoded = handler(serde_json::from_slice(&req)?)?;
                            Ok(serde_json::from_slice(&encoded)?)
                        })()
                        .map_err(|e| e.to_string());
                        let failed = result.is_err();
                        if reply.send(result).is_err() || failed {
                            return;
                        }
                    }
                }
            })?;
        Ok(Self {
            child: None,
            stop: Some(stop),
            _private: private,
            send,
            recv,
            next: 0,
        })
    }

    pub(super) fn encode(&self, calls: Vec<Call>) -> Result<Vec<u8>> {
        let mut data = Vec::new();
        for (index, call) in calls.into_iter().enumerate() {
            let id = self
                .next
                .checked_add(index as u64 + 1)
                .ok_or("worker ID overflow")?;
            data.extend(louvre_native::frame(&Request {
                protocol: PROTOCOL,
                id,
                method: call.method,
                params: call.params,
            })?);
            if data.len() > MAX_FRAME {
                return Err("native batch exceeds 1 MiB".into());
            }
        }
        Ok(data)
    }

    pub(super) fn exchange(
        &mut self,
        bytes: Vec<u8>,
        count: usize,
        token: Option<&Cancellation>,
    ) -> Result<Vec<Outcome>> {
        self.send.send(bytes).map_err(|_| "worker is unavailable")?;
        let start = Instant::now();
        let mut out = Vec::with_capacity(count);
        // JSON array delimiters cost two bytes and there are count-1 commas.
        let mut remaining = MAX_FRAME - 1;
        while out.len() < count {
            if token.is_some_and(Cancellation::is_cancelled) {
                return Err("native task cancelled".into());
            }
            if start.elapsed() >= TIMEOUT {
                return Err("native request timed out".into());
            }
            match self.recv.recv_timeout(Duration::from_millis(25)) {
                Ok(response) => {
                    let response = response?;
                    self.next += 1;
                    if response.protocol != PROTOCOL || response.id != self.next {
                        return Err("native protocol or id mismatch".into());
                    }
                    if count > 1 {
                        remaining = remaining
                            .checked_sub(serde_json::to_vec(&response.outcome)?.len() + 1)
                            .ok_or("native batch result exceeds 1 MiB")?;
                    }
                    out.push(response.outcome);
                }
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(_) => return Err("native worker disconnected".into()),
            }
        }
        Ok(out)
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        #[cfg(any(feature = "inline-sqlite", feature = "inline-regex"))]
        if let Some(stop) = &self.stop {
            stop.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        if let Some(child) = &mut self.child {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}
