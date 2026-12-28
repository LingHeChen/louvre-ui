//! Sealed Web applications. No build-time JavaScript tools, interpreters,
//! remote runtime, or project-supplied HTML are needed to export an app.
use crate::{
    Project, Result,
    build_args::Options,
    deps, fail, manifest,
    optimize::{
        BuildCache, Mode,
        graph::{known_imports, reduce_cached},
    },
    project, stdlib,
};
use base64::{Engine, engine::general_purpose::STANDARD as B64};
use flate2::{Compression, read::GzDecoder, write::GzEncoder};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};

mod output;
mod serve;
#[cfg(test)]
mod tests;
pub(crate) use serve::serve;

const ENGINE: &[u8] = include_bytes!("../web/vendor/luau-web.js.gz");
const LICENSES: &str = concat!(
    include_str!("../../../LICENSE"),
    "\n\n",
    include_str!("../web/vendor/LICENSE.txt")
);
const HOST: &str = include_str!("../web/host.luau");
const WORKER: &str = include_str!("../web/worker.js");
const PAGE: &str = concat!(
    include_str!("../web/render.js"),
    "\n",
    include_str!("../web/session.js")
);
const CSS: &str = include_str!("../web/style.css");
const CORE: &[&str] = &["ui", "host", "state", "router", "task", "timer", "event"];
const BROWSER: &[&str] = &["web", "window", "clipboard", "screen", "app"];
const SHARED: &[&str] = &["env", "log", "collection", "i18n"];

type Files = BTreeMap<String, Vec<u8>>;

// Serialize these structs directly. The desktop dependency graph can enable
// serde_json/preserve_order, while the headless CLI sorts Value object keys.
// Declaration order and sorted maps keep both builds on the same cache keys.
#[derive(Serialize)]
struct Program<'a> {
    core: Vec<(&'static str, &'static str)>,
    host: &'static str,
    sdk: BTreeMap<&'static str, &'static str>,
    files: BTreeMap<&'a str, &'a str>,
    entry: &'a str,
    imports: &'a louvre_ui::Imports,
    app: Metadata<'a>,
    env: &'a BTreeMap<String, String>,
    licenses: &'a str,
    dev: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Metadata<'a> {
    name: &'a str,
    identifier: &'a str,
    version: &'a str,
    louvre_version: &'static str,
}

#[derive(Serialize)]
#[serde(rename_all = "lowercase")]
enum Worker {
    Gzip([String; 2]),
    Path(String),
}

#[derive(Serialize)]
struct PageConfig<'a> {
    worker: Worker,
    images: BTreeMap<&'a str, String>,
    downloads: BTreeMap<&'a str, String>,
    clipboard: bool,
    revision: Option<u64>,
}

struct Application {
    base: PathBuf,
    config: manifest::Web,
    settings: stdlib::Settings,
    bundle: louvre_ui::Bundle,
    assets: Files,
    downloads: Files,
    licenses: String,
    watch: BTreeSet<PathBuf>,
}

fn mime(path: &str) -> Result<&'static str> {
    Ok(
        match path
            .rsplit('.')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase()
            .as_str()
        {
            "jpg" | "jpeg" => "image/jpeg",
            "png" => "image/png",
            "svg" => "image/svg+xml",
            "gif" => "image/gif",
            "avif" => "image/avif",
            "webp" => "image/webp",
            "ico" => "image/x-icon",
            _ => {
                return Err(format!(
                    "unsupported Web image: {path}; use [web.files] for downloads"
                )
                .into());
            }
        },
    )
}

fn public_name(name: &str) -> Result<()> {
    let ext = name.rsplit('.').next().unwrap_or("");
    if name.len() > 160
        || name.starts_with('.')
        || name.eq_ignore_ascii_case("licenses.txt")
        || !name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
        || !matches!(ext, "txt" | "md" | "luau" | "lvpk" | "zip" | "csv" | "pdf")
    {
        return Err(format!("invalid [web.files] download name {name:?}").into());
    }
    Ok(())
}

