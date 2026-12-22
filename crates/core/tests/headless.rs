use louvre_ui::{
    Action, Event, Result, Role, Runtime,
    headless::{Bounds, Headless},
};
use std::{rc::Rc, time::Duration};

#[test]
fn geometry_reflows_on_text_margin_position_theme_and_viewport_changes() -> Result<()> {
    let mut rt = Runtime::load(
        r#"
        local ui=require("ui")
        local expanded=ui.state(false)
        local content=ui.component{key="content",render=function()
            return ui.Text{id="text",text=if expanded:get() then string.rep("测试",42) else "ok"}
        end}
        local stable=ui.component{key="stay",render=function()
            return ui.Button{"Switch",id="switch",style={height=32,margin=4},onClick=function()
                expanded:set(not expanded:get())
            end}
        end}
        return ui.app{width=400,height=500,root=ui.Column{id="root",style={padding=12,gap=8},
            ui.Column{content},stable,
            ui.Button{"Night",id="overlay",style={position="absolute",left=210,top=12,width=92,height=38},
                onClick=function() ui.theme("dark") end}}}
    "#,
    )?;
    let mut surface = Headless::default();
    rt.render(&mut surface);
    let b = surface.bounds("switch").unwrap();
    assert_eq!(b.x, 16.);
    assert_eq!(b.width, 368.);
    assert_eq!(
        surface.bounds("overlay").unwrap(),
        Bounds {
            x: 210.,
            y: 12.,
            width: 92.,
            height: 38.
        }
    );
    let before = rt.frame().clone();
    assert!(surface.click(&mut rt, 20., b.y + 2.)?);
    assert!(surface.bounds("switch").unwrap().y > b.y);
    assert!(Rc::ptr_eq(
        &before.root.children[1],
        &rt.frame().root.children[1]
    ));
    let after = surface.bounds("switch").unwrap();
    assert!(surface.click(&mut rt, 220., 24.)?);
    assert_ne!(
        before.find("switch").unwrap().style.background,
        rt.frame().find("switch").unwrap().style.background
    );
    assert_eq!(surface.bounds("switch").unwrap(), after);
    assert_eq!(surface.measurements(), 0);
    surface.resize(220., 500.)?;
    assert!(surface.bounds("switch").unwrap().y > after.y);
    Ok(())
}

#[test]
fn same_pixels_rebind_events_and_keep_the_existing_measurement() -> Result<()> {
    let mut rt = Runtime::load(
        r#"
        local ui=require("ui")
        local n, result=ui.state(0), ui.state("-")
        local button=ui.component{key="button",render=function()
            local captured=n:get()
            return ui.Button{"Read",id="read",onClick=function() result:set(tostring(captured)) end}
        end}
        return ui.Row{button,ui.Button{"Change",id="go",onClick=function() n:set(n:get()+1) end},
            ui.Text{id="out",text=result}}
    "#,
    )?;
    let mut screen = Headless::default();
    rt.render(&mut screen);
    rt.dispatch("go", Event::Press)?;
    rt.render(&mut screen);
    assert_eq!(screen.measurements(), 0);
    rt.dispatch("read", Event::Press)?;
    assert_eq!(rt.frame().find("out").unwrap().text, "1");
    Ok(())
}

