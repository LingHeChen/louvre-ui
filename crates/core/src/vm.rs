//! Builtins are embedded source, names are independent of the current directory.
use crate::{Bundle, Host, host::Commands};
use mlua::{Function, Lua, StdLib, Table, Value, chunk::ChunkMode};
use std::{cell::Cell, rc::Rc};

const MODULES: &[(&str, &str)] = &[
    (
        "./runtime/reactivity",
        include_str!("../luau/runtime/reactivity.luau"),
    ),
    (
        "./runtime/snapshot",
        include_str!("../luau/runtime/snapshot.luau"),
    ),
    (
        "./runtime/router",
        include_str!("../luau/runtime/router.luau"),
    ),
    (
        "./runtime/theme",
        include_str!("../luau/runtime/theme.luau"),
    ),
    (
        "./runtime/lifecycle",
        include_str!("../luau/runtime/lifecycle.luau"),
    ),
];

pub(crate) struct Vm {
    pub lua: Lua,
    pub app: Table,
    pub bundle: Bundle,
    pub restricted: bool,
    pub commands: Commands,
    ticks: Rc<Cell<u32>>,
}

impl Vm {
    pub fn reset(&self) {
        self.ticks.set(0);
    }

    pub fn new(host: &Host, bundle: &Bundle) -> mlua::Result<Self> {
        let lua = Lua::new_with(
            StdLib::TABLE | StdLib::MATH | StdLib::STRING | StdLib::UTF8,
            mlua::LuaOptions::default(),
        )?;
        let restricted = host.restricted;
        lua.set_memory_limit(if restricted { 16 } else { 64 } * 1024 * 1024)?;
        let ticks = Rc::new(Cell::new(0u32));
        let count = ticks.clone();
        lua.set_interrupt(move |_| {
            if count.get() >= 2_000_000 {
                return Err(mlua::Error::runtime("Luau execution budget exceeded"));
            }
            count.set(count.get() + 1);
            Ok(mlua::VmState::Continue)
        });
        let env = lua.create_table()?;
        for key in [
            "assert",
            "error",
            "ipairs",
            "pairs",
            "next",
            "select",
            "tostring",
            "tonumber",
            "type",
            "typeof",
            "pcall",
            "xpcall",
            "rawequal",
            "rawget",
            "setmetatable",
            "getmetatable",
            "math",
            "string",
            "table",
            "utf8",
            "bit32",
        ] {
            env.raw_set(key, lua.globals().get::<Value>(key)?)?;
        }
        if !restricted {
            env.raw_set("print", lua.globals().get::<Value>("print")?)?;
        }
        let modules = lua.create_table()?;
        let loaded = modules.clone();
        env.set(
            "require",
            lua.create_function(move |_, name: String| {
                let value = loaded.raw_get::<Value>(&*name)?;
                if value.is_nil() {
                    return Err(mlua::Error::runtime(format!("unknown module: {name}")));
                }
                Ok(value)
            })?,
        )?;
        lua.set_globals(env.clone())?;
        lua.sandbox(true)?;
        let load = |name: &str, code: &str| {
            lua.load(code)
                .set_environment(env.clone())
                .set_mode(ChunkMode::Text)
                .set_name(format!("@builtin/{name}.luau"))
                .into_function()
        };
        for &(name, code) in MODULES {
            let value = load(name, code)?.call::<Value>(())?;
            modules.raw_set(name, value)?;
            if name == "./runtime/snapshot" {
                modules.raw_set("./snapshot", modules.raw_get::<Value>(name)?)?;
            }
        }
        let commands = Commands::default();
        let bridge = host.install(&lua, &commands)?;
        bundle.install_locations(&lua, &bridge)?;
        let (ui, host_module, build): (Table, Table, Function) =
            load("ui", include_str!("../luau/ui.luau"))?.call(bridge)?;
        modules.clear()?;
        modules.raw_set("ui", ui)?;
        modules.raw_set("host", host_module)?;
        modules.set_readonly(true);
        let entry = lua.globals();
        entry.set_readonly(true);
        entry.set_safeenv(false);
        let spec = bundle.evaluate(&lua, entry, modules)?;
        let app = build.call::<Table>(spec)?;
        Ok(Self {
            lua,
            app,
            bundle: bundle.clone(),
            restricted,
            commands,
            ticks,
        })
    }
}
