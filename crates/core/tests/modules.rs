use luau_ui::{Bundle, Event, Host, Module, Result, Runtime, headless::Headless};
use std::{cell::RefCell, rc::Rc, sync::mpsc, time::Duration};

const APP: &str = r#"local ui=require('ui')
    local open=ui.state(true)
    return ui.Column{style={width=460,gap=8},
        ui.Button{'toggle',id='tap',onClick=function()open:set(not open:get())end},
        ui.binding(function() return if open:get() then ui.Slot{id='left'} else ui.Text{'off'} end),
        ui.Slot{id='right'},
    }"#;
const PANEL: &str = r#"local ui=require('ui')
    local count=ui.state(0,'count')
    return ui.component{key='root',render=function() return ui.Button{
        id='tap',text=tostring(count:get()),style={height=34,width=140},
        onClick=function() count:set(count:get()+1) end
    } end}"#;

fn module(id: &str, slot: &str, code: &str) -> Module {
    Module::new(id, slot, Bundle::single(code).unwrap())
}

fn label<'a>(rt: &'a Runtime, name: &str) -> &'a str {
    &rt.frame()
        .find(&rt.module_id(name, "tap").unwrap())
        .unwrap()
        .text
}

#[test]
fn isolated_events_layout_reload_and_cache_reuse() -> Result<()> {
    let mut app = Runtime::load(APP)?;
    app.mount_module(module("a", "left", PANEL))?;
    app.mount_module(module("b", "right", PANEL))?;
    app.mount_module(module("c", "right", PANEL))?;
    let sibling = app.frame().root.children[2].clone();
    let old = app.module_id("a", "tap").unwrap();
    let mut ui = Headless::default();
    app.render(&mut ui);
    let a = ui.bounds(&old).unwrap();
    let b = ui.bounds(&app.module_id("b", "tap").unwrap()).unwrap();
    let c = ui.bounds(&app.module_id("c", "tap").unwrap()).unwrap();
    assert!(a.y + a.height <= b.y && b.y + b.height <= c.y);
    assert!(ui.click(&mut app, a.x + 4., a.y + 4.)?);
    assert_eq!(label(&app, "a"), "1");
    assert_eq!(label(&app, "b"), "0");
    assert_eq!(app.frame().stats.rendered_components, 1);
    assert!(Rc::ptr_eq(&sibling, &app.frame().root.children[2]));
    let scope = app.frame().scope;
    let rev = app.frame().revision;
    let broken = Bundle::single("error('candidate failed')")?;
    assert!(app.reload_module("a", broken).is_err());
    assert_eq!(app.frame().revision, rev);
    app.dispatch(&old, Event::Press)?;
    app.reload_module(
        "a",
        Bundle::single(PANEL.replace("+1", "+4").replace("height=34", "height=62"))?,
    )?;
    assert_eq!(app.frame().stats.rendered_components, 1);
    assert!(app.dispatch(&old, Event::Press).is_err());
    assert_eq!(label(&app, "a"), "2");
    app.dispatch_module("a", "tap", Event::Press)?;
    assert_eq!(label(&app, "a"), "6");
    assert!(Rc::ptr_eq(&sibling, &app.frame().root.children[2]));
    assert_eq!(app.frame().scope, scope);
    app.render(&mut ui);
    let moved = ui.bounds(&app.module_id("b", "tap").unwrap()).unwrap();
    assert_eq!(moved.y - b.y, 28.);
    assert!(ui.click(&mut app, moved.x + 4., moved.y + 4.)?);
    assert_eq!(label(&app, "b"), "1");
    assert_eq!(label(&app, "c"), "0");
    app.unmount_module("a")?;
    assert!(app.frame().find("left").unwrap().children.is_empty());
    assert_eq!(label(&app, "b"), "1");
    Ok(())
}

#[test]
fn removed_slots_drop_resources_and_remount_cold() -> Result<()> {
    let mut host = Host::new();
    host.register_event("tick")?;
    let code = PANEL.replace(
        "key='root',",
        r#"key='root',onMount=function()
        local h=require('host')
        h.listen('e','tick',function(n) count:set(n) end)
        h.after('t',10000,function() error('leak') end)
    end,"#,
    );
    let mut app = host.load_project(
        Bundle::single(APP)?,
        vec![module("a", "left", &code).grant("tick")],
    )?;
    let old = app.module_id("a", "tap").unwrap();
    app.emit("tick", 8)?;
    assert_eq!(label(&app, "a"), "8");
    assert_eq!(app.pending_tasks(), 1);
    app.dispatch("tap", Event::Press)?;
    assert!(!app.is_mounted("a"));
    assert_eq!(app.resources(), Default::default());
    assert_eq!(app.emit("tick", 12)?, 0);
    app.dispatch("tap", Event::Press)?;
    assert!(app.is_mounted("a"));
    assert_eq!(app.resources().listeners, 1);
    assert_eq!(label(&app, "a"), "0");
    assert_eq!(app.frame().stats.rendered_components, 1);
    assert!(app.dispatch(&old, Event::Press).is_err());
    Ok(())
}

