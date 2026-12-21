use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

fn run(cmd: &str, project: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_luau-ui"))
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
    assert!(ok("check", &app, &[]).contains("6 nodes"));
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
    fs::write(app.join(".luau-ui/ui.luau"), "user").unwrap();
    failure("new", &app, &[]);
    failure("sdk", &app, &[]);
    assert_eq!(
        fs::read_to_string(app.join(".luau-ui/ui.luau")).unwrap(),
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
