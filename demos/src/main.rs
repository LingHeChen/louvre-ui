use louvre_gpui::Desktop;
use louvre_ui::{Host, Result};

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
        "editor" => louvre_demos::EDITOR,
        "orders" => {
            louvre_demos::orders::register(&mut host)?;
            louvre_demos::ORDERS
        }
        "todo" | "louvre-demos" => louvre_demos::TODO,
        "tools" => {
            let panels = louvre_demos::tools::Panels::new(args.next().map(Into::into));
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
            return Err(louvre_ui::Error::new(
                "expected todo, orders, editor or tools",
            ));
        }
    };
    desktop.run(host.load(source)?)
}
