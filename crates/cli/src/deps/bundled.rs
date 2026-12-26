//! The portable source catalog is identical on every OS. Prebuilt worker
//! binaries live in the CLI for its target and share its distribution trust.
use super::{
    Result,
    archive::{Archive, Metadata, Native},
};
use std::collections::BTreeMap;

pub(crate) fn worker(name: &str) -> Result<&'static [u8]> {
    match name {
        "sqlite" => Ok(include_bytes!(concat!(env!("OUT_DIR"), "/sqlite.z"))),
        "regex" => Ok(include_bytes!(concat!(env!("OUT_DIR"), "/regex.z"))),
        _ => Err(format!("unknown built-in worker {name}").into()),
    }
}

pub(crate) fn is_service(name: &str) -> bool {
    matches!(name, "http" | "ws" | "tcp" | "udp" | "sse" | "tray")
}

pub fn package(name: &str) -> Result<Archive> {
    const LICENSE: &str = include_str!("../../../../LICENSE");
    let (version, source, license, types, methods): (&str, &str, &str, Option<&str>, &[&str]) =
        match name {
            "tray" => (
                "1.0.0",
                include_str!("../../../../extensions/tray/index.luau"),
                LICENSE,
                Some(include_str!("../../../../extensions/tray/types.luau")),
                &["create", "remove"],
            ),
            "http" => (
                "1.0.0",
                include_str!("../../../../extensions/http/index.luau"),
                LICENSE,
                Some(include_str!("../../../../extensions/http/types.luau")),
                &["request"],
            ),
            "ws" | "tcp" | "udp" | "sse" => (
                "1.0.0",
                match name {
                    "ws" => r#"return require("./stream")("ws")"#,
                    "udp" => r#"return require("./stream")("udp")"#,
                    "sse" => r#"return require("./stream")("sse")"#,
                    _ => r#"return require("./stream")("tcp")"#,
                },
                LICENSE,
                Some(match name {
                    "sse" => include_str!("../../../../extensions/streams/sse.luau"),
                    _ => include_str!("../../../../extensions/streams/types.luau"),
                }),
                &["connect", "receive", "send", "close"],
            ),
            "json" => (
                "0.1.2",
                include_str!("../../../../packages/json/src/json.lua"),
                include_str!("../../../../packages/json/LICENSE"),
                Some(include_str!("../../../../packages/json/types.luau")),
                &[],
            ),
            "classic" => (
                "1.0.0",
                include_str!("../../../../packages/classic/src/classic.lua"),
                include_str!("../../../../packages/classic/LICENSE"),
                Some(include_str!("../../../../packages/classic/types.luau")),
                &[],
            ),
            "sqlite" => (
                "1.0.0",
                include_str!("../../../../extensions/sqlite/index.luau"),
                LICENSE,
                None,
                &["open", "execute", "query", "close"],
            ),
            "regex" => (
                "1.0.0",
                include_str!("../../../../extensions/regex/index.luau"),
                LICENSE,
                None,
                &["is_match", "find"],
            ),
            _ => {
                return Err(format!(
                    "unknown package {name:?}, specify --github, --path or --registry"
                )
                .into());
            }
        };
    let entry = "src/index.luau".to_owned();
    let mut files = BTreeMap::from([(entry.clone(), source.into())]);
    if matches!(name, "ws" | "tcp" | "udp" | "sse") {
        files.insert(
            "src/stream.luau".to_owned(),
            include_str!("../../../../extensions/streams/stream.luau").to_owned(),
        );
    }
    Ok(Archive {
        format: 1,
        manifest: Metadata {
            name: name.into(),
            version: version.into(),
            entry: entry.clone(),
            dependencies: BTreeMap::new(),
            native: (!methods.is_empty()).then(|| Native {
                protocol: louvre_native::PROTOCOL,
                methods: methods.iter().map(|s| s.to_string()).collect(),
                binaries: BTreeMap::new(),
            }),
        },
        license: license.into(),
        types: types.map(Into::into),
        files,
        executables: BTreeMap::new(),
    })
}
