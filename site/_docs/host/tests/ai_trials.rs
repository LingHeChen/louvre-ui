//! Exercise the unmodified first drafts linked from the AI guide, without a display server.
use louvre_ui::{Bundle, Event, Host, Node, Result, Runtime};
use std::thread;
use std::time::{Duration, Instant};

fn shows(node: &Node, expected: &str) -> bool {
    node.text == expected || node.children.iter().any(|child| shows(child, expected))
}

#[test]
fn ticket_total_and_lower_bound() -> Result<()> {
    let mut app = Runtime::load(include_str!("../../trials/tickets/main.luau"))?;
    assert!(shows(&app.frame().root, "总价 15 元"));
    assert!(app.frame().find("decrease").unwrap().disabled);
    app.dispatch("increase", Event::Press)?;
    assert!(shows(&app.frame().root, "总价 30 元"));
    assert!(!app.frame().find("decrease").unwrap().disabled);
    app.dispatch("guided", Event::Press)?;
    assert!(shows(&app.frame().root, "总价 36 元"));
    app.dispatch("decrease", Event::Press)?;
    assert!(shows(&app.frame().root, "总价 21 元"));
    assert!(app.frame().find("decrease").unwrap().disabled);
    app.dispatch("guided", Event::Press)?;
    assert!(shows(&app.frame().root, "总价 15 元"));
    app.unmount()
}

fn wait_for_page(app: &mut Runtime, expected: &str) -> Result<()> {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !shows(&app.frame().root, expected) {
        assert!(Instant::now() < deadline, "did not reach {expected}");
        thread::sleep(Duration::from_millis(10));
        app.poll()?;
    }
    Ok(())
}

#[test]
fn pause_and_unmount_release_the_readers_timer() -> Result<()> {
    let bundle = Bundle::new(
        "src/main.luau",
        [
            (
                "src/main.luau".into(),
                include_str!("../../trials/reader/src/main.luau").into(),
            ),
            (
                "src/book.luau".into(),
                include_str!("../../trials/reader/src/book.luau").into(),
            ),
        ],
    )?;
    let mut app = Host::new().load_bundle(bundle)?;
    assert!(app.frame().find("pause").unwrap().disabled);
    app.dispatch("start", Event::Press)?;
    wait_for_page(&mut app, "第 2 页")?;
    app.dispatch("pause", Event::Press)?;
    assert_eq!(app.pending_tasks(), 0);
    assert!(!app.frame().find("start").unwrap().disabled);
    app.dispatch("start", Event::Press)?;
    wait_for_page(&mut app, "第 3 页")?;
    assert_eq!(app.resources().timers, 1);
    app.dispatch("visibility", Event::Press)?;
    assert!(app.frame().find("start").is_none());
    assert_eq!(app.resources().timers, 0);
    assert_eq!(app.pending_tasks(), 0);
    app.dispatch("visibility", Event::Press)?;
    assert!(shows(&app.frame().root, "第 3 页"));
    assert!(!app.frame().find("start").unwrap().disabled);
    assert!(app.frame().find("pause").unwrap().disabled);
    assert_eq!(app.pending_tasks(), 0);
    app.unmount()
}
