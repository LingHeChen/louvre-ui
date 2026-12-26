//! Example of an independently distributed, stateless native extension.
#![forbid(unsafe_code)]
use regex::{Regex, RegexBuilder};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
#[serde(tag = "method", content = "params", rename_all = "snake_case")]
enum Call {
    IsMatch { pattern: String, text: String },
    Find { pattern: String, text: String },
}

// One compiled expression per client. Repeated validation of a column
// reuses the pattern without accumulating arbitrary user-supplied regexes.
fn worker() -> impl FnMut(Call) -> Result<Value, String> {
    let mut last: Option<Regex> = None;
    move |call| {
        let (pattern, text) = match &call {
            Call::IsMatch { pattern, text } | Call::Find { pattern, text } => (pattern, text),
        };
        let regex = match &last {
            Some(re) if re.as_str() == pattern => re,
            _ => last.insert(
                RegexBuilder::new(pattern)
                    .size_limit(1024 * 1024)
                    .build()
                    .map_err(|e| e.to_string())?,
            ),
        };
        Ok(match call {
            Call::IsMatch { .. } => json!(regex.is_match(text)),
            Call::Find { .. } => json!(regex.find(text).map(|m| m.as_str())),
        })
    }
}

pub fn serve() -> std::io::Result<()> {
    louvre_native::serve(worker())
}

pub fn embedded() -> impl FnMut(louvre_native::Request) -> std::io::Result<Vec<u8>> {
    let mut run = worker();
    move |request| louvre_native::reply(request, &mut run)
}

#[test]
fn successive_patterns_errors_and_methods_use_the_current_input() {
    let mut run = worker();
    let find = |p: &str| Call::Find {
        pattern: p.into(),
        text: "图册-42".into(),
    };
    assert_eq!(run(find("[0-9]+")).unwrap(), "42");
    assert!(run(find("[")).is_err());
    assert_eq!(
        run(Call::IsMatch {
            pattern: "[0-9]+".into(),
            text: "no digits".into()
        })
        .unwrap(),
        false
    );
    assert_eq!(run(find("图.")).unwrap(), "图册");
    assert_eq!(run(find("[0-9]+")).unwrap(), "42");
}
