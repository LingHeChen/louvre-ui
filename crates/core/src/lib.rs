//! Louvre UI turns Luau applications into immutable, renderer-independent frames.
//!
//! ```
//! use louvre_ui::{Runtime, Event};
//! let mut app = Runtime::load(r#"
//!     local ui = require("ui")
//!     local count = ui.state(0)
//!     return ui.Column {
//!         ui.Text { id="count", text=ui.binding(function() return tostring(count:get()) end) },
//!         ui.Button { "Add", id="add", onClick=function() count:set(count:get()+1) end },
//!     }
//! "#)?;
//! app.dispatch("add", Event::Press)?;
//! assert_eq!(app.frame().find("count").unwrap().text, "1");
//! # Ok::<(), louvre_ui::Error>(())
//! ```
#![forbid(unsafe_code)]

mod animation;
mod bundle;
mod channels;
pub mod editing;
mod error;
mod frame;
pub mod headless;
mod host;
mod instance;
mod modules;
mod resources;
mod rows;
mod runtime;
mod semantics;
mod snapshot;
mod tasks;
mod vm;

pub use animation::{Animation, Clock};
pub use bundle::{Bundle, Imports};
pub use error::{Error, Result};
pub use frame::{Event, Frame, Node, Renderer, Shadow, Stats, Style};
pub use host::Host;
pub use modules::Module;
pub use resources::ResourceCounts;
pub use rows::{Column, Grid, Row, Rows};
pub use runtime::Runtime;
pub use semantics::{Action, Role, Semantics};
pub use tasks::{Cancellation, Completion, Updates};

/// Built-in sources in VM load order, for alternate Luau hosts.
#[doc(hidden)]
pub fn runtime_sources() -> impl Iterator<Item = (&'static str, &'static str)> {
    vm::MODULES.iter().copied().chain([("ui", vm::UI)])
}
