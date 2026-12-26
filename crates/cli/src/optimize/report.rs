//! No first frame, scripts, Cargo invocation, network or native execution.
use super::{Mode, Plan, Reduction, graph};
use crate::{Project, Result, native::Program};
use louvre_ui::Bundle;
use serde::Serialize;
use std::{
    collections::BTreeMap,
    ffi::OsString,
    path::{Path, PathBuf},
};

#[derive(Serialize)]
struct File {
    scope: String,
    path: String,
    retained: bool,
    source_bytes: usize,
    bytecode_before: usize,
    bytecode_after: usize,
    removed_functions: Vec<String>,
    removed_aliases: Vec<String>,
    removed_constants: Vec<String>,
}
#[derive(Serialize)]
struct Package {
    name: String,
    version: String,
    retained: bool,
    kind: &'static str,
    dependencies: Vec<String>,
    worker_bytes: usize,
    deployed_worker_bytes: usize,
    delivery: &'static str,
    required_by: Vec<String>,
}
#[derive(Serialize, Default)]
struct Totals {
    files_before: usize,
    files_after: usize,
    bytecode_before: usize,
    bytecode_after: usize,
    packages_before: usize,
    packages_after: usize,
    worker_bytes_before: usize,
    worker_bytes_after: usize,
    removed_functions: usize,
    removed_aliases: usize,
    removed_constants: usize,
}

fn files(scope: &str, original: &Bundle, optimized: &Reduction) -> Result<Vec<File>> {
    let mut result = vec![];
    for (path, before) in &optimized.before {
        let retained = optimized.code.get(path);
        result.push(File {
            scope: scope.to_owned(),
            retained: retained.is_some(),
            source_bytes: original.files()[path].len(),
            bytecode_before: *before,
            bytecode_after: retained.map_or(0, |v| v.len()),
            removed_functions: optimized.functions.get(path).cloned().unwrap_or_default(),
            removed_aliases: optimized.aliases.get(path).cloned().unwrap_or_default(),
            removed_constants: optimized.constants.get(path).cloned().unwrap_or_default(),
            path: path.clone(),
        });
    }
    Ok(result)
}

fn packages(project: &Project, plan: &Plan) -> Result<Vec<Package>> {
    let mut records = vec![];
    let linked = plan.linked();
    for key in project.installed.licenses.keys() {
        let (name, version) = key.split_once(' ').ok_or("invalid installed package id")?;
        let (kind, worker_bytes) = match project.installed.native.get(name) {
            None => ("luau", 0),
            Some(image) => (
                match image.program {
                    Program::Bundled(_) => "bundled-worker",
                    Program::Service(_) => "service",
                    Program::Linked(_) => "linked-worker",
                    Program::InProcess(_) => "in-process",
                    Program::Shared(_) => "shared-worker",
                    Program::External(_) => "external-worker",
                },
                image.worker_bytes()?,
            ),
        };
        let retained = plan.packages.contains(name);
        let delivery = if !retained {
            "pruned"
        } else if plan.in_process.contains(name) {
            "in-process"
        } else if linked.contains(name) {
            "linked"
        } else if plan.shared.contains_key(name) {
            "shared"
        } else {
            kind
        };
        let required_by = plan
            .app
            .edges
            .iter()
            .filter(|edge| {
                graph::scope(&edge.to) == Some(name) && graph::scope(&edge.from) != Some(name)
            })
            .map(|edge| format!("{}:{}", edge.from, edge.line))
            .collect();
        records.push(Package {
            name: name.into(),
            version: version.into(),
            kind,
            retained,
            delivery,
            required_by,
            deployed_worker_bytes: if delivery == kind { worker_bytes } else { 0 },
            dependencies: project
                .app
                .imports()
                .get(name)
                .into_iter()
                .flat_map(|m| m.keys().cloned())
                .collect(),
            worker_bytes,
        });
    }
    Ok(records)
}

