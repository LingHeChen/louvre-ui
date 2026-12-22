//! An ordinary host owns all filesystem access and explicitly selects two
//! trusted panel scripts. No registry or document API is linked into the UI.
use louvre_ui::{Error, Host, Result};
use std::{cell::Cell, path::PathBuf, rc::Rc};

#[derive(Default, Clone)]
pub struct Panels {
    directory: Option<PathBuf>,
    mounted: Rc<Cell<usize>>,
    released: Rc<Cell<usize>>,
}
impl Panels {
    pub fn new(directory: Option<PathBuf>) -> Self {
        Self {
            directory,
            ..Self::default()
        }
    }
    pub fn source(&self, name: &str) -> Result<String> {
        let embedded = match name {
            "stats" => include_str!("../ui/tools/stats.luau"),
            "clean" => include_str!("../ui/tools/clean.luau"),
            _ => return Err(Error::new("unknown tool")),
        };
        if let Some(dir) = &self.directory {
            std::fs::read_to_string(dir.join(format!("{name}.luau")))
                .map_err(|e| Error::new(e.to_string()))
        } else {
            Ok(embedded.to_owned())
        }
    }
    pub fn counts(&self) -> (usize, usize) {
        (self.mounted.get(), self.released.get())
    }
    pub fn register(&self, host: &mut Host, replace: impl Fn(String) + 'static) -> Result<()> {
        let panels = self.clone();
        let replace = Rc::new(replace);
        host.register_action("panel.open", move |name: String| {
            let source = panels.source(&name)?;
            let replace = replace.clone();
            Ok(move || replace(source))
        })?;
        let panels = self.clone();
        host.register_action("panel.mounted", move |mounted: bool| {
            let count = if mounted {
                panels.mounted.clone()
            } else {
                panels.released.clone()
            };
            Ok(move || count.set(count.get() + 1))
        })?;
        host.register_task("text.measure", |value: String, token| {
            let mut chars = 0usize;
            for line in value.split('\n') {
                if token.is_cancelled() {
                    return Err(Error::new("cancelled"));
                }
                chars += line.chars().filter(|c| !c.is_whitespace()).count();
            }
            Ok(chars)
        })
    }
}
