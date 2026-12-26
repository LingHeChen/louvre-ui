use crate::{
    Bundle, Cancellation, Completion, Error, Result, Rows, Runtime,
    channels::Channels,
    resources::{Acquire, Request},
    tasks::{Command, Key, Owner, Work},
};
use mlua::{Function, Lua, LuaSerdeExt, Table, Value};
use serde::{Serialize, de::DeserializeOwned};
use std::{cell::RefCell, collections::HashMap, rc::Rc};

type Call = dyn Fn(&Lua, Value) -> mlua::Result<Value>;
type Action = dyn Fn(&Lua, Value) -> mlua::Result<Box<dyn FnOnce()>>;
type Resource = dyn Fn(&Lua, Value) -> mlua::Result<Acquire>;
type Task = dyn Fn(&Lua, Value) -> mlua::Result<Work>;

#[derive(Clone)]
enum Capability {
    Query(Rc<Call>),
    Action(Rc<Action>),
    Task(Rc<Task>),
    Resource(Rc<Resource>),
    Event,
    Channel {
        name: String,
        initial: Rc<str>,
        read: bool,
    },
}

/// The only capabilities visible to an application are explicitly registered.
/// Names are unique across calls, actions, row sources and tasks.
#[derive(Default, Clone)]
pub struct Host {
    capabilities: HashMap<String, Capability>,
    pub(crate) restricted: bool,
    pub(crate) print_to_stderr: bool,
    pub(crate) libraries: HashMap<&'static str, &'static str>,
}

impl Host {
    pub fn new() -> Self {
        Self::default()
    }

    /// Reserve stdout for structured host output, including during VM startup
    /// and unmount. Restricted modules still have no print function.
    pub fn redirect_print_to_stderr(&mut self) {
        self.print_to_stderr = true;
    }

    fn insert(&mut self, name: &str, capability: Capability) -> Result<()> {
        if name.trim().is_empty() || self.capabilities.contains_key(name) {
            return Err(Error::new(format!("empty or duplicate capability: {name}")));
        }
        self.capabilities.insert(name.into(), capability);
        Ok(())
    }

    /// Make an embedded Luau module available through require("@sdk/name").
    /// Only the root host inherits libraries. Restricted VMs use their own SDK
    /// and receive only the individual capabilities on their allowlist.
    pub fn register_library(&mut self, name: &'static str, source: &'static str) -> Result<()> {
        if self.restricted
            || !name.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
            || !name
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
            || matches!(
                name,
                "ui" | "host" | "task" | "state" | "timer" | "event" | "router"
            )
            || self.libraries.contains_key(name)
        {
            return Err(Error::new(format!(
                "invalid or duplicate SDK module: {name}"
            )));
        }
        self.libraries.insert(name, source);
        Ok(())
    }

    /// A pure, synchronous read exposed as host.call(name, argument).
    pub fn register<T, R>(
        &mut self,
        name: &str,
        call: impl Fn(T) -> Result<R> + 'static,
    ) -> Result<()>
    where
        T: DeserializeOwned + 'static,
        R: Serialize + 'static,
    {
        self.insert(
            name,
            Capability::Query(Rc::new(move |lua, arg| {
                let result = call(lua.from_value(arg)?).map_err(mlua::Error::external)?;
                lua.to_value(&result)
            })),
        )
    }

    /// A binary-safe transform for strings. No UTF-8 or JSON conversion.
    pub fn register_bytes(
        &mut self,
        name: &str,
        call: impl Fn(&[u8]) -> Result<Vec<u8>> + 'static,
    ) -> Result<()> {
        self.insert(
            name,
            Capability::Query(Rc::new(move |lua, arg| {
                let bytes = arg
                    .as_string()
                    .ok_or_else(|| mlua::Error::runtime("expected a byte string"))?;
                let value = call(&bytes.as_bytes()).map_err(mlua::Error::external)?;
                Ok(Value::String(lua.create_string(value)?))
            })),
        )
    }

    /// Like register, but returns an opaque immutable handle, not a serialized collection.
    pub fn register_rows<T>(
        &mut self,
        name: &str,
        call: impl Fn(T) -> Result<Rows> + 'static,
    ) -> Result<()>
    where
        T: DeserializeOwned + 'static,
    {
        self.insert(
            name,
            Capability::Query(Rc::new(move |lua, arg| {
                let rows = call(lua.from_value(arg)?).map_err(mlua::Error::external)?;
                Ok(Value::UserData(lua.create_userdata(rows)?))
            })),
        )
    }

    /// Preparation is pure. The returned effect only runs after a successful commit.
    pub fn register_action<T, F>(
        &mut self,
        name: &str,
        prepare: impl Fn(T) -> Result<F> + 'static,
    ) -> Result<()>
    where
        T: DeserializeOwned + 'static,
        F: FnOnce() + 'static,
    {
        self.insert(
            name,
            Capability::Action(Rc::new(move |lua, arg| {
                Ok(Box::new(
                    prepare(lua.from_value(arg)?).map_err(mlua::Error::external)?,
                ))
            })),
        )
    }

