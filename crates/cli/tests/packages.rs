//! Black box verification through the same commands as a downloaded CLI.
use std::{fs, path::PathBuf, process::Command};

#[path = "packages/sync.rs"]
mod sync;

struct Project(tempfile::TempDir);
impl Project {
    fn create() -> Self {
        let home = tempfile::tempdir().unwrap();
        let user = Self(home);
        user.exec(&["new", "my-app"], true);
        user
    }
    fn root(&self) -> PathBuf {
        self.0.path().join("my-app")
    }
    fn exec(&self, args: &[&str], pass: bool) -> String {
        let output = Command::new(env!("CARGO_BIN_EXE_louvre"))
            .args(args)
            .current_dir(if self.root().is_dir() {
                self.root()
            } else {
                self.0.path().to_owned()
            })
            .env("LOUVRE_HOME", self.0.path().join("profile"))
            .output()
            .unwrap();
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(output.status.success(), pass, "{args:?}\n{text}");
        text
    }
    fn read(&self, name: &str) -> String {
        fs::read_to_string(self.root().join(name)).unwrap()
    }
    fn write(&self, name: &str, data: &str) {
        fs::write(self.root().join(name), data).unwrap()
    }
    fn snapshot(&self) -> (String, String) {
        (self.read("louvre.toml"), self.read("louvre.lock"))
    }
    fn package(&self, name: &str, version: &str, deps: &str, src: &str) -> PathBuf {
        let base = self.root().join(format!("{name}-{version}"));
        fs::create_dir_all(base.join("src")).unwrap();
        let config = format!(
            "name={name:?}\nversion={version:?}\nentry='src/main.lua'\n[dependencies]\n{deps}\n"
        );
        fs::write(base.join("package.toml"), config).unwrap();
        fs::write(base.join("LICENSE"), "fixture").unwrap();
        fs::write(base.join("src/main.lua"), src).unwrap();
        base
    }
    fn publish(&self, name: &str, version: &str, deps: &str, src: &str) {
        let base = self.package(name, version, deps, src);
        let record = self.exec(&["pack", base.to_str().unwrap()], true);
        let index = self.root().join("registry.toml");
        let mut text = fs::read_to_string(&index).unwrap_or_else(|_| "format = 1\n".to_owned());
        text.push_str(&record);
        fs::write(index, text).unwrap();
    }
    fn manifest(&self, text: &str) {
        self.write("louvre.toml", &format!("entry='src/main.luau'\n{text}\n"));
    }
}

#[test]
fn pinned_upstream_sources_are_cached_in_the_vm_and_included_in_type_checks() {
    let p = Project::create();
    p.exec(&["add", "json"], true);
    p.exec(&["add", "classic"], true);
    assert!(p.read("louvre.toml").contains("# Run explicitly"));
    let source = r#"--!strict
local ui=require("@sdk/ui")
local json=require("json")
assert(json==require("@pkg/json"))
local Object=require("classic")
local Item=Object:extend()
assert(Item():is(Object))
local s=json.encode({hello="中文",rows={2,3}})
assert(json.decode(s).rows[2]==3)
return ui.Text{s}"#;
    p.write("src/main.luau", source);
    p.exec(&["check"], true);
    if std::env::var_os("LUAU_ANALYZE").is_some() {
        p.exec(&["check", "--types"], true);
        p.write(
            "src/main.luau",
            &source.replace("json.decode(s)", "json.decode(5)"),
        );
        assert!(p.exec(&["check", "--types"], false).contains("TypeError"));
        p.write("src/main.luau", source);
    }
    let old = p.snapshot();
    p.exec(&["install", "--locked", "--offline"], true);
    assert_eq!(p.snapshot(), old);
    p.exec(&["add", "json@^9"], false);
    p.exec(&["add", "ui"], false);
    p.exec(&["add", "json", "--native"], false);
    p.exec(&["add", "sqlite"], false);
    p.exec(
        &[
            "add",
            "other",
            "--registry",
            "http://example.invalid/index.toml",
        ],
        false,
    );
    assert_eq!(p.snapshot(), old);
    p.exec(&["remove", "json"], true);
    assert!(!p.exec(&["list"], true).contains("json@"));
    p.exec(&["check"], false);
    assert!(p.read("louvre.toml").contains("classic"));
}

