//! Example of an independently distributed, stateless native extension.
#![forbid(unsafe_code)]
use regex::RegexBuilder;
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
#[serde(tag = "method", content = "params", rename_all = "snake_case")]
enum Call {
    IsMatch { pattern: String, text: String },
    Find { pattern: String, text: String },
}

fn run(call: Call) -> Result<Value, String> {
    let (pattern, text) = match &call {
        Call::IsMatch { pattern, text } | Call::Find { pattern, text } => (pattern, text),
    };
    let regex = RegexBuilder::new(pattern)
        .size_limit(1024 * 1024)
        .build()
        .map_err(|e| e.to_string())?;
    Ok(match call {
        Call::IsMatch { .. } => json!(regex.is_match(text)),
        Call::Find { .. } => json!(regex.find(text).map(|m| m.as_str())),
    })
}
fn main() -> std::io::Result<()> {
    louvre_native::serve(run)
}
