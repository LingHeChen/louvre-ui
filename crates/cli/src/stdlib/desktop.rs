//! Permission checks at the Rust boundary also cover direct host.task calls.
//! Headless consumers can load and type-check the same Luau modules without
//! creating OS objects or inheriting a live window.
use super::{Host, Permissions, Pool, Result, Settings, Value, error, files::Storage, string};
use std::sync::Arc;

fn check(permissions: &Permissions, req: &Value, pool: &Pool) -> Result<()> {
    let op = string(req, "op")?;
    let allowed = match op {
        "clipboard.read" | "clipboard.write" if cfg!(louvre_cap = "clipboard") => {
            permissions.clipboard
        }
        "dialog.open" | "dialog.directory" | "dialog.openMany" | "dialog.save"
        | "dialog.message" | "dialog.confirm"
            if cfg!(louvre_cap = "dialog") =>
        {
            permissions.dialog
        }
        "shell.url" | "shell.open" | "shell.reveal" if cfg!(louvre_cap = "shell") => {
            permissions.shell
        }
        "shortcut.register" if cfg!(louvre_cap = "shortcut") => {
            req["global"] != true || permissions.shortcut
        }
        "menu.set" | "menu.popup" | "menu.context" if cfg!(louvre_cap = "menu") => true,
        "screen.list" if cfg!(louvre_cap = "screen") => true,
        "system.theme" if cfg!(louvre_cap = "system") => true,
        "window.list" | "window.info" | "window.title" | "window.open" | "window.close"
        | "window.focus" | "window.post" | "window.minimize" | "window.maximize"
        | "window.fullscreen" | "window.resize"
            if cfg!(louvre_cap = "window") =>
        {
            true
        }
        "tray.create" if cfg!(louvre_cap = "tray") => permissions.tray && pool.has_service("tray"),
        _ => return Err("unknown desktop request".into()),
    };
    if !allowed {
        return Err(format!("permission denied for {op}").into());
    }
    if cfg!(louvre_cap = "shell") && op == "shell.url" {
        let url = url::Url::parse(string(req, "url")?)?;
        if !matches!(url.scheme(), "http" | "https")
            || url.host_str().is_none()
            || !url.username().is_empty()
            || url.password().is_some()
        {
            return Err("shell.openUrl requires an http(s) URL without credentials".into());
        }
    }
    if cfg!(louvre_cap = "window") && op == "window.open" {
        let path = string(req, "entry")?;
        if !path.starts_with("src/") || !path.ends_with(".luau") {
            return Err("window entry must be a project script under src/".into());
        }
    }
    Ok(())
}

#[cfg(feature = "desktop")]
fn prepare(
    call: &mut louvre_gpui::DesktopCall,
    pool: &Pool,
    cfg: &Settings,
    files: Arc<Storage>,
) -> Result<()> {
    let req = &mut call.request;
    let op = string(req, "op")?;
    match op {
        "window.open" if cfg!(louvre_cap = "window") => {
            let pool = pool.clone();
            let cfg = cfg.clone();
            let entry = string(req, "entry")?.to_owned();
            call.create = Some(Box::new(move |bundle, window| {
                let bundle = bundle.with_entry(&entry)?;
                let pool = pool.with_desktop(window);
                let host = cfg.host(&pool).map_err(error)?;
                host.load_bundle(bundle)
            }));
        }
        "window.post" => {
            req["from"] = pool.desktop.as_ref().ok_or("no window")?.window_id().into();
        }
        "shell.open" | "shell.reveal" if cfg!(louvre_cap = "shell") => {
            let path = files.shell_path(string(req, "path")?)?;
            if op == "shell.open"
                && path.extension().and_then(|s| s.to_str()).is_some_and(|s| {
                    matches!(
                        s.to_ascii_lowercase().as_str(),
                        "app"
                            | "com"
                            | "exe"
                            | "bat"
                            | "cmd"
                            | "ps1"
                            | "vbs"
                            | "lnk"
                            | "url"
                            | "desktop"
                            | "command"
                            | "sh"
                            | "msi"
                            | "scr"
                    )
                })
            {
                return Err("use process for executable files".into());
            }
            req["path"] = path.to_str().ok_or("expected a UTF-8 path")?.into();
        }
        "dialog.open" | "dialog.directory" | "dialog.openMany" | "dialog.save"
            if cfg!(louvre_cap = "dialog") =>
        {
            if op == "dialog.save" && req.get("directory").is_none() {
                req["directory"] = files.data.to_str().ok_or("expected a UTF-8 path")?.into();
            }
            call.grant = Some(Box::new(move |path, save| {
                files.grant(path, save).map_err(error)
            }));
        }
        _ => {}
    }
    Ok(())
}

