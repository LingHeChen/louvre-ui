//! The CLI standard library. Luau owns the user-facing interfaces. System
//! calls are implemented here and are only granted to the application host.
mod config;
mod data;
mod desktop;
mod files;
#[cfg(louvre_network)]
mod network;
mod process;
mod system;
use crate::{Result, native::Pool};
#[cfg(feature = "desktop")]
pub(crate) use config::DEV_FILES;
pub(crate) use config::{Environment, Permissions, Settings};
use louvre_ui::{Error, Host};
use serde_json::{Value, json};
use std::sync::Arc;

// mlua serializes JSON null as a truthy sentinel. Omit absent fields from
// typed SDK records, leaving JSON bodies, arrays and stored data untouched.
fn record(mut value: Value) -> Value {
    if let Some(fields) = value.as_object_mut() {
        fields.retain(|_, value| !value.is_null());
    }
    value
}

fn error(e: impl std::fmt::Display) -> Error {
    Error::new(e.to_string())
}

impl Settings {
    pub(crate) fn host(&self, pool: &Pool) -> Result<Host> {
        configure(pool.bind(crate::Project::host()?)?, self, pool)
    }
}

pub(crate) fn library_sources() -> &'static [(&'static str, &'static str)] {
    macro_rules! collect {
        ($($name:literal),+ $(,)?) => {
            &[$(($name,include_str!(concat!("luau/",$name,".luau")))),+]
        }
    }
    crate::optimize::caps::libraries!(collect)
}

pub(crate) fn configure(mut host: Host, settings: &Settings, pool: &Pool) -> Result<Host> {
    macro_rules! libraries {
        ($($name:literal),+ $(,)?)=> {
            $(if cfg!(louvre_cap = $name) {
                host.register_library($name, include_str!(concat!("luau/",$name,".luau")))?;
            })+
        }
    }
    crate::optimize::caps::libraries!(libraries);
    let live = pool.data_dir().is_some();
    if cfg!(louvre_cap = "env") {
        let env = settings.environment(live);
        host.register("std.env", move |_: ()| Ok(env.clone()))?;
    }
    if cfg!(louvre_cap = "app") {
        let app = json!({"name":settings.name,"version":settings.version,"identifier":settings.identifier,
        "louvreVersion":env!("CARGO_PKG_VERSION")});
        host.register("std.app", move |_: ()| Ok(app.clone()))?;
    }
    if cfg!(any(
        louvre_network,
        louvre_cap = "fs",
        louvre_cap = "dirs",
        louvre_cap = "store",
        louvre_cap = "process",
        louvre_cap = "app",
        louvre_cap = "notification",
        louvre_cap = "desktop"
    )) {
        let storage = Arc::new(files::Storage::new(settings, pool.data_dir())?);
        files::install(&mut host, storage.clone())?;
        #[cfg(louvre_network)]
        network::install(&mut host, settings, pool, storage.clone(), live)?;
        if cfg!(any(
            louvre_cap = "app",
            louvre_cap = "notification",
            louvre_cap = "desktop"
        )) {
            desktop::install(&mut host, settings, pool, storage.clone())?;
        }
        if cfg!(louvre_cap = "process") {
            process::install(&mut host, settings, storage, live)?;
        }
    }
    system::install(&mut host)?;
    data::install(&mut host)?;
    Ok(host)
}

fn string<'a>(data: &'a Value, name: &str) -> Result<&'a str> {
    data.get(name)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("expected {name} string").into())
}
#[cfg(test)]
mod tests;
