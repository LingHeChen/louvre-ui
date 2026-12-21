//! Immutable, in-memory source trees. The VM never resolves imports on disk.
use crate::{Error, Result};
use mlua::{Lua, Table, Value, chunk::ChunkMode};
use std::{
    cell::RefCell,
    collections::{BTreeMap, HashSet},
    rc::Rc,
    sync::Arc,
};

/// UTF-8 Luau sources indexed by canonical, relative slash paths. Clones share
/// their contents. Build a fresh bundle when any file in the project changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bundle {
    files: Arc<BTreeMap<String, String>>,
    entry: String,
    debug: bool,
}

impl Bundle {
    pub const MAX_FILES: usize = 256;
    pub const MAX_BYTES: usize = 4 * 1024 * 1024;

    pub fn new(
        entry: impl Into<String>,
        sources: impl IntoIterator<Item = (String, String)>,
    ) -> Result<Self> {
        let entry = entry.into();
        let mut files = BTreeMap::new();
        let mut total = 0usize;
        for (path, code) in sources {
            if !valid_path(&path) {
                return Err(Error::new(format!("invalid Luau source path: {path:?}")));
            }
            total = total.saturating_add(code.len());
            if files.len() >= Self::MAX_FILES || total > Self::MAX_BYTES {
                return Err(Error::new("source bundle budget exceeded"));
            }
            if files.insert(path.clone(), code).is_some() {
                return Err(Error::new(format!("duplicate source: {path}")));
            }
        }
        if !files.contains_key(&entry) {
            return Err(Error::new(format!("missing entry: {entry}")));
        }
        Ok(Self {
            files: Arc::new(files),
            entry,
            debug: false,
        })
    }

    pub fn single(code: impl Into<String>) -> Result<Self> {
        Self::new("app.luau", [("app.luau".into(), code.into())])
    }

    /// Collect control creation locations in development builds only.
    pub fn with_debug(mut self, enabled: bool) -> Self {
        self.debug = enabled;
        self
    }

    pub fn entry(&self) -> &str {
        &self.entry
    }
    /// Select another entry without copying a plugin's shared source files.
    pub fn with_entry(&self, entry: &str) -> Result<Self> {
        if !self.files.contains_key(entry) {
            return Err(Error::new(format!("missing entry: {entry}")));
        }
        Ok(Self {
            entry: entry.into(),
            ..self.clone()
        })
    }

    pub fn files(&self) -> &BTreeMap<String, String> {
        &self.files
    }

    /// Compile every source as text, including files not required at startup.
    pub fn check_syntax(&self) -> Result<()> {
        let compiler = mlua::chunk::Compiler::new();
        for (path, code) in self.files.iter() {
            compiler
                .compile(code.trim_start_matches('\u{feff}'))
                .map_err(|error| match error {
                    mlua::Error::SyntaxError { message, .. } => {
                        self.diagnostic(format!("{path}:{message}"))
                    }
                    other => self.diagnostic(format!("{path}: {other}")),
                })?;
        }
        Ok(())
    }

    pub(crate) fn diagnostic(&self, error: impl std::fmt::Display) -> Error {
        let message = error.to_string();
        let mut closest = None;
        for (path, code) in self.files.iter() {
            let needle = format!("{path}:");
            for (at, _) in message.match_indices(&needle) {
                if closest.as_ref().is_some_and(|(pos, _)| *pos <= at) {
                    break;
                }
                if at > 0 && message[..at].ends_with('/') {
                    continue;
                }
                let digits = message[at + needle.len()..]
                    .split(|c: char| !c.is_ascii_digit())
                    .next()
                    .unwrap_or("");
                if let Ok(line) = digits.parse::<usize>()
                    && let Some(src) = code.lines().nth(line.saturating_sub(1))
                {
                    let src: String = src.trim().chars().take(180).collect();
                    closest = Some((at, format!("{path}:{line}  {src}\n{message}")));
                    break;
                }
            }
        }
        Error::new(closest.map_or(message, |(_, s)| s))
    }