#[test]
fn local_lua_packages_resolve_relative_files_and_never_run_install_scripts() {
    let p = Project::create();
    let dir = p.package(
        "greet",
        "1.0.0",
        "json='^0.1'",
        r#"local j=require("json")
local s=require("./word")
return j.decode(j.encode({message=s})).message"#,
    );
    fs::write(dir.join("src/word.luau"), "return 'hello'").unwrap();
    fs::write(dir.join(".env"), "not a dependency").unwrap();
    p.exec(&["add", "greet", "--path", "greet-1.0.0"], true);
    p.write(
        "src/main.luau",
        r#"local ui=require("ui")
assert(require("greet")=="hello")
assert(not pcall(require, "json"))
assert(not pcall(require,"../packages/greet/src/main"))
return ui.Text{"ok"}"#,
    );
    p.exec(&["check"], true);
    let source = p.read("src/main.luau");
    if std::env::var_os("LUAU_ANALYZE").is_some() {
        p.write(
            "src/main.luau",
            r#"--!strict
local ui = require("@sdk/ui")
local word: string = require("greet")
return ui.Text{word}"#,
        );
        p.exec(&["check", "--types"], true);
        p.write("src/main.luau", &source);
    }
    let old = p.snapshot();
    fs::write(dir.join("src/word.luau"), "return 'world'").unwrap();
    p.exec(&["install", "--locked", "--offline"], true);
    p.exec(&["check"], true);
    assert_eq!(old, p.snapshot());
    p.exec(&["update", "greet"], true);
    assert_ne!(p.read("louvre.lock"), old.1);
    p.exec(&["check"], false);
    p.write(
        "src/main.luau",
        r#"assert(require("greet")=="world") return require("ui").Text{"ok"}"#,
    );
    p.exec(&["check"], true);
    fs::write(dir.join("src/word.lua"), "return 'collision'").unwrap();
    let saved = p.snapshot();
    p.exec(&["update"], false);
    assert_eq!(p.snapshot(), saved);
    p.exec(&["remove", "greet"], true);
    assert!(!p.read("louvre.lock").contains("json"));
}

#[test]
fn registry_resolves_shared_versions_and_replays_offline() {
    let p = Project::create();
    for (v, value) in [("1.0.0", "1"), ("2.0.0", "2")] {
        p.publish("shared", v, "", &format!("return {value}"));
    }
    p.publish("alpha", "1.0.0", "shared='^1'", "return require('shared')");
    p.publish("alpha", "1.1.0", "shared='^2'", "return require('shared')");
    p.publish("beta", "1.0.0", "shared='^1'", "return require('shared')");
    p.manifest("[dependencies]\nalpha={version='^1',registry='registry.toml'}\nbeta={version='^1',registry='registry.toml'}");
    p.exec(&["install"], true);
    let locked = p.read("louvre.lock");
    assert!(p.exec(&["list"], true).contains("alpha@1.0.0"));
    p.write(
        "src/main.luau",
        "assert(require('alpha')==1 and require('beta')==1) return require('ui').Text{'ok'}",
    );
    p.exec(&["check"], true);
    p.exec(&["install", "--locked", "--offline"], true);
    assert_eq!(locked, p.read("louvre.lock"));
    p.exec(&["remove", "beta"], true);
    p.exec(&["update"], true);
    assert!(p.exec(&["list"], true).contains("alpha@1.1.0"));
    fs::remove_file(p.root().join("registry.toml")).unwrap();
    p.exec(&["install", "--locked", "--offline"], true);
    p.write(
        "src/main.luau",
        "assert(require('alpha')==2) return require('ui').Text{'ok'}",
    );
    p.exec(&["check"], true);
}

#[test]
fn lock_drift_tamper_and_unreachable_nodes_are_rejected() {
    let p = Project::create();
    p.publish("util", "1.0.0", "", "return 42");
    p.exec(&["add", "util", "--registry", "registry.toml"], true);
    let (text, lock) = p.snapshot();
    p.write("louvre.toml", &text.replace("^1.0.0", "^2"));
    p.exec(&["install", "--locked"], false);
    p.exec(&["check"], false);
    p.write("louvre.toml", &text);
    p.write(
        "louvre.lock",
        &lock.replace("sha256 = \"", "sha256 = \"../"),
    );
    p.exec(&["check"], false);
    p.write("louvre.lock", &lock);
    let cache = p.root().join(".louvre/packages");
    let path = cache.read_dir().unwrap().next().unwrap().unwrap().path();
    fs::write(&path, "{}").unwrap();
    assert!(p.exec(&["check"], false).contains("checksum mismatch"));
    fs::remove_file(path).unwrap();
    p.write("util-1.0.0.lvpk", "{}");
    assert!(
        p.exec(&["install", "--locked"], false)
            .contains("checksum mismatch")
    );
    assert_eq!(lock, p.read("louvre.lock"));
}

