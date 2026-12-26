//! A lazy, per-application native worker pool. Child executables never run
//! during installation. No shell, search path, or project-selected arguments.
mod executable;
use crate::{Result, deps};
use base64::{Engine, engine::general_purpose::STANDARD as B64};
use flate2::read::ZlibDecoder;
use louvre_native::Outcome;
use louvre_ui::{Cancellation, Error, Host};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    io::Read,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, RwLock},
    time::Duration,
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
    /// One linked executable, separate worker process and protocol per package.
    Linked(String),
    /// Explicitly requested, built into a custom runner. No external ABI.
    InProcess(String),
    /// A one-hop payload reference. Resolved before a pool sees the image.
    Shared(String),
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
    /// Select the deployment form without reading any built-in executable.
    #[cfg(feature = "desktop")]
    pub(crate) fn deploy(&self, linked: Option<&str>, shared: Option<&String>) -> Self {
        let mut image = self.clone();
        if let Some(target) = shared {
            image.program = Program::Shared(target.clone());
        } else if let Some(name) = linked {
            image.program = Program::Linked(name.to_owned());
        }
        image.approval = None;
        image
    }
    /// Standalone templates omit workers. Expand only while writing real
    /// payload bytes, not when returning a cached measurement.
    #[cfg(feature = "desktop")]
    pub(crate) fn materialize(&mut self, cache: &crate::optimize::BuildCache) -> Result<()> {
        if cfg!(louvre_runners)
            && let Program::Bundled(name) = &self.program
        {
            self.program = Program::External(cache.worker(deps::bundled::worker(name)?, || {
                Ok(B64.encode(self.binary()?))
            })?);
        }
        Ok(())
    }
    pub(crate) fn worker_bytes(&self) -> Result<usize> {
        if let Program::Bundled(name) = &self.program {
            // Even a dropped package is counted in the "before" column.
            // Counting it must not decompress an executable.
            let bytes: usize = match name.as_str() {
                "regex" => env!("LOUVRE_REGEX_BYTES"),
                "sqlite" => env!("LOUVRE_SQLITE_BYTES"),
                _ => return Err(format!("unknown bundled worker {name}").into()),
            }
            .parse()?;
            if !(1..=MAX_BINARY).contains(&bytes) {
                return Err("invalid built-in worker size".into());
            }
            return Ok(bytes);
        }
        if matches!(
            self.program,
            Program::Service(_) | Program::Linked(_) | Program::InProcess(_)
        ) {
            Ok(0)
        } else {
            Ok(self.binary()?.len())
        }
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
            Program::Shared(_) => return Err("unresolved shared worker".into()),
            Program::Linked(_) | Program::InProcess(_) => {
                return Err("linked worker has no standalone binary".into());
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

mod transport;
use transport::Worker;

#[cfg(feature = "desktop")]
pub(crate) fn inline_available(name: &str) -> bool {
    (name == "sqlite" && cfg!(feature = "inline-sqlite"))
        || (name == "regex" && cfg!(feature = "inline-regex"))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Warm {
    package: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Batch {
    package: String,
    calls: Vec<Call>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Call {
    method: String,
    #[serde(default)]
    params: Value,
}

struct Client {
    image: Image,
    worker: Mutex<Option<Worker>>,
    data: Option<PathBuf>,
}
impl Client {
    fn start(
        &self,
        token: Option<&Cancellation>,
    ) -> Result<std::sync::MutexGuard<'_, Option<Worker>>> {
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
        Ok(slot)
    }
    fn batch(&self, calls: Vec<Call>, token: Option<&Cancellation>) -> Result<Vec<Outcome>> {
        if !(1..=64).contains(&calls.len()) {
            return Err("native batch requires 1..64 calls".into());
        }
        for call in &calls {
            if !self.image.methods.contains(&call.method) {
                return Err(format!("method {:?} is not declared", call.method).into());
            }
        }
        let mut slot = self.start(token)?;
        let worker = slot.as_mut().expect("started");
        let count = calls.len();
        let bytes = worker.encode(calls)?;
        if token.is_some_and(Cancellation::is_cancelled) {
            return Err("native task cancelled".into());
        }
        if !self.image.allowed() {
            *slot = None;
            return Err("native approval was revoked".into());
        }
        match worker.exchange(bytes, count, token) {
            Ok(replies) => Ok(replies),
            Err(error) => {
                *slot = None;
                Err(error)
            }
        }
    }
    fn call(&self, call: Invocation, token: Option<&Cancellation>) -> Result<Value> {
        let mut out = self.batch(
            vec![Call {
                method: call.method,
                params: call.params,
            }],
            token,
        )?;
        match out.pop().expect("one response") {
            Outcome::Ok(value) => Ok(value),
            Outcome::Error(error) => Err(error.into()),
        }
    }
}

#[derive(Clone, Default)]
pub struct Pool {
    #[cfg(feature = "desktop")]
    pub(crate) desktop: Option<louvre_gpui::DesktopHandle>,
    clients: Arc<RwLock<BTreeMap<String, Arc<Client>>>>,
    data: Option<PathBuf>,
    json_inspection: bool,
}
impl Pool {
    pub(crate) fn for_json_inspection() -> Self {
        Self {
            json_inspection: true,
            ..Self::default()
        }
    }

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

    fn client(&self, name: &str) -> louvre_ui::Result<Arc<Client>> {
        self.clients
            .read()
            .expect("client registry")
            .get(name)
            .filter(|c| !matches!(c.image.program, Program::Service(_)))
            .cloned()
            .ok_or_else(|| Error::new(format!("no installed native capability for {name}")))
    }
    fn batch(
        &self,
        request: Batch,
        token: Option<&Cancellation>,
    ) -> louvre_ui::Result<Vec<Outcome>> {
        self.client(&request.package)?
            .batch(request.calls, token)
            .map_err(|e| Error::new(format!("native batch {}: {e}", request.package)))
    }

    fn invoke(
        &self,
        request: Invocation,
        token: Option<&Cancellation>,
    ) -> louvre_ui::Result<Value> {
        let op = format!("{}.{}", request.package, request.method);
        self.client(&request.package)?
            .call(request, token)
            .map_err(|e| Error::new(format!("native {op}: {e}")))
    }
    pub fn bind(&self, mut host: Host) -> louvre_ui::Result<Host> {
        if self.json_inspection {
            host.redirect_print_to_stderr();
        }
        let sync = self.clone();
        host.register("native.call", move |input: Invocation| {
            sync.invoke(input, None)
        })?;
        let background = self.clone();
        host.register_task("native.task", move |input: Invocation, token| {
            background.invoke(input, Some(&token))
        })?;
        let batch = self.clone();
        host.register("native.batch", move |input: Batch| batch.batch(input, None))?;
        let background = self.clone();
        host.register_task("native.batchAsync", move |input: Batch, token| {
            background.batch(input, Some(&token))
        })?;
        let prewarm = self.clone();
        host.register_task("native.prewarm", move |input: Warm, token| {
            let client = prewarm.client(&input.package)?;
            drop(
                client
                    .start(Some(&token))
                    .map_err(|e| Error::new(e.to_string()))?,
            );
            Ok(true)
        })?;
        Ok(host)
    }
}
#[cfg(all(test, any(unix, louvre_workers)))]
mod tests;
