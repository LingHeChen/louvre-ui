use super::*;
use gpui::{Entity, EntityInputHandler, Modifiers, TestAppContext, VisualTestContext};

fn mount<'a>(
    cx: &'a mut TestAppContext,
    source: &str,
) -> (Entity<View>, &'a mut VisualTestContext) {
    cx.update(install_keys);
    let runtime = Runtime::load(source).unwrap();
    let (view, cx) =
        cx.add_window_view(move |window, cx| View::new(runtime, Desktop::new(), window, cx));
    cx.run_until_parked();
    (view, cx)
}

fn edit<R>(
    input: &Entity<input::TextInput>,
    cx: &mut VisualTestContext,
    f: impl FnOnce(&mut input::TextInput, &mut Window, &mut Context<input::TextInput>) -> R,
) -> R {
    cx.update(|window, cx| input.update(cx, |input, cx| f(input, window, cx)))
}

fn value(view: &Entity<View>, cx: &mut VisualTestContext, id: &str) -> String {
    cx.update(|_, cx| {
        let view = view.read(cx);
        assert!(view.error.is_none(), "{:?}", view.error);
        view.runtime.frame().find(id).unwrap().text.clone()
    })
}

#[gpui::test]
fn platform_composition_is_local_until_commit_and_clipboard_uses_selection(
    cx: &mut TestAppContext,
) {
    let (view, cx) = mount(
        cx,
        r#"
        local ui=require("ui")
        local doc=ui.state("A🌔Z")
        return ui.Column{ui.TextArea{id="field",model=doc,style={height=160,width=400}},
            ui.Text{id="mirror",text=doc}}
    "#,
    );
    let field = cx.update(|window, cx| {
        let input = view.read(cx).root.read(cx).inputs["field"].clone();
        input.read(cx).handle.focus(window);
        input
    });
    cx.run_until_parked();
    edit(&field, cx, |input, window, cx| {
        input.replace_and_mark_text_in_range(Some(1..3), "zhong", Some(5..5), window, cx);
        assert_eq!(input.marked_text_range(window, cx), Some(1..6));
        assert_eq!(
            input.selected_text_range(false, window, cx).unwrap().range,
            6..6
        );
        let mut actual = None;
        assert_eq!(
            input
                .text_for_range(0..50, &mut actual, window, cx)
                .unwrap(),
            "AzhongZ"
        );
        assert_eq!(actual, Some(0..7));
        let b = input
            .bounds_for_range(
                6..6,
                Bounds::new(point(px(0.), px(0.)), size(px(400.), px(160.))),
                window,
                cx,
            )
            .unwrap();
        assert!(b.size.height > px(0.) && b.size.width >= px(1.));
    });
    cx.run_until_parked();
    assert_eq!(value(&view, cx, "mirror"), "A🌔Z");
    cx.simulate_keystrokes("tab");
    edit(&field, cx, |input, window, _| {
        assert!(input.composing(window));
    });
    edit(&field, cx, |input, window, cx| {
        input.replace_and_mark_text_in_range(None, "中文", Some(0..1), window, cx);
        assert_eq!(input.marked_text_range(window, cx), Some(1..3));
        assert_eq!(
            input.selected_text_range(false, window, cx).unwrap().range,
            1..2
        );
        input.replace_text_in_range(None, "中文", window, cx);
        assert!(input.marked_text_range(window, cx).is_none());
    });
    cx.run_until_parked();
    assert_eq!(value(&view, cx, "mirror"), "A中文Z");
    let keys = if cfg!(target_os = "macos") {
        "shift-left shift-left cmd-c"
    } else {
        "shift-left shift-left ctrl-c"
    };
    cx.simulate_keystrokes(keys);
    assert_eq!(
        cx.read_from_clipboard().unwrap().text().as_deref(),
        Some("中文")
    );
    cx.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-x"
    } else {
        "ctrl-x"
    });
    assert_eq!(value(&view, cx, "mirror"), "AZ");
    cx.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-v enter cmd-v"
    } else {
        "ctrl-v enter ctrl-v"
    });
    assert_eq!(value(&view, cx, "mirror"), "A中文\n中文Z");
}

