use super::Project;
use std::{fs, process::Command};

#[test]
fn both_names_share_one_command_set_and_script_namespace() {
    let p = Project::create();
    let root = p.root();
    for (binary, name) in [
        (env!("CARGO_BIN_EXE_louvre"), "louvre"),
        (env!("CARGO_BIN_EXE_louvre-ui"), "louvre-ui"),
    ] {
        let run = |args: &[&str]| {
            let out = Command::new(binary)
                .args(args)
                .current_dir(&root)
                .output()
                .unwrap();
            assert!(out.status.success(), "{out:?}");
            String::from_utf8(out.stdout).unwrap()
        };
        assert_eq!(
            run(&["-V"]).trim(),
            format!("{name} {}", env!("CARGO_PKG_VERSION"))
        );
        let help = run(&["--help"]);
        for cmd in ["sync", "tree", "update", "lock", "install"] {
            assert!(help.contains(&format!("louvre {cmd} ")));
            assert_eq!(run(&["help", cmd]), run(&[cmd, "--help"]));
        }
        p.manifest(
            r#"
[dependencies]
json = "^0.1.2"
[scripts]
sync = ["louvre-ui", "list"]
tree = ["louvre", "scripts"]
legacy = "louvre-ui tree"
primary = "louvre tree"
"#,
        );
        run(&["lock", "--offline"]);
        run(&["sync", "--locked", "--offline"]);
        run(&["install", "--locked", "--offline"]);
        assert!(run(&["run", "sync"]).contains("json@0.1.2"));
        assert!(run(&["run", "tree"]).contains("legacy"));
        assert_eq!(run(&["run", "legacy"]), run(&["run", "primary"]));
        assert!(run(&["tree"]).contains("json@0.1.2"));
    }
}

#[test]
fn lock_only_writes_a_portable_flat_graph_and_tree_does_not_require_a_cache() {
    let p = Project::create();
    p.publish("leaf", "1.0.0", "", "return 42");
    for name in ["left", "right"] {
        p.publish(name, "1.0.0", "leaf='^1'", "return require('leaf')");
    }
    p.manifest("[dependencies]\nleft={registry='registry.toml'}\nright={registry='registry.toml'}");
    let root = p.root();
    let before = p.read("louvre.toml");
    p.exec(&["lock", "--offline"], true);
    let lock = p.read("louvre.lock");
    assert_eq!(before, p.read("louvre.toml"));
    assert!(lock.starts_with("format = 2\n"));
    assert_eq!(lock.matches("[[package]]").count(), 3);
    assert!(!lock.contains("[packages."));
    assert_eq!(lock.matches("dependencies = [\"leaf\"]").count(), 2);
    assert!(lock.contains("source = \"registry+registry.toml\""));
    assert!(!root.join(".louvre").exists());
    fs::rename(root.join("registry.toml"), root.join("absent")).unwrap();
    fs::rename(root.join("leaf-1.0.0.lvpk"), root.join("absent-leaf")).unwrap();
    let tree = p.exec(&["tree"], true);
    assert!(tree.contains("├── left@1.0.0") && tree.contains("└── right@1.0.0"));
    assert_eq!(tree.matches("leaf@1.0.0").count(), 2);
    assert_eq!(tree.matches("(*)").count(), 1);
    let output = p.exec(&["tree", "--json", "--offline"], true);
    let data: serde_json::Value = serde_json::from_str(&output).unwrap();
    assert_eq!(data["roots"], serde_json::json!(["left", "right"]));
    assert_eq!(
        data["packages"][1]["dependencies"],
        serde_json::json!(["leaf"])
    );
    assert_eq!(data["packages"][0]["dependencies"], serde_json::json!([]));
    assert!(!root.join(".louvre").exists());
    p.exec(&["sync", "--locked", "--offline"], false);
    assert_eq!(p.read("louvre.lock"), lock);
    fs::rename(root.join("absent-leaf"), root.join("leaf-1.0.0.lvpk")).unwrap();
    p.exec(&["sync", "--locked", "--offline"], true);
    p.exec(&["lock", "--offline"], true);
    assert_eq!(p.read("louvre.lock"), lock);
    p.exec(&["sync", "--locked", "--offline"], true);
    assert_eq!(p.read("louvre.lock"), lock);
}

