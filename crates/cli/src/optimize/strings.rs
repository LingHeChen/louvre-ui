//! A bounded abstract interpreter for module paths. Never evaluate Luau or
//! assume that a condition observed during preview stays true at run time.
use super::syntax::{Syntax, children, unwrapped, variables};
use std::collections::{BTreeMap, BTreeSet};
use tree_sitter::Node;

const MAX_CHOICES: usize = 32;
const MAX_TEXT: usize = 4096;

struct Local<'a> {
    value: Node<'a>,
    visible: std::ops::Range<usize>,
}

pub(super) struct Strings<'a> {
    locals: BTreeMap<&'a str, Local<'a>>,
}

impl<'a> Strings<'a> {
    pub fn collect(names: &BTreeMap<&'a str, Vec<Node<'a>>>) -> Self {
        let mut locals = BTreeMap::new();
        // One lexical declaration in the whole file and no write at any
        // depth. A shadow, a parameter or an implicit method self widens.
        'name: for (&name, references) in names {
            if name == "self" {
                continue;
            }
            let mut definition = None;
            for &id in references {
                let Some(parent) = id.parent() else {
                    continue 'name;
                };
                match parent.kind() {
                    "parameter" | "parameters" | "for_numeric_clause"
                        if parent.child_by_field_name("name") == Some(id)
                            || parent.kind() != "for_numeric_clause" =>
                    {
                        continue 'name;
                    }
                    "function_declaration" if parent.child_by_field_name("name") == Some(id) => {
                        continue 'name;
                    }
                    "variable_list" => {
                        if definition.is_some() {
                            continue 'name;
                        }
                        let Some(assign) = parent
                            .parent()
                            .filter(|p| p.kind() == "assignment_statement")
                        else {
                            continue 'name;
                        };
                        let Some(stmt) = assign
                            .parent()
                            .filter(|p| p.kind() == "variable_declaration")
                        else {
                            continue 'name;
                        };
                        let Some(scope) = stmt
                            .parent()
                            .filter(|p| matches!(p.kind(), "chunk" | "block"))
                        else {
                            continue 'name;
                        };
                        let Some(i) = variables(parent).iter().position(|v| *v == id) else {
                            continue 'name;
                        };
                        let Some(values) = children(assign).get(1).copied() else {
                            continue 'name;
                        };
                        let Some(value) = children(values).get(i).copied() else {
                            continue 'name;
                        };
                        definition = Some(Local {
                            value,
                            visible: stmt.end_byte()..scope.end_byte(),
                        });
                    }
                    _ => {}
                }
            }
            if let Some(def) = definition {
                locals.insert(name, def);
            }
        }
        Self { locals }
    }
}

type Choices = BTreeSet<String>;

fn insert(set: &mut Choices, s: String, remaining: &mut usize) -> Option<()> {
    if s.len() > MAX_TEXT {
        return None;
    }
    *remaining = remaining.checked_sub(s.len() + 1)?;
    set.insert(s);
    (set.len() <= MAX_CHOICES).then_some(())
}

fn operands<'a>(expr: Node<'a>, op: &str) -> Option<(Node<'a>, Node<'a>)> {
    let mut cur = expr.walk();
    if expr.kind() != "binary_expression" || !expr.children(&mut cur).any(|n| n.kind() == op) {
        return None;
    }
    Some((
        expr.child_by_field_name("left")?,
        expr.child_by_field_name("right")?,
    ))
}

impl<'a> Syntax<'a> {
    /// An alias is safe to follow only when every reference resolves to
    /// this exact immutable declaration. Each step moves strictly forward.
    pub(super) fn loader_uses(&self, name: Node<'a>, value: Node<'a>) -> Option<Vec<Node<'a>>> {
        let key = self.text(name);
        if matches!(key, "require" | "pcall") {
            return None;
        }
        let local = self.strings.locals.get(key)?;
        if local.value != value {
            return None;
        }
        self.names
            .get(key)?
            .iter()
            .copied()
            .filter(|n| *n != name)
            .map(|n| local.visible.contains(&n.start_byte()).then_some(n))
            .collect()
    }

    pub fn constant(&self, n: Node<'a>) -> Option<String> {
        let names = self.choices(n)?;
        (names.len() == 1).then(|| names.into_iter().next().unwrap())
    }

    pub fn choices(&self, n: Node<'a>) -> Option<Choices> {
        self.evaluate(n, 0, &mut (128 * 1024))
    }

    fn evaluate(&self, n: Node<'a>, depth: u8, remaining: &mut usize) -> Option<Choices> {
        if depth >= 32 {
            return None;
        }
        *remaining = remaining.checked_sub(128)?;
        let n = unwrapped(n);
        let mut out = Choices::new();
        if let Some(text) = self.literal(n) {
            insert(&mut out, text.into(), remaining)?;
        } else if n.kind() == "identifier" {
            let local = self.strings.locals.get(self.text(n))?;
            if !local.visible.contains(&n.start_byte()) {
                return None;
            }
            return self.evaluate(local.value, depth + 1, remaining);
        } else if let Some((left, right)) = operands(n, "..") {
            let left = self.evaluate(left, depth + 1, remaining)?;
            let right = self.evaluate(right, depth + 1, remaining)?;
            for a in left {
                for b in &right {
                    insert(&mut out, format!("{a}{b}"), remaining)?;
                }
            }
        } else {
            let branches = if n.kind() == "if_expression" {
                let mut values = vec![n.child_by_field_name("consequence")?];
                let mut otherwise = false;
                for clause in children(n) {
                    if matches!(clause.kind(), "else_clause" | "elseif_clause") {
                        values.push(clause.child_by_field_name("consequence")?);
                        otherwise |= clause.kind() == "else_clause";
                    }
                }
                if !otherwise {
                    return None;
                }
                values
            } else if let Some((left, right)) = operands(n, "or") {
                // (cond and X) or Y. Do not treat a bare 'cond and X' as X.
                let (_, yes) = operands(unwrapped(left), "and")?;
                vec![yes, right]
            } else {
                return None;
            };
            for expr in branches {
                for s in self.evaluate(expr, depth + 1, remaining)? {
                    insert(&mut out, s, remaining)?;
                }
            }
        }
        Some(out)
    }
}