#[gpui::test]
fn cached_siblings_keep_focus_and_events_after_nested_reflow(cx: &mut TestAppContext) {
    let (view, cx) = mount(
        cx,
        r#"
        local ui=require("ui")
        local wide,flag,clicks=ui.state(false),ui.state(false),ui.state(0)
        local changing=ui.component{key="label",render=function()
            return ui.Text{id="label",text=if wide:get() then "a\nb\nc\nd" else "a"}
        end}
        local nextButton=ui.component{key="child",render=function()
            local reverse=flag:get()
            return ui.Button{id="hit",text="Click",style={height=44,width=130,margin=7},
                onClick=function() clicks:set(clicks:get()+(if reverse then -1 else 1)) end}
        end}
        return ui.Column{id="outer",style={padding=12,width=400,gap=4},
            ui.Column{changing},nextButton,ui.Text{id="count",text=ui.binding(function() return tostring(clicks:get()) end)},
            ui.Button{"Resize",id="resize",onClick=function() wide:set(not wide:get()) end},
            ui.Button{"Reverse",id="reverse",onClick=function() flag:set(true) end},
            ui.Button{"Overlay",id="floating",style={position="absolute",top=20,left=190,width=96,height=32}}}
    "#,
    );
    let bounds = |id: &str, cx: &mut VisualTestContext| {
        cx.update(|_, cx| view.read(cx).root.read(cx).resources.bounds.rects.borrow()[id])
    };
    let before = bounds("hit", cx);
    assert_eq!(before.left(), px(19.));
    let absolute = bounds("floating", cx);
    let resize = bounds("resize", cx);
    cx.simulate_click(resize.center(), Modifiers::default());
    cx.run_until_parked();
    let after = bounds("hit", cx);
    assert!(after.top() > before.bottom(), "{before:?} -> {after:?}");
    assert_eq!(bounds("floating", cx), absolute);
    cx.simulate_click(before.center(), Modifiers::default());
    assert_eq!(value(&view, cx, "count"), "0");
    cx.simulate_click(after.center(), Modifiers::default());
    assert_eq!(value(&view, cx, "count"), "1");
    let reverse = bounds("reverse", cx);
    cx.simulate_click(reverse.center(), Modifiers::default());
    cx.simulate_click(after.center(), Modifiers::default());
    assert_eq!(value(&view, cx, "count"), "0");
    cx.simulate_keystrokes("space");
    assert_eq!(value(&view, cx, "count"), "-1");
}

#[gpui::test]
fn native_repaint_stays_local_for_data_animation_and_unchanged_callbacks(cx: &mut TestAppContext) {
    let (view, cx) = mount(
        cx,
        r#"
        local ui=require("ui")
        local v,reverse,run=ui.state(0),ui.state(false),ui.state(true)
        local function cell(key,fn) return ui.component{key=key,render=fn} end
        return ui.Column{style={width=410,gap=4},
            cell("static",function()
                return ui.Text{id="stable",text="stable",style={width=100,height=32}}
            end),
            cell("counter",function()
                return ui.Text{id="count",text=tostring(v:get()),style={width=100,height=32}}
            end),
            cell("ticker",function()
                return ui.Div{id="animated",style={width=90,height=20,background="$accent"},
                    animate={property="opacity",from=0,to=1,duration_ms=4000,running=run,repeat_forever=false}}
            end),
            cell("button",function()
                local increment=if reverse:get() then -1 else 1
                return ui.Button{id="increment",text="Go",onClick=function() v:set(v:get()+increment) end}
            end),
            ui.Button{id="reverse",onClick=function() reverse:set(true) end},
            ui.Button{id="stop",onClick=function() run:set(false) end}}
    "#,
    );
    let (paints, ticker) = cx.update(|_, cx| {
        let root = view.read(cx).root.read(cx);
        (
            root.resources.bounds.paints.clone(),
            root.children[2].clone(),
        )
    });
    let dispatch = |id: &str, cx: &mut VisualTestContext| {
        cx.update(|_, cx| view.update(cx, |v, cx| v.dispatch(id, Event::Press, cx)));
        cx.run_until_parked();
    };
    let advance = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            ticker.update(cx, |t, cx| {
                t.last = Instant::now() - std::time::Duration::from_secs(1);
                cx.notify();
            })
        });
        cx.run_until_parked();
        cx.update(|_, cx| {
            let t = ticker.read(cx);
            animation_value(&t.node, &t.clocks)
        })
    };
    let initial = paints.borrow().clone();
    dispatch("increment", cx);
    assert_eq!(value(&view, cx, "count"), "1");
    assert_eq!(paints.borrow()["stable"], initial["stable"]);
    assert!(paints.borrow()["count"] > initial["count"]);
    let after_click = paints.borrow().clone();
    dispatch("reverse", cx);
    assert_eq!(paints.borrow()["increment"], initial["increment"]);
    dispatch("increment", cx);
    assert_eq!(value(&view, cx, "count"), "0");
    assert_eq!(paints.borrow()["stable"], after_click["stable"]);
    let (before, revision) = cx.update(|_, cx| {
        let t = ticker.read(cx);
        (
            animation_value(&t.node, &t.clocks),
            view.read(cx).runtime.frame().revision,
        )
    });
    let after_count = paints.borrow().clone();
    let after = advance(cx);
    assert!(after > before);
    assert!(paints.borrow()["animated"] > after_count["animated"]);
    assert_eq!(paints.borrow()["count"], after_count["count"]);
    assert_eq!(paints.borrow()["stable"], initial["stable"]);
    assert_eq!(
        cx.update(|_, cx| view.read(cx).runtime.frame().revision),
        revision
    );
    dispatch("stop", cx);
    assert_eq!(advance(cx), after);
}