impl Application {
    fn read(input: &Path, opts: &Options, types: bool, development: bool) -> Result<Self> {
        let project = Project::read(input, false)?;
        if !project.plugins.order().is_empty() {
            return Err(
                "Web does not support desktop plugins. Disable them or use a separate project."
                    .into(),
            );
        }
        let manifest = if project.single {
            None
        } else {
            Some(manifest::load(input)?)
        };
        let mut watch = BTreeSet::new();
        let mut settings = if development {
            watch = project.watch_paths(input);
            let mut local = project.settings.clone();
            // The preview is still a browser application. Never send the OS
            // environment or non-public values to the browser, even locally.
            let public = manifest.as_ref().and_then(|m| m.env.as_ref());
            local
                .values
                .retain(|key, _| public.is_some_and(|env| env.public.contains(key)));
            local
        } else {
            stdlib::Settings::read(input, manifest.as_ref(), true)?
        };
        if let Some(name) = &opts.name {
            settings.name.clone_from(name);
        }
        let config = manifest.and_then(|m| m.web).unwrap_or_default();
        let base = if project.single {
            input.parent().ok_or("missing script directory")?
        } else {
            input
        };
        let source = if let Some(name) = &config.entry {
            if !name.starts_with("src/") {
                return Err("web.entry must be inside src/".into());
            }
            project.app.with_entry(name)?
        } else {
            project.app.clone()
        };
        if types {
            project.check(input, true)?;
        }
        let plan = reduce_cached(
            &source,
            &BTreeSet::from([source.entry().to_string()]),
            opts.optimize != Some(Mode::None),
            &project.installed.native,
            &project.package.dynamic_imports,
            &BuildCache::open(),
        )?;
        if let Some(why) = &plan.fallback {
            eprintln!("Keeping full Web bundle: {why}");
        }
        let bundle = plan.bundle;
        for name in project.installed.native.keys() {
            if bundle.imports().contains_key(name) {
                return Err(format!(
                    "Web cannot run native package {name:?}; use a pure Luau package or [web].entry"
                )
                .into());
            }
        }
        let edges = if plan.fallback.is_some() || opts.optimize == Some(Mode::None) {
            known_imports(&bundle, &project.package.dynamic_imports)?
        } else {
            plan.edges
        };
        for edge in edges {
            if let Some(name) = edge.to.strip_prefix("@sdk/")
                && !(CORE.contains(&name) || SHARED.contains(&name) || BROWSER.contains(&name))
            {
                return Err(format!("{}:{}: module {name:?} is unavailable on Web. Check imports or use [web].entry",edge.from,edge.line).into());
            }
        }
        let mut paths = project.package.assets;
        paths.extend_from_slice(&opts.assets);
        paths.extend_from_slice(&config.assets);
        if let Some(icon) = &config.icon
            && !paths.contains(icon)
        {
            paths.push(icon.clone());
        }
        for path in &paths {
            mime(path)?;
        }
        let assets = project::assets(base, &paths)?;
        if development {
            watch.extend(paths.iter().map(|path| base.join(path)));
        }
        let mut downloads = Files::new();
        let mut used: usize = 0;
        let mut names = BTreeSet::new();
        for (name, path) in &config.files {
            public_name(name)?;
            if !names.insert(name.to_ascii_lowercase()) || names.len() > 256 {
                return Err(format!("duplicate Web filename or too many downloads: {name}").into());
            }
            let data = if let Some(package) = path.strip_prefix("@pkg/") {
                if !name.ends_with(".lvpk") || !bundle.imports().contains_key(package) {
                    return Err(
                        format!("expected a used package and .lvpk filename for {path}").into(),
                    );
                }
                deps::public_archive(base, package)?
            } else {
                if path.split('/').any(|part| part.starts_with('.')) {
                    return Err("Web downloads may not use hidden files".into());
                }
                if development {
                    watch.insert(base.join(path));
                }
                project::assets(base, std::slice::from_ref(path))?
                    .remove(path)
                    .unwrap()
            };
            used += data.len();
            if used > 32 * 1024 * 1024 {
                return Err("Web downloads exceed 32 MiB".into());
            }
            downloads.insert(name.clone(), data);
        }
        let mut licenses = LICENSES.to_owned();
        for (id, text) in project
            .installed
            .licenses_for(|name| bundle.imports().contains_key(name))
        {
            licenses.push_str(&format!("\n\n{id}\n{text}"));
        }
        downloads.insert("licenses.txt".into(), licenses.as_bytes().to_vec());
        Ok(Self {
            base: base.into(),
            config,
            settings,
            bundle,
            assets,
            downloads,
            licenses,
            watch,
        })
    }

    fn worker(&self) -> Result<String> {
        // Load separate text chunks in the VM. Never interpolate an application
        // into the framework's privileged closure or ship native bytecode.
        let settings = &self.settings;
        let data = serde_json::to_string(&Program {
            core: louvre_ui::runtime_sources().collect(),
            host: HOST,
            sdk: stdlib::library_sources()
                .iter()
                .copied()
                .filter(|(key, _)| SHARED.contains(key))
                .collect(),
            files: self
                .bundle
                .files()
                .iter()
                .map(|(k, v)| (k.as_str(), v.trim_start_matches('\u{feff}')))
                .collect(),
            entry: self.bundle.entry(),
            imports: self.bundle.imports(),
            app: Metadata {
                name: &settings.name,
                identifier: &settings.identifier,
                version: &settings.version,
                louvre_version: env!("CARGO_PKG_VERSION"),
            },
            env: &settings.values,
            licenses: &self.licenses,
            dev: !settings.packaged,
        })?;
        Ok(format!(
            "\nconst program = JSON.parse({});\n{WORKER}",
            serde_json::to_string(&data)?
        ))
    }

