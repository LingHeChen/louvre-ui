//! Shared network executor for verified stock packages. Origins are checked
//! before DNS or proxy resolution. Every stream also holds an owner lease.
#[cfg(any(feature = "net-http", feature = "net-sse", feature = "net-ws"))]
mod http;
#[cfg(louvre_streams)]
mod sockets;
#[cfg(feature = "net-sse")]
mod sse;

use super::json;
use super::{Host, Pool, Result, Settings, Value, error, files::Storage, string};
#[cfg(any(
    feature = "net-http",
    feature = "net-tcp",
    feature = "net-udp",
    feature = "net-ws"
))]
use base64::{Engine, engine::general_purpose::STANDARD as B64};
use louvre_ui::{Cancellation, Completion};
use std::{
    collections::BTreeSet,
    sync::{Arc, OnceLock},
    time::Duration,
};
#[cfg(louvre_streams)]
use std::{collections::HashMap, sync::Mutex};
use tokio::runtime::Runtime;
#[cfg(louvre_streams)]
use tokio::sync::watch;
use url::Url;

#[cfg(feature = "net-http")]
const MAX: usize = 8 * 1024 * 1024;
#[cfg(louvre_streams)]
const FRAME: usize = 1024 * 1024;

type Origin = (String, String, u16);
fn origin(url: &Url) -> Result<Origin> {
    if !url.username().is_empty() || url.password().is_some() || url.fragment().is_some() {
        return Err("credentials and fragments are not allowed in endpoints".into());
    }
    let host = url.host_str().ok_or("missing network host")?;
    let port = url
        .port_or_known_default()
        .filter(|p| *p != 0)
        .ok_or("specify a valid port")?;
    Ok((url.scheme().to_owned(), host.to_ascii_lowercase(), port))
}
fn validate(url: &Url, schemes: &[&str], exact: bool) -> Result<Origin> {
    if !schemes.contains(&url.scheme())
        || (exact && (!matches!(url.path(), "" | "/") || url.query().is_some()))
    {
        return Err("expected a supported network origin with no extra paths or query".into());
    }
    origin(url)
}
fn grants(config: &Settings) -> Result<BTreeSet<Origin>> {
    config
        .permissions
        .network
        .iter()
        .map(|s| {
            validate(
                &Url::parse(s)?,
                &[
                    "http", "https", "ws", "wss", "tcp", "udp", "socks5", "socks5h",
                ],
                true,
            )
        })
        .collect()
}

#[cfg(louvre_streams)]
struct Slot {
    closed: watch::Sender<bool>,
    socket: OnceLock<sockets::Socket>,
}
#[cfg(louvre_streams)]
#[derive(Default)]
struct Streams(Mutex<HashMap<String, Arc<Slot>>>);
#[cfg(louvre_streams)]
struct Lease(Arc<Streams>, String, Arc<Slot>);
#[cfg(louvre_streams)]
impl Drop for Lease {
    fn drop(&mut self) {
        let mut streams = self.0.0.lock().expect("streams");
        if streams
            .get(&self.1)
            .is_some_and(|v| Arc::ptr_eq(v, &self.2))
        {
            streams.remove(&self.1);
        }
        self.2.closed.send_replace(true);
    }
}
#[cfg(louvre_streams)]
impl Streams {
    fn lease(self: &Arc<Self>, id: String) -> Lease {
        let slot = Arc::new(Slot {
            closed: watch::channel(false).0,
            socket: OnceLock::new(),
        });
        if let Some(old) = self
            .0
            .lock()
            .expect("streams")
            .insert(id.clone(), slot.clone())
        {
            old.closed.send_replace(true);
        }
        Lease(self.clone(), id, slot)
    }
}

struct Network {
    allowed: BTreeSet<Origin>,
    pool: Pool,
    live: bool,
    #[cfg(feature = "net-http")]
    files: Arc<Storage>,
    #[cfg(louvre_streams)]
    streams: Arc<Streams>,
    #[cfg(any(feature = "net-http", feature = "net-sse"))]
    client: OnceLock<reqwest::Client>,
}

