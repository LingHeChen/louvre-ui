use super::{Host, Result, Value, error, json, string};
use chrono::{Local, TimeZone, Utc};
use std::{
    io::Write,
    path::{Component, Path, PathBuf},
};

fn path_op(arg: Value) -> Result<Value> {
    let op = string(&arg, "op")?;
    if op == "join" {
        let mut out = PathBuf::new();
        for part in arg["parts"]
            .as_array()
            .ok_or("path.join requires strings")?
        {
            out.push(part.as_str().ok_or("path.join requires strings")?);
        }
        return Ok(out.to_string_lossy().into_owned().into());
    }
    let path = Path::new(string(&arg, "path")?);
    let value = match op {
        "basename" => path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned(),
        "dirname" => path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .or_else(|| path.has_root().then_some(path))
            .unwrap_or_else(|| Path::new("."))
            .to_string_lossy()
            .into_owned(),
        "stem" => path
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned(),
        "extname" => path
            .extension()
            .map(|v| format!(".{}", v.to_string_lossy()))
            .unwrap_or_default(),
        "isAbsolute" => return Ok(path.is_absolute().into()),
        "normalize" => {
            let mut out = PathBuf::new();
            for c in path.components() {
                match c {
                    Component::CurDir => {}
                    Component::ParentDir if out.file_name().is_some() => {
                        out.pop();
                    }
                    Component::ParentDir if out.has_root() => {}
                    _ => out.push(c.as_os_str()),
                }
            }
            if out.as_os_str().is_empty() {
                ".".to_string()
            } else {
                out.to_string_lossy().into_owned()
            }
        }
        _ => return Err("unknown path operation".into()),
    };
    Ok(value.into())
}

fn date(arg: Value) -> Result<Value> {
    let ms = arg["ms"]
        .as_i64()
        .unwrap_or_else(|| Utc::now().timestamp_millis());
    let date = Utc
        .timestamp_millis_opt(ms)
        .single()
        .ok_or("invalid timestamp")?;
    match string(&arg, "op")? {
        "now" => Ok(ms.into()),
        "parse" => Ok(
            chrono::DateTime::parse_from_rfc3339(string(&arg, "value")?)?
                .timestamp_millis()
                .into(),
        ),
        "iso" => Ok(date
            .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
            .into()),
        "format" => {
            let format = string(&arg, "format")?;
            if format.len() > 1024
                || chrono::format::StrftimeItems::new(format)
                    .any(|part| matches!(part, chrono::format::Item::Error))
            {
                return Err("invalid date format".into());
            }
            Ok(if arg["utc"].as_bool() == Some(true) {
                date.format(format).to_string()
            } else {
                date.with_timezone(&Local).format(format).to_string()
            }
            .into())
        }
        _ => Err("unknown time operation".into()),
    }
}

pub fn install(host: &mut Host) -> Result<()> {
    if cfg!(louvre_cap = "path") {
        host.register("std.path", |arg| path_op(arg).map_err(error))?;
    }
    if cfg!(louvre_cap = "time") {
        host.register("std.time", |arg| date(arg).map_err(error))?;
        let epoch = std::time::Instant::now();
        host.register("std.clock", move |_: ()| {
            Ok(epoch.elapsed().as_secs_f64() * 1000.)
        })?;
    }
    if cfg!(louvre_cap = "log") {
        host.register_action("std.log", |(level, text): (String, String)| {
            if !matches!(level.as_str(), "debug" | "info" | "warn" | "error") || text.len() > 16384
            {
                return Err(error("invalid log level or message over 16 KiB"));
            }
            Ok(move || {
                let _ = writeln!(
                    std::io::stderr(),
                    "{} [{level}] {text}",
                    Utc::now().to_rfc3339()
                );
            })
        })?;
    }
    if cfg!(louvre_cap = "system") {
        host.register("std.system", |_: ()| {
        let mut s = sysinfo::System::new();
        s.refresh_memory();
        s.refresh_cpu_list(sysinfo::CpuRefreshKind::new());
        Ok(
            json!({"os":sysinfo::System::name().unwrap_or_else(||std::env::consts::OS.into()),"version":sysinfo::System::os_version().unwrap_or_default(),
            "arch":std::env::consts::ARCH,
            "cpuCount":s.cpus().len(),"cpu":s.cpus().first().map(|cpu|cpu.brand()).unwrap_or_default(),
            "totalMemory":s.total_memory(),"availableMemory":s.available_memory()}),
        )
    })?;
    }
    Ok(())
}