#[gpui::test]
fn resizing_nested_flex_and_reordering_keyed_inputs_keeps_the_correct_handle(
    cx: &mut TestAppContext,
) {
    let (view, cx) = mount(
        cx,
        r#"
        local ui=require("ui")
        local reverse=ui.state(false)
        local function field(id)
            local state=ui.state(id)
            return ui.component{key=id,render=function()
                return ui.Input{id=id,model=state,style={margin=4,grow=true}}
            end}
        end
        local first,second=field("first"),field("second")
        local fields=ui.component{key="fields",render=function()
            local a,b=first,second
            if reverse:get() then a,b=b,a end
            return ui.Row{style={gap=8,padding=4},a,b}
        end}
        return ui.Column{style={padding=6},fields,
            ui.Button{id="swap",shortcut="mod+s",onClick=function() reverse:set(not reverse:get()) end}}
    "#,
    );
    let bounds = |id: &str, cx: &mut VisualTestContext| {
        cx.update(|_, cx| view.read(cx).root.read(cx).resources.bounds.rects.borrow()[id])
    };
    cx.simulate_resize(size(px(460.), px(320.)));
    cx.run_until_parked();
    let old = bounds("first", cx);
    cx.simulate_resize(size(px(740.), px(320.)));
    cx.run_until_parked();
    let first = bounds("first", cx);
    let second = bounds("second", cx);
    assert!(first.size.width > old.size.width, "{old:?} -> {first:?}");
    assert_eq!(first.left(), px(14.));
    assert_eq!(second.left() - first.right(), px(16.));
    cx.simulate_click(first.center(), Modifiers::default());
    cx.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-a cmd-s"
    } else {
        "ctrl-a ctrl-s"
    });
    assert_eq!(bounds("first", cx), second);
    assert_eq!(bounds("second", cx), first);
    cx.simulate_input("中文");
    assert_eq!(value(&view, cx, "first"), "中文");
    assert_eq!(value(&view, cx, "second"), "second");
}

#[gpui::test]
fn desktop_reload_rejects_broken_code_then_swaps_views_and_callbacks(cx: &mut TestAppContext) {
    let source = r#"
        local ui=require("ui")
        local count=ui.state(0,"total")
        return ui.app{title="First",root=ui.Button{id="hit",shortcut="mod+g",
            text=ui.binding(function() return tostring(count:get()) end),
            onClick=function() count:set(count:get()+1) end}}
    "#;
    let desktop = Desktop::new();
    let handle = desktop.handle();
    let runtime = Runtime::load(source).unwrap();
    cx.update(install_keys);
    let (app, cx) = cx.add_window_view(move |window, cx| View::new(runtime, desktop, window, cx));
    let go = if cfg!(target_os = "macos") {
        "cmd-g"
    } else {
        "ctrl-g"
    };
    cx.run_until_parked();
    cx.simulate_keystrokes(go);
    let identity = cx.update(|_, cx| app.read(cx).root.entity_id());
    assert_eq!(value(&app, cx, "hit"), "1");
    handle.reload("local ui = ???").unwrap();
    cx.run_until_parked();
    cx.update(|_, cx| {
        let v = app.read(cx);
        assert!(v.error.is_some());
        assert_eq!(v.root.entity_id(), identity);
        assert_eq!(v.runtime.frame().root.text, "1");
    });
    cx.simulate_keystrokes(go);
    assert_eq!(value(&app, cx, "hit"), "2");
    handle
        .reload(
            source
                .replace("First", "Second")
                .replace("count:get()+1", "count:get()+10"),
        )
        .unwrap();
    cx.run_until_parked();
    assert_eq!(value(&app, cx, "hit"), "2");
    assert_ne!(identity, cx.update(|_, cx| app.read(cx).root.entity_id()));
    assert_eq!(cx.window_title().as_deref(), Some("Second"));
    cx.simulate_keystrokes(go);
    assert_eq!(value(&app, cx, "hit"), "12");
}

