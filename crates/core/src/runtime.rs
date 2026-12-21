use crate::{
    Bundle, Error, Event, Frame, Host, Node, Renderer, Result, Stats, Updates,
    snapshot::{SnapshotCache, number, parse_snapshot},
    tasks::{CAPACITY, Command, Scheduler},
    vm::Vm,
};
use mlua::{Function, Lua, LuaSerdeExt, Table, Value};

struct Session {
    vm: Vm,
    cache: SnapshotCache,
    tasks: Scheduler,
    page: u64,
    mounted: bool,
}

type Resolved = (Table, Option<String>, Option<String>, Option<u64>, usize);
type Prepared = (Session, Frame, Vec<Command>);

impl Session {
    fn prepare(
        host: &Host,
        source: &Bundle,
        wake: async_channel::Sender<()>,
        previous: Option<&Runtime>,
    ) -> Result<Prepared> {
        let vm = Vm::new(host, source).map_err(|error| source.diagnostic(error))?;
        if let Some(old) = previous {
            let from = &old.session.vm;
            from.reset();
            let saved: Table = from.app.get::<Function>("export_state")?.call(())?;
            let saved: serde_json::Value = from.lua.from_value(Value::Table(saved))?;
            vm.app
                .get::<Function>("import_state")?
                .call::<()>(vm.lua.to_value(&saved)?)?;
        }
        let mut session = Self {
            vm,
            cache: SnapshotCache::default(),
            tasks: Scheduler::new(wake),
            page: 0,
            mounted: false,
        };
        let (mut frame, commands) = session.transact(None, |_| Ok(()))?;
        if let Some(old) = previous {
            frame.scope = old.frame.scope + 1;
            frame.revision = old.frame.revision + 1;
        }
        Ok((session, frame, commands))
    }

    fn transact(
        &mut self,
        previous: Option<&Frame>,
        run: impl FnOnce(&Vm) -> mlua::Result<()>,
    ) -> Result<(Frame, Vec<Command>)> {
        let vm = &self.vm;
        let app = &vm.app;
        vm.reset();
        app.get::<Function>("begin")?.call::<()>(())?;
        vm.commands.begin();
        let candidate = (|| -> mlua::Result<_> {
            run(vm)?;
            let advance = app.get::<Function>("advance")?;
            let resolve = app.get::<Function>("snapshot")?;
            let cacheable = app.get::<Function>("is_snapshot_cacheable")?;
            let mut cache = self.cache.clone();
            let mut stats = Stats::default();
            for _ in 0..16 {
                let (tree, route, title, page, renders): Resolved = resolve.call(())?;
                let page = page.unwrap_or_default();
                let root = parse_snapshot(tree, Some(cacheable.clone()), &mut cache)?;
                stats.passes += 1;
                stats.rendered_components += renders;
                stats.nodes = cache.len();
                stats.reused = cache.reused;
                let width = number(app, "width", 800.)?;
                let height = number(app, "height", 600.)?;
                if width <= 0. || height <= 0. {
                    return Err(mlua::Error::runtime("invalid window size"));
                }
                if advance.call::<bool>(())? {
                    continue;
                }
                let frame = Frame {
                    root,
                    route,
                    title: title.unwrap_or(app.get("title")?),
                    width,
                    height,
                    revision: previous.map_or(1, |p| p.revision + 1),
                    scope: previous.map_or(1, |p| p.scope + u64::from(page != self.page)),
                    stats,
                };
                let commands = vm.commands.take();
                self.tasks.validate(&commands)?;
                app.get::<Function>("finish")?.call::<()>(())?;
                return Ok((frame, cache, page, commands));
            }
            Err(mlua::Error::runtime(
                "component lifecycle did not stabilize",
            ))
        })();
        match candidate {
            Ok((frame, cache, page, commands)) => {
                self.cache = cache;
                self.mounted = true;
                self.page = page;
                Ok((frame, commands))
            }
            Err(error) => {
                vm.reset();
                vm.commands.begin();
                let cleanup = app.get::<Function>("rollback")?.call::<String>(());
                vm.commands.take();
                let cleanup = cleanup?;
                if cleanup.is_empty() {
                    Err(vm.bundle.diagnostic(error))
                } else {
                    Err(vm
                        .bundle
                        .diagnostic(format!("{error}\nRollback: {cleanup}")))
                }
            }
        }
    }

    fn dispose(&mut self) -> Result<()> {
        if !std::mem::take(&mut self.mounted) {
            return Ok(());
        }
        self.tasks.clear();
        self.vm.reset();
        self.vm.commands.begin();
        let cleanup = self.vm.app.get::<Function>("dispose")?.call::<String>(());
        for command in self.vm.commands.take() {
            if let Command::Effect(effect) = command {
                effect()
            }
        }
        let errors = cleanup?;
        if errors.is_empty() {
            Ok(())
        } else {
            Err(Error::new(errors))
        }
    }
}

/// One application, one VM. Own on the UI thread. Loading mounts the first frame.
pub struct Runtime {
    host: Host,
    session: Session,
    frame: Frame,
    wake: async_channel::Sender<()>,
    updates: async_channel::Receiver<()>,
}

impl Runtime {
    pub fn load(source: &str) -> Result<Self> {
        Host::new().load(source)
    }

