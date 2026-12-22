use louvre_ui::editing::{Editor, Motion};

#[test]
fn chinese_preedit_over_a_selection_tracks_utf16_and_undo_as_one_edit() {
    let mut e = Editor::new("来🧪试", false);
    let r = e.from_utf16(1..3);
    e.select(r.start, r.end);
    e.compose(None, "zhong", Some(5..5));
    assert_eq!(e.text(), "来zhong试");
    e.sync("来🧪试");
    e.compose(None, "中文", Some(0..1));
    assert_eq!(e.selected_text(), "中");
    assert_eq!(e.range_to_utf16(e.marked().unwrap()), 1..3);
    assert!(e.commit(None, "中文"));
    assert_eq!(e.text(), "来中文试");
    assert!(e.undo());
    assert_eq!(e.selected_text(), "🧪");
    assert!(e.redo());
    assert_eq!(e.text(), "来中文试");
}

#[test]
fn composition_cancel_and_external_change_do_not_publish_stale_text() {
    let mut e = Editor::new("a", false);
    e.compose(None, "ni", None);
    e.compose(None, "", None);
    assert!(!e.unmark());
    assert_eq!(e.text(), "a");
    e.compose(None, "hao", None);
    e.sync("other");
    assert_eq!(e.text(), "other");
    assert!(e.marked().is_none());
    assert!(!e.undo());
    e.commit(None, "\r\nx");
    assert_eq!(e.text(), "other  x");
}

#[test]
fn cursor_selection_and_delete_operate_on_graphemes() {
    let mut e = Editor::new("你好e\u{301}👩🏽‍🚀", false);
    e.move_cursor(Motion::Left, true);
    assert_eq!(e.selected_text(), "👩🏽‍🚀");
    assert!(e.reversed());
    assert!(e.delete(false));
    assert!(e.delete(true));
    assert_eq!(e.text(), "你好");
    e.move_cursor(Motion::Home, false);
    e.move_cursor(Motion::Right, true);
    assert_eq!(e.selected_text(), "你");
    e.place(usize::MAX, false);
    assert_eq!(e.cursor(), e.text().len());
}

#[test]
fn vertical_movement_recovers_column_and_composition_offsets_are_relative() {
    let mut e = Editor::new("天地人\r\nA\nB🦀CD", true);
    e.place("天地人".len(), false);
    e.move_cursor(Motion::Down, false);
    assert_eq!(e.cursor(), "天地人\nA".len());
    e.move_cursor(Motion::Down, false);
    assert_eq!(e.cursor(), "天地人\nA\nB🦀C".len());
    e.compose(None, "拼🌙音", Some(1..3));
    assert_eq!(e.selected_text(), "🌙");
    assert!(e.unmark());
    assert_eq!(e.text(), "天地人\nA\nB🦀C拼🌙音D");
    assert!(!e.unmark());
}
