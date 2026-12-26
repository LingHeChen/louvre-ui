//! Read-only Luau syntax. An unsupported construct widens the graph.
use super::{Demand, strings::Strings};
use std::collections::BTreeMap;
use tree_sitter::Node;

pub(super) type Nodes<'a> = Vec<Node<'a>>;

pub(super) struct Syntax<'a> {
    pub code: &'a str,
    pub root: Node<'a>,
    pub names: BTreeMap<&'a str, Nodes<'a>>,
    pub strings: Strings<'a>,
    pub opaque_nodes: bool,
}

pub(super) fn children(n: Node<'_>) -> Nodes<'_> {
    let mut cur = n.walk();
    n.named_children(&mut cur)
        .filter(|c| !c.is_extra())
        .collect()
}

pub(super) fn only(n: Node<'_>) -> Option<Node<'_>> {
    let v = children(n);
    (v.len() == 1).then(|| v[0])
}

pub(super) fn unwrapped(mut node: Node<'_>) -> Node<'_> {
    while matches!(node.kind(), "cast_expression" | "parenthesized_expression") {
        let Some(first) = children(node).first().copied() else {
            break;
        };
        node = first;
    }
    node
}

pub(super) fn outer(mut n: Node<'_>) -> Node<'_> {
    while let Some(parent) = n.parent()
        && matches!(
            parent.kind(),
            "cast_expression" | "parenthesized_expression"
        )
        && children(parent).first() == Some(&n)
    {
        n = parent;
    }
    n
}

pub(super) fn variables(n: Node<'_>) -> Nodes<'_> {
    let mut cur = n.walk();
    n.children_by_field_name("name", &mut cur).collect()
}

/// Pair a RHS with its local, including typed and parallel declarations.
fn binding_at(value: Node<'_>, result: usize) -> Option<Node<'_>> {
    let exprs = value.parent().filter(|p| p.kind() == "expression_list")?;
    let assign = exprs
        .parent()
        .filter(|p| p.kind() == "assignment_statement")?;
    assign
        .parent()
        .filter(|p| p.kind() == "variable_declaration")?;
    let rhs = children(exprs);
    let idx = rhs.iter().position(|n| *n == value)?;
    if result > 0 && (idx + 1 != rhs.len() || value.kind() != "function_call") {
        return None;
    }
    let name = *variables(*children(assign).first()?).get(idx + result)?;
    (name.kind() == "identifier").then_some(name)
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub(super) struct Access {
    pub line: usize,
    pub name: String,
    pub arg: Option<String>,
    pub package: Option<String>,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub(super) struct Import {
    pub name: String,
    pub members: Option<Vec<Access>>,
    pub line: usize,
    pub declared: bool,
    pub forwarded: bool,
}

impl Import {
    pub fn demand(&self) -> Demand {
        match &self.members {
            None => Demand::All,
            Some(uses) => Demand::Fields(uses.iter().map(|a| a.name.clone()).collect()),
        }
    }
}

impl<'a> Syntax<'a> {
    pub fn new(code: &'a str, root: Node<'a>) -> Result<Self, &'static str> {
        if root.has_error() {
            return Err("unsupported Luau grammar");
        }
        let mut names: BTreeMap<&str, Nodes<'_>> = BTreeMap::new();
        let mut cur = root.walk();
        let mut depth = 0;
        let mut count = 0usize;
        let mut opaque_nodes = false;
        loop {
            count += 1;
            if count > 250_000 || depth > 256 {
                return Err("syntax analysis limit");
            }
            let n = cur.node();
            if n.kind() == "identifier" {
                let key = &code[n.byte_range()];
                names.entry(key).or_default().push(n);
                // A hand-built node, metatable or raw write can produce a
                // widget without ever touching a public UI constructor.
                opaque_nodes |= matches!(key, "kind" | "rawset" | "setmetatable" | "loadstring");
            } else if n.kind() == "field" && code[n.byte_range()].starts_with('[')
                || n.kind() == "bracket_index_expression"
                    && n.parent().is_some_and(|p| p.kind() == "variable_list")
            {
                opaque_nodes = true;
            }
            if cur.goto_first_child() {
                depth += 1;
                continue;
            }
            while !cur.goto_next_sibling() {
                if !cur.goto_parent() {
                    let strings = Strings::collect(&names);
                    return Ok(Self {
                        code,
                        root,
                        names,
                        strings,
                        opaque_nodes,
                    });
                }
                depth -= 1;
            }
        }
    }

    pub fn text(&self, n: Node<'_>) -> &'a str {
        &self.code[n.byte_range()]
    }

    pub fn literal(&self, n: Node<'_>) -> Option<&'a str> {
        let n = unwrapped(n);
        if n.kind() != "string" {
            return None;
        }
        let s = self.text(n);
        // Escapes can express arbitrary bytes. Leave these and interpolated
        // paths to the VM instead of interpreting a different string.
        if let Some(tail) = s.strip_prefix('[') {
            let size = 2 + tail.bytes().take_while(|b| *b == b'=').count();
            let raw = s.get(size..s.len().checked_sub(size)?)?;
            return (!raw.contains(['\r', '\n'])).then_some(raw);
        }
        if s.contains('\\') || (s.starts_with('\x60') && s.contains('{')) {
            return None;
        }
        s.get(1..s.len().checked_sub(1)?)
    }

    pub fn member(&self, n: Node<'a>) -> Option<&'a str> {
        let n = outer(n);
        let index = n.parent()?;
        if index.child_by_field_name("table")? != n {
            return None;
        }
        let field = index.child_by_field_name("field")?;
        match index.kind() {
            "dot_index_expression" => Some(self.text(field)),
            "bracket_index_expression" => self.literal(field),
            _ => None,
        }
    }

    fn access(&self, n: Node<'a>) -> Option<Access> {
        let name = self.member(n).map(str::to_owned).or_else(|| {
            let table = outer(n);
            let index = table.parent()?;
            if index.kind() != "bracket_index_expression"
                || index.child_by_field_name("table")? != table
            {
                return None;
            }
            self.constant(index.child_by_field_name("field")?)
        })?;
        let expr = outer(outer(n).parent()?);
        let args = expr
            .parent()
            .filter(|p| p.kind() == "function_call" && p.child_by_field_name("name") == Some(expr))
            .and_then(|call| call.child_by_field_name("arguments"))
            .map(children)
            .unwrap_or_default();
        let index = usize::from(matches!(name.as_str(), "task" | "acquire" | "listen"));
        let arg = args.get(index).and_then(|v| self.constant(*v));
        let package = args.get(index + 1).and_then(|n| self.package_key(*n));
        Some(Access {
            line: expr.start_position().row + 1,
            name,
            arg,
            package,
        })
    }

    fn package_key(&self, node: Node<'a>) -> Option<String> {
        let node = unwrapped(node);
        if node.kind() != "table_constructor" {
            return None;
        }
        let mut name = None;
        for field in children(node) {
            let key = field.child_by_field_name("name")?;
            if key.kind() != "identifier" || self.text(field).starts_with('[') {
                return None;
            }
            if self.text(key) == "package" {
                if name.is_some() {
                    return None;
                }
                name = Some(self.constant(field.child_by_field_name("value")?)?);
            }
        }
        name
    }

    fn uses(&self, call: Node<'a>, result: usize, budget: &mut usize) -> Option<Vec<Access>> {
        let call = outer(call);
        if result == 0
            && let Some(access) = self.access(call)
        {
            return Some(vec![access]);
        }
        let name = binding_at(call, result)?;
        let references = self.names.get(self.text(name))?;
        *budget = budget.checked_sub(references.len())?;
        // Shadowing, iteration, aliases, method calls and dynamic indices can
        // expose the table as a whole. In that case retain every export.
        references
            .iter()
            .filter(|n| **n != name && !n.parent().is_some_and(|p| p.kind() == "field_type"))
            .map(|n| self.access(*n))
            .collect()
    }

    pub fn imports(&self) -> Result<Vec<Import>, (usize, &'static str)> {
        self.imports_with(&[])
    }

    pub fn imports_with(&self, declared: &[String]) -> Result<Vec<Import>, (usize, &'static str)> {
        for k in ["getfenv", "setfenv", "loadstring", "_G"] {
            if let Some(v) = self.names.get(k) {
                return Err((v[0].start_position().row + 1, "dynamic environment"));
            }
        }
        let plain_pcall = self.names.get("pcall").is_some_and(|calls| {
            calls.iter().all(|n| {
                n.parent().is_some_and(|p| {
                    p.kind() == "function_call" && p.child_by_field_name("name") == Some(*n)
                })
            })
        });
        let mut found = Vec::new();
        let mut budget = 200_000usize;
        let mut loaders: std::collections::VecDeque<_> = self
            .names
            .get("require")
            .into_iter()
            .flatten()
            .copied()
            .collect();
        while let Some(id) = loaders.pop_front() {
            let expr = outer(id);
            let line = expr.start_position().row + 1;
            if let Some(uses) = binding_at(expr, 0).and_then(|name| self.loader_uses(name, expr)) {
                budget = budget
                    .checked_sub(uses.len() + 1)
                    .ok_or((line, "binding analysis limit"))?;
                loaders.extend(uses);
                continue;
            }
            let Some(parent) = expr.parent() else {
                return Err((line, "unresolved require"));
            };
            let (arg, call, result) = if parent.kind() == "function_call"
                && parent.child_by_field_name("name") == Some(expr)
            {
                let arg = parent
                    .child_by_field_name("arguments")
                    .and_then(|args| children(args).first().copied());
                (arg, parent, 0)
            } else if parent.kind() == "arguments"
                && parent
                    .parent()
                    .and_then(|p| p.child_by_field_name("name"))
                    .is_some_and(|n| self.text(n) == "pcall")
                && children(parent).first() == Some(&expr)
                && plain_pcall
            {
                (
                    children(parent).get(1).copied(),
                    parent.parent().unwrap(),
                    1,
                )
            } else {
                return Err((line, "require escapes static analysis"));
            };
            let choices = arg.and_then(|value| self.choices(value));
            let explicit = choices.is_none();
            if explicit && declared.is_empty() {
                return Err((line, "dynamic require"));
            }
            let members = self.uses(call, result, &mut budget);
            let forwarded = result == 0
                && outer(call).parent().is_some_and(|list| {
                    list.kind() == "expression_list"
                        && only(list) == Some(outer(call))
                        && list.parent().is_some_and(|ret| {
                            ret.kind() == "return_statement" && ret.parent() == Some(self.root)
                        })
                });
            let names = choices.unwrap_or_else(|| declared.iter().cloned().collect());
            let count = members.as_ref().map_or(1, |v| v.len() + 1);
            for name in names {
                budget = budget
                    .checked_sub(count + name.len())
                    .ok_or((line, "binding analysis limit"))?;
                found.push(Import {
                    name,
                    members: members.clone(),
                    line,
                    declared: explicit,
                    forwarded,
                });
            }
        }
        Ok(found)
    }
}
