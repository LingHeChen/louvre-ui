//! A lazy, per-application native worker pool. Child executables never run
//! during installation. No shell, search path, or project-selected arguments.
use crate::{Result, deps};
use base64::{Engine, engine::general_purpose::STANDARD as B64};
use flate2::read::ZlibDecoder;
use louvre_native::{Outcome, PROTOCOL, Request, Response};
use louvre_ui::{Cancellation, Error, Host};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{BufReader, Read, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex, RwLock, mpsc},
    time::{Duration, Instant},
};

const MAX_BINARY: usize = 16 * 1024 * 1024;
const TIMEOUT: Duration = Duration::from_secs(5);

pub fn home() -> Result<PathBuf> {
    if let Some(dir) = std::env::var_os("LOUVRE_HOME") {
        let dir = PathBuf::from(dir);
        if !dir.is_absolute() {
            return Err("LOUVRE_HOME must be absolute".into());
        }
        return Ok(dir);
    }
    Ok(std::env::home_dir()
        .ok_or("no home directory for native state")?
        .join(".louvre-ui"))
}

pub(crate) fn approved(file: &Path) -> bool {
    let Some(sha) = file.file_name().and_then(|v| v.to_str()) else {
        return false;
    };
    file.parent()
        .is_some_and(|dir| crate::project::directory(dir).is_ok())
        && crate::project::read(file, 128).ok().as_deref() == Some(sha)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Program {
    Bundled(String),
    Service(String),
    External(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Image {
    pub program: Program,
    pub methods: BTreeSet<String>,
    /// Development consent is local to the machine. Packaged applications
    /// are themselves the distribution/trust unit, with no host paths.
    #[serde(skip)]
    pub approval: Option<PathBuf>,
}
pub type Images = BTreeMap<String, Image>;

impl Image {
    fn allowed(&self) -> bool {
        self.approval.as_deref().is_none_or(approved)
    }
    /// Standalone templates omit all worker binaries. Include only the
    /// workers selected by the resolved manifest and its lockfile.
    #[cfg(feature = "desktop")]
    pub(crate) fn deploy(&self) -> Result<Self> {
        let mut image = self.clone();
        if cfg!(louvre_runners) && matches!(self.program, Program::Bundled(_)) {
            image.program = Program::External(B64.encode(self.binary()?));
        }
        image.approval = None;
        Ok(image)
    }
    fn binary(&self) -> Result<Vec<u8>> {
        let bytes = match &self.program {
            Program::Bundled(name) => {
                let mut bytes = vec![];
                let z = deps::bundled::worker(name)?;
                ZlibDecoder::new(z)
                    .take(MAX_BINARY as u64 + 1)
                    .read_to_end(&mut bytes)?;
                bytes
            }
            Program::Service(_) => {
                return Err("this service uses its installed Luau interface".into());
            }
            Program::External(b64) => B64.decode(b64)?,
        };
        if bytes.is_empty() || bytes.len() > MAX_BINARY {
            return Err("invalid extension executable size".into());
        }
        Ok(bytes)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Invocation {
    package: String,
    method: String,
    #[serde(default)]
    params: Value,
}

struct Worker {
    child: Child,
    _private: tempfile::TempDir,
    send: mpsc::Sender<Vec<u8>>,
    recv: mpsc::Receiver<std::result::Result<Response, String>>,
    next: u64,
}

/// A concurrent fork can briefly inherit a writable descriptor for a
/// freshly extracted executable, even when close-on-exec is set. Retry
/// ETXTBSY only: a failed spawn has not delivered a request to any worker.
fn spawn_worker<T>(mut spawn: impl FnMut() -> std::io::Result<T>) -> std::io::Result<T> {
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
    fn start(image: &Image, persistent: Option<&PathBuf>) -> Result<Self> {
        let private = tempfile::Builder::new().prefix("louvre-rpc-").tempdir()?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(private.path(), fs::Permissions::from_mode(0o700))?;
        }
        let file = private.path().join(if cfg!(windows) {
            "worker.exe"
        } else {
            "worker"
        });
        fs::write(&file, image.binary()?)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&file, fs::Permissions::from_mode(0o700))?;
        }
        let data = persistent
            .cloned()
            .unwrap_or_else(|| private.path().join("data"));
        fs::create_dir_all(&data)?;
        crate::project::directory(&data)?;
        let mut cmd = Command::new(file);
        cmd.current_dir(private.path())
            .env_clear()
            .env("LOUVRE_DATA_DIR", data)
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
        let mut child = spawn_worker(|| cmd.spawn())?;
        let mut stdin = child.stdin.take().expect("piped worker input");
        let mut stdout = BufReader::new(child.stdout.take().expect("piped worker output"));
        let (send, inbox) = mpsc::channel::<Vec<u8>>();
        let (reply, recv) = mpsc::sync_channel(1);
        let worker = Self {
            child,
            _private: private,
            send,
            recv,
            next: 0,
        };
        // Both write and read may block. Apply one deadline to the entire exchange.
        std::thread::Builder::new()
            .name("louvre-rpc".into())
            .spawn(move || {
                while let Ok(bytes) = inbox.recv() {
                    let result = (|| -> Result<Response> {
                        stdin.write_all(&bytes)?;
                        stdin.flush()?;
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
    fn rpc(&mut self, call: Invocation, token: Option<&Cancellation>) -> Result<Outcome> {
        self.next += 1;
        let bytes = louvre_native::frame(&Request {
            protocol: PROTOCOL,
            id: self.next,
            method: call.method,
            params: call.params,
        })?;
        self.send.send(bytes).map_err(|_| "worker is unavailable")?;
        let start = Instant::now();
        loop {
            if token.is_some_and(Cancellation::is_cancelled) {
                return Err("native task cancelled".into());
            }
            if start.elapsed() >= TIMEOUT {
                return Err("native request timed out".into());
            }
            match self.recv.recv_timeout(Duration::from_millis(25)) {
                Ok(response) => {
                    let response = response?;
                    if response.protocol != PROTOCOL || response.id != self.next {
                        return Err("native protocol or id mismatch".into());
                    }
                    return Ok(response.outcome);
                }
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(_) => return Err("native worker disconnected".into()),
            }
        }
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

struct Client {
    image: Image,
    worker: Mutex<Option<Worker>>,
    data: Option<PathBuf>,
}
impl Client {
    fn call(&self, call: Invocation, token: Option<&Cancellation>) -> Result<Value> {
        if !self.image.methods.contains(&call.method) {
            return Err(format!("method {:?} is not declared", call.method).into());
        }
        let mut slot = self
            .worker
            .lock()
            .map_err(|_| "native worker lock poisoned")?;
        if token.is_some_and(Cancellation::is_cancelled) {
            return Err("native task cancelled".into());
        }
        if !self.image.allowed() {
            *slot = None;
            return Err("native approval was revoked".into());
        }
        if slot.is_none() {
            *slot = Some(Worker::start(&self.image, self.data.as_ref())?);
        }
        match slot.as_mut().expect("started").rpc(call, token) {
            Ok(Outcome::Ok(value)) => Ok(value),
            Ok(Outcome::Error(error)) => Err(error.into()),
            Err(error) => {
                *slot = None;
                Err(error)
            }
        }
    }
}

#[derive(Clone, Default)]
pub struct Pool {
    #[cfg(feature = "desktop")]
    pub(crate) desktop: Option<louvre_gpui::DesktopHandle>,
    clients: Arc<RwLock<BTreeMap<String, Arc<Client>>>>,
    data: Option<PathBuf>,
}
impl Pool {
    #[cfg(test)]
    pub(crate) fn for_test(dir: &Path) -> Self {
        Self {
            data: Some(dir.into()),
            ..Self::default()
        }
    }
    pub(crate) fn has_service(&self, name: &str) -> bool {
        self.clients
            .read()
            .expect("client registry")
            .get(name)
            .is_some_and(|client| {
                matches!(&client.image.program,Program::Service(service) if service==name)
                    && client.image.allowed()
            })
    }

    pub(crate) fn data_dir(&self) -> Option<&Path> {
        self.data.as_deref()
    }
    #[cfg(feature = "desktop")]
    pub fn with_desktop(mut self, handle: louvre_gpui::DesktopHandle) -> Self {
        self.desktop = Some(handle);
        self
    }
    #[cfg(feature = "desktop")]
    pub fn persistent(id: &str) -> Result<Self> {
        use sha2::{Digest, Sha256};
        let name = format!("{:x}", Sha256::digest(id.as_bytes()));
        Ok(Self {
            data: Some(home()?.join("data").join(name)),
            ..Self::default()
        })
    }

    #[cfg(feature = "desktop")]
    pub fn retire_revoked(&self) {
        self.clients
            .write()
            .expect("client registry")
            .retain(|_, c| c.image.allowed());
    }

    /// Unchanged dependencies keep connections across ordinary Luau edits.
    /// A failed edit restores the old client set without replaying RPC calls.
    pub fn stage<T, E>(
        &self,
        images: &Images,
        apply: impl FnOnce() -> std::result::Result<T, E>,
    ) -> std::result::Result<T, E> {
        let previous = {
            let mut current = self.clients.write().expect("client registry");
            let fresh = images
                .iter()
                .map(|(name, image)| {
                    let old = current.get(name).filter(|c| c.image == *image).cloned();
                    let data = self.data.as_ref().map(|d| d.join(name));
                    let client = old.unwrap_or_else(|| {
                        Arc::new(Client {
                            image: image.clone(),
                            worker: Mutex::new(None),
                            data,
                        })
                    });
                    (name.clone(), client)
                })
                .collect();
            std::mem::replace(&mut *current, fresh)
        };
        let result = apply();
        if result.is_err() {
            *self.clients.write().expect("client registry") = previous;
        }
        result
    }

    fn invoke(
        &self,
        request: Invocation,
        token: Option<&Cancellation>,
    ) -> louvre_ui::Result<Value> {
        let op = format!("{}.{}", request.package, request.method);
        let client = self
            .clients
            .read()
            .expect("client registry")
            .get(&request.package)
            .cloned()
            .ok_or_else(|| Error::new(format!("no installed native capability for {op}")))?;
        client
            .call(request, token)
            .map_err(|e| Error::new(format!("native {op}: {e}")))
    }
    pub fn bind(&self, mut host: Host) -> louvre_ui::Result<Host> {
        let sync = self.clone();
        host.register("native.call", move |input: Invocation| {
            sync.invoke(input, None)
        })?;
        let background = self.clone();
        host.register_task("native.task", move |input: Invocation, token| {
            background.invoke(input, Some(&token))
        })?;
        Ok(host)
    }
}
#[cfg(all(test, any(unix, louvre_workers)))]
mod tests;
