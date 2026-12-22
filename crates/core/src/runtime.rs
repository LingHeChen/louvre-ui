use crate::{
    Bundle, Error, Event, Frame, Host, Module, Renderer, ResourceCounts, Result, Stats, Updates,
    channels::Channels,
    instance::{Instance, Session, event_value},
    modules::Modules,
    tasks::{CAPACITY, Workers},
    vm::Vm,
};
use mlua::{Function, LuaSerdeExt, Value};

/// One UI-thread owner, one application and optional isolated module VMs.
/// Renderers receive a single immutable frame and dispatch its qualified IDs.
pub struct Runtime {
    host: Host,
    primary: Instance,
    modules: Modules,
    frame: Frame,
    workers: Workers,
    channels: Channels,
    updates: async_channel::Receiver<()>,
}

impl Runtime {
    pub fn load(source: &str) -> Result<Self> {
        Host::new().load(source)
    }

    pub(crate) fn build(host: Host, source: &Bundle, desired: Vec<Module>) -> Result<Self> {
        let (wake, updates) = async_channel::bounded(1);
        let mut host = host;
        let channels = Channels::new(wake.clone());
        host.bind_channels(&channels);
        let workers = Workers::new(wake);
        let root = Session::prepare(&host, source, &workers, String::new(), None)?;
        let mut modules = Modules::default();
        let plan = modules.plan(&host, &workers, root.frame(), desired, true, None)?;
        let primary = root.activate();
        modules.commit(plan, |_| {});
        let mut frame = primary.frame.clone();
        frame.revision = 0;
        let mut runtime = Self {
            host,
            primary,
            modules,
            frame,
            workers,
            channels,
            updates,
        };
        runtime.publish(u32::MAX);
        Ok(runtime)
    }

    /// The active application's immutable bundle, including its resolved imports.
    pub fn bundle(&self) -> &Bundle {
        &self.primary.session.vm.bundle
    }
    pub fn accepts_event(&self, topic: &str) -> bool {
        self.host.check_event(topic).is_ok()
    }
    pub fn frame(&self) -> &Frame {
        &self.frame
    }
    pub fn render<R: Renderer>(&self, renderer: &mut R) -> R::Output {
        renderer.present(&self.frame)
    }
    pub fn updates(&self) -> Updates {
        Updates(self.updates.clone())
    }
    pub fn modules(&self) -> impl Iterator<Item = &Module> {
        self.modules.items.iter().map(|m| &m.spec)
    }
    pub fn is_mounted(&self, name: &str) -> bool {
        self.modules.active(name).is_some()
    }

    fn instances(&self) -> impl Iterator<Item = &Instance> {
        std::iter::once(&self.primary).chain(
            self.modules
                .items
                .iter()
                .filter_map(|m| m.instance.as_ref()),
        )
    }
    fn instance(&self, index: usize) -> Option<&Instance> {
        if index == 0 {
            Some(&self.primary)
        } else {
            self.modules.items[index - 1].instance.as_ref()
        }
    }

    /// Total size of all VM heaps, excluding renderer and host allocations.
    pub fn memory_bytes(&self) -> usize {
        self.instances()
            .map(|a| a.session.vm.lua.used_memory())
            .sum()
    }
    pub fn resources(&self) -> ResourceCounts {
        let mut result = ResourceCounts::default();
        for instance in self.instances() {
            let tasks = &instance.session.tasks;
            let current = tasks.resources.counts(tasks.len());
            result.tasks += current.tasks;
            result.timers += current.timers;
            result.listeners += current.listeners;
            result.guards += current.guards;
        }
        result
    }
    pub fn pending_tasks(&self) -> usize {
        let counts = self.resources();
        counts.tasks + counts.timers + self.channels.pending()
    }

    /// Get a generation-qualified control id. Do not cache it across reloads.
    pub fn module_id(&self, name: &str, local: &str) -> Option<String> {
        let a = self.modules.active(name)?;
        let id = format!("{}{local}", a.session.prefix());
        a.frame.find(&id).map(|n| n.id.clone())
    }
    pub fn dispatch_module(&mut self, name: &str, id: &str, event: Event) -> Result<()> {
        let id = self
            .module_id(name, id)
            .ok_or_else(|| Error::new(format!("unknown module control: {name}/{id}")))?;
        self.dispatch(&id, event)
    }

    fn publish(&mut self, changed: u32) {
        let mut frame = self.primary.frame.clone();
        let mut stats = Stats::default();
        let mut accumulate = |i: usize, snapshot: &Frame| {
            let s = snapshot.stats;
            stats.nodes += s.nodes;
            if changed & (1 << i) != 0 {
                stats.rendered_components += s.rendered_components;
                stats.passes += s.passes;
                stats.reused += s.reused;
            } else {
                stats.reused += s.nodes;
            }
        };
        accumulate(0, &self.primary.frame);
        for (index, item) in self.modules.items.iter().enumerate() {
            if let Some(instance) = &item.instance {
                accumulate(index + 1, &instance.frame);
            }
        }
        frame.stats = stats;
        frame.root = self.modules.compose(&frame.root);
        frame.revision = self.frame.revision + 1;
        self.frame = frame;
    }