#[test]
fn animation_pauses_restarts_and_finishes_without_luau_frames() -> Result<()> {
    let mut rt = Runtime::load(
        r#"
        local ui=require("ui")
        local key,running=ui.state("a"),ui.state(true)
        return ui.Column{
            ui.Button{"Pause",id="pause",onClick=function() running:set(not running:get()) end},
            ui.Button{"Restart",id="restart",onClick=function() key:set("b") running:set(true) end},
            ui.Text{"Move",id="move",animate={key=key,running=running,property="translate_y",
                from=0,to=80,delay_ms=100,duration_ms=1000,repeat_forever=false}}}
    "#,
    )?;
    let mut surface = Headless::default();
    rt.render(&mut surface);
    let y = surface.bounds("move").unwrap().y;
    assert!(surface.tick(Duration::from_millis(600)));
    assert_eq!(surface.bounds("move").unwrap().y, y + 70.);
    assert_eq!(rt.frame().revision, 1);
    rt.dispatch("pause", Event::Press)?;
    rt.render(&mut surface);
    assert!(!surface.tick(Duration::from_secs(2)));
    assert_eq!(surface.animation("move"), Some(70.));
    rt.dispatch("restart", Event::Press)?;
    rt.render(&mut surface);
    assert_eq!(surface.animation("move"), Some(0.));
    assert!(!surface.tick(Duration::from_secs(2)));
    assert_eq!(surface.animation("move"), Some(80.));
    Ok(())
}

#[test]
fn ime_clipboard_focus_shortcuts_and_accessible_state_share_an_event_path() -> Result<()> {
    let mut rt = Runtime::load(
        r#"
        local ui=require("ui")
        local text,check,level=ui.state("A🦀"),ui.state(false),ui.state(50)
        return ui.Column{
            ui.Input{id="in",label="Title",autofocus=true,model=text},
            ui.Button{"Disabled",id="disabled",disabled=true},
            ui.Checkbox{"Ready",id="check",model=check,shortcut="mod+k"},
            ui.Slider{id="level",model=level,label="Volume"},
            ui.Progress{id="progress",value=level,label="Progress"},
            ui.TextArea{id="out",label="Notes",model=ui.state("")}}
    "#,
    )?;
    let mut s = Headless::default();
    rt.render(&mut s);
    assert_eq!(s.focused(), Some("in"));
    s.key(&mut rt, "shift+left")?;
    s.key(&mut rt, "mod+x")?;
    assert_eq!(s.clipboard(), "🦀");
    s.edit(&mut rt, |e| {
        e.compose(None, "zhong", Some(5..5));
        false
    })?;
    rt.render(&mut s);
    assert_eq!(rt.frame().find("in").unwrap().text, "A");
    assert_eq!(s.editor("in").unwrap().text(), "Azhong");
    s.edit(&mut rt, |e| e.commit(None, "中"))?;
    assert_eq!(rt.frame().find("in").unwrap().text, "A中");
    s.key(&mut rt, "tab")?;
    assert_eq!(s.focused(), Some("check"));
    assert!(
        rt.frame()
            .find("disabled")
            .unwrap()
            .semantics()
            .actions
            .is_empty()
    );
    s.key(&mut rt, "space")?;
    let check = rt.frame().find("check").unwrap().semantics();
    assert_eq!(check.role, Role::CheckBox);
    assert_eq!(check.checked, Some(true));
    assert!(check.actions.contains(&Action::Press));
    s.key(&mut rt, "tab")?;
    s.key(&mut rt, "right")?;
    assert_eq!(rt.frame().find("progress").unwrap().value, 51.);
    s.key(&mut rt, "tab")?;
    assert_eq!(s.focused(), Some("out"));
    s.key(&mut rt, "enter")?;
    s.key(&mut rt, "mod+v")?;
    s.key(&mut rt, "mod+k")?;
    assert_eq!(rt.frame().find("out").unwrap().text, "\n🦀");
    assert!(!rt.frame().find("check").unwrap().checked);
    s.key(&mut rt, "shift+tab")?;
    assert_eq!(s.focused(), Some("level"));
    Ok(())
}

