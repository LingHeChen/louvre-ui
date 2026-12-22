use super::*;
use gpui::TestAppContext;
use louvre_ui::Host;

#[gpui::test]
fn visible_rows_share_rendered_data_and_dispatch_by_current_key(cx: &mut TestAppContext) {
    let mut host = Host::new();
    let reads = Rc::new(Cell::new(0usize));
    let count = reads.clone();
    host.register_rows("rows", move |swap: bool| {
        let count = count.clone();
        Ok(Rows::new(50_000, move |i| {
            count.set(count.get() + 1);
            let number = if i < 2 && swap { 2 - i } else { i + 1 };
            Row::new(number.to_string(), [format!("记录 {number}")])
        }))
    })
    .unwrap();
    let runtime = host.load(r#"
            local ui,host=require("ui"),require("host")
            local swapped,selected,current=ui.state(false),ui.state(0),ui.state("")
            local source=ui.computed(function() return host.call("rows",swapped:get()) end)
            return ui.Column{
                ui.Table{id="grid",label="Orders",source=source,selected=selected,
                    columns={{title="记录",width=210}},style={height=244,width=320},
                    onRowClick=function(r) current:set(r.key) selected:set(r.index) end},
                ui.Text{id="current",text=current},
                ui.Button{id="swap",text="Swap",onClick=function() swapped:set(true) selected:set(0) end}}
        "#).unwrap();
    let (view, cx) =
        cx.add_window_view(move |window, cx| View::new(runtime, Desktop::new(), window, cx));
    cx.run_until_parked();
    let tree = |v: &mut View, cx: &App| {
        let count = reads.get();
        let bounds = &v.root.read(cx).resources.bounds;
        let update =
            v.accessibility
                .state
                .build(v.runtime.frame(), bounds, Some("grid".into()), 2., cx);
        assert_eq!(count, reads.get());
        let parent = update
            .nodes
            .iter()
            .find(|(id, _)| *id == update.focus)
            .unwrap();
        assert_eq!(parent.1.row_count(), Some(50_000));
        assert!((2..=8).contains(&parent.1.children().len()));
        let first = update
            .nodes
            .iter()
            .find(|(id, _)| *id == parent.1.children()[0])
            .unwrap();
        assert_eq!(
            first.1.bounds().unwrap().y0,
            2. * (f64::from(f32::from(bounds.rects.borrow()["grid"].top())) + 36.)
        );
        assert_eq!(first.1.row_index(), Some(0));
        assert!(first.1.supports_action(Action::Click));
        update
    };
    let first = cx.update(|_, cx| {
        view.update(cx, |v, cx| {
            let t = tree(v, cx);
            assert!(reads.get() < 30);
            t.nodes
                .iter()
                .find(|(_, n)| n.label() == Some("记录 1"))
                .unwrap()
                .0
        })
    });
    let click = ActionRequest {
        action: Action::Click,
        target: first,
        data: None,
    };
    cx.update(|window, cx| {
        view.update(cx, |v, cx| {
            v.dispatch("swap", Event::Press, cx);
            // A queued request addressed to the old source must have no effect.
            v.accessible(click.clone(), window, cx);
            assert_eq!(v.runtime.frame().find("current").unwrap().text, "");
        })
    });
    cx.run_until_parked();
    cx.update(|window, cx| {
        view.update(cx, |v, cx| {
            let t = tree(v, cx);
            let row = &t.nodes.iter().find(|(id, _)| *id == first).unwrap().1;
            assert_eq!(row.row_index(), Some(1));
            assert_eq!(row.label(), Some("记录 1"));
            v.accessible(click, window, cx);
            assert_eq!(v.runtime.frame().find("current").unwrap().text, "1");
        })
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        view.update(cx, |v, cx| {
            let t = tree(v, cx);
            assert_eq!(
                t.nodes
                    .iter()
                    .find(|(id, _)| *id == first)
                    .unwrap()
                    .1
                    .is_selected(),
                Some(true)
            );
        })
    });
}

#[gpui::test]
fn accessible_text_selection_maps_to_grapheme_clusters_and_survives_undo(cx: &mut TestAppContext) {
    let app = Runtime::load(
        r#"
        local ui=require("ui")
        return ui.TextArea{id="field",document="doc",model=ui.state("甲第一行\n第二行👩🏽‍🚀乙")}
    "#,
    )
    .unwrap();
    let (view, cx) = cx.add_window_view(move |w, cx| View::new(app, Desktop::new(), w, cx));
    cx.run_until_parked();
    let tree = |v: &mut View, cx: &App| {
        v.accessibility.state.build(
            v.runtime.frame(),
            &v.root.read(cx).resources.bounds,
            Some("field".into()),
            2.,
            cx,
        )
    };
    let range = cx.update(|window, cx| {
        view.update(cx, |v, cx| {
            let update = tree(v, cx);
            let runs = update
                .nodes
                .iter()
                .filter(|(_, n)| n.role() == Role::TextRun)
                .collect::<Vec<_>>();
            assert_eq!(runs.len(), 2);
            assert_eq!(runs[0].1.character_lengths(), [3, 3, 3, 3, 1]);
            assert_eq!(
                runs[1].1.character_lengths(),
                [3, 3, 3, "👩🏽‍🚀".len() as u8, 3]
            );
            for (_, node) in &runs {
                assert_eq!(
                    node.word_lengths()
                        .iter()
                        .map(|n| *n as usize)
                        .sum::<usize>(),
                    node.character_lengths().len()
                );
                assert!(node.bounds().is_some());
            }
            let range = accesskit::TextSelection {
                anchor: accesskit::TextPosition {
                    node: runs[1].0,
                    character_index: 4,
                },
                focus: accesskit::TextPosition {
                    node: runs[0].0,
                    character_index: 1,
                },
            };
            v.accessible(
                ActionRequest {
                    target: update.focus,
                    action: Action::SetTextSelection,
                    data: Some(ActionData::SetTextSelection(range)),
                },
                window,
                cx,
            );
            let input = v.root.read(cx).resources.bounds.editor("field").unwrap();
            assert_eq!(input.read(cx).editor.selected_text(), "第一行\n第二行👩🏽‍🚀");
            assert!(input.read(cx).editor.reversed());
            range
        })
    });
    cx.run_until_parked();
    cx.simulate_input("中");
    cx.update(|_, cx| assert_eq!(view.read(cx).runtime.frame().root.text, "甲中乙"));
    cx.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-z"
    } else {
        "ctrl-z"
    });
    cx.update(|_, cx| {
        view.update(cx, |v, cx| {
            let update = tree(v, cx);
            let field = &update
                .nodes
                .iter()
                .find(|(id, _)| *id == update.focus)
                .unwrap()
                .1;
            assert_eq!(field.text_selection(), Some(&range));
            assert_eq!(field.value(), Some("甲第一行\n第二行👩🏽‍🚀乙"));
        })
    });
}
