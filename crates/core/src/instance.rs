use crate::{
    Bundle, Error, Event, Frame, Host, Node, Result, Stats,
    snapshot::{SnapshotCache, number, parse_snapshot},
    tasks::{Command, Scheduler, Workers},
    vm::Vm,
};
use mlua::{Function, Lua, LuaSerdeExt, Table, Value};

pub(crate) struct Session {
    pub namespace: String,
    pub vm: Vm,
    cache: SnapshotCache,
    pub tasks: Scheduler,
    pub page: u64,
    mounted: bool,
}

type Resolved = (Table, Option<String>, Option<String>, Option<u64>, usize);
pub(crate) struct Instance {
    pub session: Session,
    pub frame: Frame,
}

pub(crate) struct Prepared(Instance, Vec<Command>);

impl Prepared {
    pub fn frame(&self) -> &Frame {
        &self.0.frame
    }
    pub fn activate(mut self) -> Instance {
        self.0.session.tasks.commit(self.1);
        self.0
    }
}

impl Session {
    pub fn prepare(
        host: &Host,
        source: &Bundle,
        workers: &Workers,
        namespace: String,
        previous: Option<&Instance>,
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
            namespace,
            cache: SnapshotCache::default(),
            tasks: Scheduler::new(workers.clone()),
            page: 0,
            mounted: false,
        };
        let (mut frame, commands) = session.transact(None, |_| Ok(()), |_| Ok(()))?;
        if let Some(old) = previous {
            frame.scope = old.frame.scope + 1;
            frame.revision = old.frame.revision + 1;
        }
        Ok(Prepared(Instance { session, frame }, commands))
    }

    pub fn transact(
        &mut self,
        previous: Option<&Frame>,
        run: impl FnOnce(&Vm) -> mlua::Result<()>,
        check: impl FnOnce(&Frame) -> Result<()>,
    ) -> Result<(Frame, Vec<Command>)> {
        let vm = &self.vm;
        let app = &vm.app;
        vm.reset();
        vm.commands.begin();
        let candidate = (|| -> mlua::Result<_> {
            app.get::<Function>("begin")?.call::<()>(())?;
            run(vm)?;
            let advance = app.get::<Function>("advance")?;
            let resolve = app.get::<Function>("snapshot")?;
            let cacheable = app.get::<Function>("is_snapshot_cacheable")?;
            let mut cache = self.cache.clone();
            let mut cached_page = self.page;
            let mut stats = Stats::default();
            for _ in 0..16 {
                let (tree, route, title, page, renders): Resolved = resolve.call(())?;
                let page = page.unwrap_or_default();
                if page != cached_page {
                    cached_page = page;
                    cache = SnapshotCache::default();
                }
                let prefix = Self::make_prefix(&self.namespace, page);
                let root = parse_snapshot(
                    tree,
                    Some(cacheable.clone()),
                    &mut cache,
                    vm.restricted,
                    &prefix,
                )?;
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
                check(&frame).map_err(mlua::Error::external)?;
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

    pub fn prefix(&self) -> String {
        Self::make_prefix(&self.namespace, self.page)
    }
    fn make_prefix(namespace: &str, page: u64) -> String {
        if namespace.is_empty() {
            String::new()
        } else {
            format!("{namespace}{page}/")
        }
    }

    pub fn dispose(&mut self) -> Result<()> {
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

pub(crate) fn event_value(lua: &Lua, node: &Node, event: Event) -> Result<(&'static str, Value)> {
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
