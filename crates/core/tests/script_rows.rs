use louvre_ui::{Event, Result, Runtime, headless::Headless};

#[test]
fn script_pages_are_immutable_and_preserve_row_identity() -> Result<()> {
    let mut rt = Runtime::load(
        r#"
        local ui=require("ui")
        local rows={}
        for i=1,512 do table.insert(rows,{key="k"..i,cells={"编号 "..i,tostring(i)}}) end
        local original=ui.rows(rows)
        rows[1].cells[1]="edited"
        assert(original:len()==512)
        local selected=ui.state(0)
        local source=ui.state(original)
        return ui.Column{
            ui.Table{id="orders",rowHeight=26,source=source,selected=selected,
                columns={{title="编号",width=180},{title="金额",width=100}},
                onRowClick=function(row) assert(row.key=="k"..row.index); selected:set(row.index) end},
            ui.Button{id="change",onClick=function()
                selected:set(0)
                source:set(ui.rows({{key="other",cells={"另一个","1"}}}))
            end},
        }
    "#,
    )?;
    let mut surface = Headless::default();
    rt.render(&mut surface);
    let rows = surface.visible_rows("orders", 0)?;
    assert!(rows.len() < 24);
    assert_eq!(rows[0].cells[0], "编号 1");
    assert_eq!(surface.visible_rows("orders", 511)?[0].key, "k512");
    rt.dispatch(
        "orders",
        Event::Row {
            index: 511,
            key: "k512".into(),
        },
    )?;
    assert_eq!(
        rt.frame()
            .find("orders")
            .unwrap()
            .grid
            .as_ref()
            .unwrap()
            .selected,
        Some(511)
    );
    rt.dispatch("change", Event::Press)?;
    assert!(
        rt.dispatch(
            "orders",
            Event::Row {
                index: 0,
                key: "k1".into()
            }
        )
        .is_err()
    );
    rt.render(&mut surface);
    assert_eq!(surface.visible_rows("orders", 0)?[0].key, "other");
    rt.unmount()
}

#[test]
fn pages_reject_malformed_and_oversized_inputs_before_render() -> Result<()> {
    Runtime::load(
        r#"
        local ui=require("ui")
        assert(ui.rows({}):len()==0)
        local r={key="k",cells={"ok"}}
        for _,bad in ipairs({
            {r,r},{{key=" ",cells={"x"}}},{{key="a",cells={3}}},
            {r,{key="y",cells={"x","y"}}},{[2]=r},{bar=r},
            {{key="a",cells={}}},{{key="a",cells={other=true}}},
            {{key="a",cells={string.char(255)}}},
            {{key="a",cells=table.create(257,"a")}},
            table.create(1025,r),{{key="x",cells=table.create(256,string.rep("x",9000))}},
        }) do assert(not pcall(ui.rows,bad)) end
        local page={{key="a",cells=table.create(180,string.rep("x",8192))}}
        local handles={}
        for i=1,11 do table.insert(handles,ui.rows(page)) end
        assert(not pcall(ui.rows,page))
        table.clear(handles)
        assert(ui.rows(page):len()==1)
        return ui.Text{"ok"}
    "#,
    )?
    .unmount()
}
