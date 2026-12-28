//! Compute a fixed point over file reachability and observed module members.
//! We may discover more callers of an already visited module. Revisit it from
//! its original source whenever the demanded set grows.
use super::{
    BuildCache, Demand, exports,
    incremental::Scan,
    syntax::{Import, Syntax},
};
use crate::{
    Result,
    native::{Images, Program},
};
use louvre_ui::Bundle;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use tree_sitter::Parser;

#[derive(Clone, Debug, Serialize, PartialOrd, Ord, PartialEq, Eq)]
pub(crate) struct Edge {
    pub from: String,
    pub to: String,
    pub kind: &'static str,
    pub line: usize,
}

pub(crate) struct Reduction {
    pub bundle: Bundle,
    pub code: BTreeMap<String, Vec<u8>>,
    pub before: BTreeMap<String, usize>,
    pub functions: BTreeMap<String, Vec<String>>,
    pub aliases: BTreeMap<String, Vec<String>>,
    pub constants: BTreeMap<String, Vec<String>>,
    pub edges: BTreeSet<Edge>,
    pub sdk: BTreeSet<String>,
    pub renderers: BTreeSet<&'static str>,
    pub fallback: Option<String>,
}

struct Walker<'a> {
    source: &'a Bundle,
    native: &'a Images,
    declared: &'a BTreeMap<String, Vec<String>>,
    pending: BTreeSet<String>,
    demand: BTreeMap<String, Demand>,
    output: BTreeMap<String, String>,
    functions: BTreeMap<String, Vec<String>>,
    aliases: BTreeMap<String, Vec<String>>,
    constants: BTreeMap<String, Vec<String>>,
    edges: BTreeSet<Edge>,
    sdk: BTreeSet<String>,
    renderers: BTreeSet<&'static str>,
    parser: Parser,
    cache: &'a BuildCache,
    budget: usize,
}