    /// Schedule nonblocking I/O on an external executor. `start` runs at
    /// commit on the UI thread and must return immediately. The executor may
    /// complete on any thread. Only a live owner receives the result.
    pub fn register_deferred<T: DeserializeOwned + 'static>(
        &mut self,
        name: &str,
        start: impl Fn(T, Cancellation, Completion) + 'static,
    ) -> Result<()> {
        let start = Rc::new(start);
        self.insert(
            name,
            Capability::Task(Rc::new(move |lua, arg| {
                let arg = lua.from_value::<T>(arg)?;
                let start = start.clone();
                Ok(Work::Deferred(Box::new(move |token, done| {
                    start(arg, token, done)
                })))
            })),
        )
    }

    /// Capture a typed request on the UI thread, run the work off-thread, and
    /// deliver the response via a new UI transaction on the UI thread.
    pub fn register_task<T, R>(
        &mut self,
        name: &str,
        run: impl Fn(T, Cancellation) -> Result<R> + Send + Sync + 'static,
    ) -> Result<()>
    where
        T: DeserializeOwned + Send + 'static,
        R: Serialize + 'static,
    {
        let run = std::sync::Arc::new(run);
        self.insert(
            name,
            Capability::Task(Rc::new(move |lua, arg| {
                let arg = lua.from_value::<T>(arg)?;
                let run = run.clone();
                Ok(Work::Blocking(Box::new(move |token| {
                    Ok(serde_json::to_value(run(arg, token)?)?)
                })))
            })),
        )
    }

    /// Add a per-runtime UTF-8 channel and three independent capabilities.
    /// Writes are staged actions and notifications run on the next poll.
    pub fn register_channel(&mut self, name: &str, initial: &str) -> Result<()> {
        if !crate::Module::valid_id(name) {
            return Err(Error::new("invalid channel name"));
        }
        Channels::check(initial)?;
        let mut candidate = self.clone();
        let initial: Rc<str> = initial.into();
        for (suffix, read) in [("read", true), ("write", false)] {
            candidate.insert(
                &format!("{name}.{suffix}"),
                Capability::Channel {
                    name: name.into(),
                    initial: initial.clone(),
                    read,
                },
            )?;
        }
        candidate.register_event(&format!("{name}.changed"))?;
        *self = candidate;
        Ok(())
    }

    pub(crate) fn bind_channels(&mut self, channels: &Channels) {
        for capability in self.capabilities.values_mut() {
            if let Capability::Channel {
                name,
                initial,
                read,
            } = capability
            {
                channels.init(name, initial);
                let channels = channels.clone();
                let name = name.clone();
                *capability = if *read {
                    Capability::Query(Rc::new(move |lua, _| lua.to_value(&channels.read(&name))))
                } else {
                    Capability::Action(Rc::new(move |lua, arg| {
                        let value: String = lua.from_value(arg)?;
                        Channels::check(&value).map_err(mlua::Error::external)?;
                        let channels = channels.clone();
                        let name = name.clone();
                        Ok(Box::new(move || channels.write(&name, value)))
                    }))
                };
            }
        }
    }

    /// Declare an event source. Only scripts with this grant may subscribe.
    pub fn register_event(&mut self, name: &str) -> Result<()> {
        self.insert(name, Capability::Event)
    }

    pub(crate) fn check_event(&self, name: &str) -> Result<()> {
        if !matches!(self.capabilities.get(name), Some(Capability::Event)) {
            return Err(Error::new(format!("unknown host event: {name}")));
        }
        Ok(())
    }

    /// Preparation must be pure. The returned factory runs once at commit.
    /// Its guard is dropped on key replacement, cancellation or owner teardown.
    pub fn register_resource<T, F, G>(
        &mut self,
        name: &str,
        prepare: impl Fn(T) -> Result<F> + 'static,
    ) -> Result<()>
    where
        T: DeserializeOwned + 'static,
        F: FnOnce() -> G + 'static,
        G: 'static,
    {
        self.insert(
            name,
            Capability::Resource(Rc::new(move |lua, arg| {
                let factory = prepare(lua.from_value(arg)?).map_err(mlua::Error::external)?;
                Ok(Box::new(move || Box::new(factory())))
            })),
        )
    }

    /// Narrow the host to an explicit allowlist. A restricted host cannot
    /// restore a withheld registration or reference a local image path.
    pub fn restricted<'a>(&self, grants: impl IntoIterator<Item = &'a str>) -> Result<Self> {
        let mut host = Self {
            restricted: true,
            ..Self::default()
        };
        for name in grants {
            let cap = self
                .capabilities
                .get(name)
                .ok_or_else(|| Error::new(format!("unknown host capability: {name}")))?;
            host.insert(name, cap.clone())?;
        }
        Ok(host)
    }

    pub fn load(&self, source: &str) -> Result<Runtime> {
        self.load_bundle(Bundle::single(source)?)
    }

    pub fn load_bundle(&self, bundle: Bundle) -> Result<Runtime> {
        self.load_project(bundle, Vec::new())
    }

    /// Stage the root and every contribution before activating any effects.
    pub fn load_project(&self, bundle: Bundle, modules: Vec<crate::Module>) -> Result<Runtime> {
        Runtime::build(self.clone(), &bundle, modules)
    }

    pub(crate) fn install(&self, lua: &Lua, commands: &Commands) -> mlua::Result<Table> {
        let bridge = lua.create_table()?;
        let host = self.clone();
        bridge.set(
            "call",
            lua.create_function(move |lua, (name, arg): (String, Value)| {
                let Some(Capability::Query(call)) = host.capabilities.get(&name) else {
                    return Err(mlua::Error::runtime(format!("unknown host call: {name}")));
                };
                call(lua, arg)
            })?,
        )?;
        let host = self.clone();
        let queue = commands.clone();
        bridge.set(
            "action",
            lua.create_function(move |lua, (name, arg): (String, Value)| {
                let Some(Capability::Action(prepare)) = host.capabilities.get(&name) else {
                    return Err(mlua::Error::runtime(format!("unknown host action: {name}")));
                };
                queue.push(Command::Effect(prepare(lua, arg)?))
            })?,
        )?;
        let host = self.clone();
        let queue = commands.clone();
        bridge.set(
            "task",
            lua.create_function(
                move |lua,
                      (owner, key, name, arg, callback): (
                    Owner,
                    String,
                    String,
                    Value,
                    Function,
                )| {
                    let Some(Capability::Task(prepare)) = host.capabilities.get(&name) else {
                        return Err(mlua::Error::runtime(format!("unknown host task: {name}")));
                    };
                    if key.is_empty() {
                        return Err(mlua::Error::runtime("task key required"));
                    }
                    queue.push(Command::Start(
                        Key(owner, key),
                        prepare(lua, arg)?,
                        callback,
                    ))
                },
            )?,
        )?;
        let queue = commands.clone();
        bridge.set(
            "after",
            lua.create_function(
                move |_, (owner, key, delay, done): (Owner, String, f64, Function)| {
                    if !(1.0..=86_400_000.0).contains(&delay) || delay.fract() != 0. {
                        return Err(mlua::Error::runtime(
                            "timer delay must be 1..86400000 whole milliseconds",
                        ));
                    }
                    queue.push(Command::Hold(
                        Key(owner, key),
                        Request::After(std::time::Duration::from_millis(delay as u64), done),
                    ))
                },
            )?,
        )?;
        let host = self.clone();
        let queue = commands.clone();
        bridge.set(
            "listen",
            lua.create_function(
                move |_, (owner, key, name, done): (Owner, String, String, Function)| {
                    host.check_event(&name).map_err(mlua::Error::external)?;
                    queue.push(Command::Hold(Key(owner, key), Request::Listen(name, done)))
                },
            )?,
        )?;
        let host = self.clone();
        let queue = commands.clone();
        bridge.set(
            "acquire",
            lua.create_function(
                move |lua, (owner, key, name, arg): (Owner, String, String, Value)| {
                    let Some(Capability::Resource(prepare)) = host.capabilities.get(&name) else {
                        return Err(mlua::Error::runtime(format!(
                            "unknown host resource: {name}"
                        )));
                    };
                    queue.push(Command::Hold(
                        Key(owner, key),
                        Request::Acquire(prepare(lua, arg)?),
                    ))
                },
            )?,
        )?;
        let queue = commands.clone();
        bridge.set(
            "cancel",
            lua.create_function(move |_, (owner, key): (Owner, String)| {
                queue.push(Command::Cancel(Key(owner, key)))
            })?,
        )?;
        let queue = commands.clone();
        bridge.set(
            "release",
            lua.create_function(move |_, owner: Owner| queue.push(Command::Release(owner)))?,
        )?;
        Ok(bridge)
    }
}

#[derive(Default, Clone)]
pub(crate) struct Commands(Rc<RefCell<Option<Vec<Command>>>>);

impl Commands {
    fn push(&self, command: Command) -> mlua::Result<()> {
        let mut queue = self.0.borrow_mut();
        let active = queue
            .as_mut()
            .ok_or_else(|| mlua::Error::runtime("outside UI transaction"))?;
        if let Command::Start(key, ..) | Command::Hold(key, ..) | Command::Cancel(key) = &command
            && (key.1.is_empty() || key.1.len() > 256)
        {
            return Err(mlua::Error::runtime("invalid resource key"));
        }
        if active.len() >= 512 && !matches!(command, Command::Release(_)) {
            return Err(mlua::Error::runtime("too many commands in one transaction"));
        }
        active.push(command);
        Ok(())
    }
    pub(crate) fn begin(&self) {
        *self.0.borrow_mut() = Some(Vec::new());
    }
    pub(crate) fn take(&self) -> Vec<Command> {
        self.0.borrow_mut().take().unwrap_or_default()
    }
}
