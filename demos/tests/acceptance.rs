use louvre_demos::{EDITOR, ORDERS, TODO, orders, tools::Panels};
use louvre_ui::{Event, Host, Result, Runtime, headless::Headless};
use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};

#[test]
fn todo_add_filter_remove_and_switch_theme() -> Result<()> {
    let mut rt = Runtime::load(TODO)?;
    let mut screen = Headless::default();
    rt.render(&mut screen);
    assert_eq!(screen.focused(), Some("draft"));
    screen.edit(&mut rt, |e| e.commit(None, "检查中文输入"))?;
    screen.key(&mut rt, "enter")?;
    assert_eq!(rt.frame().find("draft").unwrap().text, "");
    assert_eq!(rt.frame().find("count").unwrap().text, "已完成 1 / 5");
    let old = rt.frame().clone();
    rt.dispatch("check-5", Event::Press)?;
    assert_eq!(rt.frame().find("progress").unwrap().value, 40.);
    assert!(std::ptr::eq(
        old.find("row-2").unwrap(),
        rt.frame().find("row-2").unwrap()
    ));
    rt.dispatch("filter-done", Event::Press)?;
    assert!(rt.frame().find("row-2").is_none());
    assert!(rt.frame().find("row-5").is_some());
    rt.dispatch("delete-5", Event::Press)?;
    assert!(rt.dispatch("check-5", Event::Press).is_err());
    screen.key(&mut rt, "mod+d")?;
    assert_ne!(old.root.style.background, rt.frame().root.style.background);
    assert_eq!(rt.frame().find("count").unwrap().text, "已完成 1 / 4");
    Ok(())
}

#[test]
fn real_workbench_uses_only_visible_rows_and_rejects_old_sort_keys() -> Result<()> {
    let mut host = Host::new();
    let metrics = orders::register(&mut host)?;
    let mut rt = host.load(ORDERS)?;
    let mut screen = Headless::default();
    rt.render(&mut screen);
    assert_eq!(metrics.reads(), 0);
    let rows = screen.visible_rows("orders", 0)?;
    assert!(!rows.is_empty() && rows.len() <= 13);
    assert_eq!(metrics.reads(), rows.len());
    let previous = rt.frame().clone();
    screen.focus("orders")?;
    screen.key(&mut rt, "end")?;
    assert_eq!(
        rt.frame().find("selection").unwrap().text,
        "已选中 OD-050000   ·   第 50000 行"
    );
    assert_eq!(rt.frame().stats.rendered_components, 1);
    assert!(std::ptr::eq(
        previous.find("total").unwrap(),
        rt.frame().find("total").unwrap()
    ));
    assert_eq!(metrics.queries(), 1);
    assert_eq!(metrics.reads(), rows.len() + 2);
    rt.dispatch("sort", Event::Press)?;
    assert!(
        rt.dispatch(
            "orders",
            Event::Row {
                index: 0,
                key: rows[0].key.clone()
            }
        )
        .is_err()
    );
    rt.render(&mut screen);
    assert_eq!(screen.visible_rows("orders", 0)?[0].key, "OD-050000");
    rt.dispatch("pending", Event::Press)?;
    rt.render(&mut screen);
    assert!(
        screen
            .visible_rows("orders", 0)?
            .iter()
            .all(|r| r.cells[4] == "待发货")
    );
    rt.dispatch("all", Event::Press)?;
    rt.dispatch("search", Event::Text("050000".into()))?;
    rt.render(&mut screen);
    assert_eq!(screen.visible_rows("orders", 0)?.len(), 1);
    let b = screen.bounds("orders").unwrap();
    assert!(screen.click(&mut rt, b.x + 30., b.y + 45.)?);
    assert_eq!(
        rt.frame().find("selection").unwrap().text,
        "已选中 OD-050000   ·   第 1 行"
    );
    Ok(())
}