#[test]
fn strict_sync_preserves_legacy_bytes_and_normal_sync_migrates_without_drift() {
    let p = Project::create();
    p.exec(&["add", "json", "--offline"], true);
    let current = p.read("louvre.lock");
    let entry: toml::Table = toml::from_str(&current).unwrap();
    let json = &entry["package"][0];
    let legacy = format!(
        "format = 1\nmanifest_sha256 = {}\n\n[packages.json]\nversion = {}\nsource = \"bundled\"\nsha256 = {}\nnative = false\n",
        entry["manifest_sha256"], json["version"], json["sha256"]
    );
    p.write("louvre.lock", &legacy);
    p.exec(&["sync", "--locked", "--offline"], true);
    assert!(p.exec(&["tree"], true).contains("json@0.1.2"));
    assert_eq!(p.read("louvre.lock"), legacy);
    p.exec(&["sync", "--offline"], true);
    assert_eq!(p.read("louvre.lock"), current);
    p.manifest("[dependencies]\nclassic = '^1'");
    p.exec(&["sync", "--locked", "--offline"], false);
    p.exec(&["tree"], false);
    assert_eq!(p.read("louvre.lock"), current);
    p.exec(&["sync", "--offline"], true);
    assert!(p.read("louvre.lock").contains("classic"));
}

#[test]
fn lock_and_tree_do_not_authorize_launch_or_install_native_packages() {
    let p = Project::create();
    let base = p.package("worker", "1.0.0", "", "return {}");
    fs::write(base.join("worker.bin"), "never launch").unwrap();
    let path = base.join("package.toml");
    let mut config = fs::read_to_string(&path).unwrap();
    config.push_str("\n[native]\nprotocol=1\nmethods=['read']\n[native.binaries]\n");
    for os in [
        "macos-arm64",
        "macos-x64",
        "windows-x64",
        "windows-arm64",
        "linux-x64",
        "linux-arm64",
    ] {
        config.push_str(&format!("{os}='worker.bin'\n"));
    }
    fs::write(path, config).unwrap();
    p.manifest("[native-dependencies]\nworker={path='worker-1.0.0'}");
    p.exec(&["lock", "--allow-native"], false);
    p.exec(&["lock", "--offline"], true);
    let locked = p.snapshot();
    assert!(locked.1.contains("source = \"path+worker-1.0.0\""));
    assert!(p.exec(&["tree"], true).contains("worker@1.0.0 (native"));
    assert!(!p.root().join(".louvre").exists());
    assert!(p.exec(&["sync", "--locked"], false).contains("unapproved"));
    assert!(!p.0.path().join("profile/approved").exists());
    assert_eq!(locked, p.snapshot());
    p.exec(&["sync", "--locked", "--allow-native"], true);
    assert_eq!(locked, p.snapshot());
    p.exec(&["revoke", "worker"], true);
    p.exec(&["lock", "--offline"], true);
    p.exec(&["tree", "--json"], true);
    p.exec(&["sync", "--locked", "--offline"], false);
}

#[test]
fn sync_prunes_only_unmodified_managed_files_even_after_a_separate_lock() {
    let p = Project::create();
    p.exec(&["add", "classic", "--offline"], true);
    p.exec(&["add", "json", "--offline"], true);
    let root = p.root();
    let cache = root.join(".louvre");
    let userfile = cache.join("types/my-own.luau");
    fs::write(&userfile, "user data").unwrap();
    fs::write(cache.join("types/classic.luau"), "hand edited").unwrap();
    p.manifest("");
    p.exec(&["lock", "--offline"], true);
    assert!(cache.join("types/json.luau").is_file());
    assert_eq!(cache.join("packages").read_dir().unwrap().count(), 2);
    p.exec(&["sync", "--locked", "--offline"], true);
    assert_eq!(cache.join("packages").read_dir().unwrap().count(), 0);
    assert!(!cache.join("types/json.luau").exists());
    assert_eq!(fs::read_to_string(userfile).unwrap(), "user data");
    assert_eq!(p.read(".louvre/types/classic.luau"), "hand edited");
    assert!(p.exec(&["tree"], true).contains("No dependencies"));
}