#[test]
fn scroll_clips_hit_targets_and_tab_reveals_hidden_controls() -> Result<()> {
    let mut rt = Runtime::load(
        r#"
        local ui=require("ui")
        local last=ui.state("none")
        local function button(id)
            return ui.Button{id=id,text=id,style={height=40,width=100},
                onClick=function() last:set(id) end}
        end
        return ui.Column{ui.Scroll{id="clip",style={height=80,width=120},
            button("one"),button("two"),button("three"),button("four")},
            ui.Text{id="output",text=last}}
    "#,
    )?;
    let mut s = Headless::default();
    rt.render(&mut s);
    assert!(!s.click(&mut rt, 40., 100.)?);
    assert!(s.click(&mut rt, 40., 10.)?);
    assert_eq!(rt.frame().find("output").unwrap().text, "one");
    s.key(&mut rt, "tab")?;
    s.key(&mut rt, "tab")?;
    assert_eq!(s.focused(), Some("three"));
    assert_eq!(s.scroll_offset("clip"), 40.);
    assert_eq!(s.scroll_to("clip", 10000.)?, 80.);
    assert!(s.click(&mut rt, 40., 45.)?);
    assert_eq!(rt.frame().find("output").unwrap().text, "four");
    assert_eq!(s.scroll_to("clip", -30.)?, 0.);
    assert!(s.click(&mut rt, 40., 45.)?);
    assert_eq!(rt.frame().find("output").unwrap().text, "two");
    Ok(())
}

#[test]
fn partially_scrolled_list_clicks_keyboard_reveal_and_shrinking_data_agree() -> Result<()> {
    use louvre_ui::{Host, Row, Rows};
    let mut host = Host::new();
    host.register_rows("rows", |count: usize| {
        Ok(Rows::new(count, |i| {
            Row::new(i.to_string(), [i.to_string()])
        }))
    })?;
    let mut rt=host.load(r#"
        local ui,h=require("ui"),require("host")
        local last,first=ui.state(""),ui.state(false)
        return ui.Column{ui.VirtualList{id="list",autofocus=true,rowHeight=30,
            source=ui.computed(function() return h.call("rows",if first:get() then 1 else 50000) end),
            style={width=190,height=90},onRowClick=function(row) last:set(row.key) end},
            ui.Text{id="last",text=last},ui.Button{id="short",onClick=function() first:set(true) end}}
    "#)?;
    let mut s = Headless::default();
    rt.render(&mut s);
    assert_eq!(s.scroll_to("list", 35.)?, 35.);
    assert_eq!(s.rows_in_view("list")?.len(), 4);
    assert!(s.click(&mut rt, 10., 24.)?);
    assert_eq!(rt.frame().find("last").unwrap().text, "1");
    assert!(s.click(&mut rt, 10., 26.)?);
    assert_eq!(rt.frame().find("last").unwrap().text, "2");
    s.key(&mut rt, "end")?;
    assert_eq!(s.rows_in_view("list")?[0].key, "49997");
    assert!(s.click(&mut rt, 10., 50.)?);
    assert_eq!(rt.frame().find("last").unwrap().text, "49998");
    rt.dispatch("short", Event::Press)?;
    assert!(!s.click(&mut rt, 10., 50.)?);
    assert_eq!(s.scroll_offset("list"), 0.);
    assert_eq!(s.rows_in_view("list")?.len(), 1);
    Ok(())
}

#[test]
fn marked_input_keeps_focus_and_shortcuts_until_composition_ends() -> Result<()> {
    let mut rt = Runtime::load(
        r#"
        local ui=require("ui")
        local state=ui.state("before")
        return ui.Column{
            ui.Input{id="edit",model=state,autofocus=true},
            ui.Button{id="next",shortcut="mod+t",onClick=function() state:set("after") end}}
    "#,
    )?;
    let mut s = Headless::default();
    rt.render(&mut s);
    s.edit(&mut rt, |e| {
        e.compose(None, "pin", None);
        false
    })?;
    for chord in ["enter", "tab", "shift+tab", "mod+t", "mod+v"] {
        assert!(!s.key(&mut rt, chord)?);
        assert_eq!(s.focused(), Some("edit"));
    }
    assert_eq!(s.editor("edit").unwrap().text(), "beforepin");
    assert!(s.key(&mut rt, "escape")?);
    assert_eq!(s.editor("edit").unwrap().text(), "before");
    assert!(s.key(&mut rt, "mod+t")?);
    assert_eq!(s.editor("edit").unwrap().text(), "after");
    Ok(())
}
