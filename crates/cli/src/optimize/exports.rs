//! Remove unobserved closures, scalar constants and local aliases. Never delete
//! require calls or run an initializer to decide whether it has side effects.
use super::{
    Demand,
    syntax::{Syntax, children, only, unwrapped, variables},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    ops::Range,
};
use tree_sitter::Node;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Key<'a> {
    Local(&'a str),
    Export(&'a str),
}

enum Kind {
    Function,
    Alias,
    Constant,
}

fn pure_value(ast: &Syntax<'_>, value: Node<'_>) -> Option<Kind> {
    match value.kind() {
        "function_definition" => Some(Kind::Function),
        "number" | "true" | "false" | "nil" => Some(Kind::Constant),
        "string" if ast.literal(value).is_some() => Some(Kind::Constant),
        _ => None,
    }
}

struct Definition<'a> {
    key: Key<'a>,
    span: Range<usize>,
    kind: Kind,
}

fn span(node: Node<'_>) -> Range<usize> {
    let mut span = node.byte_range();
    let mut next = node.next_sibling();
    while let Some(extra) = next.filter(|n| n.is_extra()) {
        next = extra.next_sibling();
    }
    if let Some(end) = next.filter(|n| matches!(n.kind(), "," | ";" | "empty_statement")) {
        span.end = end.end_byte();
    }
    span
}

fn assignment(mut n: Node<'_>) -> Option<(Node<'_>, Node<'_>)> {
    if n.kind() == "variable_declaration" {
        n = only(n)?;
    }
    if n.kind() != "assignment_statement" {
        return None;
    }
    let parts = children(n);
    let [vars, values] = parts.as_slice() else {
        return None;
    };
    let names = variables(*vars);
    let [name] = names.as_slice() else {
        return None;
    };
    Some((*name, unwrapped(only(*values)?)))
}

/// Simple table literals and a private, non-escaping local table returned at
/// the end of the module are the only shapes we rewrite. An unknown key,
/// reassignment or a second definition keeps the whole table.
fn exports<'a>(
    ast: &Syntax<'a>,
    statements: &[Node<'a>],
    locals: &BTreeMap<&'a str, usize>,
) -> Option<(Option<&'a str>, Vec<Definition<'a>>)> {
    let last = *statements.last()?;
    if last.kind() != "return_statement" {
        return None;
    }
    let mut returned = unwrapped(only(only(last)?)?);
    // The sandbox's read-only table.freeze returns the same table. A local
    // binding or any other use of the global name could change that contract.
    if returned.kind() == "function_call" {
        let callee = returned.child_by_field_name("name")?;
        if ast.text(callee) != "table.freeze" || ast.names.get("table")?.len() != 1 {
            return None;
        }
        returned = unwrapped(only(returned.child_by_field_name("arguments")?)?);
    }
    let mut defs = vec![];
    let mut keys = BTreeSet::new();
    let mut table = returned;
    let mut object = None;
    let mut sites = BTreeSet::new();
    let pure = |n: Node<'a>| {
        pure_value(ast, n).or_else(|| {
            (n.kind() == "identifier"
                && locals
                    .get(ast.text(n))
                    .is_some_and(|start| *start < n.start_byte()))
            .then_some(Kind::Alias)
        })
    };
    if returned.kind() == "identifier" {
        let name = ast.text(returned);
        object = Some(name);
        for &stmt in statements {
            if stmt.kind() == "variable_declaration"
                && let Some((id, rhs)) = assignment(stmt)
                && ast.text(id) == name
            {
                if table != returned || rhs.kind() != "table_constructor" {
                    return None;
                }
                table = rhs;
                sites.insert(id.start_byte());
                continue;
            }
            let (index, kind) = if stmt.kind() == "function_declaration" {
                (stmt.child_by_field_name("name")?, Kind::Function)
            } else if stmt.kind() == "assignment_statement" {
                let (lhs, rhs) = assignment(stmt)?;
                let Some(kind) = pure(rhs) else {
                    continue;
                };
                (lhs, kind)
            } else {
                continue;
            };
            if index.kind() != "dot_index_expression" {
                continue;
            }
            let base = index.child_by_field_name("table")?;
            if ast.text(base) != name {
                continue;
            }
            if table == returned {
                return None;
            }
            let key = ast.member(base)?;
            if !keys.insert(key) {
                return None;
            }
            defs.push(Definition {
                key: Key::Export(key),
                kind,
                span: span(stmt),
            });
        }
        sites.insert(returned.start_byte());
        for &usage in ast.names.get(name)? {
            if !sites.contains(&usage.start_byte()) {
                ast.member(usage)?;
            }
        }
    }
    if table.kind() != "table_constructor" {
        return None;
    }
    for field in children(table) {
        let key = field.child_by_field_name("name")?;
        let name = match key.kind() {
            "identifier" if !ast.text(field).starts_with('[') => ast.text(key),
            "string" => ast.literal(key)?,
            _ => return None,
        };
        if !keys.insert(name) {
            return None;
        }
        let value = unwrapped(field.child_by_field_name("value")?);
        if let Some(kind) = pure(value) {
            defs.push(Definition {
                key: Key::Export(name),
                kind,
                span: span(field),
            });
        }
    }
    Some((object, defs))
}

