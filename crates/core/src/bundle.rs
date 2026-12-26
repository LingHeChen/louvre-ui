//! Immutable, in-memory source trees. The VM never resolves imports on disk.
use crate::{Error, Host, Result};
use mlua::{Lua, Table, Value, chunk::ChunkMode};
use std::{
    cell::RefCell,
    collections::{BTreeMap, HashSet},
    rc::Rc,
    sync::Arc,
};

/// Direct package aliases by importing package. The empty key is the app.
pub type Imports = BTreeMap<String, BTreeMap<String, String>>;

/// UTF-8 Luau sources indexed by canonical, relative slash paths. Clones share
/// their contents. Build a fresh bundle when any file in the project changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bundle {
    files: Arc<BTreeMap<String, String>>,
    #[cfg(feature = "native-package")]
    compiled: Option<Arc<BTreeMap<String, Vec<u8>>>>,
    entry: String,
    imports: Arc<Imports>,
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
            #[cfg(feature = "native-package")]
            compiled: None,
            entry,
            imports: Arc::default(),
            debug: false,
        })
    }

    /// Bind a sealed dependency graph. Never probe a search path on disk.
    pub fn with_imports(mut self, imports: Imports) -> Result<Self> {
        if !imports.is_empty() {
            if self.entry.starts_with("packages/") || !imports.contains_key("") {
                return Err(Error::new("invalid app package scope"));
            }
            for deps in imports.values() {
                for (name, path) in deps {
                    if name.is_empty()
                        || name.contains(['/', '\\'])
                        || matches!(name.as_str(), "." | ".." | "ui" | "host")
                        || !path.starts_with(&format!("packages/{name}/"))
                        || !imports.contains_key(name)
                        || !self.files.contains_key(path)
                    {
                        return Err(Error::new(format!("invalid package entry: {name}")));
                    }
                }
            }
        }
        self.imports = Arc::new(imports);
        Ok(self)
    }

    pub fn imports(&self) -> &Imports {
        &self.imports
    }

    /// Resolve a literal import to its canonical in-bundle path using the
    /// same package boundaries as the VM. SDK and missing imports have no file.
    pub fn source_import(&self, origin: &str, name: &str) -> Option<&str> {
        if !self.files.contains_key(origin) || name.starts_with("@sdk/") {
            return None;
        }
        let key = imported(&self.imports, origin, name).ok()?;
        self.files
            .get_key_value(&key)
            .map(|(path, _)| path.as_str())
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

    /// Source text. Precompiled applications retain the file names only.
    pub fn files(&self) -> &BTreeMap<String, String> {
        &self.files
    }

    /// Compile with the exact Luau toolchain linked into the native runner.
    #[cfg(feature = "native-package")]
    pub fn compile_native(&self) -> Result<BTreeMap<String, Vec<u8>>> {
        if self.compiled.is_some() {
            return Err(Error::new("bundle already compiled"));
        }
        self.files
            .keys()
            .map(|name| {
                self.compile_native_file(name)
                    .map(|bytes| (name.clone(), bytes))
            })
            .collect()
    }

    /// Compile one source with the same settings and diagnostic context as
    /// the full bundle. Used by the packaging tool's incremental compiler.
    #[cfg(feature = "native-package")]
    pub fn compile_native_file(&self, name: &str) -> Result<Vec<u8>> {
        if self.compiled.is_some() {
            return Err(Error::new("bundle already compiled"));
        }
        let source = self
            .files
            .get(name)
            .ok_or_else(|| Error::new(format!("missing source: {name}")))?;
        mlua::chunk::Compiler::new()
            .compile(source.trim_start_matches('\u{feff}'))
            .map_err(|error| self.diagnostic(format!("{name}: {error}")))
    }

    /// For the native application's own build output only. Luau bytecode
    /// requires the same trust as native code. Never accept it from a source
    /// file, script command, external plugin or downloaded data.
    #[cfg(feature = "native-package")]
    #[doc(hidden)]
    pub fn from_trusted_bytecode(entry: String, code: BTreeMap<String, Vec<u8>>) -> Result<Self> {
        let mut bundle = Self::new(entry, code.keys().map(|k| (k.clone(), String::new())))?;
        if code.values().any(|v| v.is_empty() || v[0] == 0)
            || code.values().map(Vec::len).sum::<usize>() > Self::MAX_BYTES * 8
        {
            return Err(Error::new("invalid compiled bundle"));
        }
        bundle.compiled = Some(Arc::new(code));
        Ok(bundle)
    }

    /// Compile every source as text, including files not required at startup.
    pub fn check_syntax(&self) -> Result<()> {
        #[cfg(feature = "native-package")]
        if self.compiled.is_some() {
            return Ok(());
        }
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

    pub(crate) fn evaluate(
        &self,
        lua: &Lua,
        globals: Table,
        sdk: Table,
        host: &Host,
    ) -> mlua::Result<Table> {
        let loader = Rc::new(Loader {
            globals,
            sdk,
            libraries: host.libraries.clone(),
            files: self.files.clone(),
            imports: self.imports.clone(),
            #[cfg(feature = "native-package")]
            compiled: self.compiled.clone(),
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

fn scope(file: &str) -> &str {
    file.strip_prefix("packages/")
        .and_then(|p| p.split_once('/'))
        .map_or("", |(name, _)| name)
}

fn imported(imports: &Imports, origin: &str, name: &str) -> mlua::Result<String> {
    if !imports.is_empty() {
        let local_scope = scope(origin);
        let bare = name.strip_prefix("@pkg/").unwrap_or(name);
        if let Some(path) = imports.get(local_scope).and_then(|deps| deps.get(bare)) {
            return Ok(path.clone());
        }
        let path = resolve(origin, name)?;
        if scope(&path) != local_scope {
            return Err(mlua::Error::runtime(format!(
                "{origin}: package boundary crossed by {name:?}"
            )));
        }
        return Ok(path);
    }
    resolve(origin, name)
}

struct Loader {
    imports: Arc<Imports>,
    globals: Table,
    sdk: Table,
    libraries: std::collections::HashMap<&'static str, &'static str>,
    files: Arc<BTreeMap<String, String>>,
    #[cfg(feature = "native-package")]
    compiled: Option<Arc<BTreeMap<String, Vec<u8>>>>,
    cache: Table,
    visiting: RefCell<HashSet<String>>,
}

impl Loader {
    fn load(self: &Rc<Self>, lua: &Lua, path: &str) -> mlua::Result<Value> {
        let cached = self.cache.raw_get::<Value>(path)?;
        if !cached.is_nil() {
            return Ok(cached);
        }
        let library = path
            .strip_prefix("@sdk/")
            .and_then(|key| self.libraries.get(key))
            .copied();
        let source = library
            .or_else(|| self.files.get(path).map(String::as_str))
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
                    let sdk = name.strip_prefix("@sdk/").unwrap_or(&name);
                    let explicit = name.starts_with("@sdk/");
                    let declared = library.is_none()
                        && loader
                            .imports
                            .get(scope(&origin))
                            .is_some_and(|deps| deps.contains_key(&name));
                    if explicit || !declared {
                        let builtin = loader.sdk.raw_get::<Value>(sdk)?;
                        if !builtin.is_nil() {
                            return Ok(builtin);
                        }
                        if loader.libraries.contains_key(sdk) {
                            return loader.load(lua, &format!("@sdk/{sdk}"));
                        }
                    }
                    if library.is_some() {
                        return Err(mlua::Error::runtime(format!("unknown SDK module {name:?}")));
                    }
                    loader.load(lua, &imported(&loader.imports, &origin, &name)?)
                })?,
            )?;
            env.set_readonly(true);
            env.set_safeenv(false);
            let chunk = lua
                .load(source.trim_start_matches('\u{feff}'))
                .set_mode(ChunkMode::Text);
            #[cfg(feature = "native-package")]
            let chunk = if let Some(compiled) = &self.compiled
                && library.is_none()
            {
                lua.load(&compiled[path][..]).set_mode(ChunkMode::Binary)
            } else {
                chunk
            };
            chunk
                .set_environment(env)
                .set_name(format!("@{path}"))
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
