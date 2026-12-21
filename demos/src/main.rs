use luau_ui::{Host, Result};
use luau_ui_gpui::Desktop;

fn main() -> Result<()> {
    let desktop = Desktop::new();
    let mut host = Host::new();
    let mut args = std::env::args();
    let executable = args.next().unwrap_or_default();
    let example = args.next().unwrap_or_else(|| {
        std::path::Path::new(&executable)
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    });
    let panel;
    let source = match example.as_str() {
        "editor" => ui_demos::EDITOR,
        "orders" => {
            ui_demos::orders::register(&mut host)?;
            ui_demos::ORDERS
        }
        "todo" | "ui-demos" => ui_demos::TODO,
        "tools" => {
            let panels = ui_demos::tools::Panels::new(args.next().map(Into::into));
            let handle = desktop.handle();
            panels.register(&mut host, move |source| {
                if let Err(err) = handle.reload(source) {
                    eprintln!("Panel: {err}");
                }
            })?;
            panel = panels.source("stats")?;
            &panel
        }
        _ => {
            return Err(luau_ui::Error::new(
                "expected todo, orders, editor or tools",
            ));
        }
    };
    desktop.run(host.load(source)?)
}