    pub(crate) fn install_locations(&self, lua: &Lua, bridge: &Table) -> mlua::Result<()> {
        if !self.debug {
            return Ok(());
        }
        let files = self.files.clone();
        bridge.set(
            "location",
            lua.create_function(move |lua, ()| {
                for level in 1..=12 {
                    let Some(location) = lua.inspect_stack(level, |frame| {
                        let source = frame.source();
                        let path = source.source.as_deref()?.strip_prefix('@')?;
                        files
                            .contains_key(path)
                            .then(|| format!("{path}:{}", frame.current_line().unwrap_or(1)))
                    }) else {
                        break;
                    };
                    if location.is_some() {
                        return Ok(location);
                    }
                }
                Ok(None)
            })?,
        )
    }

    pub(crate) fn evaluate(&self, lua: &Lua, globals: Table, sdk: Table) -> mlua::Result<Table> {
        let loader = Rc::new(Loader {
            globals,
            sdk,
            files: self.files.clone(),
            cache: lua.create_table()?,
            visiting: RefCell::new(HashSet::new()),
        });
        loader
            .load(lua, &self.entry)?
            .as_table()
            .cloned()
            .ok_or_else(|| {
                mlua::Error::runtime(format!(
                    "{}:1: entry must return a UI description",
                    self.entry
                ))
            })
    }
}

fn valid_path(path: &str) -> bool {
    path.len() <= 256
        && path.ends_with(".luau")
        && !path.contains([':', '\\'])
        && !path.chars().any(char::is_control)
        && path.split('/').all(|part| !matches!(part, "" | "." | ".."))
}

fn resolve(origin: &str, name: &str) -> mlua::Result<String> {
    let invalid =
        || mlua::Error::runtime(format!("{origin}: unknown module or unsafe path: {name:?}"));
    if !(name.starts_with("./") || name.starts_with("../")) || name.len() > 256 {
        return Err(invalid());
    }
    let mut parts: Vec<_> = origin.split('/').collect();
    parts.pop();
    for part in name.split('/') {
        match part {
            "" => return Err(invalid()),
            "." => {}
            ".." => {
                parts.pop().ok_or_else(invalid)?;
            }
            _ => parts.push(part),
        }
    }
    let mut path = parts.join("/");
    if !path.ends_with(".luau") {
        path.push_str(".luau");
    }
    if !valid_path(&path) {
        return Err(invalid());
    }
    Ok(path)
}

struct Loader {
    globals: Table,
    sdk: Table,
    files: Arc<BTreeMap<String, String>>,
    cache: Table,
    visiting: RefCell<HashSet<String>>,
}

impl Loader {
    fn load(self: &Rc<Self>, lua: &Lua, path: &str) -> mlua::Result<Value> {
        let cached = self.cache.raw_get::<Value>(path)?;
        if !cached.is_nil() {
            return Ok(cached);
        }
        let source = self
            .files
            .get(path)
            .ok_or_else(|| mlua::Error::runtime(format!("missing module: {path}")))?;
        if self.visiting.borrow().len() >= 32 {
            return Err(mlua::Error::runtime("module import depth exceeded"));
        }
        if !self.visiting.borrow_mut().insert(path.to_owned()) {
            return Err(mlua::Error::runtime(format!("cyclic require: {path}")));
        }
        let result = (|| {
            let env = lua.create_table()?;
            let mt = lua.create_table()?;
            mt.raw_set("__index", self.globals.clone())?;
            mt.raw_set("__metatable", false)?;
            env.set_metatable(Some(mt))?;
            let origin = path.to_owned();
            let loader = self.clone();
            env.raw_set(
                "require",
                lua.create_function(move |lua, name: String| {
                    match name.strip_prefix("@sdk/").unwrap_or(&name) {
                        sdk @ ("ui" | "host") => loader.sdk.raw_get::<Value>(sdk),
                        _ => loader.load(lua, &resolve(&origin, &name)?),
                    }
                })?,
            )?;
            env.set_readonly(true);
            env.set_safeenv(false);
            lua.load(source.trim_start_matches('\u{feff}'))
                .set_environment(env)
                .set_name(format!("@{path}"))
                .set_mode(ChunkMode::Text)
                .eval::<Value>()
        })();
        self.visiting.borrow_mut().remove(path);
        let value = result?;
        if value.is_nil() {
            return Err(mlua::Error::runtime(format!(
                "{path}:1: module must return a value"
            )));
        }
        self.cache.raw_set(path, value.clone())?;
        Ok(value)
    }
}