    fn render(&self, single: bool, revision: Option<u64>) -> Result<Files> {
        let mut files = Files::new();
        let mut images = BTreeMap::new();
        let mut links = BTreeMap::new();
        let mut worker = self.worker()?;
        let target = if single {
            // Keep the vendored engine compressed. Escaping its inline Wasm
            // byte strings inside JSON otherwise more than triples their size.
            let mut stream = GzEncoder::new(Vec::new(), Compression::fast());
            stream.write_all(worker.as_bytes())?;
            Worker::Gzip([B64.encode(ENGINE), B64.encode(stream.finish()?)])
        } else {
            let mut engine = String::new();
            GzDecoder::new(ENGINE).read_to_string(&mut engine)?;
            let vm = fingerprint("luau", "js", engine.as_bytes());
            worker.insert_str(0, &format!("importScripts('./{vm}');"));
            let name = fingerprint("app", "js", worker.as_bytes());
            files.insert(vm, engine.into_bytes());
            files.insert(name.clone(), worker.into_bytes());
            files.insert(".nojekyll".into(), vec![]);
            Worker::Path(name)
        };
        for (path, data) in &self.assets {
            let href = if single {
                format!("data:{};base64,{}", mime(path)?, B64.encode(data))
            } else {
                let ext = path.rsplit('.').next().unwrap().to_ascii_lowercase();
                let name = fingerprint("asset", &ext, data);
                files.insert(name.clone(), data.clone());
                name
            };
            images.insert(path.as_str(), href);
        }
        for (path, data) in &self.downloads {
            let href = if single {
                format!("data:application/octet-stream;base64,{}", B64.encode(data))
            } else {
                files.insert(path.clone(), data.clone());
                path.clone()
            };
            links.insert(path.as_str(), href);
        }
        let web = &self.config;
        let icon = web
            .icon
            .as_ref()
            .map(|path| format!(r#"<link rel="icon" href="{}">"#, images[path.as_str()]))
            .unwrap_or_default();
        let app = PageConfig {
            worker: target,
            images,
            downloads: links,
            clipboard: self.settings.permissions.clipboard,
            revision,
        };
        let live = if revision.is_some() {
            "connect-src 'self'; "
        } else {
            ""
        };
        // The page script has a fixed hash and never includes application
        // strings. Even a literal </script> remains data in the JSON block.
        let settings = serde_json::to_string(&app)?.replace('<', "\\u003c");
        let title = html(web.title.as_ref().unwrap_or(&self.settings.name));
        let desc = html(web.description.as_deref().unwrap_or_default());
        let lang = html(web.lang.as_deref().unwrap_or("en"));
        let hash = B64.encode(Sha256::digest(PAGE.as_bytes()));
        let index = format!(
            r#"<!doctype html>
<html lang="{lang}"><head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1,viewport-fit=cover">
<meta name="generator" content="Louvre UI">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; {live}script-src 'sha256-{hash}' 'wasm-unsafe-eval'; worker-src 'self' blob:; img-src 'self' data:; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'">
<meta name="description" content="{desc}">
<title>{title}</title>{icon}
<style>{CSS}</style>
</head><body>
<div id="louvre" aria-busy="true"></div>
<div id="louvre-loading" role="status" aria-label="Loading"></div>
<noscript>Enable JavaScript and WebAssembly to run this application.</noscript>
<script id="louvre-config" type="application/json">{settings}</script>
<script>{PAGE}</script>
</body></html>
"#
        );
        files.insert("index.html".into(), index.into_bytes());
        Ok(files)
    }
}

fn fingerprint(stem: &str, ext: &str, bytes: &[u8]) -> String {
    let hash = format!("{:x}", Sha256::digest(bytes));
    format!("{stem}-{}.{ext}", &hash[..16])
}

fn html(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

pub fn check(path: &Path, types: bool) -> Result<()> {
    let app = Application::read(
        &std::path::absolute(path)?,
        &Options::default(),
        types,
        false,
    )?;
    println!(
        "OK · Web · {} · {} modules · {} images",
        app.bundle.entry(),
        app.bundle.files().len(),
        app.assets.len()
    );
    Ok(())
}

pub fn build(opts: Options) -> Result<()> {
    let input = std::path::absolute(opts.input.as_deref().unwrap_or_else(|| Path::new(".")))?;
    let app = Application::read(&input, &opts, false, false)?;
    let single = opts.single_file;
    let dest = opts.out.unwrap_or_else(|| {
        app.base
            .join(if single { "dist/web.html" } else { "dist/web" })
    });
    let dest = std::path::absolute(&dest)?;
    let mut files = app.render(single, None)?;
    let size: usize = files.values().map(Vec::len).sum();
    if single {
        output::file(&dest, files.remove("index.html").unwrap(), opts.force)?;
    } else {
        output::site(&dest, files, opts.force)?;
    }
    println!(
        "Built Web · {} modules · {} bytes · {}",
        app.bundle.files().len(),
        size,
        dest.display()
    );
    Ok(())
}
