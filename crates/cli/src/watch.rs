use super::{Project, Result};
use luau_ui::Error;
use luau_ui_gpui::Desktop;
use std::{path::PathBuf, time::Duration};

pub(super) fn open(path: PathBuf, dev: bool) -> Result<()> {
    if !dev {
        return Ok(Desktop::new().run(Project::read(&path, false)?.start()?)?);
    }
    let desktop = Desktop::new().with_inspector();
    let handle = desktop.handle();
    let read = move || Project::read(&path, true).map_err(|e| e.to_string());
    let initial = read();
    let app = match initial
        .as_ref()
        .map_err(Clone::clone)
        .and_then(|p| p.start().map_err(|e| e.to_string()))
    {
        Ok(app) => app,
        Err(error) => {
            handle.update(move |_| Err(Error::new(error)))?;
            Project::host()?
                .load(r#"return require("ui").Text{"等待修复后保存…", style={padding=24}}"#)?
        }
    };
    std::thread::Builder::new()
        .name("ui-watch".into())
        .spawn(move || {
            let mut sent = initial;
            let mut previous = sent.clone();
            while !handle.is_closed() {
                // Two matching snapshots debounce partial saves and rename-on-write editors.
                std::thread::sleep(Duration::from_millis(180));
                let current = read();
                if current != sent && current == previous {
                    let next = current.clone();
                    if handle
                        .update(move |app| next.map_err(Error::new)?.reload(app))
                        .is_ok()
                    {
                        sent = current.clone();
                    }
                }
                previous = current;
            }
        })?;
    Ok(desktop.run(app)?)
}
