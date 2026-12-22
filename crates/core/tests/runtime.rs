use louvre_ui::{Error, Event, Host, Result, Row, Rows, Runtime};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

fn log_host() -> Result<(Host, Rc<RefCell<Vec<String>>>)> {
    let mut host = Host::new();
    let log = Rc::new(RefCell::new(Vec::new()));
    let events = log.clone();
    host.register_action("record", move |s: String| {
        let events = events.clone();
        Ok(move || events.borrow_mut().push(s))
    })?;
    Ok((host, log))
}

#[test]
fn shorthand_generated_ids_are_targetable_and_automatic_invalidation_is_local() -> Result<()> {
    let mut rt = Runtime::load(
        r#"
        local ui = require("ui")
        local count = ui.state(0)
        local stable = ui.component{ key="stable", render=function()
            return ui.Text{"untouched",id="stable"}
        end }
        local child = ui.component{ key="child", render=function()
            return ui.Button{tostring(count:get()),onClick=function() count:set(count:get()+1) end}
        end }
        return ui.component{ key="outer",render=function() return ui.Column{stable,child} end }
    "#,
    )?;
    let old = rt.frame().clone();
    let id = old.focus_order().pop().unwrap();
    assert_eq!(old.stats.rendered_components, 3);
    rt.dispatch(&id, Event::Press)?;
    let next = rt.frame();
    assert_eq!(next.stats.rendered_components, 1);
    assert_eq!(next.stats.reused, 1);
    assert!(Rc::ptr_eq(&old.root.children[0], &next.root.children[0]));
    assert_eq!(old.find(&id).unwrap().text, "0");
    assert_eq!(next.find(&id).unwrap().text, "1");
    Ok(())
}

#[test]
fn computed_prunes_dependencies_batches_and_skips_equal_outputs() -> Result<()> {
    let mut rt = Runtime::load(
        r#"
        local ui = require("ui")
        local a, b, useA = ui.state(1), ui.state(10), ui.state(true)
        local selected = ui.computed(function()
            if useA:get() then return a:get() else return b:get() end
        end)
        local even = ui.computed(function() return selected:get()%2==0 end)
        local badge = ui.component{key="badge",render=function()
            return ui.Text{id="badge",text=tostring(even:get())}
        end}
        return ui.Row{badge,ui.Button{id="add",onClick=function()
            ui.batch(function()
                a:set(a:get()+1)
                assert(selected:get()==(if useA:get() then a:get() else b:get()))
                a:set(a:get()+1)
            end)
        end},ui.Button{id="switch",onClick=function() useA:set(not useA:get()) end}}
    "#,
    )?;
    rt.dispatch("add", Event::Press)?;
    assert_eq!(rt.frame().stats.rendered_components, 0);
    assert_eq!(rt.frame().stats.reused, rt.frame().stats.nodes);
    rt.dispatch("switch", Event::Press)?;
    assert_eq!(rt.frame().find("badge").unwrap().text, "true");
    rt.dispatch("add", Event::Press)?;
    assert_eq!(rt.frame().stats.rendered_components, 0);
    Ok(())
}

