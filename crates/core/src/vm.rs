//! Builtins are embedded source, names are independent of the current directory.
use crate::{Bundle, Host, host::Commands};
use mlua::{Function, Lua, StdLib, Table, Value, chunk::ChunkMode};
use std::{cell::Cell, rc::Rc};

// Match Luau's tostring semantics and separators. Write each argument as
// bytes, avoiding a second, unbounded copy of a potentially large message.
fn diagnostic_print(lua: &Lua, args: mlua::MultiValue) -> mlua::Result<()> {
    use std::io::Write;
    let tostring = lua.globals().get::<Function>("tostring")?;
    let mut output = std::io::stderr().lock();
    for (index, value) in args.into_iter().enumerate() {
        let text = tostring.call::<mlua::LuaString>(value)?;
        if index != 0 {
            let _ = output.write_all(b"\t");
        }
        let _ = output.write_all(&text.as_bytes());
    }
    let _ = output.write_all(b"\n");
    Ok(())
}

pub(crate) const MODULES: &[(&str, &str)] = &[
    (
        "./runtime/scope",
        include_str!("../luau/runtime/scope.luau"),
    ),
    (
        "./runtime/tasks",
        include_str!("../luau/runtime/tasks.luau"),
    ),
    (
        "./runtime/timer",
        include_str!("../luau/runtime/timer.luau"),
    ),
    (
        "./runtime/event",
        include_str!("../luau/runtime/event.luau"),
    ),
    (
        "./runtime/effects",
        include_str!("../luau/runtime/effects.luau"),
    ),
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

pub(crate) const UI: &str = include_str!("../luau/ui.luau");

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
            StdLib::TABLE | StdLib::MATH | StdLib::STRING | StdLib::UTF8 | StdLib::COROUTINE,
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
        // Only the scheduler can suspend the VM. Keep raw threads out of application globals.
        let threads = lua.globals().get::<Table>("coroutine")?;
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
        if !restricted && host.print_to_stderr {
            env.raw_set("print", lua.create_function(diagnostic_print)?)?;
        } else if !restricted {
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
        bridge.set("threads", threads)?;
        crate::rows::script::install(&lua, &bridge)?;
        let epoch = std::time::Instant::now();
        bridge.set(
            "monotonic",
            lua.create_function(move |_, ()| Ok(epoch.elapsed().as_secs_f64() * 1000.0))?,
        )?;
        let (sdk, build, spawn, wait): (Table, Function, Function, Function) =
            load("ui", UI)?.call(bridge)?;
        modules.clear()?;
        for item in sdk.pairs::<String, Table>() {
            let (name, module) = item?;
            modules.raw_set(name, module)?;
        }
        modules.set_readonly(true);
        let entry = lua.globals();
        entry.raw_set("async", spawn)?;
        entry.raw_set("await", wait)?;
        entry.set_readonly(true);
        entry.set_safeenv(false);
        let spec = bundle.evaluate(&lua, entry, modules, host)?;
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
