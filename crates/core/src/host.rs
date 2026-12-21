use crate::{
    Bundle, Cancellation, Error, Result, Rows, Runtime,
    tasks::{Command, Key, Owner, Work},
};
use mlua::{Function, Lua, LuaSerdeExt, Table, Value};
use serde::{Serialize, de::DeserializeOwned};
use std::{cell::RefCell, collections::HashMap, rc::Rc};

type Call = dyn Fn(&Lua, Value) -> mlua::Result<Value>;
type Action = dyn Fn(&Lua, Value) -> mlua::Result<Box<dyn FnOnce()>>;
type Task = dyn Fn(&Lua, Value) -> mlua::Result<Work>;

#[derive(Clone)]
enum Capability {
    Query(Rc<Call>),
    Action(Rc<Action>),
    Task(Rc<Task>),
}

/// The only capabilities visible to an application are explicitly registered.
/// Names are unique across calls, actions, row sources and tasks.
#[derive(Default, Clone)]
pub struct Host(HashMap<String, Capability>);

impl Host {
    pub fn new() -> Self {
        Self::default()
    }

    fn insert(&mut self, name: &str, capability: Capability) -> Result<()> {
        if name.trim().is_empty() || self.0.contains_key(name) {
            return Err(Error::new(format!("empty or duplicate capability: {name}")));
        }
        self.0.insert(name.into(), capability);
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
                Ok(Box::new(move |token| {
                    Ok(serde_json::to_value(run(arg, token)?)?)
                }))
            })),
        )
    }

    pub fn load(&self, source: &str) -> Result<Runtime> {
        self.load_bundle(Bundle::single(source)?)
    }

    pub fn load_bundle(&self, bundle: Bundle) -> Result<Runtime> {
        Runtime::build(self.clone(), &bundle)
    }

    pub(crate) fn install(&self, lua: &Lua, commands: &Commands) -> mlua::Result<Table> {
        let bridge = lua.create_table()?;
        let host = self.clone();
        bridge.set(
            "call",
            lua.create_function(move |lua, (name, arg): (String, Value)| {
                let Some(Capability::Query(call)) = host.0.get(&name) else {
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
                let Some(Capability::Action(prepare)) = host.0.get(&name) else {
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
                    let Some(Capability::Task(prepare)) = host.0.get(&name) else {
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