    pub(crate) fn build(host: Host, source: &Bundle) -> Result<Self> {
        let (wake, updates) = async_channel::bounded(1);
        let (mut session, frame, commands) = Session::prepare(&host, source, wake.clone(), None)?;
        session.tasks.commit(commands);
        Ok(Self {
            host,
            session,
            frame,
            wake,
            updates,
        })
    }

    /// Current size of the VM heap, excluding renderer and host allocations.
    pub fn memory_bytes(&self) -> usize {
        self.session.vm.lua.used_memory()
    }

    pub fn frame(&self) -> &Frame {
        &self.frame
    }
    pub fn render<R: Renderer>(&self, renderer: &mut R) -> R::Output {
        renderer.present(&self.frame)
    }

    fn update(&mut self, run: impl FnOnce(&Vm) -> mlua::Result<()>) -> Result<()> {
        let (frame, commands) = self.session.transact(Some(&self.frame), run)?;
        self.frame = frame;
        self.session.tasks.commit(commands);
        Ok(())
    }

    pub fn dispatch(&mut self, id: &str, event: Event) -> Result<()> {
        let node = self
            .frame
            .find(id)
            .ok_or_else(|| Error::new(format!("unknown control: {id}")))?;
        let (tag, value) = event_value(&self.session.vm.lua, node, event)?;
        self.update(|vm| {
            vm.app
                .get::<Function>("dispatch")?
                .call::<()>((id, tag, value))
        })
    }

    /// Returns false if the chord has no enabled target.
    pub fn shortcut(&mut self, chord: &str) -> Result<bool> {
        let Some(id) = self.frame.shortcut(chord).map(str::to_owned) else {
            return Ok(false);
        };
        self.dispatch(&id, Event::Press)?;
        Ok(true)
    }

    pub fn pending_tasks(&self) -> usize {
        self.session.tasks.len()
    }
    pub fn updates(&self) -> Updates {
        Updates(self.updates.clone())
    }

    /// Drain at most one queue's worth of results. No busy polling is needed
    /// in a native renderer. Await updates().changed() between drains.
    pub fn poll(&mut self) -> Result<usize> {
        let mut count = 0;
        while count < CAPACITY {
            let Some((token, callback, result)) = self.session.tasks.take_ready() else {
                break;
            };
            let delivered = self.update(|vm| {
                let (value, error) = match result {
                    Ok(value) => (vm.lua.to_value(&value)?, None),
                    Err(err) => (Value::Nil, Some(err.to_string())),
                };
                vm.app
                    .get::<Function>("complete")?
                    .call::<()>((token, callback, value, error))
            });
            if let Err(err) = delivered {
                let _ = self.wake.try_send(());
                return Err(err);
            }
            count += 1;
        }
        if count == CAPACITY {
            let _ = self.wake.try_send(());
        }
        Ok(count)
    }

    /// Stage a new VM and migrate matching named scalar states. A failed stage
    /// keeps the old application live. Cleanup errors after a successful swap
    /// are returned separately so a caller never retries a committed swap.
    pub fn reload(&mut self, source: &str) -> Result<Option<Error>> {
        self.reload_bundle(Bundle::single(source)?)
    }

    pub fn reload_bundle(&mut self, bundle: Bundle) -> Result<Option<Error>> {
        let (mut session, frame, commands) =
            Session::prepare(&self.host, &bundle, self.wake.clone(), Some(self))?;
        let cleanup = self.session.dispose().err();
        // Keep a single concurrency budget across generations. Disposal drops
        // every old callback, while cancelled workers may still be finishing.
        // Their replies free slots without ever entering the fresh VM.
        std::mem::swap(&mut self.session.tasks, &mut session.tasks);
        self.session = session;
        self.frame = frame;
        self.session.tasks.commit(commands);
        Ok(cleanup)
    }

    /// Explicit teardown reports hook failures. Drop is also sufficient.
    pub fn unmount(mut self) -> Result<()> {
        self.session.dispose()
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
        if let Err(error) = self.session.dispose() {
            eprintln!("UI cleanup: {error}");
        }
        self.wake.close();
    }
}

fn event_value(lua: &Lua, node: &Node, event: Event) -> Result<(&'static str, Value)> {
    if node.disabled {
        return Err(Error::new(format!("disabled control: {}", node.id)));
    }
    match event {
        Event::Press if node.is_button() => Ok(("press", Value::Nil)),
        Event::Text(value)
            if node.kind == "Input" && (node.multiline || !value.contains(['\n', '\r'])) =>
        {
            Ok(("change", Value::String(lua.create_string(value)?)))
        }
        Event::Submit if node.kind == "Input" => {
            Ok(("submit", Value::String(lua.create_string(&node.text)?)))
        }
        Event::Value(n) if node.kind == "Slider" && (node.min..=node.max).contains(&n) => {
            Ok(("change", Value::Number(n.into())))
        }
        Event::Row { index, key }
            if node
                .grid
                .as_ref()
                .and_then(|g| g.source.get(index))
                .is_some_and(|row| row.key == key) =>
        {
            let row = lua.create_table()?;
            row.set("index", index + 1)?;
            row.set("key", key)?;
            Ok(("row", Value::Table(row)))
        }
        _ => Err(Error::new(format!(
            "invalid event for {} {}",
            node.kind, node.id
        ))),
    }
}
