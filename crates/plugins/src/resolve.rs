use crate::Registry;
use louvre_ui::{Bundle, Error, Module, Result, Runtime};
use std::collections::BTreeSet;

/// A checked, ordered snapshot. Can be built off-thread and sent to a desktop.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub(crate) modules: Vec<Module>,
    order: Vec<String>,
}
impl Plan {
    pub fn order(&self) -> &[String] {
        &self.order
    }
    pub fn modules(&self) -> &[Module] {
        &self.modules
    }
    pub fn into_modules(self) -> Vec<Module> {
        self.modules
    }
    pub fn apply(self, runtime: &mut Runtime, root: Option<Bundle>) -> Result<Option<Error>> {
        runtime.reconcile(root, self.modules)
    }
}

impl Registry {
    /// Resolve enabled plugins only. Ties sort by id and contributions keep
    /// manifest order. A disabled dependency is never silently activated.
    pub fn resolve(&self) -> Result<Plan> {
        let mut plan = Plan {
            modules: Vec::new(),
            order: Vec::new(),
        };
        let mut stack = Vec::new();
        let mut done = BTreeSet::new();
        for (id, item) in &self.installed {
            if item.access.enabled {
                self.visit(id, &mut stack, &mut done, &mut plan)?;
            }
        }
        Ok(plan)
    }

    fn visit(
        &self,
        id: &str,
        stack: &mut Vec<String>,
        done: &mut BTreeSet<String>,
        plan: &mut Plan,
    ) -> Result<()> {
        if done.contains(id) {
            return Ok(());
        }
        if let Some(start) = stack.iter().position(|name| name == id) {
            let cycle = stack[start..].join(" -> ");
            return Err(Error::new(format!(
                "plugin dependency cycle: {cycle} -> {id}"
            )));
        }
        let item = &self.installed[id];
        let manifest = &item.plugin.manifest;
        if !manifest.api.matches(&self.api) {
            return Err(Error::new(format!(
                "{id} requires API {}, host is {}",
                manifest.api, self.api
            )));
        }
        if let Some(missing) = manifest.permissions.difference(&item.access.grants).next() {
            return Err(Error::new(format!("{id} missing host grant: {missing}")));
        }
        stack.push(id.into());
        for (dep, version) in &manifest.dependencies {
            let target = self
                .installed
                .get(dep)
                .ok_or_else(|| Error::new(format!("{id} missing dependency: {dep} {version}")))?;
            if !target.access.enabled {
                return Err(Error::new(format!("{id} depends on disabled plugin {dep}")));
            }
            let installed = &target.plugin.manifest.version;
            if !version.matches(installed) {
                return Err(Error::new(format!(
                    "{id} requires {dep} {version}, installed {installed}"
                )));
            }
            self.visit(dep, stack, done, plan)?;
        }
        stack.pop();
        for item_spec in &manifest.contributes {
            let slot = self.points.get(&item_spec.point).ok_or_else(|| {
                Error::new(format!("{id} unknown extension point: {}", item_spec.point))
            })?;
            let sources = item.plugin.sources.with_entry(&item_spec.entry)?;
            let mut module = Module::new(format!("{id}.{}", item_spec.id), slot, sources);
            // Extra grants never become visible to code that didn't request them.
            for name in &manifest.permissions {
                module = module.grant(name);
            }
            plan.modules.push(module);
            if plan.modules.len() > Module::MAX_MODULES {
                return Err(Error::new("too many plugin contributions"));
            }
        }
        done.insert(id.into());
        plan.order.push(id.into());
        Ok(())
    }
}
