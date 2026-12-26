//! Inspect the locked graph without loading code, requesting native approval,
//! creating a cache or consulting a remote.
use super::{Lock, Manifest, Pin, Result, Source, Version, github, roots, solve};
use std::{collections::BTreeSet, fmt::Write, path::Path};

fn origin(pin: &Pin) -> String {
    match &pin.source {
        Source::Bundled => "bundled".into(),
        Source::Registry(index) => format!("registry {index}"),
        Source::Path(path) => format!("path {path}"),
        Source::Github(spec) => {
            let reference = pin
                .github
                .as_ref()
                .and_then(|g| g.tag.as_ref().or(g.commit.as_ref()));
            let mode = match spec.mode {
                github::Mode::Prebuilt => "prebuilt",
                github::Mode::Source => "source",
            };
            format!(
                "github.com/{}@{} {mode}",
                spec.github,
                reference.map_or("", String::as_str)
            )
        }
    }
}

struct Tree<'a> {
    lock: &'a Lock,
    direct: &'a [String],
    seen: BTreeSet<&'a str>,
    stack: Vec<&'a str>,
    text: String,
}

impl<'a> Tree<'a> {
    fn draw(&mut self, names: &'a [String], prefix: &str) -> Result<()> {
        for (i, name) in names.iter().enumerate() {
            let pin = self
                .lock
                .packages
                .get(name)
                .ok_or_else(|| format!("missing {name} in louvre.lock"))?;
            if self.stack.contains(&name.as_str()) {
                return Err(
                    format!("dependency cycle: {} -> {name}", self.stack.join(" -> ")).into(),
                );
            }
            if self.stack.len() >= 31 {
                return Err("dependency depth exceeded".into());
            }
            if let Some(parent) = self.stack.last()
                && !self.direct.contains(name)
            {
                let from = &self.lock.packages[*parent];
                if pin.native || pin.source != solve::dependency_source(from, name)? {
                    return Err(format!("invalid indirect dependency {name} in louvre.lock").into());
                }
            }
            let last = i + 1 == names.len();
            let line = if last { "└──" } else { "├──" };
            let kind = if pin.native { "native" } else { "luau" };
            let first = self.seen.insert(name);
            writeln!(
                self.text,
                "{prefix}{line} {name}@{} ({kind}, {}){}",
                pin.version,
                origin(pin),
                if first { "" } else { " (*)" }
            )?;
            if first && let Some(children) = self.lock.edges.get(name) {
                self.stack.push(name);
                self.draw(
                    children,
                    &format!("{prefix}{}", if last { "    " } else { "│   " }),
                )?;
                self.stack.pop();
            }
        }
        Ok(())
    }
}

pub(super) fn show(
    root: &Path,
    config: &Manifest,
    previous: Option<Lock>,
    json: bool,
) -> Result<()> {
    let direct = roots(config)?;
    let Some(mut lock) = previous else {
        if !direct.is_empty() {
            return Err("missing louvre.lock, run louvre lock".into());
        }
        println!(
            "{}",
            if json {
                r#"{"roots":[],"packages":[]}"#
            } else {
                "No dependencies."
            }
        );
        return Ok(());
    };
    if lock.manifest_sha256 != Lock::fingerprint(config)? {
        return Err("stale louvre.lock, run louvre lock".into());
    }
    // v1 did not store edges. Recover them locally without upgrading the file.
    if lock.format == 1 {
        lock = solve::resolve(
            root,
            config,
            Some(&lock),
            None,
            true,
            true,
            &mut github::Client::new(true),
        )
        .map_err(|e| format!("cannot read legacy tree locally: {e}. Run louvre lock"))?
        .0;
    }
    for (name, (range, source, native)) in &direct {
        let pin = lock
            .packages
            .get(name)
            .ok_or_else(|| format!("missing {name} in louvre.lock"))?;
        if pin.source != *source
            || pin.native != *native
            || !range.matches(&Version::parse(&pin.version)?)
        {
            return Err(format!("inconsistent lockfile for {name}, run louvre lock").into());
        }
    }
    let names: Vec<_> = direct.into_keys().collect();
    let mut tree = Tree {
        lock: &lock,
        direct: &names,
        seen: BTreeSet::new(),
        stack: Vec::new(),
        text: String::new(),
    };
    tree.draw(&names, "")?;
    if tree.seen.len() != lock.packages.len() {
        return Err("unreachable packages in louvre.lock".into());
    }
    if json {
        println!("{}", lock.as_tree_json(&names)?);
    } else if names.is_empty() {
        println!("No dependencies.");
    } else {
        let title = config.package.name.as_deref().unwrap_or("project");
        println!("{title}\n{}", tree.text.trim_end());
    }
    Ok(())
}