#[test]
fn editor_keeps_per_document_selection_clipboard_and_undo() -> Result<()> {
    let mut rt = Runtime::load(EDITOR)?;
    let mut screen = Headless::default();
    rt.render(&mut screen);
    screen.key(&mut rt, "mod+3")?;
    assert_eq!(screen.focused(), Some("body"));
    screen.set_clipboard("第一行中文\n第二行🌔");
    screen.key(&mut rt, "mod+v")?;
    screen.key(&mut rt, "shift+left")?;
    screen.key(&mut rt, "mod+2")?;
    screen.edit(&mut rt, |e| e.commit(None, "核对交互"))?;
    screen.key(&mut rt, "mod+3")?;
    assert_eq!(screen.editor("body").unwrap().selected_text(), "🌔");
    screen.edit(&mut rt, |e| e.commit(None, "！"))?;
    assert_eq!(
        rt.frame().find("body").unwrap().text,
        "第一行中文\n第二行！"
    );
    screen.key(&mut rt, "mod+z")?;
    assert_eq!(
        rt.frame().find("body").unwrap().text,
        "第一行中文\n第二行🌔"
    );
    screen.key(&mut rt, "mod+2")?;
    assert!(rt.frame().find("body").unwrap().text.ends_with("核对交互"));
    Ok(())
}

#[test]
fn tools_swap_vms_preserve_named_state_and_release_every_mount() -> Result<()> {
    let panels = Panels::default();
    let pending = Rc::new(RefCell::new(None));
    let next = pending.clone();
    let mut host = Host::new();
    panels.register(&mut host, move |source| *next.borrow_mut() = Some(source))?;
    let mut rt = host.load(&panels.source("stats")?)?;
    assert_eq!(panels.counts(), (1, 0));
    rt.dispatch("source", Event::Text(" 中文 \n 中文 \n\nLuau".into()))?;
    assert!(rt.reload("error('broken panel')").is_err());
    assert_eq!(panels.counts(), (1, 0));
    for _ in 0..5 {
        rt.dispatch("switch", Event::Press)?;
        assert!(rt.reload(&pending.take().unwrap())?.is_none());
        assert_eq!(rt.pending_tasks(), 0);
        rt.dispatch("apply", Event::Press)?;
        assert_eq!(rt.frame().find("source").unwrap().text, "中文\nLuau");
        rt.dispatch("switch", Event::Press)?;
        assert!(rt.reload(&pending.take().unwrap())?.is_none());
        let deadline = Instant::now() + Duration::from_secs(4);
        while rt.pending_tasks() > 0 {
            rt.poll()?;
            assert!(Instant::now() < deadline);
            std::thread::yield_now();
        }
        assert_eq!(rt.frame().find("result").unwrap().text, "6 字");
    }
    rt.unmount()?;
    assert_eq!(panels.counts(), (11, 11));
    Ok(())
}

#[test]
fn directory_panel_reload_reads_changed_code_and_survives_a_broken_file() -> Result<()> {
    use std::fs;
    use std::time::SystemTime;
    let unique = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("louvre-demos-{}-{unique}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    struct Cleanup(std::path::PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let _cleanup = Cleanup(dir.clone());
    let file = dir.join("stats.luau");
    let original = Panels::default().source("stats")?;
    fs::write(&file, &original).unwrap();
    let panels = Panels::new(Some(dir));
    let pending = Rc::new(RefCell::new(None));
    let next = pending.clone();
    let mut host = Host::new();
    panels.register(&mut host, move |source| *next.borrow_mut() = Some(source))?;
    assert!(panels.source("../other").is_err());
    let mut app = host.load(&panels.source("stats")?)?;
    app.dispatch("source", Event::Text("留住用户输入".into()))?;
    fs::write(&file, "local broken =").unwrap();
    assert!(app.shortcut("mod+r")?);
    assert!(app.reload(&pending.take().unwrap()).is_err());
    assert_eq!(panels.counts(), (1, 0));
    assert_eq!(app.frame().find("source").unwrap().text, "留住用户输入");
    fs::write(
        &file,
        original
            .replace("阅读时长", "新版面板")
            .replace("ui.state(320)", "ui.state(480)"),
    )
    .unwrap();
    assert!(app.shortcut("mod+r")?);
    assert!(app.reload(&pending.take().unwrap())?.is_none());
    assert_eq!(app.frame().title, "文本工具 · 新版面板");
    assert_eq!(app.frame().find("source").unwrap().text, "留住用户输入");
    assert_eq!(app.frame().find("speed").unwrap().value, 480.);
    app.unmount()?;
    assert_eq!(panels.counts(), (2, 2));
    Ok(())
}