#[test]
fn lifecycle_stabilizes_and_disposes_in_reverse_order_exactly_once() -> Result<()> {
    let (host, log) = log_host()?;
    let mut app = host.load(r#"
        local ui, host = require("ui"), require("host")
        local visible, n = ui.state(true), ui.state(0)
        local function record(msg) host.action("record",msg) end
        local child = ui.component{key="child",render=function()
            return ui.Text{id="out",text=tostring(n:get())}
        end, onMount=function()
            record("mount child")
            n:set(1)
            return function() record("clean child") end
        end, onUpdate=function() record("update child") end, onUnmount=function() record("leave child") end}
        local parent = ui.component{key="parent",render=function() return ui.Column{child} end,
            onMount=function() record("mount parent") end, onUnmount=function() record("leave parent") end}
        return ui.Column{ui.Button{id="hide",onClick=function() visible:set(not visible:get()) end},
            ui.Button{id="inc",onClick=function() n:set(n:get()+1) end},
            ui.binding(function() return if visible:get() then parent else ui.Text{"-"} end)}
    "#)?;
    assert_eq!(app.frame().find("out").unwrap().text, "1");
    assert_eq!(app.frame().stats.passes, 2);
    app.dispatch("inc", Event::Press)?;
    app.dispatch("hide", Event::Press)?;
    app.unmount()?;
    assert_eq!(
        *log.borrow(),
        [
            "mount parent",
            "mount child",
            "update child",
            "clean child",
            "leave child",
            "leave parent"
        ]
    );
    Ok(())
}

#[test]
fn failure_restores_state_handlers_actions_and_the_exact_committed_tree() -> Result<()> {
    let (host, log) = log_host()?;
    let mut app = host.load(r#"
        local ui, host = require("ui"),require("host")
        local fail, n = ui.state(false), ui.state(0)
        local function click() n:set(n:get()+1) host.action("record","ok") end
        return ui.component{key="root",render=function()
            return ui.Column{
                ui.Button{id="go",text=tostring(n:get()),onClick=if fail:get() then error else click},
                ui.Button{id="bad",onClick=function()
                    fail:set(true) n:set(42) host.action("record","discard")
                end},
                if fail:get() then ui.Slider{id="invalid",min=20,max=2} else ui.Text{"safe"}
            }
        end}
    "#)?;
    let before = app.frame().clone();
    assert!(app.dispatch("bad", Event::Press).is_err());
    assert_eq!(app.frame().revision, before.revision);
    assert!(Rc::ptr_eq(&app.frame().root, &before.root));
    app.dispatch("go", Event::Press)?;
    assert_eq!(app.frame().find("go").unwrap().text, "1");
    assert_eq!(*log.borrow(), ["ok"]);
    Ok(())
}

#[test]
fn route_scope_does_not_reuse_equal_component_keys_and_rolls_back_errors() -> Result<()> {
    let (host, events) = log_host()?;
    let mut rt = host.load(
        r#"
        local ui, host = require("ui"),require("host")
        local function page(name)
            return ui.page{ setup=function(ctx)
                return ui.component{key="same", onMount=function() host.action("record",name) end,
                    onUnmount=function() host.action("record","-"..name) end,
                    render=function()
                        if name=="bad" then error("render rejected") end
                        return ui.Row{
                            ui.Button{id="next",onClick=function() ctx.router:go("b",{id=2}) end},
                            ui.Button{id="bad",onClick=function() ctx.router:go("bad") end},
                            ui.Button{id="back",onClick=function() ctx.router:back() end}
                        }
                    end}
            end}
        end
        return ui.app{initial="a",routes={
            {name="a",path="/",page=page("a")},
            {name="b",path="/b/:id",params={id="int"},page=page("b")},
            {name="bad",path="/bad",page=page("bad")},
        }}
    "#,
    )?;
    let scope = rt.frame().scope;
    rt.dispatch("next", Event::Press)?;
    assert_ne!(rt.frame().scope, scope);
    assert!(rt.dispatch("bad", Event::Press).is_err());
    assert_eq!(rt.frame().route.as_deref(), Some("b"));
    rt.dispatch("back", Event::Press)?;
    assert_eq!(rt.frame().route.as_deref(), Some("a"));
    rt.unmount()?;
    assert_eq!(*events.borrow(), ["a", "b", "-a", "a", "-b", "-a"]);
    Ok(())
}

#[test]
fn host_calls_are_typed_and_virtual_sources_are_lazy_and_checked() -> Result<()> {
    let mut host = Host::new();
    let reads = Rc::new(Cell::new(0));
    let counter = reads.clone();
    host.register("sum", |arg: Vec<i32>| Ok(arg.iter().sum::<i32>()))?;
    assert!(host.register("sum", |_: ()| Ok(())).is_err());
    host.register_rows("rows", move |n: usize| {
        let reads = counter.clone();
        Ok(Rows::new(n, move |i| {
            reads.set(reads.get() + 1);
            Row::new(i.to_string(), [format!("number {i}")])
        }))
    })?;
    let mut rt = host.load(
        r#"
        local ui,host = require("ui"),require("host")
        local s = ui.state(tostring(host.call("sum",{1,2,3})))
        local source = host.call("rows",50000)
        assert(source:len()==50000)
        return ui.Column{ui.Text{id="label",text=s},
            ui.VirtualList{id="list",source=source,onRowClick=function(row)
                s:set(row.key..":"..tostring(row.index))
            end}}
    "#,
    )?;
    assert_eq!(reads.get(), 0);
    assert_eq!(rt.frame().find("label").unwrap().text, "6");
    assert!(
        rt.dispatch(
            "list",
            Event::Row {
                index: 49_999,
                key: "wrong".into()
            }
        )
        .is_err()
    );
    rt.dispatch(
        "list",
        Event::Row {
            index: 49_999,
            key: "49999".into(),
        },
    )?;
    assert_eq!(reads.get(), 2);
    assert_eq!(rt.frame().find("label").unwrap().text, "49999:50000");
    Ok(())
}

#[test]
fn cold_and_failed_reload_are_isolated() -> Result<()> {
    let src = r#"
        local ui = require("ui")
        local count = ui.state(0,"count")
        return ui.Button{id="go",text=ui.binding(function() return tostring(count:get()) end),
            onClick=function() count:set(count:get()+1) end }
    "#;
    let mut first = Runtime::load(src)?;
    let second = Runtime::load(src)?;
    first.dispatch("go", Event::Press)?;
    assert!(first.reload("return require('bad')").is_err());
    first.dispatch("go", Event::Press)?;
    let scope = first.frame().scope;
    assert!(
        first
            .reload(&src.replace("count:get()+1", "count:get()+3"))?
            .is_none()
    );
    assert_ne!(scope, first.frame().scope);
    first.dispatch("go", Event::Press)?;
    assert_eq!(first.frame().root.text, "5");
    assert_eq!(second.frame().root.text, "0");
    Ok(())
}

#[test]
fn invalid_inputs_do_not_bypass_dispatch() -> Result<()> {
    let mut rt = Runtime::load(
        r#"
        local ui=require("ui")
        return ui.Column{ ui.Button{"A",id="off",disabled=true},ui.Slider{id="s",min=0,max=5,value=1} }
    "#,
    )?;
    for (id, event) in [
        ("off", Event::Press),
        ("s", Event::Value(f32::NAN)),
        ("s", Event::Press),
        ("s", Event::Value(9.)),
        ("?", Event::Submit),
    ] {
        assert!(rt.dispatch(id, event).is_err());
    }
    assert_eq!(rt.frame().revision, 1);
    let mut host = Host::new();
    host.register("err", |_: ()| Err::<(), _>(Error::new("host rejected")))?;
    assert!(host.load("return require('host').call('err')").is_err());
    Ok(())
}

#[test]
fn remount_forgets_static_description_and_uncached_children_bypass_cached_parents() -> Result<()> {
    let mut host = Host::new();
    let generation = Rc::new(Cell::new(1u32));
    let source = generation.clone();
    host.register("generation", move |(): ()| Ok(source.get()))?;
    let mut app = host.load(
        r#"
        local ui,host = require("ui"),require("host")
        local visible=ui.state(true)
        local function label(id)
            return ui.Text{id=id,text=tostring(host.call("generation"))}
        end
        local memo=ui.component{key="memo", render=function() return label("fixed") end}
        local live=ui.component{key="live", cache=false,render=function() return label("live") end}
        local parent=ui.component{key="outer",render=function() return ui.Column{memo,live} end}
        return ui.Column{ui.Button{id="refresh"},ui.Button{id="toggle",onClick=function()
            visible:set(not visible:get())
        end},ui.binding(function() return if visible:get() then parent else ui.Text{"hidden"} end)}
    "#,
    )?;
    generation.set(2);
    app.dispatch("refresh", Event::Press)?;
    assert_eq!(app.frame().find("fixed").unwrap().text, "1");
    assert_eq!(app.frame().find("live").unwrap().text, "2");
    assert_eq!(app.frame().stats.rendered_components, 1);
    app.dispatch("toggle", Event::Press)?;
    assert!(app.frame().find("live").is_none());
    generation.set(3);
    app.dispatch("toggle", Event::Press)?;
    assert_eq!(app.frame().find("fixed").unwrap().text, "3");
    assert_eq!(app.frame().find("live").unwrap().text, "3");
    assert_eq!(app.frame().stats.rendered_components, 3);
    Ok(())
}

#[test]
fn rejected_mount_unmount_update_and_impure_render_preserve_the_committed_instance() -> Result<()> {
    let (host, log) = log_host()?;
    let mut rt=host.load(r#"
        local ui,host=require("ui"),require("host")
        local mode=ui.state("start")
        local function record(s) host.action("record",s) end
        local old=ui.component{key="old",
            onMount=function() record("+old") return function() record("cleanup") end end,
            onUnmount=function() record("-old") if mode:get()=="unmount" then error("reject") end end,
            onUpdate=function() record("update") if mode:get()=="update" then error("reject") end end,
            render=function()
                if mode:get()=="write" then mode:set("mutated") end
                return ui.Text{id="value",text=mode:get()}
            end}
        local new=ui.component{key="new",
            onMount=function() record("+new") if mode:get()=="mount" then error("reject") end end,
            onUnmount=function() record("-new") end,
            render=function() return ui.Text{"new"} end}
        local function set(m)
            return ui.Button{id=m,onClick=function() mode:set(m) end}
        end
        return ui.Column{set("mount"),set("unmount"),set("update"),set("write"),set("ok"),
            ui.binding(function()
                local hide = mode:get()=="unmount" or mode:get()=="mount"
                return if hide then new else old
            end)}
    "#)?;
    let first = rt.frame().clone();
    for case in ["mount", "unmount", "update", "write", "update"] {
        let error = rt.dispatch(case, Event::Press).unwrap_err();
        assert!(
            error.to_string().contains(if case == "write" {
                "must not write state"
            } else {
                "reject"
            }),
            "{error}"
        );
        assert_eq!(rt.frame().revision, 1);
        assert!(Rc::ptr_eq(&first.root, &rt.frame().root));
        assert_eq!(rt.frame().find("value").unwrap().text, "start");
        assert_eq!(*log.borrow(), ["+old"]);
    }
    rt.dispatch("ok", Event::Press)?;
    assert_eq!(rt.frame().find("value").unwrap().text, "ok");
    rt.unmount()?;
    assert_eq!(*log.borrow(), ["+old", "update", "cleanup", "-old"]);
    Ok(())
}

#[test]
fn snapshot_checks_shortcut_changes_and_reordered_ids_without_rebuilding_untouched_trees()
-> Result<()> {
    let mut rt = Runtime::load(
        r#"
        local ui=require("ui")
        local flip,bad,count=ui.state(false),ui.state(false),ui.state(0)
        local function action(id,key)
            return ui.component{key=id,render=function()
                return ui.Button{id=id,shortcut=key,onClick=function() count:set(count:get()+1) end}
            end}
        end
        local a=action("a","mod+1")
        local b=action("b",ui.binding(function() return if bad:get() then "mod+1" else "mod+2" end))
        return ui.component{key="root",render=function()
            local first,second=a,b
            if flip:get() then first,second=second,first end
            return ui.Column{first,second,ui.Button{id="swap",onClick=function() flip:set(not flip:get()) end},
                ui.Button{id="break",onClick=function() bad:set(true) end},
                ui.Text{id="count",text=tostring(count:get())}}
        end}
    "#,
    )?;
    let before = rt.frame().clone();
    rt.dispatch("swap", Event::Press)?;
    assert!(Rc::ptr_eq(
        &before.root.children[0],
        &rt.frame().root.children[1]
    ));
    assert!(Rc::ptr_eq(
        &before.root.children[1],
        &rt.frame().root.children[0]
    ));
    assert!(rt.dispatch("break", Event::Press).is_err());
    assert!(rt.shortcut("mod+2")?);
    assert_eq!(rt.frame().find("count").unwrap().text, "1");
    Ok(())
}

#[test]
fn interruption_inside_a_render_does_not_poison_subsequent_events() -> Result<()> {
    let mut app = Runtime::load(
        r#"
        local ui=require("ui")
        local value=ui.state(0)
        local label=ui.component{key="memo",render=function()
            if value:get()<0 then while true do end end
            return ui.Text{id="value",text=tostring(value:get())}
        end}
        return ui.Column{label,
            ui.Button{id="loop",onClick=function() value:set(-1) end},
            ui.Button{id="continue",onClick=function() value:set(value:get()+1) end}}
    "#,
    )?;
    let err = app.dispatch("loop", Event::Press).unwrap_err();
    assert!(err.to_string().contains("budget"), "{err}");
    assert_eq!(app.frame().revision, 1);
    app.dispatch("continue", Event::Press)?;
    assert_eq!(app.frame().find("value").unwrap().text, "1");
    Ok(())
}