impl Walker<'_> {
    fn reach(&mut self, path: &str, next: Demand) {
        match self.demand.get_mut(path) {
            Some(Demand::All) => return,
            Some(Demand::Fields(current)) if matches!(next, Demand::Fields(_)) => {
                let Demand::Fields(names) = next else {
                    unreachable!()
                };
                let n = current.len();
                current.extend(names);
                if current.len() == n {
                    return;
                }
            }
            _ => {
                self.demand.insert(path.into(), next);
            }
        }
        self.pending.insert(path.into());
    }

    fn follow(&mut self, path: &str, import: Import) -> std::result::Result<(), String> {
        let line = import.line;
        if let Some(target) = self.source.source_import(path, &import.name) {
            self.edges.insert(Edge {
                from: path.into(),
                to: target.into(),
                kind: if import.declared {
                    "declared"
                } else {
                    "require"
                },
                line,
            });
            // A bare module re-export passes on every member requested by
            // its callers. Re-visits widen this set at the same fixed point.
            self.reach(
                target,
                if import.forwarded {
                    self.demand[path].clone()
                } else {
                    import.demand()
                },
            );
            return Ok(());
        }
        let name = import.name.strip_prefix("@sdk/").unwrap_or(&import.name);
        if name.starts_with('.') || name.starts_with("@pkg/") {
            // A literal missing import must keep failing normally, including
            // inside pcall. Do not open paths outside the sealed bundle.
            return Ok(());
        }
        self.sdk.insert(name.to_owned());
        if name == "ui" {
            match &import.members {
                None => self.renderers.extend(super::caps::RENDERERS),
                Some(uses) => {
                    for access in uses {
                        self.renderers.extend(super::renderer(&access.name));
                    }
                }
            }
        }
        if name == "window" {
            let error = |line| format!("{path}:{line}: dynamic window entry");
            let uses = import.members.as_ref().ok_or_else(|| error(line))?;
            for access in uses.iter().filter(|a| a.name == "open") {
                let line = access.line;
                let entry = access.arg.as_ref().ok_or_else(|| error(line))?;
                if self.source.files().contains_key(entry) {
                    self.edges.insert(Edge {
                        from: path.into(),
                        to: entry.clone(),
                        kind: "window",
                        line,
                    });
                    self.reach(entry, Demand::All);
                }
            }
        }
        self.edges.insert(Edge {
            from: path.into(),
            to: format!("@sdk/{name}"),
            kind: if import.declared {
                "declared-sdk"
            } else {
                "sdk"
            },
            line,
        });
        if matches!(name, "host" | "task" | "desktop")
            && !scope(path)
                .and_then(|p| self.native.get(p))
                .is_some_and(|image| {
                    matches!(image.program, Program::Service(_) | Program::Bundled(_))
                })
        {
            self.bridge(path, name, &import)?;
        }
        Ok(())
    }

    // Raw calls can bypass a require of the adapter. A computed worker
    // name keeps all worker entry points, but need not keep unrelated
    // Luau modules or the network and tray services.
    fn bridge(
        &mut self,
        path: &str,
        sdk: &str,
        import: &Import,
    ) -> std::result::Result<(), String> {
        let reason = |line| format!("{path}:{line}: direct or dynamic host dispatch");
        for access in import.members.as_ref().ok_or_else(|| reason(import.line))? {
            let line = access.line;
            let dynamic = || reason(line);
            match (sdk, access.name.as_str()) {
                ("desktop", "request" | "bind") => return Err(dynamic()),
                ("host", "call" | "action" | "task" | "bytes" | "acquire" | "listen")
                | ("task", "run") => {}
                _ => continue,
            }
            let action = access.arg.as_deref().ok_or_else(dynamic)?;
            if action.starts_with("std.") {
                return Err(dynamic());
            }
            if !action.starts_with("native.") {
                continue;
            }
            if self.native.is_empty() {
                return Err(dynamic());
            }
            for (name, image) in self.native {
                if matches!(image.program, Program::Service(_))
                    || access.package.as_ref().is_some_and(|key| key != name)
                {
                    continue;
                }
                let Some(entry) = self.source.imports().get("").and_then(|m| m.get(name)) else {
                    return Err(dynamic());
                };
                let kind = if access.package.is_some() {
                    "worker"
                } else {
                    "dynamic-worker"
                };
                self.edges.insert(Edge {
                    from: path.into(),
                    to: entry.clone(),
                    kind,
                    line,
                });
                self.reach(entry, Demand::All);
            }
        }
        Ok(())
    }

    fn scan(&mut self, path: &str) -> std::result::Result<(), String> {
        let text = &self.source.files()[path];
        self.budget = self
            .budget
            .checked_sub(text.len() + 1024)
            .ok_or_else(|| format!("{path}: graph analysis limit"))?;
        if text.len() > 1024 * 1024 {
            return Err(format!("{path}: large module"));
        }
        let code = text.trim_start_matches('\u{feff}');
        let declared = self.declared.get(path).map_or(&[][..], Vec::as_slice);
        let demand = &self.demand[path];
        let scan = self.cache.scan(code, demand, declared, || {
            let tree = self
                .parser
                .parse(code, None)
                .ok_or_else(|| format!("{path}: parser unavailable"))?;
            let ast = Syntax::new(code, tree.root_node()).map_err(|e| format!("{path}: {e}"))?;
            let failure = |(n, e)| format!("{path}:{n}: {e}");
            if let Some(candidate) = exports::shake(&ast, demand)
                && let Some(parsed) = self.parser.parse(&candidate.code, None)
                && let Ok(rewritten) = Syntax::new(&candidate.code, parsed.root_node())
            {
                let imports = rewritten.imports_with(declared).map_err(failure)?;
                return Ok(Scan {
                    imports,
                    opaque_nodes: rewritten.opaque_nodes,
                    rewrite: Some(candidate),
                });
            }
            Ok(Scan {
                imports: ast.imports_with(declared).map_err(failure)?,
                opaque_nodes: ast.opaque_nodes,
                rewrite: None,
            })
        })?;
        if scan.opaque_nodes {
            self.renderers.extend(super::caps::RENDERERS);
        }
        self.functions.remove(path);
        self.aliases.remove(path);
        self.constants.remove(path);
        let retained = if let Some(candidate) = scan.rewrite {
            self.functions.insert(path.into(), candidate.functions);
            self.aliases.insert(path.into(), candidate.aliases);
            self.constants.insert(path.into(), candidate.constants);
            candidate.code
        } else {
            text.clone()
        };
        let imports = scan.imports;
        self.output.insert(path.into(), retained);
        for import in imports {
            self.follow(path, import)?
        }
        Ok(())
    }
}

/// Recover the statically known module edges when pruning is disabled or
/// conservative. Unknown dynamic names are resolved by the sealed VM.
#[cfg(not(louvre_template))]
pub(crate) fn known_imports(
    source: &Bundle,
    declared: &BTreeMap<String, Vec<String>>,
) -> Result<BTreeSet<Edge>> {
    let mut parser = Parser::new();
    parser.set_language(&tree_sitter_luau::LANGUAGE.into())?;
    let mut pending = BTreeSet::from([source.entry().to_owned()]);
    let mut visited = BTreeSet::new();
    let mut edges = BTreeSet::new();
    while let Some(from) = pending.pop_first() {
        if !visited.insert(from.clone()) {
            continue;
        }
        let code = source.files()[&from].trim_start_matches('\u{feff}');
        let Some(parsed) = parser.parse(code, None) else {
            continue;
        };
        let Ok(ast) = Syntax::new(code, parsed.root_node()) else {
            continue;
        };
        // One empty candidate keeps literal imports in files which also
        // contain a dynamic require without an explicit candidate list.
        let unknown = [String::new()];
        let names = declared.get(&from).map_or(&unknown[..], Vec::as_slice);
        let Ok(imports) = ast.imports_with(names) else {
            continue;
        };
        for import in imports {
            let name = &import.name;
            if let Some(file) = source.source_import(&from, name) {
                pending.insert(file.into());
            } else if !name.is_empty() && !name.starts_with('.') && !name.starts_with("@pkg/") {
                let sdk = name.strip_prefix("@sdk/").unwrap_or(name);
                edges.insert(Edge {
                    from: from.clone(),
                    to: format!("@sdk/{sdk}"),
                    kind: "sdk",
                    line: import.line,
                });
            }
        }
    }
    Ok(edges)
}