    fn update(&mut self, index: usize, run: impl FnOnce(&Vm) -> mlua::Result<()>) -> Result<()> {
        let mut changed = 1 << index;
        if index == 0 {
            let mut visibility = None;
            let (frame, commands) =
                self.primary
                    .session
                    .transact(Some(&self.primary.frame), run, |new_frame| {
                        visibility =
                            self.modules
                                .visibility(&self.host, &self.workers, new_frame)?;
                        Ok(())
                    })?;
            self.primary.frame = frame;
            self.primary.session.tasks.commit(commands);
            if let Some(plan) = visibility {
                changed |= plan.rendered();
                if let Some(warning) = self.modules.commit(plan, |_| {}) {
                    eprintln!("Module cleanup: {warning}");
                }
            }
        } else {
            let slot = &mut self.modules.items[index - 1];
            let instance = slot
                .instance
                .as_mut()
                .ok_or_else(|| Error::new("inactive module"))?;
            let (frame, commands) = instance
                .session
                .transact(Some(&instance.frame), run, |_| Ok(()))
                .map_err(|e| Error::new(format!("module {}: {e}", slot.spec.id())))?;
            instance.frame = frame;
            instance.session.tasks.commit(commands);
        }
        self.publish(changed);
        Ok(())
    }

    pub fn dispatch(&mut self, id: &str, event: Event) -> Result<()> {
        let unknown = || Error::new(format!("unknown control: {id}"));
        let (index, local) = if let Some(rest) = id.strip_prefix("@module/") {
            let (name, _) = rest.split_once('/').ok_or_else(unknown)?;
            let i = self
                .modules
                .items
                .iter()
                .position(|m| m.spec.id() == name)
                .ok_or_else(unknown)?;
            let instance = self.modules.items[i]
                .instance
                .as_ref()
                .ok_or_else(unknown)?;
            (
                i + 1,
                id.strip_prefix(&instance.session.prefix())
                    .ok_or_else(unknown)?,
            )
        } else {
            (0, id)
        };
        let instance = self.instance(index).ok_or_else(unknown)?;
        let node = instance.frame.find(id).ok_or_else(unknown)?;
        let (tag, value) = event_value(&instance.session.vm.lua, node, event)?;
        self.update(index, |vm| {
            vm.app
                .get::<Function>("dispatch")?
                .call::<()>((local, tag, value))
        })
    }

    pub fn shortcut(&mut self, chord: &str) -> Result<bool> {
        let Some(id) = self.frame.shortcut(chord).map(str::to_owned) else {
            return Ok(false);
        };
        self.dispatch(&id, Event::Press)?;
        Ok(true)
    }

    /// Deliver one host event in owner/key order. Each VM is an independent
    /// transaction. A failing VM cannot prevent delivery to other subscribers.
    pub fn emit(&mut self, topic: &str, payload: impl serde::Serialize) -> Result<usize> {
        self.host.check_event(topic)?;
        self.deliver(topic, payload)
    }

    fn deliver(&mut self, topic: &str, payload: impl serde::Serialize) -> Result<usize> {
        let mut count = 0;
        let mut errors = Vec::new();
        for index in 0..=self.modules.items.len() {
            let Some(instance) = self.instance(index) else {
                continue;
            };
            let listeners = instance.session.tasks.resources.listeners(topic);
            if listeners.is_empty() {
                continue;
            }
            let length = listeners.len();
            let result = self.update(index, |vm| {
                let complete = vm.app.get::<Function>("complete")?;
                for (owner, cb) in listeners {
                    complete.call::<()>((owner, cb, vm.lua.to_value(&payload)?, Value::Nil))?;
                }
                Ok(())
            });
            match result {
                Ok(()) => count += length,
                Err(e) => errors.push(e.to_string()),
            }
        }
        if errors.is_empty() {
            Ok(count)
        } else {
            Err(Error::new(errors.join("\n")))
        }
    }

    /// Drain up to one queue of callbacks, in round-robin order across VMs.
    pub fn poll(&mut self) -> Result<usize> {
        let mut count = 0;
        while count < CAPACITY {
            let before = count;
            for index in 0..=self.modules.items.len() {
                let instance = if index == 0 {
                    &mut self.primary
                } else if let Some(module) = &mut self.modules.items[index - 1].instance {
                    module
                } else {
                    continue;
                };
                let Some((token, callback, result)) = instance.session.tasks.take_ready() else {
                    continue;
                };
                if let Err(error) = self.update(index, |vm| {
                    let (value, error) = match result {
                        Ok(value) => (vm.lua.to_value(&value)?, None),
                        Err(err) => (Value::Nil, Some(err.to_string())),
                    };
                    vm.app
                        .get::<Function>("complete")?
                        .call::<()>((token, callback, value, error))
                }) {
                    let _ = self.workers.wake.try_send(());
                    return Err(error);
                }
                count += 1;
                if count == CAPACITY {
                    break;
                }
            }
            if count == before {
                break;
            }
        }
        if count == CAPACITY {
            let _ = self.workers.wake.try_send(());
        }
        Ok(count + self.drain_channels()?)
    }

