//! Offline help uses the very same SDK and package definitions as check --types.
use crate::{Result, deps::bundled, project::SDK};

const OPTIONAL: &[&str] = &[
    "json", "regex", "sqlite", "http", "ws", "tcp", "udp", "sse", "tray",
];
fn builtins() -> impl Iterator<Item = (&'static str, &'static str)> {
    SDK.iter().filter_map(|(path, source)| {
        let name = path.strip_suffix(".luau")?;
        (!matches!(name, "globals" | "desktop")).then_some((name, *source))
    })
}

pub(crate) fn lookup(name: &str) -> Result<String> {
    if name == "stdlib" {
        let direct = builtins().map(|(k, _)| k).collect::<Vec<_>>().join(" ");
        return Ok(format!(
            "Louvre UI · Luau\n\nGlobal functions\n  async  await\n\nBuilt-in modules\n  {direct}\n\nOptional packages\n  {}  csv (registry)\n\nRun 'louvre-ui help NAME' for installation, permissions and API.\nExamples and guide in docs/STANDARD-LIBRARY.md",
            OPTIONAL.join(" ")
        ));
    }
    if matches!(name, "async" | "await") {
        return Ok("async(function() ... end) returns a Task. Only use await(task) inside async.\n\nlocal task = require(\"task\")\nasync(function()\n    await(task.sleep(250))\nend)".into());
    }
    let (install, types) = if let Some((_, source)) = builtins().find(|(k, _)| *k == name) {
        ("Built in".to_owned(), source.to_owned())
    } else if name == "csv" {
        (
            format!(
                "Verify the release and worker before installation.\nlouvre-ui add csv@1.0.0 --native --registry https://github.com/LingHeChen/louvre-ui/releases/download/v{}/registry.toml",
                env!("CARGO_PKG_VERSION")
            ),
            "csv.parse(text), csv.parseAsync(key, text, done), csv.encode(columns, rows)".into(),
        )
    } else if OPTIONAL.contains(&name) || name == "classic" {
        let pkg = bundled::package(name)?;
        let flag = if pkg.manifest.native.is_some() {
            " --native"
        } else {
            ""
        };
        let source = match name {
            "classic" => {
                "local Animal = classic:extend()\nlocal instance = Animal()\ninstance:is(Animal)"
                    .into()
            }
            "regex" => concat!(
                "regex.isMatch(pattern, text)\nregex.find(pattern, text)\n",
                "regex.findAsync(key, pattern, text, done)"
            )
            .into(),
            "sqlite" => concat!(
                "local db = sqlite.open(name)\ndb:execute(sql, bindings)\n",
                "db:query(sql, bindings)\ndb:queryAsync(key, sql, bindings, done)\n",
                "db:close()"
            )
            .into(),
            _ => pkg.types.ok_or("missing package type declaration")?,
        };
        (format!("louvre-ui add {name}{flag} --offline"), source)
    } else {
        return Err(format!(
            "unknown library {name:?}. Run 'louvre-ui help stdlib' to list modules."
        )
        .into());
    };
    let note = match name {
        "http" | "sse" => "[permissions]\nnetwork = [\"https://example.com\"]".into(),
        "tcp" | "udp" => format!("[permissions]\nnetwork = [\"{name}://127.0.0.1:7000\"]"),
        "ws" => "[permissions]\nnetwork = [\"wss://example.com\"]".into(),
        "dialog" | "clipboard" | "notification" | "shell" | "tray" => {
            format!("[permissions]\n{name} = true")
        }
        "shortcut" => "Global shortcuts require shortcut = true in [permissions].".into(),
        "env" => concat!(
            "Add [env] to louvre.toml to read project .env files.\n",
            "Only public keys are packaged. Use allow for OS variables."
        )
        .into(),
        "fs" | "dirs" => concat!(
            "Relative paths start in dirs.appData().\n",
            "Grant additional paths with a file picker or [permissions]."
        )
        .into(),
        "process" => "Grant absolute executable paths with process in [permissions].".into(),
        _ => String::new(),
    };
    let mut lines = vec![install];
    if !note.is_empty() {
        lines.push(note);
    }
    lines.push(format!("\nlocal {name} = require(\"{name}\")\n"));
    for line in types.lines().filter(|s| !s.starts_with("--")) {
        if line.starts_with("return (nil") {
            // Show the interface, omit the analyzer's dummy return value.
            if let Some(at) = line.find('{') {
                lines.push(format!("type API = {}", &line[at..]));
            }
        } else {
            lines.push(line.replace("require(\"./", "require(\"@sdk/"));
        }
    }
    Ok(lines.join("\n"))
}

#[test]
fn all_public_modules_have_offline_help() {
    let names = builtins()
        .map(|(k, _)| k)
        .chain(OPTIONAL.iter().copied())
        .chain(["csv"])
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(names.len(), 41);
    for name in names {
        assert!(
            lookup(name)
                .unwrap()
                .contains(&format!("require(\"{name}\")"))
        );
    }
    assert!(lookup("http").unwrap().contains("network ="));
    assert!(lookup("desktop").is_err());
    assert!(lookup("runtime").is_err());
}
