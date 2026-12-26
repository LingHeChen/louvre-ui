use super::*;
use louvre_ui::Event;

fn sample() -> Result<Payload> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/workbench");
    let project = Project::read(&dir, false)?;
    let info = Metadata::new(&dir, &project, None)?;
    Payload::build(&project, info, &dir, &[])
}

#[test]
fn compiled_workbench_keeps_shared_modules_events_and_grants() -> Result<()> {
    let data = sample()?.encode()?;
    let mut file = Cursor::new(b"test runner".to_vec());
    file.get_mut().extend_from_slice(&data);
    let app = Payload::read(&mut file)?.expect("footer");
    let (mut rt, _) = app.into_app()?;
    rt.poll()?;
    assert_eq!(rt.frame().stats.nodes, 72);
    let modules: Vec<_> = rt.modules().collect();
    assert_eq!(modules.len(), 3);
    assert!(
        modules
            .iter()
            .all(|m| m.bundle().files().values().all(String::is_empty))
    );
    let goal = modules.iter().find(|m| m.id() == "goal.progress").unwrap();
    assert!(goal.grants().contains("workspace.result.read"));
    assert!(!goal.grants().contains("workspace.text.read"));
    rt.dispatch_module("goal.progress", "target-300", Event::Press)?;
    rt.poll()?;
    let percent = rt.module_id("goal.progress", "percent").unwrap();
    assert_eq!(rt.frame().find(&percent).unwrap().text, "52%");
    rt.dispatch("draft", Event::Text("新文章".to_owned()))?;
    rt.poll()?;
    assert_eq!(rt.frame().find(&percent).unwrap().text, "1%");
    rt.unmount()?;
    Ok(())
}

#[test]
fn malformed_and_mismatched_payloads_are_rejected_before_vm_load() -> Result<()> {
    let mut app = sample()?;
    assert!(Payload::read(&mut Cursor::new(b"unrelated executable"))?.is_none());
    let mut data = app.encode()?;
    let len = data.len();
    data[1] ^= 1;
    assert!(Payload::read(&mut Cursor::new(&data)).is_err());
    data[len - 24..len - 16].copy_from_slice(&u64::MAX.to_le_bytes());
    assert!(Payload::read(&mut Cursor::new(data)).is_err());
    assert!(platform::format(Some("native"), Some(Path::new("conflict.dmg"))).is_err());
    app.metadata.name = "A & B".into();
    assert!(validate_name(&app.metadata.name).is_ok());
    for bad in [
        "",
        "../bad",
        "aux",
        "con.txt",
        "a\"b",
        "COM1",
        "bad.",
        "C:\\\\path",
        "foo:*",
    ] {
        assert!(validate_name(bad).is_err(), "{bad}");
    }
    Ok(())
}

#[test]
fn packaging_includes_declared_images_and_omits_script_commands_and_source_comments() -> Result<()>
{
    let temp = tempfile::tempdir()?;
    let dir = temp.path();
    fs::create_dir(dir.join("src"))?;
    fs::create_dir(dir.join("assets"))?;
    fs::write(
        dir.join("louvre.toml"),
        r#"
[package]
name = "测试 图像"
version = "1.2.3"
identifier = "org.example.picture"
assets = ["assets/picture.svg"]
[scripts]
build = "echo DO_NOT_DISTRIBUTE"
"#,
    )?;
    fs::write(
        dir.join("src/main.luau"),
        r#"-- PRIVATE_SOURCE_COMMENT
        local ui=require("@sdk/ui")
        return ui.Image {src="assets/picture.svg"}"#,
    )?;
    let image = b"<svg xmlns='http://www.w3.org/2000/svg' width='10' height='10'/>";
    fs::write(dir.join("assets/picture.svg"), image)?;
    fs::write(dir.join(".env"), "not in the output")?;
    let project = Project::read(dir, false)?;
    let make =
        |list: &[String]| Payload::build(&project, Metadata::new(dir, &project, None)?, dir, list);
    let packed = make(&project.package.assets)?;
    assert_eq!(packed.metadata.version, "1.2.3");
    assert!(!serde_json::to_string(&packed)?.contains("DO_NOT_DISTRIBUTE"));
    let doc = serde_json::to_value(&packed)?;
    let text = doc["app"]["src/main.luau"].as_str().unwrap();
    use base64::{Engine, engine::general_purpose::STANDARD};
    let binary = STANDARD.decode(text)?;
    assert!(!String::from_utf8_lossy(&binary).contains("PRIVATE_SOURCE_COMMENT"));
    let (app, images) = packed.into_app()?;
    assert_eq!(images.len(), 1);
    assert_eq!(images["assets/picture.svg"], image);
    assert_eq!(app.frame().root.src, "assets/picture.svg");
    Desktop::new().with_images(images)?;
    app.unmount()?;
    for name in [
        "../secret",
        "/absolute",
        "assets/../louvre.toml",
        "assets\\bad",
        "missing.png",
    ] {
        assert!(make(&[name.into()]).is_err(), "{name}");
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(dir.join("assets"), dir.join("alias"))?;
        assert!(make(&["alias/picture.svg".into()]).is_err());
    }
    Ok(())
}

#[test]
fn compiled_app_embeds_only_explicit_production_env_and_uses_packaged_mode() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path();
    fs::create_dir(dir.join("src"))?;
    fs::write(
        dir.join("louvre.toml"),
        r#"
[package]
name="Env example"
version="1.2.3"
identifier="org.example.env"
[env]
public=["API"]
[env.defaults]
KEY="DEFAULT_SECRET"
"#,
    )?;
    fs::write(dir.join(".env"), "API=dev\nKEY=ENV_SECRET\n")?;
    fs::write(dir.join(".env.local"), "API=LOCAL_SECRET\n")?;
    fs::write(
        dir.join(".env.production"),
        "API=https://example.org\nKEY=PROD_SECRET\n",
    )?;
    fs::write(
        dir.join("src/main.luau"),
        r#"
    local env=require("env")
    if env.isPackaged then
        assert(env.mode=="production" and not env.isDev and not env.has("KEY"))
        assert(require("app").version=="1.2.3")
    end
    return require("ui").Text{env.get("API")}"#,
    )?;
    let project = Project::read(dir, false)?;
    let app = project.start()?;
    assert_eq!(app.frame().root.text, "LOCAL_SECRET");
    let mut payload = Payload::build(&project, Metadata::new(dir, &project, None)?, dir, &[])?;
    let serialized = serde_json::to_string(&payload)?;
    assert!(!serialized.contains("_SECRET"));
    assert!(!serialized.contains(".env.local"));
    let encoded = payload.encode()?;
    let (runtime, _) = Payload::read(&mut std::io::Cursor::new(encoded))?
        .unwrap()
        .into_app()?;
    assert_eq!(runtime.frame().root.text, "https://example.org");
    Ok(())
}
