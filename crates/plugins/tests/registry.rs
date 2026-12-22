use louvre_plugins::{Access, Plugin, Registry};
use louvre_ui::{Bundle, Event, Host, Result};
use serde_json::{Value, json};
use std::rc::Rc;

const ROOT: &str = r#"local ui=require("ui")
return ui.Column{ui.Slot{id="panels"},ui.Slot{id="footer"}}"#;
const CODE: &str = r#"local ui=require("ui")
local n=ui.state(0,"hits")
return ui.Button{id="tap",text=ui.binding(function()return tostring(n:get())end),
    onClick=function()n:set(n:get()+1)end}"#;
fn spec(id: &str) -> Value {
    json!({"id":id,"name":id,"version":"1.1.0","api":"^0.1",
        "contributes":[{"id":"main","point":"tools","entry":"src/main.luau"}]})
}
fn package(value: Value, code: &str) -> Result<Plugin> {
    Plugin::from_json(&value.to_string(), [("src/main.luau".into(), code.into())])
}
fn registry() -> Registry {
    let mut r = Registry::new();
    r.point("tools", "panels").unwrap();
    r.point("status", "footer").unwrap();
    r
}
fn dep(id: &str, requires: Value) -> Plugin {
    let mut manifest = spec(id);
    manifest["dependencies"] = requires;
    package(manifest, CODE).unwrap()
}

#[test]
fn multiple_contributions_shared_dependency_and_stable_order() -> Result<()> {
    let mut r = registry();
    let mut multi = spec("a.top");
    multi["contributes"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"details","point":"status","entry":"src/detail.luau"}));
    multi["dependencies"] = json!({"left":"^1.0","right":"~1.1"});
    let plugin = Plugin::from_json(
        &multi.to_string(),
        [
            ("src/main.luau".into(), CODE.into()),
            (
                "src/detail.luau".into(),
                "return require('ui').Text{id='message',text='ok'}".into(),
            ),
        ],
    )?;
    r.register(plugin, Access::enabled())?;
    r.register(dep("right", json!({"z":"^1.0"})), Access::enabled())?;
    r.register(dep("left", json!({"z":">=1.0, <2"})), Access::enabled())?;
    r.register(package(spec("z"), CODE)?, Access::enabled())?;
    let plan = r.resolve()?;
    assert_eq!(plan.order(), &["z", "left", "right", "a.top"]);
    assert_eq!(plan.modules().len(), 5);
    let app = r.start(&Host::new(), Bundle::single(ROOT)?)?;
    assert_eq!(app.frame().find("panels").unwrap().children.len(), 4);
    assert_eq!(app.frame().find("footer").unwrap().children[0].text, "ok");
    assert!(app.is_mounted("a.top.details"));
    Ok(())
}

#[test]
fn dependencies_api_points_and_manifest_are_strict() -> Result<()> {
    let mut r = registry();
    r.register(dep("a", json!({"b":"^1"})), Access::enabled())?;
    assert!(
        r.resolve()
            .unwrap_err()
            .to_string()
            .contains("missing dependency")
    );
    r.register(dep("b", json!({"a":"^1"})), Access::default())?;
    assert!(r.resolve().unwrap_err().to_string().contains("disabled"));
    r.enable("b", true)?;
    assert!(r.resolve().unwrap_err().to_string().contains("a -> b -> a"));
    let mut b = spec("b");
    b["api"] = json!("^2");
    r.replace(package(b, CODE)?)?;
    assert!(
        r.resolve()
            .unwrap_err()
            .to_string()
            .contains("requires API")
    );
    let mut b = spec("b");
    b["contributes"][0]["point"] = json!("unknown");
    r.replace(package(b.clone(), CODE)?)?;
    assert!(
        r.resolve()
            .unwrap_err()
            .to_string()
            .contains("unknown extension")
    );
    let duplicate = b["contributes"][0].clone();
    b["contributes"].as_array_mut().unwrap().push(duplicate);
    assert!(package(b, CODE).is_err());
    for (key, value) in [
        ("id", "../evil"),
        ("version", "vX"),
        ("api", "=/broken"),
        ("grants", "secret"),
    ] {
        let mut manifest = spec("bad");
        manifest[key] = json!(value);
        assert!(package(manifest, CODE).is_err(), "{key}");
    }
    assert!(
        r.register(package(spec("a"), CODE)?, Access::enabled())
            .is_err()
    );
    Ok(())
}

