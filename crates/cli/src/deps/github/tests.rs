//! Exercise the production solver and codecs with a local, exact-URL transport.
//! The optional scripts/smoke_github.py additionally exercises real GitHub and GPUI.
use super::*;
use crate::deps::{Archive, Lock, Manifest, Selected, bundled, digest, solve};
use serde_json::json;
use std::io::{Cursor, Write};
use zip::{ZipWriter, write::SimpleFileOptions};

const SHA: &str = "1111111111111111111111111111111111111111";
const OLDER: &str = "2222222222222222222222222222222222222222";
const BASE: &str = "https://codeload.github.com/acme/demo/zip/";

fn client(fetch: Fetch) -> Client {
    Client {
        fetch: Some(fetch),
        ..Default::default()
    }
}

fn zip(entries: &[(&str, &str)], sha: &str) -> Vec<u8> {
    let mut writer = ZipWriter::new(Cursor::new(vec![]));
    writer.set_comment(sha);
    let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (file, data) in entries {
        if *data == "symlink" {
            writer.add_symlink(file, "../source", opts).unwrap();
        } else {
            writer.start_file(file, opts).unwrap();
            writer.write_all(data.as_bytes()).unwrap();
        }
    }
    writer.finish().unwrap().into_inner()
}

#[test]
fn linked_workers_share_only_matching_repository_commit_and_tree() -> Result<()> {
    let a = [
        ("src/crates/common/lib.rs", "shared"),
        ("src/other/Cargo.toml", "other"),
    ];
    let b = [
        ("other-root/other/Cargo.toml", "other"),
        ("other-root/crates/common/lib.rs", "shared"),
    ];
    let bytes = zip(&a, SHA);
    let mut sources = link::LinkCheckouts::default();
    let first = sources.unpack("acme/tools", &bytes)?;
    let path = first.root.path();
    assert_eq!(path, sources.unpack("Acme/Tools", &bytes)?.root.path());
    assert_eq!(
        path,
        sources.unpack("acme/tools", &zip(&b, SHA))?.root.path()
    );
    assert_ne!(path, sources.unpack("acme/other", &bytes)?.root.path());
    assert_ne!(
        path,
        sources.unpack("acme/tools", &zip(&a, OLDER))?.root.path()
    );
    let changed = zip(&[("src/crates/common/lib.rs", "edited"), a[1]], SHA);
    assert_ne!(path, sources.unpack("acme/tools", &changed)?.root.path());
    assert!(sources.unpack("acme/tools", b"broken archive").is_err());
    assert!(
        sources
            .unpack("acme/tools", &zip(&[("src/link", "symlink")], SHA))
            .is_err()
    );
    drop(sources);
    assert_eq!(std::fs::read(path.join("crates/common/lib.rs"))?, b"shared");
    Ok(())
}

