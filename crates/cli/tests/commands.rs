use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

fn run(cmd: &str, project: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_louvre-ui"))
        .arg(cmd)
        .arg(project)
        .args(args)
        .output()
        .unwrap()
}
fn ok(cmd: &str, project: &Path, args: &[&str]) -> String {
    let output = run(cmd, project, args);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}
fn failure(cmd: &str, project: &Path, args: &[&str]) -> String {
    let output = run(cmd, project, args);
    assert!(!output.status.success());
    String::from_utf8(output.stderr).unwrap()
}

#[test]
fn create_validate_inspect_and_protect_existing_files() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("中文 工程");
    ok("new", &app, &[]);
    ok("sdk", &app, &[]);
    assert!(ok("check", &app, &[]).contains("8 nodes"));
    let json = ok("inspect", &app, &["--json"]);
    assert!(!json.contains("你好"));
    let frame: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(frame["focus"], serde_json::json!(["increment"]));
    let button = &frame["nodes"][5];
    assert_eq!(button["kind"], "Button");
    assert_eq!(button["bounds"][2], 144.0);
    assert!(
        button["location"]
            .as_str()
            .unwrap()
            .starts_with("src/counter.luau:")
    );
    fs::write(app.join("src/unused.luau"), "--!strict\nreturn {bad = }").unwrap();
    assert!(failure("check", &app, &[]).contains("src/unused.luau:2"));
    fs::write(app.join(".louvre-ui/ui.luau"), "user").unwrap();
    failure("new", &app, &[]);
    failure("sdk", &app, &[]);
    assert_eq!(
        fs::read_to_string(app.join(".louvre-ui/ui.luau")).unwrap(),
        "user"
    );
}

#[test]
#[cfg(unix)]
fn reject_out_of_tree_sources() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("test");
    ok("new", &app, &[]);
    std::os::unix::fs::symlink(dir.path(), app.join("src/external")).unwrap();
    assert!(failure("check", &app, &[]).contains("symbolic"));
}

#[test]
fn check_types_when_analyzer_is_available() {
    if std::env::var_os("LUAU_ANALYZE").is_none() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("sample");
    ok("new", &app, &[]);
    ok("check", &app, &["--types"]);
    fs::write(app.join("src/typo.luau"),"--!strict\nlocal ui = require('@sdk/ui')\nui.state(0):set('bad')\nreturn ui.Button{onClick=5,style={height='bad'}}").unwrap();
    let output = run("check", &app, &["--types"]);
    assert!(!output.status.success());
    let report = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(report.matches("TypeError").count() >= 3, "{report}");
}

fn plugin(app: &Path, args: &[&str], should_succeed: bool) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_louvre-ui"))
        .arg("plugin")
        .args(args)
        .arg("--project")
        .arg(app)
        .output()
        .unwrap();
    let message = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        output.status.success(),
        should_succeed,
        "{args:?}: {message}"
    );
    message
}

#[test]
fn plugin_install_manage_rollback_and_reinstall() {
    let root = tempfile::tempdir().unwrap();
    let app = root.path().join("app");
    let source = root.path().join("sample");
    ok("new", &app, &[]);
    ok("new", &source, &["--plugin"]);
    assert!(ok("check", &source, &[]).contains("static plugin"));
    let path = source.to_str().unwrap();
    plugin(&app, &["add", path], true);
    assert!(plugin(&app, &["list"], true).contains("sample  enabled"));
    assert!(ok("inspect", &app, &[]).contains("@module/sample.main/"));
    assert!(app.join("plugins/sample/src/main.luau").is_file());
    plugin(&app, &["add", path], false);
    plugin(&app, &["disable", "sample"], true);
    assert!(!ok("inspect", &app, &[]).contains("@module/"));
    plugin(&app, &["enable", "sample"], true);
    if std::env::var_os("LUAU_ANALYZE").is_some() {
        ok("check", &app, &["--types"]);
    }
    plugin(&app, &["remove", "sample"], true);
    assert!(app.join("plugins/sample/src/main.luau").is_file());
    assert!(plugin(&app, &["add", path], true).contains("registered"));
}