#[cfg(feature = "desktop")]
fn battery() -> Result<Value> {
    let manager = starship_battery::Manager::new()?;
    let mut list = Vec::new();
    for item in manager.batteries()? {
        let b = item?;
        list.push(super::record(serde_json::json!({"state":b.state().to_string(),"percent":b.state_of_charge().value*100.,
            "secondsToEmpty":b.time_to_empty().map(|t|t.value),"secondsToFull":b.time_to_full().map(|t|t.value),
            "health":b.state_of_health().value*100.})))
    }
    Ok(Value::Array(list))
}

pub fn install(host: &mut Host, cfg: &Settings, pool: &Pool, files: Arc<Storage>) -> Result<()> {
    if cfg!(louvre_cap = "desktop") {
        host.register_event("std.desktop")?;
    }
    let cfg = cfg.clone();
    let pool = pool.clone();
    #[cfg(feature = "desktop")]
    if let Some(handle) = &pool.desktop {
        if cfg!(louvre_cap = "window") {
            let id = handle.window_id().to_owned();
            host.register("std.windowId", move |_: ()| Ok(id.clone()))?;
        }
        if cfg!(louvre_cap = "app") {
            let quit = handle.clone();
            host.register_action("std.quit", move |_: ()| {
                let handle = quit.clone();
                Ok(move || {
                    let _ = handle.quit();
                })
            })?;
        }
        if cfg!(louvre_cap = "desktop") {
            let lease = handle.clone();
            host.register_resource("std.binding", move |key: String| {
                uuid::Uuid::parse_str(&key).map_err(error)?;
                let lease = lease.clone();
                Ok(move || lease.lease(key))
            })?;
        }
        if cfg!(louvre_cap = "notification") {
            let notify = cfg.permissions.notification;
            let name = cfg.name.clone();
            host.register_task("std.notification", move |req: Value, token| {
                if !notify {
                    return Err(error("permission denied for notification"));
                }
                if token.is_cancelled() {
                    return Err(error("notification cancelled"));
                }
                let title = string(&req, "title").map_err(error)?;
                let body = req["body"].as_str().unwrap_or("");
                if title.len() > 512
                    || body.len() > 8192
                    || title.contains('\0')
                    || body.contains('\0')
                {
                    return Err(error("invalid notification text"));
                }
                notify_rust::Notification::new()
                    .appname(&name)
                    .summary(title)
                    .body(body)
                    .show()
                    .map_err(error)?;
                Ok(true)
            })?;
        }
        if cfg!(louvre_cap = "system") {
            host.register_task("std.battery", |_: (), _| battery().map_err(error))?;
        }
        if !cfg!(louvre_cap = "desktop") {
            return Ok(());
        }
        let handle = handle.clone();
        host.register_deferred("std.ui", move |req: Value, token, done| {
            let mut call = louvre_gpui::DesktopCall::new(req, token, done);
            match check(&cfg.permissions, &call.request, &pool)
                .and_then(|_| prepare(&mut call, &pool, &cfg, files.clone()))
            {
                Ok(()) => handle.request(call),
                Err(err) => call.done.finish(Err(error(err))),
            }
        })?;
        return Ok(());
    }
    let _ = files;
    if cfg!(louvre_cap = "window") {
        host.register("std.windowId", |_: ()| Ok("main"))?;
    }
    if cfg!(louvre_cap = "app") {
        host.register_action("std.quit", |_: ()| Ok(|| {}))?;
    }
    if cfg!(louvre_cap = "desktop") {
        host.register_resource("std.binding", |_: String| Ok(|| {}))?;
        host.register_deferred("std.ui", move |req: Value, _, done| {
            let err = check(&cfg.permissions, &req, &pool)
                .err()
                .map(error)
                .unwrap_or_else(|| error("desktop unavailable during preview"));
            done.finish(Err(err))
        })?;
    }
    for (name, enabled) in [
        ("std.notification", cfg!(louvre_cap = "notification")),
        ("std.battery", cfg!(louvre_cap = "system")),
    ] {
        if !enabled {
            continue;
        }
        host.register_deferred(name, |_: Value, _, done| {
            done.finish(Err(error("desktop unavailable during preview")))
        })?;
    }
    Ok(())
}