fn source(sha: &str) -> Vec<u8> {
    let ver = if sha == SHA { "3.0.0" } else { "1.2.0" };
    let package = format!(
        r#"name = "demo"
version = "{ver}"
entry = "src/init.luau"
[dependencies]
helper = "^1.0"
"#
    );
    zip(
        &[
            ("repo/pack/package.toml", &package),
            ("repo/pack/src/init.luau", r#"return require("helper")"#),
            (
                "repo/packages/helper/package.toml",
                "name='helper'\nversion='1.0.1'\nentry='src/init.lua'",
            ),
            ("repo/packages/helper/src/init.lua", "return 42"),
            ("repo/LICENSE", "demo license"),
        ],
        sha,
    )
}

fn source_fetch(url: &str, _: usize) -> Result<Vec<u8>> {
    if url == "https://api.github.com/repos/acme/demo/tags?per_page=100" {
        return Ok(serde_json::to_vec(&json!([
            {"name":"v0.1.0", "commit":{"sha":OLDER}},
            {"name":"v0.2.0", "commit":{"sha":SHA}},
            {"name":"v0.5.0-dev", "commit":{"sha":SHA}},
            {"name":"test", "commit":{"sha":SHA}}
        ]))?);
    }
    match url.strip_prefix(BASE) {
        Some(SHA | "refs/tags/v0.2.0") => Ok(source(SHA)),
        Some(OLDER) => Ok(source(OLDER)),
        _ => panic!("unexpected request: {url}"),
    }
}

#[test]
fn source_matches_package_versions_pins_peers_and_replays_without_tag_lookup() -> Result<()> {
    let root = tempfile::tempdir()?;
    let manifest: Manifest = toml::from_str(
        r#"
[dependencies]
demo = { github = "acme/demo", mode = "source", subdir = "pack", version = "^1" }
"#,
    )?;
    let mut git = client(source_fetch);
    let (lock, graph) = solve::resolve(root.path(), &manifest, None, None, false, false, &mut git)?;
    let parent = &lock.packages["demo"];
    assert_eq!(parent.version, "1.2.0");
    assert_eq!(
        parent.github.as_ref().unwrap().tag.as_deref(),
        Some("v0.1.0")
    );
    assert_eq!(graph["helper"].archive.license, "demo license");
    let Source::Github(peer) = &lock.packages["helper"].source else {
        panic!()
    };
    assert_eq!(peer.rev.as_deref(), Some(OLDER));
    assert_eq!(peer.subdir.as_deref(), Some("packages/helper"));
    assert_eq!(git.trees.len(), 2);
    let encoded = lock.encode()?;
    std::fs::write(root.path().join("louvre.lock"), &encoded)?;
    assert_eq!(Lock::read(root.path())?, Some(lock.clone()));

    let mut replay = client(|url, _| {
        assert_eq!(url, format!("{BASE}{OLDER}"));
        Ok(source(OLDER))
    });
    let (again, _) = solve::resolve(
        root.path(),
        &manifest,
        Some(&lock),
        None,
        true,
        false,
        &mut replay,
    )?;
    assert_eq!(lock, again);
    assert_eq!(
        replay.downloaded,
        source(OLDER).len(),
        "one workspace download"
    );
    assert!(
        solve::resolve(
            root.path(),
            &manifest,
            Some(&lock),
            None,
            true,
            true,
            &mut Client::new(true)
        )
        .is_err()
    );
    Ok(())
}

#[test]
fn pinned_commit_and_source_tree_are_independently_checked() -> Result<()> {
    let spec = Spec {
        github: "acme/demo".into(),
        tag: Some("v0.2.0".into()),
        mode: Mode::Source,
        subdir: Some("pack".into()),
        ..Default::default()
    };
    let mut git = client(source_fetch);
    let (pin, _) = git
        .source_package("demo", &spec, spec.tag.clone(), None)?
        .unwrap();
    git.fetch = None;
    git.pinned_tree(&spec, &pin)?;
    git.source_package("demo", &spec, spec.tag.clone(), None)?;
    assert_eq!(git.trees.len(), 1, "tag and SHA share a single archive");
    let mut wrong_commit = client(|_, _| Ok(source(OLDER)));
    assert!(wrong_commit.pinned_tree(&spec, &pin).is_err());
    let mut changed = client(|_, _| Ok(zip(&[("repo/other", "substitution")], SHA)));
    assert!(changed.pinned_tree(&spec, &pin).is_err());
    let mut invalid = pin.clone();
    invalid.github.as_mut().unwrap().tree_sha256 = None;
    assert!(spec.validate_pin(&invalid).is_err());
    invalid = pin.clone();
    invalid.github.as_mut().unwrap().tag = Some("v0.3.0".into());
    assert!(spec.validate_pin(&invalid).is_err());
    invalid = pin;
    invalid.artifact = Some("worker.lvpk".into());
    assert!(spec.validate_pin(&invalid).is_err());
    Ok(())
}

#[test]
fn tree_hash_ignores_archive_order_and_prefix_but_covers_other_workspace_members() -> Result<()> {
    let first = Tree::unpack(&zip(
        &[("repo-tag/src/a", "hello"), ("repo-tag/b", "world")],
        SHA,
    ))?;
    let second = Tree::unpack(&zip(
        &[("repo-sha/b", "world"), ("repo-sha/src/a", "hello")],
        SHA,
    ))?;
    let third = Tree::unpack(&zip(
        &[("repo-sha/b", "changed"), ("repo-sha/src/a", "hello")],
        SHA,
    ))?;
    assert_eq!(first.sha256, second.sha256);
    assert_ne!(second.sha256, third.sha256);
    assert_eq!(
        std::fs::read_to_string(first.root.path().join("src/a"))?,
        "hello"
    );
    Ok(())
}

#[test]
fn checkout_rejects_links_traversal_invalid_commits_and_ambiguous_paths() {
    for bad in [
        "repo/../../outside",
        "repo/./a",
        "repo/D:/tmp",
        "repo//tmp",
        "repo/a\\b",
        "repo/.git/config",
        "repo/aux.txt",
        "repo/a. ",
        "repo/COM1.rs",
        "/foo",
        "file",
    ] {
        assert!(Tree::unpack(&zip(&[(bad, "a")], SHA)).is_err(), "{bad}");
    }
    assert!(Tree::unpack(&zip(&[("repo/a", "symlink")], SHA)).is_err());
    assert!(Tree::unpack(&zip(&[("a/a", "1"), ("b/b", "2")], SHA)).is_err());
    assert!(Tree::unpack(&zip(&[("r/one", "1"), ("r/ONE", "2")], SHA)).is_err());
    assert!(Tree::unpack(&zip(&[("r/a", "1")], "not-a-revision")).is_err());
    assert!(Tree::unpack(b"not a zip archive").is_err());
    assert!(client(|_, _| Ok(vec![0; 4])).read("fixture", 3).is_err());
}

const API: &str = "https://api.github.com/repos/acme/demo/releases";
const RELEASE: &str = "https://github.com/acme/demo/releases/download/v0.9.0/";

fn asset(name: &str, bytes: &[u8]) -> serde_json::Value {
    json!({"name":name, "size":bytes.len(), "digest":format!("sha256:{}", digest(bytes))})
}

fn fixture_release(assets: serde_json::Value) -> serde_json::Value {
    json!({"tag_name":"v0.9.0", "draft":false, "prerelease":false, "assets":assets})
}

fn release_fetch(url: &str, _: usize) -> Result<Vec<u8>> {
    let bytes = bundled::package("json")?.bytes()?;
    let index = format!(
        "format=1\n[[package]]\nname='json'\nversion='0.1.2'\nfile='data.lvpk'\nsha256='{}'\n",
        digest(&bytes)
    );
    let release = fixture_release(json!([
        asset("registry.toml", index.as_bytes()),
        asset("data.lvpk", &bytes)
    ]));
    match (url.strip_prefix(API), url.strip_prefix(RELEASE)) {
        (Some("?per_page=100"), _) => {
            let mut draft = release.clone();
            draft["draft"] = json!(true);
            draft["tag_name"] = json!("v2.1.0");
            Ok(serde_json::to_vec(&json!([draft, release]))?)
        }
        (Some("/tags/v0.9.0"), _) => Ok(serde_json::to_vec(&release)?),
        (_, Some("registry.toml")) => Ok(index.into_bytes()),
        (_, Some("data.lvpk")) => Ok(bytes),
        _ => panic!("unexpected request: {url}"),
    }
}

#[test]
fn indexed_prebuilt_and_explicit_asset_pin_the_same_bytes_and_need_no_api_to_replay() -> Result<()>
{
    let root = tempfile::tempdir()?;
    let archive = bundled::package("json")?.bytes()?;
    for rule in ["", ", tag = 'v0.9.0', asset = 'data.lvpk'"] {
        let manifest: Manifest = toml::from_str(&format!(
            "[dependencies]\njson = {{github='acme/demo', version='^0.1'{rule}}}"
        ))?;
        let mut github = client(release_fetch);
        let (lock, _) = solve::resolve(
            root.path(),
            &manifest,
            None,
            None,
            false,
            false,
            &mut github,
        )?;
        let pin = &lock.packages["json"];
        assert_eq!(pin.github.as_ref().unwrap().tag.as_deref(), Some("v0.9.0"));
        assert_eq!(pin.sha256, digest(&archive));
        assert_eq!(pin.artifact.as_deref(), Some("data.lvpk"));
        let document = lock.encode()?;
        assert_eq!(document.contains("auto_tag = true"), rule.is_empty());
        assert_eq!(document.contains("explicit_asset = true"), !rule.is_empty());
        assert_eq!(document.matches("data.lvpk").count(), 1);
        std::fs::write(root.path().join("louvre.lock"), document)?;
        let reloaded = Lock::read(root.path())?.unwrap();
        assert_eq!(reloaded, lock);
        let mut pinned = client(|url, _| {
            assert_eq!(url, format!("{RELEASE}data.lvpk"));
            bundled::package("json")?.bytes()
        });
        let (again, _) = solve::resolve(
            root.path(),
            &manifest,
            Some(&reloaded),
            None,
            true,
            false,
            &mut pinned,
        )?;
        assert_eq!(again, lock);
        let mut tampered = client(|_, _| Ok(b"substituted".to_vec()));
        assert!(
            solve::resolve(
                root.path(),
                &manifest,
                Some(&lock),
                None,
                true,
                false,
                &mut tampered
            )
            .is_err()
        );
    }
    Ok(())
}

#[test]
fn direct_release_uses_actual_adapter_version_and_ignores_foreign_platforms() -> Result<()> {
    let manifest: Manifest =
        toml::from_str("[dependencies]\njson={github='acme/demo', tag='v0.9.0'}")?;
    let mut github = client(|url, _| {
        let archive = bundled::package("json")?.bytes()?;
        let other = if crate::deps::target() == "linux-x64" {
            "macos-x64"
        } else {
            "linux-x64"
        };
        if url.starts_with(API) {
            return Ok(serde_json::to_vec(&fixture_release(json!([
                asset(&format!("json-99.0.0-{other}.lvpk"), b"bad"),
                asset("json.lvpk", &archive)
            ])))?);
        }
        assert_eq!(url, format!("{RELEASE}json.lvpk"));
        Ok(archive)
    });
    let root = tempfile::tempdir()?;
    let (lock, _) = solve::resolve(
        root.path(),
        &manifest,
        None,
        None,
        false,
        false,
        &mut github,
    )?;
    assert_eq!(lock.packages["json"].version, "0.1.2");
    Ok(())
}

#[test]
fn malformed_or_inconsistent_release_metadata_cannot_authorize_a_download() -> Result<()> {
    let spec = Spec {
        github: "acme/demo".into(),
        tag: Some("v0.9.0".into()),
        ..Default::default()
    };
    let missing = json!({"name":"json.lvpk", "size":2});
    let bad = json!({"name":"json.lvpk", "size":2, "digest":"sha256:abc"});
    let good = asset("json.lvpk", b"{}");
    for assets in [json!([missing]), json!([bad]), json!([good, good])] {
        let release = serde_json::from_value(fixture_release(assets))?;
        let mut git = Client::new(true);
        assert!(git.release_pins(&release, &spec, "json", false).is_err());
    }
    let mut git = client(|url, n| {
        if url.ends_with("registry.toml") {
            return Ok(b"altered".to_vec());
        }
        release_fetch(url, n)
    });
    let release = git.releases(&spec)?.remove(0);
    assert!(git.release_pins(&release, &spec, "json", false).is_err());
    let mut duplicate = client(|_, _| {
        let good = asset("json.lvpk", b"{}");
        Ok(serde_json::to_vec(&fixture_release(json!([good, good])))?)
    });
    assert!(duplicate.releases(&spec).is_err());
    Ok(())
}

fn native_fixture(url: &str, _: usize) -> Result<Vec<u8>> {
    assert_eq!(url, format!("{BASE}{SHA}"));
    Ok(zip(
        &[
            (
                "r/Cargo.toml",
                r#"[package]
name = "example-worker"
version = "1.0.0"
edition = "2021"
[package.metadata.louvre]
link = "worker-v1"
[features]
default = ["unwanted"]
unwanted = []
word = []
excel = []
[[bin]]
name = "selected"
path = "src/worker.rs"
"#,
            ),
            (
                "r/Cargo.lock",
                "version = 3\n[[package]]\nname='example-worker'\nversion='1.0.0'\n",
            ),
            (
                "r/src/worker.rs",
                r#"
#[cfg(any(feature="unwanted",not(feature="word"),not(feature="excel")))]
compile_error!("Cargo feature selection incorrect");
fn main() -> std::io::Result<()> { example_worker::serve() }
"#,
            ),
            (
                "r/src/lib.rs",
                r##"
#[cfg(any(feature="unwanted",not(feature="word"),not(feature="excel")))]
compile_error!("linked features were not preserved");
pub fn serve() -> std::io::Result<()> {
    let mut input = String::new();
    std::io::stdin().read_line(&mut input)?;
    assert!(input.contains("read"));
    println!("{}", r#"{"protocol":1,"id":1,"outcome":{"ok":"word+excel"}}"#);
    Ok(())
}
"##,
            ),
            ("r/LICENSE", "license"),
            (
                "r/package/src/index.luau",
                r#"local host=require("@sdk/host")
            return {read=function() return host.call("native.call",{package="office",method="read"}) end}"#,
            ),
            ("r/package/precompiled", "untrusted"),
            (
                "r/package/package.toml",
                r#"name = "office"
version = "1.0.0"
entry = "src/index.luau"
[native]
protocol = 1
methods = ["read"]
[native.binaries]
macos-arm64 = "precompiled"
"#,
            ),
        ],
        SHA,
    ))
}

#[test]
fn cargo_builds_selected_features_and_discards_checked_in_binaries() -> Result<()> {
    let root = tempfile::tempdir()?;
    let manifest: Manifest = toml::from_str(&format!(
        r#"
[native-dependencies]
office = {{ github="acme/demo", mode="source", rev="{SHA}", bin="selected", features=["word","excel"], default-features=false }}
"#
    ))?;
    let mut git = client(native_fixture);
    let (lock, graph) = solve::resolve(root.path(), &manifest, None, None, false, false, &mut git)?;
    let document = lock.encode()?;
    assert!(document.contains("default-features = false"));
    assert!(document.contains("features = [\"excel\", \"word\"]"));
    assert!(document.contains("bin = \"selected\""));
    assert_eq!(document.matches(SHA).count(), 1);
    std::fs::write(root.path().join("louvre.lock"), document)?;
    let reloaded = Lock::read(root.path())?.unwrap();
    assert_eq!(reloaded, lock);
    let pin = &reloaded.packages["office"];
    assert!(pin.builds_worker());
    assert!(pin.approval()?.is_none());
    assert!(graph["office"].archive.executables.is_empty());
    assert!(
        !root.path().join(".louvre").exists(),
        "solver must not run builds or install packages"
    );
    git.fetch = None;
    let worker = git.build(root.path(), "office", pin)?;
    assert_ne!(worker.bytes, b"untrusted");
    assert_eq!(
        worker.link_source.as_ref().unwrap(),
        &native_fixture(&format!("{BASE}{SHA}"), 0)?
    );
    assert!(!worker.path.exists());
    let mut changed = pin.clone();
    let Source::Github(ref mut spec) = changed.source else {
        panic!()
    };
    spec.features.remove("word");
    assert_ne!(worker_path(root.path(), "office", &changed)?, worker.path);
    let mut tampered = pin.clone();
    tampered.sha256 = "0".repeat(64);
    assert!(git.build(root.path(), "office", &tampered).is_err());
    let mut archive: Archive = serde_json::from_slice(&graph["office"].bytes)?;
    archive
        .executables
        .insert("macos-arm64".into(), "dGVzdA==".into());
    let mut extra = pin.clone();
    let data = archive.bytes()?;
    extra.sha256 = digest(&data);
    assert!(Selected::verify("office", extra, data).is_err());
    Ok(())
}

#[test]
fn legacy_assets_require_an_independent_digest_for_the_exact_package() -> Result<()> {
    let spec = Spec {
        github: "acme/demo".into(),
        tag: Some("v0.9.0".into()),
        asset: Some("data.lvpk".into()),
        ..Default::default()
    };
    let bytes = bundled::package("json")?.bytes()?;
    let release = serde_json::from_value(fixture_release(json!([
        {"name":"data.lvpk", "size": bytes.len(), "digest":null}
    ])))?;
    let mut github = client(release_fetch);
    assert!(github.release_pins(&release, &spec, "json", false).is_err());
    github.expected = Some(("other".into(), digest(&bytes)));
    assert!(github.release_pins(&release, &spec, "json", false).is_err());
    assert_eq!(github.downloaded, 0);
    github.expected = Some(("json".into(), "0".repeat(64)));
    assert!(github.release_pins(&release, &spec, "json", false).is_err());
    github.expected = Some(("json".into(), digest(&bytes)));
    let pins = github.release_pins(&release, &spec, "json", false)?;
    assert_eq!(pins[0].sha256, digest(&bytes));
    assert_eq!(github.bytes(&spec, &pins[0], "json")?, bytes);
    Ok(())
}

#[test]
fn the_application_must_explicitly_choose_the_correct_package_kind() -> Result<()> {
    let root = tempfile::tempdir()?;
    let manifest: Manifest = toml::from_str("[native-dependencies]\njson={github='acme/demo'}")?;
    let result = solve::resolve(
        root.path(),
        &manifest,
        None,
        None,
        false,
        false,
        &mut client(release_fetch),
    );
    assert!(result.unwrap_err().to_string().contains("remove --native"));
    let manifest: Manifest = toml::from_str(&format!(
        "[dependencies]\noffice={{github='acme/demo',mode='source',rev='{SHA}'}}"
    ))?;
    let result = solve::resolve(
        root.path(),
        &manifest,
        None,
        None,
        false,
        false,
        &mut client(native_fixture),
    );
    assert!(
        result
            .unwrap_err()
            .to_string()
            .contains("declare it with --native")
    );
    assert!(!root.path().join(".louvre").exists());
    Ok(())
}

// Serve the repository's actual CSV extension from a second, independent
// checkout. This reproduces the identical SDK and example package names
// that Cargo cannot represent twice as separate paths in a single lock.
#[cfg(feature = "desktop")]
fn linked_fixture(url: &str, max: usize) -> Result<Vec<u8>> {
    if url == format!("{BASE}{SHA}") {
        return native_fixture(url, max);
    }
    assert_eq!(
        url,
        format!("https://codeload.github.com/acme/csv/zip/{OLDER}")
    );
    let sources = tempfile::tempdir()?;
    let root = sources.path();
    crate::package::unpack_test_sources(root)?;
    let mut files = std::collections::BTreeMap::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(dir) = pending.pop() {
        for file in std::fs::read_dir(dir)? {
            let path = file?.path();
            if path.is_dir() {
                pending.push(path);
            } else {
                let rel = path
                    .strip_prefix(root)?
                    .to_str()
                    .unwrap()
                    .replace('\\', "/");
                files.insert(format!("r/{rel}"), std::fs::read_to_string(path)?);
            }
        }
    }
    for path in ["package.toml", "src/index.luau"] {
        let rel = format!("extensions/csv/package/{path}");
        let original = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join(&rel);
        files.insert(format!("r/{rel}"), std::fs::read_to_string(original)?);
    }
    Ok(zip(
        &files
            .iter()
            .map(|(n, v)| (n.as_str(), v.as_str()))
            .collect::<Vec<_>>(),
        OLDER,
    ))
}

/// Exercise two independently pinned libraries in a single application.
/// Run explicitly on a native desktop toolchain with an isolated LOUVRE_HOME.
/// Both source archives are local. No GitHub API or Release is needed.
#[cfg(feature = "desktop")]
#[test]
#[ignore = "compiles an entire optimized desktop application"]
fn linked_source_worker_roundtrip() -> Result<()> {
    use crate::optimize::{Mode as Optimization, Plan};
    use std::fs;
    let home = crate::native::home()?;
    if !home.ends_with("louvre-test-home") {
        let outer = tempfile::tempdir()?;
        let test = std::thread::current();
        let status = std::process::Command::new(std::env::current_exe()?)
            .args(["--exact", test.name().unwrap(), "--ignored", "--nocapture"])
            .env("LOUVRE_HOME", outer.path().join("louvre-test-home"))
            .status()?;
        assert!(status.success());
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let config = format!(
        r#"
entry = "src/main.luau"
[package]
name = "Office"
[native-dependencies]
csv = {{ github="acme/csv", mode="source", rev="{OLDER}", subdir="extensions/csv" }}
office = {{ github="acme/demo", mode="source", rev="{SHA}", bin="selected", features=["word","excel"], default-features=false }}
"#
    );
    let manifest: Manifest = toml::from_str(&config)?;
    let mut git = client(linked_fixture);
    let (lock, graph) = solve::resolve(root, &manifest, None, None, false, false, &mut git)?;
    git.fetch = None;
    fs::create_dir_all(root.join("src"))?;
    fs::write(root.join("louvre.toml"), config)?;
    fs::write(root.join("louvre.lock"), lock.encode()?)?;
    fs::write(
        root.join("src/main.luau"),
        r#"local office=require("office")
        assert(office.read()=="word+excel")
        local csv=require("csv")
        local row=csv.parse("article,amount\n\"print, 12\",680\n")[1]
        assert(row.article=="print, 12" and row.amount=="680")
        assert(csv.encode({"total"},{{"920"}})=="total\n920\n")
        return require("ui").Text{"Word, Excel and CSV"}"#,
    )?;
    let mut installed = std::collections::BTreeMap::new();
    for (name, pin) in &lock.packages {
        let worker = git.build(root, name, pin)?;
        let cache = crate::deps::cache_path(root, &pin.sha256);
        fs::create_dir_all(cache.parent().unwrap())?;
        fs::write(cache, &graph[name].bytes)?;
        fs::create_dir_all(worker.path.parent().unwrap())?;
        fs::write(&worker.path, &worker.bytes)?;
        fs::write(
            worker.path.with_extension("source"),
            worker.link_source.as_ref().unwrap(),
        )?;
        fs::create_dir_all(worker.approval.parent().unwrap())?;
        fs::write(
            &worker.approval,
            worker.approval.file_name().unwrap().to_str().unwrap(),
        )?;
        installed.insert(name.as_str(), worker);
    }
    let worker = &installed["office"];
    let source = worker.path.with_extension("source");
    let project = crate::Project::read(root, false)?;
    let active = Plan::new(&project, Optimization::Size)?;
    assert!(active.linked().is_empty());
    let named = ["office".to_owned(), "csv".to_owned()];
    let plan = active.with_links(root, &named)?;
    assert_eq!(
        plan.linked(),
        std::collections::BTreeSet::from(["csv", "office"])
    );
    let source_data = fs::read(&source)?;
    fs::write(&source, zip(&[("r/Cargo.toml", "changed")], SHA))?;
    assert!(
        Plan::new(&project, Optimization::Size)?
            .with_links(root, &named)
            .is_err()
    );
    fs::write(&source, source_data)?;
    let options = crate::build_args::parse(
        [
            root.as_os_str().to_owned(),
            "--optimize=size".into(),
            "--link-native".into(),
            "office".into(),
            "--link-native=csv".into(),
        ]
        .into_iter(),
    )?;
    crate::package::build(options)?;
    for worker in installed.values() {
        assert_eq!(
            fs::read(worker.path.with_extension("source"))?,
            *worker.link_source.as_ref().unwrap()
        );
        fs::remove_file(&worker.approval)?;
    }
    assert!(
        Plan::new(&project, Optimization::Size)?
            .with_links(root, &named)
            .is_err()
    );
    Ok(())
}
