use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

fn run(dir: &Path, args: &[&str], success: bool) -> Output {
    let out = Command::new(env!("CARGO_BIN_EXE_louvre-ui"))
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap();
    assert_eq!(out.status.success(), success, "{args:?}\n{out:?}");
    out
}

fn ok(dir: &Path, args: &[&str]) -> String {
    String::from_utf8(run(dir, args, true).stdout).unwrap()
}

const HELLO: &str = r#"--!strict
local ui = require("@sdk/ui")
return ui.Text { id="hello", text="Hello" }
"#;

#[test]
fn standalone_is_isolated_and_keeps_its_filename() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let file = "早上好 demo.luau";
    fs::write(dir.join(file), HELLO).unwrap();
    fs::write(dir.join("unrelated.luau"), "error(").unwrap();
    fs::write(dir.join("louvre.toml"), "invalid##").unwrap();
    fs::write(dir.join("plugins.json"), "[1").unwrap();
    assert!(ok(dir, &["check", file]).contains("1 nodes"));
    let out = ok(dir, &["inspect", file, "--json"]);
    let frame: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(frame["nodes"][0]["location"], format!("{file}:3"));
    if std::env::var_os("LUAU_ANALYZE").is_some() {
        ok(dir, &["check", file, "--types"]);
    }
    assert_eq!(fs::read_dir(dir).unwrap().count(), 4);
    fs::write(dir.join(file), "return { broken = }").unwrap();
    let report = run(dir, &["check", file], false);
    assert!(String::from_utf8_lossy(&report.stderr).contains(&format!("{file}:1")));
    fs::write(dir.join(file), r#"return require("./unrelated")"#).unwrap();
    let report = run(dir, &["check", file], false);
    assert!(String::from_utf8_lossy(&report.stderr).contains("missing module"));
}

#[test]
fn migrate_legacy_manifest_without_overwriting_or_falling_back() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    fs::create_dir(root.join("src")).unwrap();
    fs::write(root.join("src/start.luau"), HELLO).unwrap();
    let original = r#"{"entry":"src/start.luau","scripts":{"quick":"louvre-ui check ."},"extensions":{"a":"b"}}"#;
    fs::write(root.join("ui.json"), original).unwrap();
    ok(root, &["check"]);
    ok(root, &["migrate"]);
    assert_eq!(fs::read_to_string(root.join("ui.json")).unwrap(), original);
    let config = root.join("louvre.toml");
    let before = fs::read_to_string(&config).unwrap();
    assert!(before.contains("[extensions]") && before.contains("[scripts]"));
    run(root, &["migrate"], false);
    assert_eq!(fs::read_to_string(&config).unwrap(), before);
    fs::write(root.join("ui.json"), "{} not valid").unwrap();
    assert!(ok(root, &["run", "quick"]).contains("1 nodes"));
    fs::write(root.join("ui.json"), original).unwrap();
    fs::write(config, "[package\n").unwrap();
    let e = run(root, &["check"], false);
    assert!(String::from_utf8_lossy(&e.stderr).contains("louvre.toml"));
}

#[test]
fn scripts_use_project_directory_and_forward_args_only_to_main() {
    let temp = tempfile::tempdir().unwrap();
    let base = temp.path();
    ok(base, &["new", "有 空格"]);
    let dir = base.join("有 空格");
    let path = dir.join("louvre.toml");
    assert!(path.exists() && !dir.join("ui.json").exists());
    ok(base, &["run", "check", "--project", "有 空格"]);
    let body = fs::read_to_string(&path).unwrap();
    fs::write(
        &path,
        format!(
            "{body}\n{}",
            r#"
preverify = "echo pre >> history"
verify = "louvre-ui inspect ."
postverify = "echo post >> history"
args = ["louvre-ui", "new"]
"my:check" = ["louvre-ui", "check", "."]
fail = "exit 7"
postfail = "echo bad >> history"
recurse = ["louvre-ui", "run", "recurse"]
"#
        ),
    )
    .unwrap();
    assert!(ok(base, &["scripts", "有 空格"]).contains("my:check"));
    ok(dir.as_path(), &["check"]);
    assert!(!dir.join("history").exists());
    let json = ok(
        base,
        &["run", "verify", "--project", "有 空格", "--", "--json"],
    );
    let frame: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(frame["focus"], serde_json::json!(["increment"]));
    let file = "signed & echo unexpected";
    ok(&dir, &["run", "args", "--", file]);
    assert!(dir.join(file).join("louvre.toml").exists());
    ok(&dir, &["run", "my:check"]);
    fs::create_dir(dir.join("verify")).unwrap();
    ok(&dir, &["script", "verify"]);
    assert_eq!(run(&dir, &["run", "fail"], false).status.code(), Some(7));
    assert_eq!(
        fs::read_to_string(dir.join("history"))
            .unwrap()
            .lines()
            .map(str::trim)
            .collect::<Vec<_>>(),
        ["pre", "post", "pre", "post"]
    );
    run(&dir, &["run", "nonexistent"], false);
    run(&dir, &["run", "recurse"], false);
}

#[test]
fn shell_arguments_are_not_commands() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    fs::write(
        dir.join("louvre.toml"),
        "[scripts]\nmake = 'louvre-ui new'\n",
    )
    .unwrap();
    ok(dir, &["run", "make", "--", "hello & echo attack"]);
    assert!(dir.join("hello & echo attack/louvre.toml").is_file());
    #[cfg(unix)]
    {
        ok(dir, &["run", "make", "--", "$(touch injected)"]);
        assert!(!dir.join("injected").exists());
    }
    #[cfg(windows)]
    {
        run(dir, &["run", "make", "--", "%PATH%"], false);
    }
}

#[test]
fn new_single_file_does_not_clobber_existing_content() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    ok(root, &["new", "hello.luau"]);
    assert!(ok(root, &["check", "hello.luau"]).contains("4 nodes"));
    fs::write(root.join("hello.luau"), "local changes").unwrap();
    run(root, &["new", "hello.luau"], false);
    assert_eq!(
        fs::read_to_string(root.join("hello.luau")).unwrap(),
        "local changes"
    );
    assert_eq!(fs::read_dir(root).unwrap().count(), 1);
    assert!(ok(root, &["package", "--help"]).contains("--format"));
}

#[test]
fn type_check_sibling_project_and_single_file_with_same_stem() {
    if std::env::var_os("LUAU_ANALYZE").is_none() {
        return;
    }
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    ok(root, &["new", "demo"]);
    ok(root, &["new", "demo.luau"]);
    ok(root, &["check", "demo.luau", "--types"]);
    ok(root, &["check", "demo", "--types"]);
    ok(&root.join("demo"), &["check", "--types"]);
    fs::write(
        root.join("demo/src/bad.luau"),
        "--!strict\nlocal n:number='not a number'\nreturn n",
    )
    .unwrap();
    run(root, &["check", "demo", "--types"], false);
}