#[test]
fn malformed_packages_never_replace_the_manifest() {
    let p = Project::create();
    p.publish("first", "1.0.0", "second='1'", "return 1");
    p.publish("second", "1.0.0", "first='1'", "return 2");
    let original = p.read("louvre.toml");
    assert!(
        p.exec(&["add", "first", "--registry", "registry.toml"], false)
            .contains("cycle")
    );
    assert_eq!(p.read("louvre.toml"), original);
    assert!(!p.root().join("louvre.lock").exists());
    let dir = p.package("extra", "1.0.0", "", "return 1");
    let mut manifest = fs::read_to_string(dir.join("package.toml")).unwrap();
    manifest.push_str("[scripts]\npostinstall='exit 1'\n");
    fs::write(dir.join("package.toml"), manifest).unwrap();
    p.exec(&["pack", "extra-1.0.0"], false);
    p.write(
        "registry.toml",
        &p.read("registry.toml")
            .replace("first-1.0.0.lvpk", "../first-1.0.0.lvpk"),
    );
    p.exec(&["add", "first", "--registry", "registry.toml"], false);
    assert_eq!(p.read("louvre.toml"), original);
}

#[test]
fn standalone_scripts_do_not_inherit_package_permissions() {
    let p = Project::create();
    p.exec(&["add", "json"], true);
    p.write(
        "src/isolated.luau",
        "local j=require('json') return require('ui').Text{j.encode(42)}",
    );
    p.exec(&["check", "src/isolated.luau"], false);
    p.write(
        "src/main.luau",
        "local ui=require('ui') return ui.Text{require('json').encode(42)}",
    );
    p.exec(&["check"], true);
}

#[test]
fn first_install_can_be_pinned_to_an_independently_obtained_digest() {
    use sha2::{Digest, Sha256};
    let p = Project::create();
    p.publish("trusted", "1.0.0", "", "return 123");
    let original = p.read("louvre.toml");
    for name in ["com1", "lpt9", "nul", "ui", "a/b"] {
        assert!(p.exec(&["add", name], false).contains("reserved package"));
    }
    let args = |hash: &str, pass| {
        p.exec(
            &[
                "add",
                "trusted",
                "--registry",
                "registry.toml",
                "--sha256",
                hash,
            ],
            pass,
        )
    };
    assert!(args("abcdef", false).contains("SHA-256"));
    assert!(args(&"0".repeat(64), false).contains("checksum mismatch"));
    assert_eq!(p.read("louvre.toml"), original);
    assert!(!p.root().join("louvre.lock").exists());
    let sha = format!(
        "{:x}",
        Sha256::digest(p.read("trusted-1.0.0.lvpk").as_bytes())
    );
    args(&sha, true);
    assert!(p.read("louvre.lock").contains(&sha));
}

#[cfg(unix)]
#[test]
fn install_rejects_linked_destinations_and_preserves_manifest_permissions() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let p = Project::create();
    let file = p.root().join("louvre.toml");
    fs::set_permissions(&file, fs::Permissions::from_mode(0o640)).unwrap();
    let contents = p.read("louvre.toml");
    let dir = p.root().join(".louvre");
    fs::create_dir_all(&dir).unwrap();
    symlink(&file, dir.join("install.lock")).unwrap();
    p.exec(&["add", "json"], false);
    assert_eq!(p.read("louvre.toml"), contents);
    fs::remove_file(dir.join("install.lock")).unwrap();
    symlink(p.root(), dir.join("types")).unwrap();
    p.exec(&["add", "json"], false);
    assert!(!p.root().join("json.luau").exists());
    assert_eq!(p.read("louvre.toml"), contents);
    fs::remove_file(dir.join("types")).unwrap();
    p.exec(&["add", "json"], true);
    assert_eq!(file.metadata().unwrap().permissions().mode() & 0o777, 0o640);
}

