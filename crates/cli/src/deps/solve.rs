//! One version per name. Re-evaluate every constraint when a new edge
//! appears and backtrack across registry versions, with a bounded search.
use super::{
    Archive, Graph, Lock, MAX_PACKAGES, MAX_TOTAL, Manifest, Pin, Result, Selected, Source,
    Version, VersionReq, archive, bundled, cached, digest, registry, roots,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    sync::Arc,
};

struct Need {
    ranges: Vec<VersionReq>,
    source: Source,
    native: bool,
}
impl Need {
    fn accepts(&self, pin: &Pin) -> bool {
        pin.source == self.source
            && pin.native == self.native
            && Version::parse(&pin.version).is_ok_and(|v| self.ranges.iter().all(|r| r.matches(&v)))
    }
}

fn requirements(config: &Manifest, graph: &Graph) -> Result<BTreeMap<String, Need>> {
    let mut required = BTreeMap::new();
    let direct = roots(config)?;
    for (name, (range, source, native)) in &direct {
        required.insert(
            name.clone(),
            Need {
                ranges: vec![range.clone()],
                source: source.clone(),
                native: *native,
            },
        );
    }
    for p in graph.values() {
        for (dep, range) in &p.archive.manifest.dependencies {
            let origin = match &p.pin.source {
                Source::Registry(_) => p.pin.source.clone(),
                _ => Source::Bundled,
            };
            let need = required.entry(dep.to_owned()).or_insert_with(|| Need {
                ranges: vec![],
                source: origin.clone(),
                native: false,
            });
            if !direct.contains_key(dep) && need.source != origin {
                return Err(format!("{dep} has conflicting sources, declare it explicitly").into());
            }
            need.ranges.push(VersionReq::parse(range)?);
        }
    }
    if required.len() > MAX_PACKAGES
        || graph.values().map(|p| p.bytes.len()).sum::<usize>() > MAX_TOTAL
    {
        return Err("dependency graph exceeds package count or byte limit".into());
    }
    for (name, p) in graph {
        let need = required
            .get(name)
            .ok_or_else(|| format!("unreachable package {name} in lockfile"))?;
        if !need.accepts(&p.pin) {
            return Err(format!(
                "conflicting dependency requirements for {name} {}",
                p.pin.version
            )
            .into());
        }
    }
    Ok(required)
}

pub(super) fn validate(config: &Manifest, graph: &Graph) -> Result<()> {
    fn visit<'a>(
        name: &'a str,
        graph: &'a Graph,
        seen: &mut BTreeSet<&'a str>,
        stack: &mut Vec<&'a str>,
    ) -> Result<()> {
        if seen.contains(name) {
            return Ok(());
        }
        if stack.contains(&name) {
            return Err(format!("dependency cycle: {} -> {name}", stack.join(" -> ")).into());
        }
        if stack.len() >= 31 {
            return Err("dependency depth exceeded".into());
        }
        let p = graph
            .get(name)
            .ok_or_else(|| format!("missing {name} in lockfile"))?;
        stack.push(name);
        for dep in p.archive.manifest.dependencies.keys() {
            visit(dep, graph, seen, stack)?;
        }
        stack.pop();
        seen.insert(name);
        Ok(())
    }
    requirements(config, graph)?;
    let mut seen = BTreeSet::new();
    let names = roots(config)?;
    for name in names.keys() {
        visit(name, graph, &mut seen, &mut vec![])?;
    }
    if seen.len() != graph.len() {
        return Err("unreachable packages in lockfile".into());
    }
    Ok(())
}

struct Solver<'a> {
    root: &'a Path,
    config: &'a Manifest,
    previous: Option<&'a Lock>,
    refresh: Option<&'a str>,
    indexes: BTreeMap<String, Vec<(String, Version, Pin)>>,
    offline: bool,
    locked: bool,
    steps: usize,
}

