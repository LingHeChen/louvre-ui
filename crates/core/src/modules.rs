//! Modules share a frame and a worker limit, never a VM, globals or handlers.
use crate::{
    Bundle, Error, Frame, Host, Node, Result,
    instance::{Instance, Prepared, Session},
    tasks::Workers,
};
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    rc::Rc,
};

/// An independently reloadable module contribution. The embedding host, not
/// the module source, supplies grants. Order in the plan is order in the slot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Module {
    id: String,
    slot: String,
    bundle: Bundle,
    grants: BTreeSet<String>,
}

impl Module {
    pub const MAX_MODULES: usize = 24;
    pub fn new(id: impl Into<String>, slot: impl Into<String>, bundle: Bundle) -> Self {
        Self {
            id: id.into(),
            slot: slot.into(),
            bundle,
            grants: BTreeSet::new(),
        }
    }

    pub fn grant(mut self, name: impl Into<String>) -> Self {
        self.grants.insert(name.into());
        self
    }

    pub fn id(&self) -> &str {
        &self.id
    }
    pub fn slot(&self) -> &str {
        &self.slot
    }
    pub fn grants(&self) -> &BTreeSet<String> {
        &self.grants
    }
    pub fn bundle(&self) -> &Bundle {
        &self.bundle
    }
    pub fn with_bundle(mut self, bundle: Bundle) -> Self {
        self.bundle = bundle;
        self
    }

    pub fn valid_id(id: &str) -> bool {
        !id.is_empty()
            && id.len() <= 80
            && id.as_bytes()[0].is_ascii_alphanumeric()
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_'))
    }
}

pub(crate) struct Mount {
    pub spec: Module,
    pub instance: Option<Instance>,
}

enum Change {
    Keep(usize),
    Start(Box<Prepared>),
    Dormant,
}

pub(crate) struct Plan {
    changes: Vec<(Module, Change)>,
    serial: u64,
}

impl Plan {
    /// Bit zero represents the root. Slots use bits 1 through MAX_MODULES.
    pub fn rendered(&self) -> u32 {
        self.changes
            .iter()
            .enumerate()
            .fold(0, |mask, (i, (_, change))| {
                if matches!(change, Change::Start(_)) {
                    mask | (1 << (i + 1))
                } else {
                    mask
                }
            })
    }
}

type Branches = HashMap<String, (Rc<Node>, Rc<Node>)>;

#[derive(Default)]
pub(crate) struct Modules {
    pub items: Vec<Mount>,
    serial: u64,
    branches: Branches,
    dormant: HashSet<String>,
}

impl Modules {
    pub fn descriptors(&self) -> Vec<Module> {
        self.items.iter().map(|m| m.spec.clone()).collect()
    }

    pub fn active(&self, name: &str) -> Option<&Instance> {
        self.items
            .iter()
            .find(|m| m.spec.id == name)?
            .instance
            .as_ref()
    }

    pub fn plan(
        &self,
        host: &Host,
        workers: &Workers,
        root: &Frame,
        desired: Vec<Module>,
        require_slots: bool,
        force: Option<&str>,
    ) -> Result<Plan> {
        if desired.len() > Module::MAX_MODULES {
            return Err(Error::new("too many mounted modules"));
        }
        let mut seen = HashSet::new();
        let mut changes = Vec::with_capacity(desired.len());
        let mut serial = self.serial;
        for spec in desired {
            if !Module::valid_id(&spec.id) || !seen.insert(spec.id.clone()) {
                return Err(Error::new(format!(
                    "invalid or duplicate module id: {}",
                    spec.id
                )));
            }
            let old = self
                .items
                .iter()
                .enumerate()
                .find(|(_, m)| m.spec.id == spec.id);
            let instance = old.and_then(|(_, m)| m.instance.as_ref());
            let visible = root.root.has_slot(&spec.slot);
            let change = if !visible {
                if require_slots
                    && !self.dormant.contains(&spec.slot)
                    && old.is_none_or(|(_, m)| m.spec.slot != spec.slot || m.instance.is_some())
                {
                    return Err(Error::new(format!(
                        "module {} needs ui.Slot #{}",
                        spec.id, spec.slot
                    )));
                }
                if old.is_none_or(|(_, m)| m.spec != spec) {
                    host.restricted(spec.grants.iter().map(String::as_str))?;
                    spec.bundle.check_syntax()?;
                }
                Change::Dormant
            } else if let Some((i, m)) = old
                && instance.is_some()
                && m.spec == spec
                && force != Some(&spec.id)
            {
                Change::Keep(i)
            } else {
                serial = serial
                    .checked_add(1)
                    .ok_or_else(|| Error::new("module generation overflow"))?;
                let grants = host
                    .restricted(spec.grants.iter().map(String::as_str))
                    .map_err(|e| Error::new(format!("module {}: {e}", spec.id)))?;
                // Permission changes always cold start. Revoked data must
                // never be copied into a less privileged instance.
                let previous =
                    instance.filter(|_| old.is_some_and(|(_, m)| m.spec.grants == spec.grants));
                let prefix = format!("@module/{}/{serial}/", spec.id);
                let next = Session::prepare(&grants, &spec.bundle, workers, prefix, previous)
                    .map_err(|e| Error::new(format!("module {}: {e}", spec.id)))?;
                Change::Start(Box::new(next))
            };
            changes.push((spec, change));
        }
        Ok(Plan { changes, serial })
    }

