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

pub(crate) fn dependency_help(name: &str) -> Option<&'static str> {
    Some(match name {
        "cache" => {
            r#"louvre cache stats [--json]
louvre cache prune [--dry-run] [--max-mib N] [--json]
Inspect or remove only locally generated build, runner and worker files.
Prune removes the oldest entries first. Without --max-mib it selects all.
Application data, packages, grants and Cargo compiler trees are excluded.
LOUVRE_CACHE=off bypasses artifact reuse for diagnostics."#
        }
        "analyze" | "build" | "package" => {
            r#"louvre analyze [PATH] [--json] [--optimize=auto|none|size|speed]
louvre build [PATH] [-o OUTPUT] [--optimize=auto|none|size|speed]
  --name NAME  --asset PATH (repeatable)  --format native|app|dmg|exe|bin|web  --force
louvre build [PATH] --web [-o DIR] [--single-file] [--optimize=auto|none]
  --web, --format web and --target web export a static application.
  Default dist/web/index.html. Serve the directory over HTTP(S), including
  all generated files. --single-file writes dist/web.html for offline use.
  The browser runs Luau in a Web Worker, with local assets, no CDN or Rust.
  Set [web].entry to use a different entry point. See louvre help web.

auto  Follow static imports, remove unused plain closures, packages and
      workers, then choose a prebuilt runner. No Rust toolchain required.
none  Package every source and declared dependency for comparison.
size  Apply auto and compile a compact runtime using Rust/Cargo (opt-level=z).
speed Apply auto and optimize the Rust runtime for execution (opt-level=3).
      Both use full LTO and reuse matching native images.
      Requires the host platform's build tools. The first build may download
      locked Rust dependencies. Set CARGO_NET_OFFLINE=true to stay offline.

--in-process NAME (size/speed, repeatable) is restricted to the built-in
sqlite and regex implementations. Other workers keep their own processes.
--link-native NAME (repeatable) is available with size and speed.
A build links a reviewed GitHub source crate declaring worker-v1 into the app.
Its Rust code shares the trust of the host. Other external workers stay separate.

Analysis reads installed dependencies and never runs your code or Cargo.
Computed imports keep the affected bundle unless a finite set is known.
Declare per-file candidates in [package.dynamic-imports]. Use the package
keep-renderers list (image, grid, canvas) for raw dynamic UI. Inspect fallbacks
and incremental cache counts with --json. LOUVRE_CACHE=off disables reuse.
Run louvre sync --locked before analyzing a fresh checkout."#
        }
        "sync" | "install" => {
            r#"louvre sync [DIR] [--locked] [--offline] [--allow-native]
louvre install is an alias for sync.

Install dependencies from louvre.toml, reusing compatible pins. Writes a v2
louvre.lock unless --locked is given. Removes obsolete generated cache files.
  --locked        Require a matching lock and never rewrite it (v1 or v2).
  --offline       Never download packages or build a missing GitHub worker.
  --allow-native  Approve external native packages, including Cargo build scripts.
                  Only use after reviewing the locked code and its sources."#
        }
        "lock" => {
            r#"louvre lock [DIR] [--offline]

Resolve dependencies into louvre.lock without installing, compiling or approving
native code. May download archives for verification. Keeps compatible pins.
Use louvre update to refresh versions or louvre sync --locked to install."#
        }
        "tree" => {
            r#"louvre tree [DIR] [--json]

Read the dependency graph offline. Repeated subtrees are marked (*).
--json returns direct roots and a flat packages array with dependency names.
A v2 lock needs no cache. Run louvre lock to migrate a legacy lock."#
        }
        "update" => {
            r#"louvre update [NAME] [--project DIR] [--offline] [--allow-native]

Refresh one dependency or all compatible versions, install and update louvre.lock.
Explicit GitHub tags and commits stay fixed. Review external native code before
granting --allow-native. Use louvre sync for a normal checkout."#
        }
        _ => return None,
    })
}

pub(crate) fn lookup(name: &str) -> Result<String> {
    if let Some(help) = dependency_help(name) {
        return Ok(help.into());
    }
    if name == "github" {
        let version = env!("CARGO_PKG_VERSION");
        return Ok(format!(
            r#"GitHub packages · public repositories

Use a prebuilt .lvpk from a GitHub release (default, no Rust needed)
  louvre add csv --github LingHeChen/louvre-ui@v{version} --native

Or build the same package from reviewed sources
  louvre add github.com/LingHeChen/louvre-ui/extensions/csv@v{version} --source --native

For a pure Lua/Luau library, source mode requires no compiler installation
  louvre add github.com/LingHeChen/louvre-ui/packages/json@v{version} --source

The repository tag selects a release or source tree. NAME@RANGE constrains
the package's version. Omit the tag to search stable versions. For source
mode, --rev accepts a full 40-character commit instead of a tag.
Use --asset NAME.lvpk or --subdir DIR for custom layouts. Cargo options
include --bin NAME, --features word,excel and --no-default-features.

--native approves the selected external code. Native source builds require
Rust and can run Cargo build scripts with your user permissions. Review
the repository and dependencies before granting access. --sha256 pins the
.lvpk in prebuilt mode or the canonical source tree hash in source mode.

  louvre lock
  louvre tree
  louvre list
  louvre sync --locked --allow-native
  louvre sync --locked --offline
  louvre revoke csv

See docs/PACKAGES.md for archive layout, checksums and lockfile semantics."#
        ));
    }
    if name == "stdlib" {
        let direct = builtins().map(|(k, _)| k).collect::<Vec<_>>().join(" ");
        return Ok(format!(
            "Louvre UI · Luau\n\nGlobal functions\n  async  await\n\nBuilt-in modules\n  {direct}\n\nOptional packages\n  {}  csv (registry)\n\nRun 'louvre help NAME' for installation, permissions and API.\nExamples and guide in docs/STANDARD-LIBRARY.md",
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
                "Verify the release and worker before installation.\nlouvre add csv@1.0.0 --native --registry https://github.com/LingHeChen/louvre-ui/releases/download/v{}/registry.toml",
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
        (format!("louvre add {name}{flag} --offline"), source)
    } else {
        return Err(
            format!("unknown library {name:?}. Run 'louvre help stdlib' to list modules.").into(),
        );
    };
    let note = match name {
        "web" => concat!(
            "Web target only. Build with louvre build . --web or --web --single-file.\n",
            "Use [web].entry for a separate Luau entry. See docs/WEB.md."
        )
        .into(),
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
    assert_eq!(names.len(), 42);
    for name in names {
        assert!(
            lookup(name)
                .unwrap()
                .contains(&format!("require(\"{name}\")"))
        );
    }
    assert!(lookup("http").unwrap().contains("network ="));
    assert!(lookup("github").unwrap().contains("--source --native"));
    assert!(lookup("desktop").is_err());
    assert!(lookup("runtime").is_err());
}