#[test]
fn policy_changes_clear_private_state_and_reject_ambient_authority() -> Result<()> {
    let mut host = Host::new();
    host.register("secret", |_: ()| Ok(42))?;
    let mut app = host.load(APP)?;
    let code = PANEL.replace("count:get()+1", "require('host').call('secret')");
    app.mount_module(module("a", "left", &code).grant("secret"))?;
    app.dispatch_module("a", "tap", Event::Press)?;
    assert_eq!(label(&app, "a"), "42");
    app.reconcile(None, vec![module("a", "left", &code)])?;
    assert_eq!(label(&app, "a"), "0");
    assert!(app.dispatch_module("a", "tap", Event::Press).is_err());
    for denied in [
        "return require('ui').Button{shortcut='mod+k'}",
        "return require('ui').Input{autofocus=true}",
        "return require('ui').Slot{id='nested'}",
        "return require('ui').Image{src='/tmp/test'}",
        "return require('ui').Button{id='@module/b/1/0/tap'}",
        "return require('ui').Text{ text = require('host').call('secret') }",
        "while true do end",
    ] {
        assert!(
            app.mount_module(module("bad", "left", denied)).is_err(),
            "{denied}"
        );
    }
    assert!(app.mount_module(module("a", "right", PANEL)).is_err());
    assert!(app.mount_module(module("bad/id", "right", PANEL)).is_err());
    assert!(app.mount_module(module("x", "tap", PANEL)).is_err());
    assert!(
        app.mount_module(module("b", "right", PANEL).grant("missing"))
            .is_err()
    );
    assert!(
        Runtime::load("return require('ui').Slot{ id='nested',require('ui').Text{} }").is_err()
    );
    assert!(Runtime::load("return require('ui').Div{id='@module/a/1/0/tap'}").is_err());
    Ok(())
}

#[test]
fn failed_batch_has_no_host_effects_and_cleanup_is_reverse_order() -> Result<()> {
    let log = Rc::new(RefCell::new(Vec::new()));
    let mut host = Host::new();
    let events = log.clone();
    host.register_action("mark", move |value: String| {
        let events = events.clone();
        Ok(move || events.borrow_mut().push(value))
    })?;
    let base = r#"local h,ui=require('host'),require('ui')
        return ui.component{key="m",onMount=function()
            h.action('mark','+NAME')
            return function()h.action('mark','-NAME')end
        end, render=function()return ui.Text{"ok"}end}"#;
    let make = |id: &str| module(id, "left", &base.replace("NAME", id)).grant("mark");
    let broken = module(
        "bad",
        "right",
        "return require('ui').Text{style={opacity=3}}",
    );
    assert!(
        host.load_project(Bundle::single(APP)?, vec![make("one"), broken.clone()])
            .is_err()
    );
    assert!(log.borrow().is_empty());
    let mut app = host.load_project(Bundle::single(APP)?, vec![make("one"), make("two")])?;
    let frame = app.frame().root.clone();
    assert!(
        app.reconcile(
            Some(Bundle::single(APP.replace("toggle", "updated"))?),
            vec![make("three"), broken]
        )
        .is_err()
    );
    assert!(Rc::ptr_eq(&frame, &app.frame().root));
    assert_eq!(&*log.borrow(), &["+one", "+two"]);
    app.unmount()?;
    assert_eq!(&*log.borrow(), &["+one", "+two", "-two", "-one"]);
    Ok(())
}

#[test]
fn removing_a_worker_module_cancels_without_closing_host_wakeups() -> Result<()> {
    let (tx, rx) = mpsc::channel();
    let mut host = Host::new();
    host.register_task("work", move |_: (), token| {
        tx.send("start").unwrap();
        while !token.is_cancelled() {
            std::thread::sleep(Duration::from_millis(1));
        }
        tx.send("stop").unwrap();
        Ok(1)
    })?;
    let work = PANEL.replace(
        "key='root',",
        r#"key='root',onMount=function()
        require('host').task('sleep','work',nil,function() error('cancelled callback') end)
    end,"#,
    );
    let mut app = host.load(APP)?;
    app.mount_module(module("worker", "left", &work).grant("work"))?;
    assert_eq!(rx.recv_timeout(Duration::from_secs(3)).unwrap(), "start");
    app.unmount_module("worker")?;
    assert_eq!(rx.recv_timeout(Duration::from_secs(3)).unwrap(), "stop");
    assert_eq!(app.poll()?, 0);
    let updates = app.updates();
    let timer = PANEL.replace(
        "key='root',",
        r#"key='root',onMount=function()
        require('host').after('later',5,function()count:set(7)end)
    end,"#,
    );
    app.mount_module(module("timer", "right", &timer))?;
    let end = std::time::Instant::now() + Duration::from_secs(3);
    while app.pending_tasks() != 0 {
        assert!(std::time::Instant::now() < end);
        if updates.try_changed() {
            app.poll()?;
        }
        std::thread::yield_now();
    }
    assert_eq!(label(&app, "timer"), "7");
    Ok(())
}