#[test]
fn catalog_resolves_dependencies_before_writing_and_keeps_permissions_separate() {
    let root = tempfile::tempdir().unwrap();
    let app = root.path().join("app");
    ok("new", &app, &[]);
    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/workbench/plugins");
    let stats = examples.join("statistics");
    let goal = examples.join("goal");
    let add_stats = [
        "add",
        stats.to_str().unwrap(),
        "--grant",
        "workspace.text.read",
        "--grant",
        "workspace.text.changed",
        "--grant",
        "workspace.result.write",
    ];
    let add_goal = [
        "add",
        goal.to_str().unwrap(),
        "--grant",
        "workspace.result.read",
        "--grant",
        "workspace.result.changed",
    ];
    assert!(plugin(&app, &add_goal, false).contains("missing dependency"));
    assert!(plugin(&app, &add_stats[..2], false).contains("missing host grant"));
    assert!(!app.join("plugins.json").exists());
    assert!(!app.join("plugins").exists());
    plugin(&app, &add_stats, true);
    plugin(&app, &add_goal, true);
    let path = app.join("plugins.json");
    let before = fs::read(&path).unwrap();
    for op in ["remove", "disable"] {
        plugin(&app, &[op, "statistics"], false);
    }
    assert_eq!(before, fs::read(&path).unwrap());
    plugin(&app, &["revoke", "goal", "workspace.result.read"], true);
    assert!(plugin(&app, &["list"], true).contains("goal  disabled"));
    plugin(&app, &["enable", "goal"], false);
    plugin(&app, &["grant", "goal", "workspace.result.read"], true);
    plugin(&app, &["enable", "goal"], true);
    fs::write(
        app.join("plugins/goal/src/progress.luau"),
        "error('broken')",
    )
    .unwrap();
    plugin(&app, &["disable", "goal"], true);
    plugin(&app, &["remove", "goal"], true);
    plugin(&app, &add_goal, false);
    assert_eq!(
        fs::read_to_string(app.join("plugins/goal/src/progress.luau")).unwrap(),
        "error('broken')"
    );
    assert!(plugin(&app, &["list"], true).contains("statistics  enabled"));
    fs::write(&path, "{\"../escape\":{\"enabled\":true}}").unwrap();
    assert!(failure("check", &app, &[]).contains("invalid plugin id"));
}

#[test]
fn cli_and_scaffolds_use_the_same_product_name() {
    let cli = env!("CARGO_BIN_EXE_louvre-ui");
    let output = |flag| {
        let result = Command::new(cli).arg(flag).output().unwrap();
        assert!(result.status.success());
        String::from_utf8(result.stdout).unwrap()
    };
    assert_eq!(
        output("--version").trim(),
        concat!("louvre-ui ", env!("CARGO_PKG_VERSION"))
    );
    let help = output("--help");
    assert!(help.starts_with("Louvre UI"));
    assert!(help.contains("louvre-ui dev"));
    assert!(help.contains("louvre-ui plugin add"));

    let root = tempfile::tempdir().unwrap();
    let app = root.path().join("app");
    let addon = root.path().join("counter");
    assert!(ok("new", &app, &[]).contains("louvre-ui dev"));
    assert!(ok("new", &addon, &["--plugin"]).contains("louvre-ui plugin add"));
    assert!(
        fs::read_to_string(app.join("src/main.luau"))
            .unwrap()
            .contains("Louvre UI")
    );
    for project in [app, addon] {
        let config: serde_json::Value =
            serde_json::from_slice(&fs::read(project.join(".luaurc")).unwrap()).unwrap();
        assert_eq!(config["aliases"]["sdk"], "./.louvre-ui");
        for name in ["ui.luau", "host.luau"] {
            let text = fs::read_to_string(project.join(".louvre-ui").join(name)).unwrap();
            assert!(text.contains("Generated by louvre-ui sdk."));
        }
    }
}
