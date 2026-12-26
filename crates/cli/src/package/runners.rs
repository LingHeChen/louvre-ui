//! Select from the release CLI's built-in runtime images. Only bytes compiled
//! into the CLI can be used as runners. No sidecar or project path is loaded.
use crate::{
    Result,
    native::{Images, Program},
    optimize::{Mode, Plan},
};
mod archive;
use archive::Archive;

#[cfg(louvre_runners)]
const ARCHIVE: Option<&[u8]> = Some(include_bytes!(env!("LOUVRE_RUNTIME_ARCHIVE")));
#[cfg(not(louvre_runners))]
const ARCHIVE: Option<&[u8]> = None;
pub(super) const LIMIT: u64 = 128 * 1024 * 1024;

// Keep in sync with the four combinations checked by build_runtimes.py.
fn services(images: &Images) -> Result<usize> {
    let mut selection = 0;
    for image in images.values() {
        if let Program::Service(name) = &image.program {
            selection |= match name.as_str() {
                "tray" => 1,
                "http" | "ws" | "sse" | "tcp" | "udp" => 2,
                _ => return Err(format!("unknown runtime capability {name}").into()),
            }
        }
    }
    Ok(selection)
}

fn service_enabled(name: &str) -> bool {
    [
        ("http", cfg!(feature = "net-http")),
        ("ws", cfg!(feature = "net-ws")),
        ("sse", cfg!(feature = "net-sse")),
        ("tcp", cfg!(feature = "net-tcp")),
        ("udp", cfg!(feature = "net-udp")),
        ("tray", cfg!(feature = "tray")),
    ]
    .iter()
    .any(|(protocol, enabled)| name == *protocol && *enabled)
}

pub(super) fn validate(images: &Images) -> Result<()> {
    let active = usize::from(cfg!(feature = "tray")) | (usize::from(cfg!(louvre_network)) << 1);
    let needed = services(images)?;
    for (key, image) in images {
        if let Program::Service(name) = &image.program
            && !service_enabled(name)
        {
            return Err(format!("unavailable native service {name}").into());
        }
        if let Program::InProcess(name) = &image.program
            && (name != key || !crate::native::inline_available(name))
        {
            return Err(format!("unavailable in-process worker {key}").into());
        }
        if let Program::Linked(name) = &image.program
            && (crate::linked::find(name).is_none() || name != key)
        {
            return Err(format!("unavailable linked worker {key}").into());
        }
    }
    if needed & !active != 0 || (cfg!(louvre_template) && needed != active) {
        return Err("native packages do not match this runtime image".into());
    }
    Ok(())
}

// The extra LVRT3 entries have the same SDK as core, with no optional
// renderers. Never grant an embedded worker by matching a package name
// alone. A missing variant always selects the ordinary full UI template.
const COMPACT: [(usize, &str, &[&str]); 4] = [
    (8, "compact", &[]),
    (9, "compact+regex", &["regex"]),
    (10, "compact+sqlite", &["sqlite"]),
    (11, "compact+regex+sqlite", &["regex", "sqlite"]),
];

fn compact_choice(plan: &Plan, count: usize) -> Option<(usize, &'static str)> {
    if plan.mode != Mode::Auto
        || !plan.capabilities.is_empty()
        || !plan.renderers.is_empty()
        || !plan.plugins.is_empty()
        || plan.app.fallback.is_some()
    {
        return None;
    }
    // The reduction already visits reachable Luau package files with the same
    // renderer/capability checks as local modules. Only executable images must
    // match the linked worker set. A package name never grants a linked worker.
    COMPACT.into_iter().find_map(|(index, label, names)| {
        let exact = names.len() == plan.native.len()
            && names.iter().all(|name| {
                matches!(plan.native.get(*name).map(|i| &i.program),
                Some(Program::Bundled(key)) if key == *name)
            });
        (exact && index < count).then_some((index, label))
    })
}

pub(crate) fn compact_core(plan: &Plan) -> Result<Option<(usize, &'static str)>> {
    let Some(bytes) = ARCHIVE else {
        return Ok(None);
    };
    Ok(compact_choice(plan, Archive::parse(bytes)?.count()))
}

pub(super) fn template(plan: &Plan) -> &'static str {
    plan.compact
        .map_or_else(|| plan.profile(), |(_, name)| name)
}

fn selection(archive: &Archive, plan: &Plan) -> Result<usize> {
    if let Some((slot, _)) = plan.compact {
        return Ok(slot);
    }
    let index = match plan.profile() {
        "core" => 4,
        "light" => 5,
        "files" => 6,
        "http" => 7,
        _ => return services(&plan.native),
    };
    if index < archive.count() {
        Ok(index)
    } else {
        services(&plan.native)
    }
}

pub(super) fn length(plan: &crate::optimize::Plan) -> Result<Option<usize>> {
    if plan.mode.custom() {
        return Ok(None);
    }
    if let Some(bytes) = ARCHIVE {
        let archive = Archive::parse(bytes)?;
        Ok(Some(archive.length(selection(&archive, plan)?)?))
    } else {
        Ok(Some(usize::try_from(
            std::env::current_exe()?.metadata()?.len(),
        )?))
    }
}

