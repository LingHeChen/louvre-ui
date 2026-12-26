use louvre_ui::{Bundle, Host, Module, Result, Runtime};

fn app() -> Result<Runtime> {
    let mut runtime = Host::new().load(include_str!("../slot.luau"))?;
    let panel = Bundle::single(
        r#"
        local ui = require("ui")
        return ui.Text { "来自独立模块的展品说明", id = "caption" }
    "#,
    )?;
    runtime.mount_module(Module::new("guide", "details", panel))?;
    Ok(runtime)
}

#[cfg(feature = "desktop")]
fn main() -> Result<()> {
    louvre_gpui::run(app()?)
}

#[cfg(not(feature = "desktop"))]
fn main() -> Result<()> {
    app()?.unmount()
}

#[test]
fn slot_mounts_and_detaches() -> Result<()> {
    let mut runtime = app()?;
    let id = runtime.module_id("guide", "caption").unwrap();
    assert_eq!(
        runtime.frame().find(&id).unwrap().text,
        "来自独立模块的展品说明"
    );
    runtime.unmount_module("guide")?;
    assert!(runtime.frame().find(&id).is_none());
    runtime.unmount()
}
