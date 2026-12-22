//! Project a sealed package graph into a private workspace for luau-analyze.
//! The analyzer understands aliases but not the runtime's bare names.
use super::{Result, create, sdk};
use crate::deps::Installed;
use louvre_ui::Bundle;
use std::{collections::BTreeMap, fs, path::Path};

type Names = BTreeMap<String, String>;

fn long_literal(bytes: &[u8], start: usize) -> Option<usize> {
    if bytes.get(start) != Some(&b'[') {
        return None;
    }
    let mut i = start + 1;
    while bytes.get(i) == Some(&b'=') {
        i += 1;
    }
    if bytes.get(i) != Some(&b'[') {
        return None;
    }
    let count = i - start - 1;
    i += 1;
    while i < bytes.len() {
        if bytes[i] == b']'
            && bytes.get(i + count + 1) == Some(&b']')
            && bytes[i + 1..i + count + 1].iter().all(|c| *c == b'=')
        {
            return Some(i + count + 2);
        }
        i += 1;
    }
    Some(bytes.len())
}

fn rewrite(code: &str, visible: &Names) -> String {
    let bytes = code.as_bytes();
    let mut pos = 0;
    let mut from = 0;
    let mut result = String::with_capacity(code.len());
    while pos < bytes.len() {
        if bytes[pos..].starts_with(b"--") {
            pos += 2;
            pos = long_literal(bytes, pos).unwrap_or_else(|| {
                bytes[pos..]
                    .iter()
                    .position(|&c| c == b'\n')
                    .map_or(bytes.len(), |i| pos + i)
            });
            continue;
        }
        if let Some(end) = long_literal(bytes, pos) {
            pos = end;
            continue;
        }
        if matches!(bytes[pos], b'\'' | b'"' | b'\x60') {
            let quote = bytes[pos];
            pos += 1;
            while pos < bytes.len() {
                let ch = bytes[pos];
                pos += 1;
                if ch == quote {
                    break;
                }
                if ch == b'\\' {
                    pos += 1;
                }
            }
            continue;
        }
        if bytes[pos..].starts_with(b"require")
            && (pos == 0
                || !(bytes[pos - 1].is_ascii_alphanumeric()
                    || matches!(bytes[pos - 1], b'_' | b'.' | b':')))
        {
            let mut s = code[pos + 7..].trim_start();
            if let Some(rest) = s.strip_prefix('(') {
                s = rest.trim_start();
            }
            if let Some(q @ ('"' | '\'')) = s.chars().next()
                && let Some((name, _)) = s[1..].split_once(q)
            {
                let prefix = if visible.contains_key(name) {
                    Some("@pkg/")
                } else if name != "globals"
                    && super::SDK
                        .iter()
                        .any(|(path, _)| path.strip_suffix(".luau") == Some(name))
                {
                    Some("@sdk/")
                } else {
                    None
                };
                if let Some(prefix) = prefix {
                    let at = code.len() - s.len() + 1;
                    result.push_str(&code[from..at]);
                    result.push_str(prefix);
                    from = at;
                }
            }
            pos += 7;
            continue;
        }
        pos += 1;
    }
    result.push_str(&code[from..]);
    // Keep line numbers stable, including any --!strict or lint directives.
    let mut preamble = String::new();
    for global in ["async", "await"] {
        if code
            .split(|c: char| !c.is_alphanumeric() && c != '_')
            .any(|token| token == global)
        {
            preamble.push_str(&format!(
                "local {global}=require(\"@sdk/globals\").{global};local _={global};"
            ));
        }
    }
    if !preamble.is_empty() {
        let at = result
            .split_inclusive('\n')
            .take_while(|s| s.trim_start().starts_with("--!") || s.trim().is_empty())
            .map(str::len)
            .sum();
        result.insert_str(at, &preamble);
    }
    result
}

/// Keep relative imports usable even when a package ships no type stub.
/// The IDE and the isolated checker see exactly the same module layout.
pub(crate) fn definitions<'a>(
    name: &str,
    entry: &str,
    types: Option<&str>,
    files: impl Iterator<Item = (&'a str, &'a str)>,
    deps: &Names,
) -> Result<Names> {
    let mut output = Names::new();
    let body = if let Some(text) = types {
        rewrite(text, deps)
    } else {
        let modules: BTreeMap<_, _> = files.collect();
        if modules.len() == 1 {
            rewrite(modules.get(entry).ok_or("missing type source")?, deps)
        } else {
            let root = format!("__src/{name}");
            for (path, text) in modules {
                output.insert(format!("{root}/{path}"), rewrite(text, deps));
            }
            let target = entry.strip_suffix(".luau").ok_or("invalid module entry")?;
            let import = serde_json::to_string(&format!("./{root}/{target}"))?;
            format!("return require({import})\n")
        }
    };
    output.insert(format!("{name}.luau"), body);
    Ok(output)
}

pub(super) fn needs_sdk(bundle: &Bundle) -> bool {
    let empty = Names::new();
    bundle.files().values().any(|s| rewrite(s, &empty) != *s)
}

pub(super) fn mirror(dest: &Path, bundle: &Bundle, installed: &Installed) -> Result<()> {
    sdk(dest)?;
    let types = dest.join(".louvre/types");
    fs::create_dir_all(&types)?;
    for (name, source) in bundle
        .files()
        .iter()
        .filter(|(name, _)| bundle.imports().is_empty() || name.starts_with("src/"))
    {
        let file = dest.join(name);
        fs::create_dir_all(file.parent().ok_or("missing source directory")?)?;
        create(
            &file,
            &rewrite(source, bundle.imports().get("").unwrap_or(&Names::new())),
        )?;
    }
    for (name, deps) in bundle.imports() {
        if name.is_empty() {
            continue;
        }
        let prefix = format!("packages/{name}/");
        let entry = bundle
            .imports()
            .values()
            .find_map(|table| table.get(name))
            .and_then(|entry| entry.strip_prefix(&prefix))
            .ok_or("missing package scope")?;
        let sources = bundle.files().iter().filter_map(|(path, text)| {
            path.strip_prefix(&prefix)
                .map(|relative| (relative, text.as_str()))
        });
        let files = definitions(
            name,
            entry,
            installed.types.get(name).map(String::as_str),
            sources,
            deps,
        )?;
        for (path, text) in files {
            let file = types.join(path);
            fs::create_dir_all(file.parent().ok_or("missing types directory")?)?;
            create(&file, &text)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_literal_imports_change() {
        let visible = BTreeMap::from([("json".to_string(), "file".to_string())]);
        let source = r#"-- require("json")
local test = [==[require("json")]==]
local s = 'require("json")'
local x = require ( "json" )
local y = require'json'
local z = require("json2")"#;
        let expected = source
            .replace("( \"json\" )", "( \"@pkg/json\" )")
            .replace("require'json'", "require'@pkg/json'");
        assert_eq!(rewrite(source, &visible), expected);
    }
}