#[test]
fn install_rejects_wrong_architecture_and_implicit_native_dependencies() {
    let p = Project::create();
    let package = p.package("third", "1.0.0", "", "return 123");
    let nonlocal = if cfg!(target_os = "linux") {
        "windows-x64"
    } else {
        "linux-x64"
    };
    fs::write(package.join("worker"), "do not execute").unwrap();
    let manifest = fs::read_to_string(package.join("package.toml")).unwrap();
    fs::write(package.join("package.toml"),format!("{manifest}\n[native]\nprotocol=1\nmethods=['read']\n[native.binaries]\n{nonlocal}='worker'\n")).unwrap();
    let old = p.read("louvre.toml");
    p.exec(&["pack", "third-1.0.0"], true);
    p.exec(&["add", "third", "--path", "third-1.0.0.lvpk"], false);
    assert!(
        p.exec(
            &["add", "third", "--path", "third-1.0.0.lvpk", "--native"],
            false
        )
        .contains("executable for third")
    );
    assert_eq!(p.read("louvre.toml"), old);
    assert!(!p.root().join("louvre.lock").exists());
    assert!(!p.0.path().join("profile/approved").exists());
}

#[test]
fn github_flags_and_manifest_validation_fail_before_network_or_writes() {
    let p = Project::create();
    p.exec(&["add", "json", "--offline"], true);
    let before = p.snapshot();
    let invalid: &[&[&str]] = &[
        &["--source"],
        &["--github", "owner/repo", "--prebuilt", "--source"],
        &["--github", "owner/repo", "--mode", "auto"],
        &["--github", "owner/repo", "--tag", "a", "--tag", "b"],
        &["--github", "owner/repo", "--source", "--rev", "12345"],
        &["--github", "owner/repo", "--subdir", "src"],
        &["--github", "owner/repo", "--asset", "../file.lvpk"],
        &[
            "--github",
            "owner/repo",
            "--source",
            "--asset",
            "other.lvpk",
        ],
        &["--github", "owner/repo", "--features", "word"],
        &["--github", "owner/repo", "--source", "--features", "word"],
        &[
            "--github",
            "owner/repo",
            "--source",
            "--native",
            "--bin",
            "../bin",
        ],
        &[
            "--github",
            "owner/repo",
            "--native",
            "--source",
            "--features",
            "--locked",
        ],
        &["--github", "owner/repo", "--path", "vendor"],
        &["--github", "owner/repo", "--registry", "registry.toml"],
        &[
            "--github",
            "owner/repo",
            "--source",
            "--subdir",
            "../outside",
        ],
        &["--github", "owner/repo.git"],
        &["--github", "https://example.com/owner/repo"],
        &["--github", "https://token@github.com/org/repo"],
        &["--github", "owner/repo@../other"],
        &["--github", "owner/repo@a?foo"],
    ];
    for flags in invalid {
        let mut args = vec!["add", "demo", "--offline"];
        args.extend_from_slice(flags);
        let error = p.exec(&args, false);
        assert!(
            !error.contains("offline mode"),
            "{args:?} bypassed validation"
        );
        assert_eq!(before, p.snapshot());
    }
    for args in [
        &[
            "add",
            "github.com/org/demo@v1.0.0",
            "--prebuilt",
            "--offline",
        ][..],
        &[
            "add",
            "https://github.com/org/demo",
            "--mode",
            "source",
            "--offline",
        ],
        &[
            "add",
            "org/repo/extensions/csv@v1.0.0",
            "--native",
            "--source",
            "--offline",
        ],
        &[
            "add",
            "demo@^1",
            "--github",
            "org/repo",
            "--native",
            "--mode",
            "source",
            "--bin",
            "demo",
            "--features",
            "word,excel",
            "--no-default-features",
            "--offline",
        ],
    ] {
        let error = p.exec(args, false);
        assert!(error.contains("offline mode"), "{args:?} {error}");
        assert_eq!(before, p.snapshot());
    }
    assert!(!p.0.path().join("profile/approved").exists());
    assert!(!p.root().join(".louvre/builds").exists());
    for rule in [
        "github='owner/repo',mode='unknown'",
        "github='owner/repo',path='vendor'",
        "github='owner/repo',registry='registry.toml'",
        "github='owner/repo',mode='source',rev='abcdef'",
        "github='owner/repo',mode='source',subdir='/absolute'",
        "github='org/repo',mode='source',tag='v1',rev='1111111111111111111111111111111111111111'",
        "github='org/repo',mode='source',features=['word']",
    ] {
        p.manifest(&format!("[dependencies]\ndemo = {{ {rule} }}"));
        let error = p.exec(&["install", "--offline"], false);
        assert!(
            !error.contains("offline mode"),
            "{rule} bypassed validation"
        );
        assert_eq!(before.1, p.read("louvre.lock"));
    }
}