#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct Rewrite {
    pub code: String,
    pub functions: Vec<String>,
    pub aliases: Vec<String>,
    pub constants: Vec<String>,
}

pub(super) fn shake(ast: &Syntax<'_>, demand: &Demand) -> Option<Rewrite> {
    let statements = children(ast.root);
    let mut defs = vec![];
    let mut locals = BTreeMap::new();
    for &stmt in &statements {
        let (id, kind) = match stmt.kind() {
            "function_declaration" if ast.text(stmt).starts_with("local") => {
                (stmt.child_by_field_name("name")?, Kind::Function)
            }
            "variable_declaration" => {
                let Some((name, rhs)) = assignment(stmt) else {
                    continue;
                };
                let Some(kind) = pure_value(ast, rhs) else {
                    continue;
                };
                (name, kind)
            }
            _ => continue,
        };
        if id.kind() != "identifier" {
            continue;
        }
        let name = ast.text(id);
        if locals.insert(name, stmt.start_byte()).is_some() {
            return None;
        }
        defs.push(Definition {
            key: Key::Local(name),
            kind,
            span: span(stmt),
        });
    }
    let mut table = None;
    if matches!(demand, Demand::Fields(_))
        && let Some((name, fields)) = exports(ast, &statements, &locals)
    {
        table = name;
        defs.extend(fields);
    }
    if defs.is_empty() {
        return None;
    }
    defs.sort_by_key(|d| d.span.start);
    let mut live = BTreeSet::new();
    let mut edges: BTreeMap<Key<'_>, Vec<Key<'_>>> = BTreeMap::new();
    if let Demand::Fields(keys) = demand {
        live.extend(keys.iter().map(|k| Key::Export(k)));
    }
    // A reference in a discarded closure does not keep another function
    // alive. Shadowing only adds edges, so cannot hide a genuine read.
    for (&name, refs) in &ast.names {
        if !locals.contains_key(name) && table != Some(name) {
            continue;
        }
        for &node in refs {
            let k = if table == Some(name) {
                let Some(field) = ast.member(node) else {
                    continue;
                };
                Key::Export(field)
            } else {
                Key::Local(name)
            };
            let at = node.start_byte();
            let owner = defs.partition_point(|d| d.span.end <= at);
            if let Some(d) = defs.get(owner).filter(|d| d.span.contains(&at)) {
                edges.entry(d.key).or_default().push(k);
            } else {
                live.insert(k);
            }
        }
    }
    let mut queue: Vec<_> = live.iter().copied().collect();
    while let Some(key) = queue.pop() {
        for &dep in edges.get(&key).into_iter().flatten() {
            if live.insert(dep) {
                queue.push(dep)
            }
        }
    }
    // A parenthesized statement can become an argument list if the
    // preceding statement vanishes. Check the AST so comments and blank
    // lines cannot hide this boundary.
    if statements.iter().any(|n| ast.text(*n).starts_with('(')) {
        return None;
    }
    let mut data = ast.code.as_bytes().to_vec();
    let mut functions = vec![];
    let mut aliases = vec![];
    let mut constants = vec![];
    for d in defs {
        if live.contains(&d.key) {
            continue;
        }
        // A field referring to an existing closure does not create a
        // second function. Count its removal separately in the report.
        let removed = match d.kind {
            Kind::Alias => &mut aliases,
            Kind::Function => &mut functions,
            Kind::Constant => &mut constants,
        };
        removed.push(match d.key {
            Key::Local(name) => format!("local {name}"),
            Key::Export(name) => format!("export {name}"),
        });
        // Preserve source locations for the runtime diagnostics.
        for b in &mut data[d.span] {
            if !matches!(*b, b'\r' | b'\n') {
                *b = b' ';
            }
        }
    }
    if functions.is_empty() && aliases.is_empty() && constants.is_empty() {
        None
    } else {
        Some(Rewrite {
            code: String::from_utf8(data).ok()?,
            functions,
            aliases,
            constants,
        })
    }
}