pub(super) fn scope(file: &str) -> Option<&str> {
    file.strip_prefix("packages/")
        .and_then(|p| p.split_once('/'))
        .map(|p| p.0)
}

#[cfg(test)]
pub(super) fn reduce(
    source: &Bundle,
    roots: &BTreeSet<String>,
    enabled: bool,
    native: &Images,
) -> Result<Reduction> {
    reduce_app(source, roots, enabled, native, &BTreeMap::new())
}

#[cfg(test)]
pub(super) fn reduce_app(
    source: &Bundle,
    roots: &BTreeSet<String>,
    enabled: bool,
    native: &Images,
    declared: &BTreeMap<String, Vec<String>>,
) -> Result<Reduction> {
    reduce_cached(
        source,
        roots,
        enabled,
        native,
        declared,
        &BuildCache::default(),
    )
}

pub(crate) fn reduce_cached(
    source: &Bundle,
    roots: &BTreeSet<String>,
    enabled: bool,
    native: &Images,
    declared: &BTreeMap<String, Vec<String>>,
    cache: &BuildCache,
) -> Result<Reduction> {
    for (origin, names) in declared {
        if !origin.starts_with("src/")
            || !source.files().contains_key(origin)
            || names.is_empty()
            || names.len() > 64
            || names.iter().collect::<BTreeSet<_>>().len() != names.len()
        {
            return Err(format!("invalid package.dynamic-imports for {origin:?}, expected an existing src/ module and 1..64 distinct imports").into());
        }
        for name in names {
            let sdk = name.strip_prefix("@sdk/").unwrap_or(name);
            let builtin = crate::project::SDK
                .iter()
                .any(|(file, _)| file.strip_suffix(".luau") == Some(sdk) && sdk != "globals");
            if !builtin && source.source_import(origin, name).is_none() {
                return Err(format!(
                    "{origin}: unresolved package.dynamic-imports candidate {name:?}"
                )
                .into());
            }
        }
    }
    // Validate all input, even unreachable files. The very same bytes are
    // reused by analyze, build and preview unless the module was rewritten.
    let original = cache.originals(source)?;
    let before: BTreeMap<_, _> = original.iter().map(|(k, v)| (k.clone(), v.len())).collect();
    let keep = |fallback: Option<String>| Reduction {
        code: original.clone(),
        before: before.clone(),
        bundle: source.clone(),
        functions: BTreeMap::new(),
        aliases: BTreeMap::new(),
        constants: BTreeMap::new(),
        edges: BTreeSet::new(),
        sdk: BTreeSet::from(["*".into()]),
        renderers: super::caps::RENDERERS.iter().copied().collect(),
        fallback,
    };
    if !enabled {
        return Ok(keep(None));
    }
    let mut parser = Parser::new();
    parser.set_language(&tree_sitter_luau::LANGUAGE.into())?;
    let mut w = Walker {
        source,
        native,
        declared,
        cache,
        parser,
        output: BTreeMap::new(),
        pending: BTreeSet::new(),
        demand: BTreeMap::new(),
        functions: BTreeMap::new(),
        aliases: BTreeMap::new(),
        constants: BTreeMap::new(),
        edges: BTreeSet::new(),
        sdk: BTreeSet::new(),
        renderers: BTreeSet::new(),
        budget: Bundle::MAX_BYTES * 4,
    };
    for path in roots {
        w.reach(path, Demand::All);
    }
    while let Some(path) = w.pending.pop_first() {
        if let Err(reason) = w.scan(&path) {
            return Ok(keep(Some(reason)));
        }
    }
    let mut imports = source.imports().clone();
    for aliases in imports.values_mut() {
        aliases.retain(|_, target| w.output.contains_key(target));
    }
    let packages: BTreeSet<_> = w.output.keys().filter_map(|file| scope(file)).collect();
    imports.retain(|name, _| name.is_empty() || packages.contains(name.as_str()));
    if imports.len() == 1 && imports.get("").is_some_and(BTreeMap::is_empty) {
        imports.clear();
    }
    let bundle = Bundle::new(source.entry(), w.output)?.with_imports(imports)?;
    let mut code = BTreeMap::new();
    for (name, src) in bundle.files() {
        let bytes = if src == &source.files()[name] {
            original[name].clone()
        } else {
            let Ok(data) = cache.compile(&bundle, name) else {
                return Ok(keep(Some("Luau rejected a rewrite".into())));
            };
            data
        };
        code.insert(name.clone(), bytes);
    }
    Ok(Reduction {
        bundle,
        code,
        before,
        functions: w.functions,
        aliases: w.aliases,
        constants: w.constants,
        edges: w.edges,
        sdk: w.sdk,
        renderers: w.renderers,
        fallback: None,
    })
}