pub(crate) fn analyze(mut args: impl Iterator<Item = OsString>) -> Result<()> {
    let mut input = None;
    let mut json = false;
    let mut mode = None;
    let mut links = vec![];
    let mut in_process = vec![];
    while let Some(arg) = args.next() {
        match arg.to_str().ok_or("expected UTF-8 argument")? {
            "--json" if !json => json = true,
            "--in-process" => in_process.push(
                args.next()
                    .ok_or("missing --in-process name")?
                    .into_string()
                    .map_err(|_| "expected UTF-8 package name")?,
            ),
            s if s.starts_with("--in-process=") => in_process.push(s[13..].to_owned()),
            "--link-native" => links.push(
                args.next()
                    .ok_or("missing --link-native name")?
                    .into_string()
                    .map_err(|_| "expected UTF-8 package name")?,
            ),
            s if s.starts_with("--link-native=") => links.push(s[14..].to_owned()),
            "--optimize" if mode.is_none() => {
                mode = Some(Mode::parse(
                    &args
                        .next()
                        .ok_or("missing optimization mode")?
                        .to_string_lossy(),
                )?)
            }
            s if s.starts_with("--optimize=") && mode.is_none() => {
                mode = Some(Mode::parse(&s[11..])?)
            }
            s if !s.starts_with('-') && input.is_none() => input = Some(PathBuf::from(s)),
            s => return Err(format!("unexpected analyze argument: {s}").into()),
        }
    }
    let input = std::path::absolute(input.as_deref().unwrap_or(Path::new(".")))?;
    let project = Project::read(&input, false)?;
    let plan = Plan::new(&project, mode.unwrap_or_default())?
        .with_links(&input, &links)?
        .with_in_process(&in_process)?;
    let mut items = files("app", &project.app, &plan.app)?;
    let mut edges = BTreeMap::from([("app".to_owned(), &plan.app.edges)]);
    for (id, reduction) in &plan.plugins {
        let original = project
            .plugins
            .modules()
            .iter()
            .find(|m| m.id().rsplit_once('.').is_some_and(|(p, _)| p == id))
            .ok_or("missing plugin")?
            .bundle();
        let scope = format!("plugin:{id}");
        items.extend(files(&scope, original, reduction)?);
        edges.insert(scope, &reduction.edges);
    }
    let packages = packages(&project, &plan)?;
    let mut totals = Totals::default();
    for file in &items {
        totals.files_before += 1;
        totals.files_after += usize::from(file.retained);
        totals.bytecode_before += file.bytecode_before;
        totals.bytecode_after += file.bytecode_after;
        totals.removed_functions += file.removed_functions.len();
        totals.removed_aliases += file.removed_aliases.len();
        totals.removed_constants += file.removed_constants.len();
    }
    for package in &packages {
        totals.packages_before += 1;
        totals.worker_bytes_before += package.worker_bytes;
        if package.retained {
            totals.packages_after += 1;
            totals.worker_bytes_after += package.deployed_worker_bytes;
        }
    }
    #[cfg(feature = "desktop")]
    let output = crate::package::measure(&input, &project, &plan)?;
    #[cfg(not(feature = "desktop"))]
    let output = serde_json::Value::Null;
    let mut package_bytes = BTreeMap::<String, usize>::new();
    for file in items.iter().filter(|f| f.scope == "app") {
        if let Some(name) = graph::scope(&file.path) {
            *package_bytes.entry(name.to_owned()).or_default() += file.bytecode_after;
        }
    }
    if json {
        let libraries: BTreeMap<_,_> = plan.libraries.iter().map(|(name, lib)| (name, serde_json::json!({
            "crate": lib.package, "features": lib.features, "default_features":lib.default_features,
            "identity":lib.identity,
        }))).collect();
        println!(
            "{}",
            serde_json::json!({
                "cache":plan.cache.stats(),
                "format":1,"mode":plan.mode,"entry":project.app.entry(),
                "profile":plan.profile(),"capabilities":plan.capabilities,
                "renderers":plan.renderers,
                "native":plan.native.keys().collect::<Vec<_>>(),
                "linked_libraries":libraries,
                "in_process":plan.in_process,
                "linked_workers":plan.linked(),"shared_workers":plan.shared,
                "files":items,"packages":packages,"edges":edges,"fallbacks":plan.warnings(),
                "totals":totals,"package_bytecode":package_bytes,"output":output,
                "assets":project.package.assets,
            })
        );
        return Ok(());
    }
    println!(
        "Louvre · {} · {:?} · {} runtime",
        project.app.entry(),
        plan.mode,
        plan.profile()
    );
    println!(
        "Files  {} → {}    Packages  {} → {}    Functions removed  {}    Export aliases removed  {}    Constants removed  {}",
        totals.files_before,
        totals.files_after,
        totals.packages_before,
        totals.packages_after,
        totals.removed_functions,
        totals.removed_aliases,
        totals.removed_constants
    );
    let stats = plan.cache.stats();
    println!(
        "Cache hits / requests    Analysis  {}/{}    Bytecode  {}/{}    Workers  {}/{}    Payload  {}/{}    Measurement  {}/{}",
        stats.analysis_hits,
        stats.analysis_hits + stats.analysis_misses,
        stats.bytecode_hits,
        stats.bytecode_hits + stats.bytecode_misses,
        stats.worker_hits,
        stats.worker_hits + stats.worker_misses,
        stats.payload_hits,
        stats.payload_hits + stats.payload_misses,
        stats.measurement_hits,
        stats.measurement_hits + stats.measurement_misses
    );
    println!(
        "Luau bytecode  {} → {} B    Workers (raw)  {} → {} B",
        totals.bytecode_before,
        totals.bytecode_after,
        totals.worker_bytes_before,
        totals.worker_bytes_after
    );
    if let Some(n) = output["runner_bytes"].as_u64() {
        println!(
            "Runner  {n} B    Compressed payload  {} B",
            output["payload_bytes"]
        );
    } else if plan.mode.custom() {
        println!("Custom Rust runner size is known only after compilation.");
        if let Some(n) = output["payload_bytes"].as_u64() {
            println!("Compressed payload  {n} B");
        }
    }
    let optional = plan
        .capabilities
        .iter()
        .cloned()
        .collect::<Vec<_>>()
        .join(", ");
    println!(
        "Optional GPUI renderers  {}",
        if plan.renderers.is_empty() {
            "none".to_owned()
        } else {
            plan.renderers
                .iter()
                .copied()
                .collect::<Vec<_>>()
                .join(", ")
        }
    );
    println!(
        "Optional capabilities  {}",
        if optional.is_empty() {
            "none"
        } else {
            &optional
        }
    );
    if let Some(images) = output["images"].as_object() {
        for (path, bytes) in images {
            println!("  asset  {path}  {bytes} B");
        }
    }
    for warning in plan.warnings() {
        println!("Keep full bundle  {warning}");
    }
    for p in packages {
        println!(
            "  {}  {}@{}  {}  {} B code + {} B worker",
            if p.retained { "keep" } else { "drop" },
            p.name,
            p.version,
            p.delivery,
            package_bytes.get(&p.name).copied().unwrap_or(0),
            p.deployed_worker_bytes
        );
        if !p.required_by.is_empty() {
            println!("        used by {}", p.required_by.join(", "));
        }
    }
    for (scope, graph) in edges {
        for edge in graph {
            println!(
                "  {scope} / {}:{}  {} → {}",
                edge.from, edge.line, edge.kind, edge.to
            );
        }
    }
    for f in items {
        println!(
            "  {}  {} / {}  {} → {} B",
            if f.retained { "keep" } else { "drop" },
            f.scope,
            f.path,
            f.bytecode_before,
            f.bytecode_after
        );
        for name in f.removed_functions {
            println!("        drop {name}");
        }
        for name in f.removed_constants {
            println!("        drop constant {name}");
        }
        for name in f.removed_aliases {
            println!("        drop alias {name}");
        }
    }
    Ok(())
}