    /// A page can temporarily remove its slots. Drop resources immediately
    /// and stage a cold mount before a returning slot can become visible.
    pub fn visibility(&self, host: &Host, workers: &Workers, root: &Frame) -> Result<Option<Plan>> {
        if self
            .items
            .iter()
            .any(|m| root.root.has_slot(&m.spec.slot) != m.instance.is_some())
        {
            self.plan(host, workers, root, self.descriptors(), false, None)
                .map(Some)
        } else {
            Ok(None)
        }
    }

    pub fn commit(
        &mut self,
        plan: Plan,
        switch_host: impl FnOnce(&mut Vec<String>),
    ) -> Option<Error> {
        let keep: HashSet<_> = plan
            .changes
            .iter()
            .filter_map(|(_, change)| match change {
                Change::Keep(i) => Some(*i),
                _ => None,
            })
            .collect();
        let mut warnings = Vec::new();
        for (i, m) in self.items.iter_mut().enumerate().rev() {
            if !keep.contains(&i)
                && let Some(mut old) = m.instance.take()
                && let Err(error) = old.session.dispose()
            {
                warnings.push(format!("{}: {error}", m.spec.id));
            }
        }
        switch_host(&mut warnings);
        self.serial = plan.serial;
        // Keep track of the most recently hidden extension points even
        // when the host temporarily unregisters their last contribution.
        for (spec, change) in &plan.changes {
            if matches!(change, Change::Dormant) {
                if self.dormant.len() < Module::MAX_MODULES {
                    self.dormant.insert(spec.slot.clone());
                }
            } else {
                self.dormant.remove(&spec.slot);
            }
        }
        self.items = plan
            .changes
            .into_iter()
            .map(|(spec, change)| {
                let instance = match change {
                    Change::Keep(i) => self.items[i].instance.take(),
                    Change::Start(next) => Some(next.activate()),
                    Change::Dormant => None,
                };
                Mount { spec, instance }
            })
            .collect();
        (!warnings.is_empty()).then(|| Error::new(warnings.join("\n")))
    }

    pub fn clear(&mut self, dispose: impl FnOnce(&mut Vec<String>)) -> Option<Error> {
        self.commit(
            Plan {
                changes: Vec::new(),
                serial: self.serial,
            },
            dispose,
        )
    }

    pub fn compose(&mut self, root: &Rc<Node>) -> Rc<Node> {
        if self.items.is_empty() {
            self.branches.clear();
            return root.clone();
        }
        let mut branches = HashMap::new();
        let result = attach(root, &self.items, &self.branches, &mut branches);
        self.branches = branches;
        result
    }
}

// Only containers enclosing a slot are copied. Anchoring both generations
// allows an update in one slot to preserve pointer equality in the others.
fn attach(base: &Rc<Node>, items: &[Mount], old: &Branches, next: &mut Branches) -> Rc<Node> {
    if !base.contains_slot {
        return base.clone();
    }
    let children: Vec<_> = if base.slot {
        items
            .iter()
            .filter(|m| m.spec.slot == base.id)
            .filter_map(|m| m.instance.as_ref().map(|a| a.frame.root.clone()))
            .collect()
    } else {
        base.children
            .iter()
            .map(|n| attach(n, items, old, next))
            .collect()
    };
    let same_children = |node: &Node| {
        node.children.len() == children.len()
            && node
                .children
                .iter()
                .zip(&children)
                .all(|(a, b)| Rc::ptr_eq(a, b))
    };
    if same_children(base) {
        return base.clone();
    }
    let out = if let Some((source, cached)) = old.get(&base.id)
        && Rc::ptr_eq(base, source)
        && same_children(cached)
    {
        cached.clone()
    } else {
        let mut copy = (**base).clone();
        copy.children = children;
        Rc::new(copy)
    };
    next.insert(base.id.clone(), (base.clone(), out.clone()));
    out
}