#[test]
fn strict_sync_and_tree_reject_changed_edges_and_duplicate_pins() {
    let p = Project::create();
    p.publish("child", "1.0.0", "", "return 1");
    p.publish("parent", "1.0.0", "child='^1'", "return require('child')");
    p.manifest("[dependencies]\nparent={registry='registry.toml'}");
    p.exec(&["lock", "--offline"], true);
    let lock = p.read("louvre.lock");
    let (_, suffix) = lock.split_once("[[package]]").unwrap();
    for bad in [
        format!("{lock}\n[[package]]{suffix}"),
        lock.replace("dependencies = [\"child\"]", "dependencies = [\"parent\"]"),
        lock.replace("dependencies = [\"child\"]", "dependencies = [\"absent\"]"),
        lock.replace(
            "dependencies = [\"child\"]",
            "dependencies = [\"child\",\"child\"]",
        ),
        lock.replace("dependencies = [\"child\"]", ""),
        lock.replace("format = 2", "format = 42"),
        lock.replace("artifact = \"child-1.0.0.lvpk\"\n", ""),
        lock.replacen("source = ", "mode = \"source\"\nsource = ", 1),
    ] {
        assert_ne!(lock, bad);
        p.write("louvre.lock", &bad);
        p.exec(&["tree"], false);
        p.exec(&["sync", "--locked", "--offline"], false);
        assert_eq!(p.read("louvre.lock"), bad);
    }
}

#[test]
fn lock_leaves_existing_install_state_untouched_and_sync_respects_the_guard() {
    let p = Project::create();
    p.manifest("[dependencies]\njson='^0.1.2'");
    let cache = p.root().join(".louvre");
    fs::create_dir(&cache).unwrap();
    p.exec(&["lock", "--offline"], true);
    assert_eq!(cache.read_dir().unwrap().count(), 0);
    let original = p.snapshot();
    let guard = fs::File::create(cache.join("install.lock")).unwrap();
    guard.try_lock().unwrap();
    for command in ["lock", "sync"] {
        assert!(
            p.exec(&[command, "--offline"], false)
                .contains("in progress")
        );
        assert_eq!(p.snapshot(), original);
    }
    drop(guard);
    fs::create_dir(cache.join("managed.json")).unwrap();
    p.exec(&["add", "classic", "--offline"], false);
    assert_eq!(p.snapshot(), original);
    assert!(!cache.join("packages").exists());
    p.exec(&["lock", "--offline"], true);
    let invalid = original.1.replace(
        "source = \"bundled\"",
        "source = \"bundled\"\nartifact = \"unrelated.lvpk\"",
    );
    p.write("louvre.lock", &invalid);
    p.exec(&["tree"], false);
    p.exec(&["sync", "--locked", "--offline"], false);
    assert_eq!(p.read("louvre.lock"), invalid);
}

#[test]
fn one_renamed_executable_can_run_scripts_using_both_spellings() {
    let p = Project::create();
    p.manifest("[scripts]\nfirst='louvre tree'\nsecond='louvre-ui tree'");
    let temp = p.0.path().join("my tools");
    fs::create_dir(&temp).unwrap();
    let exe = temp.join(format!("solo{}", std::env::consts::EXE_SUFFIX));
    fs::copy(env!("CARGO_BIN_EXE_louvre"), &exe).unwrap();
    for name in ["first", "second"] {
        let out = Command::new(&exe)
            .args(["run", name, "--", "--json"])
            .current_dir(p.root())
            .env("PATH", &temp)
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        let data: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(data, serde_json::json!({"roots":[],"packages":[]}));
    }
}

#[test]
fn offline_resolution_can_change_an_incompatible_pin_using_a_local_index() {
    let p = Project::create();
    for version in ["1.0.0", "2.0.0"] {
        p.publish("leaf", version, "", "return 42");
    }
    p.publish("alpha", "1.0.0", "leaf='^1'", "return require('leaf')");
    p.publish("alpha", "1.1.0", "leaf='^2'", "return require('leaf')");
    p.publish("beta", "1.0.0", "leaf='^1'", "return require('leaf')");
    let direct = "[dependencies]\nalpha={version='^1',registry='registry.toml'}";
    p.manifest(direct);
    p.exec(&["sync", "--offline"], true);
    assert!(p.exec(&["tree"], true).contains("alpha@1.1.0"));
    let initial = p.read("louvre.lock");
    p.manifest(&format!("{direct}\nbeta={{registry='registry.toml'}}"));
    p.exec(&["sync", "--locked", "--offline"], false);
    assert_eq!(p.read("louvre.lock"), initial);
    p.exec(&["lock", "--offline"], true);
    assert!(p.exec(&["tree"], true).contains("alpha@1.0.0"));
    p.exec(&["sync", "--locked", "--offline"], true);
    p.manifest(direct);
    p.exec(&["sync", "--offline"], true);
    assert!(p.exec(&["tree"], true).contains("alpha@1.0.0"));
    p.exec(&["update", "alpha", "--offline"], true);
    assert_eq!(p.read("louvre.lock"), initial);
}
