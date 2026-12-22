//! A complete Rust host. No filesystem loader or GPUI is required.
use louvre_plugins::{Access, Plugin, Registry};
use louvre_ui::{Bundle, Event, Host, Module, Result};

fn main() -> Result<()> {
    let mut host = Host::new();
    host.register_event("document.changed")?;
    let root = Bundle::single(
        r#"
        local ui = require("ui")
        return ui.Column { ui.Slot { id = "tools" } }
    "#,
    )?;
    let plugin = Plugin::from_json(
        r#"{
            "id":"sample", "name":"Title", "api":"^0.1", "version":"1.0.0",
            "permissions":["document.changed"],
            "contributes":[{"id":"panel","point":"toolbar","entry":"main.luau"}]
        }"#,
        [(
            "main.luau".into(),
            r#"
            local ui, host = require("ui"), require("host")
            local title = ui.state("Untitled")
            return ui.component {
                key="heading",
                onMount=function()
                    host.listen("title","document.changed",function(value) title:set(value) end)
                end,
                render=function() return ui.Text { id="title", text=title } end,
            }
        "#
            .into(),
        )],
    )?;
    let mut registry = Registry::new();
    registry.point("toolbar", "tools")?;
    registry.register(plugin, Access::enabled().grant("document.changed"))?;
    let mut ui = registry.start(&host, root)?;
    // The application also owns an independent, unprivileged widget.
    ui.mount_module(Module::new(
        "local",
        "tools",
        Bundle::single(
            r#"
        local ui=require("ui")
        local clicked=ui.state("ready")
        return ui.Button { id="go",text=clicked,onClick=function()clicked:set("ok")end }
    "#,
        )?,
    ))?;
    ui.dispatch_module("local", "go", Event::Press)?;
    let stable = ui.module_id("local", "go").unwrap();
    assert_eq!(ui.emit("document.changed", "Hello")?, 1);
    let title = ui.module_id("sample.panel", "title").unwrap();
    assert_eq!(ui.frame().find(&title).unwrap().text, "Hello");
    registry.update(&mut ui, |plugins| plugins.enable("sample", false))?;
    assert_eq!(ui.emit("document.changed", "ignored")?, 0);
    assert_eq!(ui.frame().find(&stable).unwrap().text, "ok");
    assert_eq!(ui.resources().listeners, 0);
    println!("Plugin released, host widget retained");
    ui.unmount()
}
