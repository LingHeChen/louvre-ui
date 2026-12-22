use louvre_ui::{Event, Host, Result};
use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};

struct Guard(String, Rc<RefCell<Vec<String>>>);
impl Drop for Guard {
    fn drop(&mut self) {
        self.1.borrow_mut().push(format!("-{}", self.0));
    }
}

const BODY: &str = r#"local ui,h = require('ui'), require('host')
local visible=ui.state(true)
local value=ui.state("ready")
local widget=ui.component{key="meter",onMount=function()
    h.acquire("port","open","A")
    h.listen("feed","numbers",function(n) value:set(tostring(n)) end)
    h.after("delay",60000,function() error("stale") end)
end,render=function() return ui.Column{
    ui.Text{id="out",text=value},
    ui.Button{id="bad",onClick=function()
        h.acquire("port","open","X")
        h.cancel("feed")
        error("rollback")
    end},
    ui.Button{id="replace",onClick=function()
        h.acquire("port","open","unused")
        h.acquire("port","open","B")
        h.cancel("delay")
    end},
    ui.Button{id="hide",onClick=function() visible:set(false) end}
} end}
return ui.Column{ui.binding(function() return if visible:get() then widget else ui.Text{"hidden"} end)}"#;

#[test]
fn resources_obey_commit_rollback_ownership_and_replacement() -> Result<()> {
    let log = Rc::new(RefCell::new(Vec::new()));
    let captures = log.clone();
    let mut host = Host::new();
    host.register_resource("open", move |name: String| {
        let log = captures.clone();
        Ok(move || {
            log.borrow_mut().push(format!("+{name}"));
            Guard(name, log)
        })
    })?;
    host.register_event("numbers")?;
    let mut runtime = host.load(BODY)?;
    assert_eq!(runtime.resources().guards, 1);
    assert_eq!(runtime.resources().listeners, 1);
    assert_eq!(runtime.resources().timers, 1);
    assert!(runtime.dispatch("bad", Event::Press).is_err());
    assert_eq!(runtime.emit("numbers", 47)?, 1);
    assert_eq!(runtime.frame().find("out").unwrap().text, "47");
    assert_eq!(&*log.borrow(), &["+A"]);
    runtime.dispatch("replace", Event::Press)?;
    assert_eq!(&*log.borrow(), &["+A", "-A", "+B"]);
    assert_eq!(runtime.pending_tasks(), 0);
    runtime.dispatch("hide", Event::Press)?;
    assert_eq!(runtime.resources(), Default::default());
    assert_eq!(runtime.emit("numbers", 99)?, 0);
    assert!(runtime.emit("secret", 1).is_err());
    assert_eq!(&*log.borrow(), &["+A", "-A", "+B", "-B"]);
    runtime.reload(BODY)?;
    runtime.unmount()?;
    assert_eq!(&*log.borrow(), &["+A", "-A", "+B", "-B", "+A", "-A"]);
    Ok(())
}

#[test]
fn timer_wakes_an_idle_renderer_after_reloading_from_a_timer_free_vm() -> Result<()> {
    let mut app = Host::new().load("return require('ui').Text{}")?;
    let updates = app.updates();
    app.reload(
        r#"local ui,h=require("ui"),require("host")
        local text=ui.state("before")
        return ui.component{key="test",onMount=function()
            h.after("go", 10, function() text:set("after") end)
        end,render=function() return ui.Text{text=text} end}"#,
    )?;
    let deadline = Instant::now() + Duration::from_secs(2);
    while !updates.try_changed() {
        assert!(Instant::now() < deadline, "timer did not wake renderer");
        std::thread::yield_now();
    }
    assert_eq!(app.poll()?, 1);
    assert_eq!(app.frame().root.text, "after");
    assert_eq!(app.poll()?, 0);
    assert_eq!(app.resources(), Default::default());
    Ok(())
}
#[test]
fn permissions_cannot_be_broadened_and_are_enforced_after_mount() -> Result<()> {
    let mut host = Host::new();
    host.register("data", |_: ()| Ok(1))?;
    host.register_event("secret")?;
    let sandbox = host.restricted(["data"])?;
    assert!(sandbox.restricted(["secret"]).is_err());
    assert!(
        sandbox
            .load("return require('ui').Image{src='/etc/hosts'}")
            .is_err()
    );
    let mut app=sandbox.load(r#"local ui,h=require('ui'),require('host')
        assert(io==nil and os==nil and print==nil and debug==nil and loadstring==nil)
        assert(h.call('data')==1)
        local bad=ui.state(false)
        return ui.Column{
            ui.Button{id="break",onClick=function() bad:set(true) end},
            ui.Button{id="listen",onClick=function() h.listen("key","secret",function()end) end},
            ui.binding(function() return if bad:get() then ui.Image{src="/tmp/test"} else ui.Text{"safe"} end)
        }"#)?;
    assert!(app.dispatch("break", Event::Press).is_err());
    assert!(app.dispatch("listen", Event::Press).is_err());
    assert_eq!(app.frame().revision, 1);
    assert_eq!(app.resources(), Default::default());
    Ok(())
}
