use louvre_ui::{Bundle, Event, Host, Module, Result};

const APP: &str = r#"local ui,h=require('ui'),require('host')
return ui.Column{
    ui.Button{id='set',onClick=function()
        h.action('draft.write','first') h.action('draft.write','last')
    end},
    ui.Button{id='bad',onClick=function()h.action('draft.write','oops') error("no")end},
    ui.Slot{id='tools'}
}"#;
const PANEL: &str = r#"local ui,h=require('ui'),require('host')
local value=ui.state(h.call("draft.read"))
return ui.component{key="listener",onMount=function()
    h.listen("subscription","draft.changed",function(s)value:set(value:get()..s)end)
end, render=function()
    return ui.Button{id="out",text=value,onClick=function()h.action("draft.write","leak")end}
end}"#;

#[test]
fn committed_channel_values_are_local_coalesced_and_permissioned() -> Result<()> {
    let mut host = Host::new();
    host.register_channel("draft", "initial/")?;
    let build = || {
        host.load_project(
            Bundle::single(APP)?,
            vec![
                Module::new("monitor", "tools", Bundle::single(PANEL)?)
                    .grant("draft.read")
                    .grant("draft.changed"),
            ],
        )
    };
    let mut a = build()?;
    let mut b = build()?;
    let key = a.module_id("monitor", "out").unwrap();
    assert!(a.dispatch("bad", Event::Press).is_err());
    assert_eq!(a.poll()?, 0);
    assert!(a.dispatch(&key, Event::Press).is_err());
    a.dispatch("set", Event::Press)?;
    assert_eq!(a.poll()?, 1);
    assert_eq!(a.frame().find(&key).unwrap().text, "initial/last");
    assert_eq!(b.poll()?, 0);
    assert_eq!(b.frame().find(&key).unwrap().text, "initial/");
    a.unmount_module("monitor")?;
    a.dispatch("set", Event::Press)?;
    assert_eq!(a.poll()?, 0);
    Ok(())
}

#[test]
fn reactive_feedback_is_bounded_and_does_not_pin_the_ui_thread() -> Result<()> {
    let mut host = Host::new();
    host.register_channel("x", "")?;
    let mut app = host.load(
        r#"local ui,h=require("ui"),require("host")
        return ui.component{key="test",onMount=function()
            h.listen("watch","x.changed",function(n) h.action("x.write",n.."a") end)
            h.action("x.write","1")
        end,render=function()return ui.Text{}end}"#,
    )?;
    assert!(app.poll().unwrap_err().to_string().contains("feedback"));
    assert_eq!(app.pending_tasks(), 0);
    assert_eq!(app.poll()?, 0);
    Ok(())
}