impl Network {
    fn endpoint(&self, text: &str, schemes: &[&str], exact: bool) -> Result<Url> {
        let url = Url::parse(text)?;
        let target = validate(&url, schemes, exact)?;
        if !self.allowed.contains(&target) {
            return Err(format!(
                "network permission denied for {}://{}:{}",
                target.0, target.1, target.2
            )
            .into());
        }
        Ok(url)
    }

    async fn run(
        &self,
        req: Value,
        token: Cancellation,
        deadline: std::time::Instant,
    ) -> Result<Value> {
        #[cfg(not(feature = "net-http"))]
        let _ = (token, deadline);
        let service = string(&req, "service")?;
        if !self.live {
            return Err("network unavailable during preview".into());
        }
        if !self.pool.has_service(service) {
            return Err(format!("install with louvre add {service} --native").into());
        }
        match service {
            #[cfg(feature = "net-http")]
            "http" => self.http(&req, token, deadline).await,
            #[cfg(louvre_streams)]
            "ws" | "tcp" | "udp" | "sse" => {
                let id = string(&req, "id")?;
                let slot = self
                    .streams
                    .0
                    .lock()
                    .expect("streams")
                    .get(id)
                    .cloned()
                    .ok_or("connection closed or missing lease")?;
                let mut closed = slot.closed.subscribe();
                tokio::select! {
                    biased;
                    _=closed.wait_for(|v| *v)=>Err("connection closed".into()),
                    result=self.stream(&req,&slot,service)=>result,
                }
            }
            _ => Err("unsupported service".into()),
        }
    }
}
fn start(net: Arc<Network>, req: Value, token: Cancellation, done: Completion) {
    static EXECUTOR: OnceLock<std::result::Result<Runtime, String>> = OnceLock::new();
    let rt = EXECUTOR.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("louvre-io")
            .enable_all()
            .build()
            .map_err(|e| e.to_string())
    });
    let rt = match rt {
        Ok(rt) => rt,
        Err(e) => return done.finish(Err(error(e))),
    };
    rt.spawn(async move {
        let timeout = match req.get("timeout") {
            None => 30000,
            Some(v) => v.as_u64().unwrap_or(0),
        };
        if !(1..=3600000).contains(&timeout) {
            done.finish(Err(error("timeout must be between 1 and 3600000 ms")));
            return;
        }
        let deadline = std::time::Instant::now() + Duration::from_millis(timeout);
        let result = tokio::select! {
            biased;
            _=token.cancelled()=>Err("network request cancelled".into()),
            result=tokio::time::timeout_at(deadline.into(),net.run(req, token.clone(), deadline))=>
                result.unwrap_or_else(|_|Err("network request timed out".into()))
        };
        done.finish(result.map_err(error))
    });
}

pub fn install(
    host: &mut Host,
    cfg: &Settings,
    pool: &Pool,
    files: Arc<Storage>,
    live: bool,
) -> Result<()> {
    #[cfg(not(feature = "net-http"))]
    let _ = files;
    #[cfg(louvre_streams)]
    let streams = Arc::new(Streams::default());
    let net = Arc::new(Network {
        allowed: grants(cfg)?,
        pool: pool.clone(),
        #[cfg(feature = "net-http")]
        files,
        live,
        #[cfg(louvre_streams)]
        streams: streams.clone(),
        #[cfg(any(feature = "net-http", feature = "net-sse"))]
        client: OnceLock::new(),
    });
    #[cfg(louvre_streams)]
    host.register_resource("std.connection", move |id: String| {
        uuid::Uuid::parse_str(&id).map_err(error)?;
        let streams = streams.clone();
        Ok(move || streams.lease(id))
    })?;
    host.register_deferred("std.net", move |req, token, done| {
        start(net.clone(), req, token, done)
    })?;
    #[cfg(feature = "net-http")]
    host.register("std.json.decode", |text: String| {
        serde_json::from_str::<Value>(&text).map_err(error)
    })?;
    Ok(())
}

#[cfg(all(test, feature = "network"))]
mod tests;