    /// Bound feedback between independently authored signal handlers.
    fn drain_channels(&mut self) -> Result<usize> {
        let mut delivered = 0;
        let mut errors = Vec::new();
        for _ in 0..16 {
            let events = self.channels.take();
            if events.is_empty() {
                break;
            }
            for (topic, payload) in events {
                match self.deliver(&topic, payload) {
                    Ok(count) => delivered += count,
                    Err(e) => errors.push(e.to_string()),
                }
            }
        }
        if !self.channels.take().is_empty() {
            errors.push("channel feedback did not stabilize in 16 passes".into());
        }
        if errors.is_empty() {
            Ok(delivered)
        } else {
            Err(Error::new(errors.join("\n")))
        }
    }

    /// A failed stage keeps the old application live. A cleanup error after
    /// committing a successful change is returned separately as a warning.
    pub fn reload(&mut self, source: &str) -> Result<Option<Error>> {
        self.reload_bundle(Bundle::single(source)?)
    }
    /// Stage new root capabilities together with the bundle, keeping the old
    /// host and mounted tree when an edit cannot be committed.
    pub fn reconfigure(
        &mut self,
        mut host: Host,
        root: Bundle,
        modules: Vec<Module>,
    ) -> Result<Option<Error>> {
        host.bind_channels(&self.channels);
        let previous = std::mem::replace(&mut self.host, host);
        let result = self.apply(Some(root), modules, None);
        if result.is_err() {
            self.host = previous;
        }
        result
    }

    pub fn reload_bundle(&mut self, bundle: Bundle) -> Result<Option<Error>> {
        self.apply(Some(bundle), self.modules.descriptors(), None)
    }

    pub fn mount_module(&mut self, module: Module) -> Result<()> {
        let mut desired = self.modules.descriptors();
        desired.push(module);
        self.apply(None, desired, None)?;
        Ok(())
    }
    pub fn reload_module(&mut self, name: &str, bundle: Bundle) -> Result<Option<Error>> {
        let mut desired = self.modules.descriptors();
        let module = desired
            .iter_mut()
            .find(|m| m.id() == name)
            .ok_or_else(|| Error::new(format!("unknown module: {name}")))?;
        *module = module.clone().with_bundle(bundle);
        self.apply(None, desired, Some(name))
    }
    pub fn unmount_module(&mut self, name: &str) -> Result<Option<Error>> {
        let mut desired = self.modules.descriptors();
        let index = desired
            .iter()
            .position(|m| m.id() == name)
            .ok_or_else(|| Error::new(format!("unknown module: {name}")))?;
        desired.remove(index);
        self.apply(None, desired, None)
    }

    /// Atomically reconcile the application's entire ordered module list.
    /// Unchanged bundles keep their VMs and resource ownership.
    pub fn reconcile(
        &mut self,
        root: Option<Bundle>,
        modules: Vec<Module>,
    ) -> Result<Option<Error>> {
        let root = root.filter(|b| *b != self.primary.session.vm.bundle);
        if root.is_none() && self.modules().eq(modules.iter()) {
            return Ok(None);
        }
        self.apply(root, modules, None)
    }

    fn apply(
        &mut self,
        root: Option<Bundle>,
        modules: Vec<Module>,
        force: Option<&str>,
    ) -> Result<Option<Error>> {
        let prepared = root
            .map(|bundle| {
                Session::prepare(
                    &self.host,
                    &bundle,
                    &self.workers,
                    String::new(),
                    Some(&self.primary),
                )
            })
            .transpose()?;
        let frame = prepared.as_ref().map_or(&self.primary.frame, |p| p.frame());
        let plan = self
            .modules
            .plan(&self.host, &self.workers, frame, modules, true, force)?;
        let changed = plan.rendered() | u32::from(prepared.is_some());
        let warning = self.modules.commit(plan, |warnings| {
            if let Some(new) = prepared {
                if let Err(error) = self.primary.session.dispose() {
                    warnings.push(error.to_string());
                }
                self.primary = new.activate();
            }
        });
        self.publish(changed);
        Ok(warning)
    }

    fn dispose(&mut self) -> Result<()> {
        self.workers.wake.close();
        let error = self.modules.clear(|warnings| {
            if let Err(e) = self.primary.session.dispose() {
                warnings.push(e.to_string());
            }
        });
        error.map_or(Ok(()), Err)
    }
    pub fn unmount(mut self) -> Result<()> {
        self.dispose()
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
        if let Err(error) = self.dispose() {
            eprintln!("UI cleanup: {error}");
        }
    }
}