pub(super) fn resolve(plan: &crate::optimize::Plan) -> Result<Vec<u8>> {
    if plan.mode.custom() {
        return super::specialize::compile(plan);
    }
    if let Some(bytes) = ARCHIVE {
        let archive = Archive::parse(bytes)?;
        archive.read(selection(&archive, plan)?)
    } else {
        Ok(std::fs::read(std::env::current_exe()?)?)
    }
}

#[test]
fn release_images_are_distinct_and_readable() -> Result<()> {
    use sha2::{Digest, Sha256};
    if let Some(bytes) = ARCHIVE {
        let archive = Archive::parse(bytes)?;
        let mut hashes = std::collections::BTreeSet::new();
        for i in 0..archive.count() {
            let data = archive.unpack(i, false)?;
            assert_eq!(archive.length(i)?, data.len());
            assert!(hashes.insert(Sha256::digest(data)));
        }
    }
    Ok(())
}

#[test]
fn compact_core_requires_an_exact_approved_worker_set_and_all_renderers_accounted_for() -> Result<()>
{
    use crate::{Project, native::Image};
    let root = tempfile::tempdir()?;
    let source = root.path().join("main.luau");
    std::fs::write(&source, "return require('ui').Text{'hello'}")?;
    let project = Project::read(&source, false)?;
    for (index, label, names) in COMPACT {
        let mut plan = Plan::new(&project, Mode::Auto)?;
        // Simulate both an older archive and a release with every variant.
        plan.renderers.clear();
        for &key in names {
            plan.packages.insert(key.into());
            plan.native.insert(
                key.into(),
                Image {
                    program: Program::Bundled(key.into()),
                    methods: Default::default(),
                    approval: None,
                },
            );
        }
        assert_eq!(compact_choice(&plan, index), None);
        plan.compact = compact_choice(&plan, 12);
        assert_eq!(plan.compact, Some((index, label)));
        assert_eq!(template(&plan), label);
        assert_eq!(plan.linked(), names.iter().copied().collect());
        plan.renderers.insert("grid");
        assert!(compact_choice(&plan, 12).is_none());
        plan.renderers.clear();
        plan.capabilities.insert("env".into());
        assert!(compact_choice(&plan, 12).is_none());
        plan.capabilities.clear();
        plan.packages.insert("json".into());
        assert_eq!(compact_choice(&plan, 12), Some((index, label)));
        plan.app.fallback = Some("dynamic import".into());
        assert_eq!(compact_choice(&plan, 12), None);
        plan.app.fallback = None;
        if let Some(image) = plan.native.values_mut().next() {
            image.program = Program::External("AA==".into());
            assert!(compact_choice(&plan, 12).is_none());
        }
    }
    Ok(())
}

#[test]
fn compact_checks_package_code_including_transitive_and_deferred_uses() -> Result<()> {
    use crate::Project;
    use std::collections::BTreeMap;
    let root = tempfile::tempdir()?;
    let source = root.path().join("main.luau");
    std::fs::write(&source, "return require('kit').view()")?;
    let mut project = Project::read(&source, false)?;
    // A script package named like a bundled extension must not grant it.
    let kit = "packages/kit/src/main.luau";
    let leaf = "packages/sqlite/src/main.luau";
    for (view, eligible) in [
        ("return ui.Text{'hello'}", true),
        (
            "return ui.Button{onClick=function() return ui.Canvas{} end}",
            false,
        ),
        ("return ui.Table{}", false),
        ("return ui.Image{}", false),
        ("return ui[control]{}", false),
        ("return require(module)", false),
        ("return ui.Text{require('env').os}", false),
    ] {
        project.app = louvre_ui::Bundle::new(
            "main.luau",
            [
                ("main.luau".into(), std::fs::read_to_string(&source)?),
                (kit.into(), "return require('sqlite')".into()),
                (
                    leaf.into(),
                    format!("local ui=require('@sdk/ui')\nreturn {{view=function() {view} end}}"),
                ),
            ],
        )?
        .with_imports(BTreeMap::from([
            ("".into(), BTreeMap::from([("kit".into(), kit.into())])),
            (
                "kit".into(),
                BTreeMap::from([("sqlite".into(), leaf.into())]),
            ),
            ("sqlite".into(), BTreeMap::new()),
        ]))?;
        // Use the exact renderer set before auto mode widens a missing archive.
        let mut plan = Plan::new(&project, Mode::Size)?;
        assert_eq!(plan.packages.len(), 2);
        assert!(plan.native.is_empty());
        assert_eq!(compact_choice(&plan, 12), None);
        plan.mode = Mode::Auto;
        assert_eq!(
            compact_choice(&plan, 12),
            eligible.then_some((8, "compact")),
            "{view}"
        );
        assert!(plan.linked().is_empty());
    }
    Ok(())
}
