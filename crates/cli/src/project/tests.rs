use super::*;
use louvre_ui::{Event, headless::Headless};
use std::rc::Rc;

fn workbench() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/workbench")
}

fn text(rt: &Runtime, name: &str, id: &str) -> String {
    let id = rt.module_id(name, id).unwrap();
    rt.frame().find(&id).unwrap().text.clone()
}

#[test]
fn workbench_uses_live_editor_data_and_cleans_up_hidden_slots() -> Result<()> {
    let project = Project::read(&workbench(), true)?;
    let mut rt = project.start()?;
    assert_eq!(rt.modules().count(), 3);
    rt.poll()?;
    assert_eq!(rt.resources().listeners, 3);
    assert_eq!(text(&rt, "statistics.summary", "characters"), "158");
    assert_eq!(text(&rt, "statistics.summary", "paragraphs"), "3");
    assert_eq!(text(&rt, "goal.progress", "percent"), "79%");

    let mut ui = Headless::default();
    rt.render(&mut ui);
    let btn = ui
        .bounds(&rt.module_id("goal.progress", "target-300").unwrap())
        .unwrap();
    assert!(ui.click(&mut rt, btn.x + 2., btn.y + 2.)?);
    assert_eq!(text(&rt, "goal.progress", "percent"), "52%");
    let body = "蓝色海岸\n\n新的段落 🌅";
    rt.dispatch("draft", Event::Text(body.into()))?;
    rt.poll()?;
    assert_eq!(text(&rt, "statistics.summary", "characters"), "9");
    assert_eq!(text(&rt, "statistics.summary", "paragraphs"), "2");
    assert_eq!(text(&rt, "goal.progress", "percent"), "3%");
    for _ in 0..2 {
        assert!(rt.shortcut("mod+j")?);
        rt.poll()?;
    }
    assert_eq!(rt.frame().find("draft").unwrap().text, body);
    assert!(rt.shortcut("mod+e")?);
    assert_eq!(rt.resources().listeners, 1);
    assert!(!rt.is_mounted("goal.progress"));
    assert!(rt.is_mounted("statistics.reading"));
    rt.dispatch("draft", Event::Text("新草稿".into()))?;
    rt.poll()?;
    rt.shortcut("mod+e")?;
    rt.poll()?;
    assert_eq!(rt.resources().listeners, 3);
    assert_eq!(text(&rt, "statistics.summary", "characters"), "3");
    assert_eq!(text(&rt, "goal.progress", "hint"), "再写 197 个字符就达标");
    rt.unmount()?;
    Ok(())
}

#[test]
fn hot_reload_reuses_unmodified_contributions_and_recovers_from_a_broken_plugin() -> Result<()> {
    let source = workbench();
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    for file in ["louvre.toml", "plugins.json"] {
        fs::copy(source.join(file), root.join(file))?;
    }
    fs::create_dir(root.join("src"))?;
    for (file, contents) in sources(&source)? {
        fs::write(root.join(file), contents)?;
    }
    for id in ["statistics", "goal"] {
        let plugin = catalog::load(&source.join("plugins").join(id))?;
        let dir = root.join("plugins").join(id);
        fs::create_dir_all(dir.join("src"))?;
        fs::write(
            dir.join("plugin.json"),
            serde_json::to_string(plugin.manifest())?,
        )?;
        for (file, contents) in plugin.sources().files() {
            fs::write(dir.join(file), contents)?;
        }
    }
    let mut rt = Project::read(root, true)?.start()?;
    rt.poll()?;
    rt.dispatch_module("goal.progress", "target-300", Event::Press)?;
    rt.dispatch("draft", Event::Text("纸上旅行".into()))?;
    rt.poll()?;
    let original = rt.frame().root.clone();
    let label_before = rt.module_id("statistics.summary", "characters");
    let previous = rt.module_id("goal.progress", "target-300");
    let path = root.join("plugins/goal/src/progress.luau");
    let correct = fs::read_to_string(&path)?;
    fs::write(&path, "error('broken')")?;
    let error = Project::read(root, true)?
        .reload(&mut rt)
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("goal.progress") && error.contains("src/progress.luau:1"),
        "{error}"
    );
    assert!(Rc::ptr_eq(&original, &rt.frame().root));
    fs::write(&path, correct.replace("option(500)", "option(600)"))?;
    Project::read(root, true)?.reload(&mut rt)?;
    rt.poll()?;
    assert_eq!(
        label_before,
        rt.module_id("statistics.summary", "characters")
    );
    assert_ne!(previous, rt.module_id("goal.progress", "target-300"));
    assert_eq!(text(&rt, "goal.progress", "hint"), "再写 296 个字符就达标");
    assert_eq!(rt.frame().find("draft").unwrap().text, "纸上旅行");
    rt.dispatch_module("goal.progress", "target-600", Event::Press)?;
    assert_eq!(text(&rt, "goal.progress", "hint"), "再写 596 个字符就达标");
    Ok(())
}

#[test]
fn sdk_upgrades_only_generated_configuration_after_validation() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let rc = root.join(".luaurc");
    let custom = r#"{"aliases":{"sdk":"./shared"},"languageMode":"strict"}"#;
    fs::write(&rc, custom)?;
    assert!(sdk(root).is_err());
    assert_eq!(fs::read_to_string(&rc)?, custom);
    assert!(!root.join(SDK_ALIAS).exists());

    let old = format!("{PREVIOUS_SDK_CONFIG}\n");
    fs::write(&rc, &old)?;
    let dest = root.join(SDK_ALIAS);
    fs::create_dir(&dest)?;
    let conflict = dest.join("host.luau");
    fs::write(&conflict, "handwritten")?;
    assert!(sdk(root).is_err());
    assert_eq!(fs::read_to_string(&rc)?, old);
    assert_eq!(fs::read_to_string(&conflict)?, "handwritten");
    assert!(!dest.join("ui.luau").exists());
    fs::remove_file(conflict)?;
    sdk(root)?;
    sdk(root)?;
    let settings: serde_json::Value = serde_json::from_str(&fs::read_to_string(&rc)?)?;
    assert_eq!(settings["aliases"]["sdk"], SDK_ALIAS);
    for (name, contents) in SDK {
        assert_eq!(fs::read_to_string(dest.join(name))?, contents);
    }
    Ok(())
}

#[test]
fn standalone_and_project_reload_retain_named_state_and_roll_back_errors() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path().join("app");
    scaffold(&dir)?;
    let single = tmp.path().join("示例.luau");
    let original = include_str!("../../../../examples/hello.luau");
    for (root, entry) in [
        (single.clone(), single),
        (dir.clone(), dir.join("src/main.luau")),
    ] {
        fs::write(&entry, original)?;
        let mut app = Project::read(&root, true)?.start()?;
        app.dispatch("increment", Event::Press)?;
        assert_eq!(app.frame().find("value").unwrap().text, "已点击 1 次");
        let current = app.frame().root.clone();
        fs::write(&entry, "return {broken = }")?;
        assert!(Project::read(&root, true)?.reload(&mut app).is_err());
        assert!(Rc::ptr_eq(&current, &app.frame().root));
        fs::write(&entry, original.replace("已点击", "已累计"))?;
        Project::read(&root, true)?.reload(&mut app)?;
        assert_eq!(app.frame().find("value").unwrap().text, "已累计 1 次");
        app.dispatch("increment", Event::Press)?;
        assert_eq!(app.frame().find("value").unwrap().text, "已累计 2 次");
        app.unmount()?;
    }
    Ok(())
}
