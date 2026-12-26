use louvre_ui::{Host, Result, Row, Rows, Runtime};

fn app() -> Result<Runtime> {
    let mut host = Host::new();
    host.register_rows("tickets.list", |count: usize| {
        Ok(Rows::new(count, |index| {
            Row::new(
                format!("tickets-{index}"),
                [
                    format!("T-{:05}", index + 1),
                    format!("€ {}", 12 + index % 3),
                ],
            )
        }))
    })?;
    host.load(include_str!("../table.luau"))
}

#[cfg(feature = "desktop")]
fn main() -> Result<()> {
    louvre_gpui::run(app()?)
}

#[cfg(not(feature = "desktop"))]
fn main() -> Result<()> {
    app()?.unmount()
}

#[test]
fn selects_the_last_row() -> Result<()> {
    let mut runtime = app()?;
    let grid = runtime
        .frame()
        .find("tickets")
        .unwrap()
        .grid
        .as_ref()
        .unwrap();
    assert_eq!(grid.source.len(), 50_000);
    let row = grid.source.get(49_999).unwrap();
    runtime.dispatch(
        "tickets",
        louvre_ui::Event::Row {
            index: 49_999,
            key: row.key,
        },
    )?;
    assert_eq!(
        runtime.frame().find("selection").unwrap().text,
        "tickets-49999"
    );
    runtime.unmount()
}