#[test]
fn runtime_and_catalog_survive_bad_upgrades_and_dependent_removal() -> Result<()> {
    let mut r = registry();
    r.register(package(spec("tools"), CODE)?, Access::enabled())?;
    r.register(dep("user", json!({"tools":"^1.1"})), Access::enabled())?;
    let mut app = r.start(&Host::new(), Bundle::single(ROOT)?)?;
    app.dispatch_module("tools.main", "tap", Event::Press)?;
    let original = app.frame().root.clone();
    let peer = app.module_id("user.main", "tap").unwrap();
    assert!(r.update(&mut app, |r| r.enable("tools", false)).is_err());
    assert!(r.update(&mut app, |r| r.remove("tools").map(drop)).is_err());
    let mut wrong = spec("tools");
    wrong["version"] = json!("2.0.0");
    assert!(
        r.update(&mut app, |r| r.replace(package(wrong, CODE)?))
            .is_err()
    );
    assert!(
        r.update(&mut app, |r| r
            .replace(package(spec("tools"), "error('broken')")?))
            .is_err()
    );
    assert!(Rc::ptr_eq(&original, &app.frame().root));
    assert_eq!(r.list().count(), 2);
    r.update(&mut app, |r| {
        r.replace(package(spec("tools"), &CODE.replace("+1", "+4"))?)
    })?;
    app.dispatch_module("tools.main", "tap", Event::Press)?;
    let key = app.module_id("tools.main", "tap").unwrap();
    assert_eq!(app.frame().find(&key).unwrap().text, "5");
    assert_eq!(app.module_id("user.main", "tap").unwrap(), peer);
    r.update(&mut app, |r| {
        r.enable("user", false)?;
        r.remove("tools")?;
        Ok(())
    })?;
    assert_eq!(app.modules().count(), 0);
    assert_eq!(r.list().count(), 1);
    Ok(())
}

#[test]
fn neither_requested_nor_host_granted_alone_is_sufficient() -> Result<()> {
    let mut host = Host::new();
    host.register("allowed", |_: ()| Ok("ok"))?;
    host.register("other", |_: ()| Ok("secret"))?;
    let mut manifest = spec("meter");
    manifest["permissions"] = json!(["allowed"]);
    let read = "return require('ui').Text{text=require('host').call('allowed')}";
    let mut r = registry();
    r.register(package(manifest.clone(), read)?, Access::enabled())?;
    assert!(r.resolve().unwrap_err().to_string().contains("grant"));
    r.set_access("meter", Access::enabled().grant("allowed").grant("other"))?;
    let mut app = r.start(&host, Bundle::single(ROOT)?)?;
    assert_eq!(app.frame().find("panels").unwrap().children[0].text, "ok");
    assert!(
        r.update(&mut app, |r| r
            .replace(package(manifest, &read.replace("allowed", "other"))?))
            .is_err()
    );
    assert!(
        r.update(&mut app, |r| r.set_access("meter", Access::enabled()))
            .is_err()
    );
    assert_eq!(app.frame().find("panels").unwrap().children[0].text, "ok");
    Ok(())
}

#[test]
fn updates_preserve_a_separate_host_module_even_when_all_plugins_are_removed() -> Result<()> {
    let mut r = registry();
    r.register(package(spec("sample"), CODE)?, Access::enabled())?;
    let mut app = r.start(&Host::new(), Bundle::single(ROOT)?)?;
    app.mount_module(louvre_ui::Module::new(
        "local",
        "panels",
        Bundle::single(CODE)?,
    ))?;
    app.dispatch_module("local", "tap", Event::Press)?;
    let local = app.module_id("local", "tap").unwrap();
    r.update(&mut app, |r| r.remove("sample").map(drop))?;
    assert_eq!(app.modules().count(), 1);
    assert_eq!(app.frame().find(&local).unwrap().text, "1");
    Ok(())
}