impl Solver<'_> {
    fn pinned(&self, name: &str, need: &Need) -> Option<Pin> {
        if self.refresh.is_some_and(|s| s.is_empty() || s == name) {
            return None;
        }
        self.previous?
            .packages
            .get(name)
            .filter(|p| need.accepts(p))
            .cloned()
    }
    fn fetch(&self, name: &str, pin: Pin) -> Result<Arc<Selected>> {
        let bytes = match cached(self.root, &pin.sha256)? {
            Some(b) => b,
            None => match &pin.source {
                Source::Bundled => bundled::package(name)?.bytes()?,
                Source::Path(rel) => read_local(self.root, rel)?,
                Source::Registry(index) => registry::archive(self.root, index, &pin, self.offline)?,
            },
        };
        Selected::verify(name, pin, bytes)
    }
    fn resolve(&mut self, mut graph: Graph) -> Result<Graph> {
        self.steps += 1;
        if self.steps > 512 {
            return Err("dependency search limit exceeded".into());
        }
        let Some((name, need)) = requirements(self.config, &graph)?
            .into_iter()
            .find(|(name, _)| !graph.contains_key(name))
        else {
            validate(self.config, &graph)?;
            return Ok(graph);
        };
        let pinned = self.pinned(&name, &need);
        if self.locked && pinned.is_none() {
            return Err(format!("{name} is not locked").into());
        }
        let mut conflict = None;
        if let Some(pin) = pinned.as_ref() {
            graph.insert(name.clone(), self.fetch(&name, pin.clone())?);
            let result = self.resolve(graph.clone());
            if result.is_ok() || self.locked || self.offline {
                return result;
            }
            conflict = result.err();
            graph.remove(&name);
        }
        let choices = match &need.source {
            Source::Registry(location) => {
                if !self.indexes.contains_key(location) {
                    let records = registry::index(self.root, location, self.offline)?;
                    self.indexes.insert(location.clone(), records);
                }
                self.indexes[location]
                    .iter()
                    .filter(|(key, _, p)| {
                        *key == name && need.accepts(p) && Some(p) != pinned.as_ref()
                    })
                    .map(|(_, _, p)| p.clone())
                    .collect::<Vec<_>>()
            }
            _ if pinned.is_some() => vec![],
            _ => {
                let bytes = match &need.source {
                    Source::Bundled => bundled::package(&name)?.bytes()?,
                    Source::Path(path) => read_local(self.root, path)?,
                    _ => unreachable!(),
                };
                let archive: Archive = serde_json::from_slice(&bytes)?;
                let pin = Pin {
                    version: archive.manifest.version.clone(),
                    sha256: digest(&bytes),
                    source: need.source.clone(),
                    native: archive.manifest.native.is_some(),
                    artifact: None,
                };
                if pin.native != need.native {
                    return Err(format!(
                        "wrong package kind for {name}, native dependencies require --native or [native-dependencies]"
                    ).into());
                }
                if !need.accepts(&pin) {
                    return Err(format!(
                        "{name} {} does not satisfy {:?}",
                        pin.version, need.ranges
                    )
                    .into());
                }
                graph.insert(name.clone(), Selected::verify(&name, pin, bytes)?);
                return self.resolve(graph);
            }
        };
        for pin in choices {
            if self.steps >= 512 {
                return Err("dependency search limit exceeded".into());
            }
            let selected = self.fetch(&name, pin)?;
            graph.insert(name.clone(), selected);
            match self.resolve(graph.clone()) {
                Ok(found) => return Ok(found),
                Err(error) => conflict = Some(error),
            }
        }
        Err(conflict.unwrap_or_else(|| {
            format!(
                "no compatible version or kind for {name}: {:?}",
                need.ranges
            )
            .into()
        }))
    }
}

fn read_local(root: &Path, location: &str) -> Result<Vec<u8>> {
    let path = root.join(location);
    if path.is_dir() {
        Archive::directory(&path)?.bytes()
    } else {
        archive::read_file(&path, archive::MAX_ARCHIVE)
    }
}

pub(super) fn resolve(
    root: &Path,
    config: &Manifest,
    previous: Option<&Lock>,
    refresh: Option<&str>,
    locked: bool,
    offline: bool,
) -> Result<(Lock, Graph)> {
    let fingerprint = Lock::fingerprint(config)?;
    if locked && !previous.is_some_and(|p| p.manifest_sha256 == fingerprint) {
        return Err("louvre.lock is missing or out of date, run louvre-ui install".into());
    }
    let mut solver = Solver {
        root,
        config,
        previous,
        refresh,
        indexes: BTreeMap::new(),
        offline,
        locked,
        steps: 0,
    };
    let graph = solver.resolve(Graph::new())?;
    let lock = Lock {
        format: 1,
        manifest_sha256: fingerprint,
        packages: graph
            .iter()
            .map(|(n, p)| (n.clone(), p.pin.clone()))
            .collect(),
    };
    if locked && Some(&lock) != previous {
        return Err("locked graph does not match this project".into());
    }
    Ok((lock, graph))
}