#[gpui::test]
fn module_reload_reflows_native_slots_routes_clicks_and_keeps_focus(cx: &mut TestAppContext) {
    use louvre_ui::{Bundle, Module};
    const COUNTER: &str = r#"local ui=require("ui")
        local c=ui.state(0,"counter")
        return ui.Button{id="tap",style={height=40,width=120},
            text=ui.binding(function()return tostring(c:get())end),
            onClick=function()c:set(c:get()+1)end}"#;
    let mut rt = Runtime::load(
        r#"local ui=require("ui")
        return ui.Column{ui.Slot{id="upper"},ui.Slot{id="lower"}} "#,
    )
    .unwrap();
    for (name, id) in [("first", "upper"), ("second", "lower")] {
        rt.mount_module(Module::new(name, id, Bundle::single(COUNTER).unwrap()))
            .unwrap();
    }
    let desktop = Desktop::new().with_inspector();
    let handle = desktop.handle();
    cx.update(install_keys);
    let (app, cx) = cx.add_window_view(move |window, cx| View::new(rt, desktop, window, cx));
    cx.run_until_parked();
    let locate = |name: &str, cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let view = app.read(cx);
            let id = view.runtime.module_id(name, "tap").unwrap();
            let geometry = &view.root.read(cx).resources.bounds;
            let rect = geometry.rects.borrow()[&id];
            (id, rect)
        })
    };
    let (original, top) = locate("first", cx);
    let (sibling, before) = locate("second", cx);
    cx.simulate_click(top.center(), Modifiers::default());
    assert_eq!(value(&app, cx, &original), "1");
    cx.simulate_click(before.center(), Modifiers::default());
    assert_eq!(value(&app, cx, &sibling), "1");
    handle
        .update(|app| {
            app.reload_module(
                "first",
                Bundle::single(
                    COUNTER
                        .replace("height=40", "height=90")
                        .replace("+1", "+5"),
                )?,
            )
        })
        .unwrap();
    cx.run_until_parked();
    let (current, top) = locate("first", cx);
    let (kept, after) = locate("second", cx);
    assert_ne!(original, current);
    assert_eq!(sibling, kept);
    assert_eq!(after.origin.y - before.origin.y, px(50.));
    cx.simulate_keystrokes("space");
    assert_eq!(value(&app, cx, &sibling), "2");
    cx.simulate_click(top.center(), Modifiers::default());
    assert_eq!(value(&app, cx, &current), "6");
    cx.simulate_click(after.center(), Modifiers::default());
    assert_eq!(value(&app, cx, &sibling), "3");
    let chord = if cfg!(target_os = "macos") {
        "cmd-shift-i"
    } else {
        "ctrl-shift-i"
    };
    for state in [true, false] {
        cx.simulate_keystrokes(chord);
        cx.run_until_parked();
        assert_eq!(
            cx.update(|_, cx| app.read(cx).inspector.as_ref().unwrap().open),
            state
        );
    }
    handle.update(|rt| rt.unmount_module("first")).unwrap();
    cx.run_until_parked();
    let (_, last) = locate("second", cx);
    assert_eq!(last.origin.y, top.origin.y);
    cx.simulate_click(last.center(), Modifiers::default());
    assert_eq!(value(&app, cx, &sibling), "4");
}

#[gpui::test]
fn dev_reload_diagnostic_survives_unrelated_polls_until_a_successful_update(
    cx: &mut TestAppContext,
) {
    let desktop = Desktop::new().with_inspector();
    let handle = desktop.handle();
    let rt = Runtime::load("return require('ui').Text{'initial'}").unwrap();
    let (window, cx) = cx.add_window_view(move |window, cx| View::new(rt, desktop, window, cx));
    cx.run_until_parked();
    handle
        .reload("return require('ui').Text{ text = }")
        .unwrap();
    cx.run_until_parked();
    cx.update(|_, cx| {
        window.update(cx, |view, cx| {
            view.refresh(None, cx);
            assert!(view.error.as_ref().unwrap().contains("app.luau:1"));
            assert_eq!(view.runtime.frame().root.text, "initial");
        })
    });
    handle.reload("return require('ui').Text{'fixed'}").unwrap();
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert_eq!(window.read(cx).runtime.frame().root.text, "fixed");
        assert!(window.read(cx).error.is_none());
    });
}
