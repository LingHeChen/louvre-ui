//! The same CSV protocol is available as a worker executable or an opt-in library.
#![forbid(unsafe_code)]
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
#[serde(tag = "method", content = "params", rename_all = "snake_case")]
enum Call {
    Parse {
        text: String,
    },
    Encode {
        columns: Vec<String>,
        rows: Vec<Vec<String>>,
    },
}
fn parse(text: &str) -> Result<Value, String> {
    let mut reader = csv::Reader::from_reader(text.as_bytes());
    let headers = reader.headers().map_err(|e| e.to_string())?.clone();
    if headers.is_empty()
        || headers.len() > 128
        || headers.iter().any(str::is_empty)
        || headers
            .iter()
            .collect::<std::collections::BTreeSet<_>>()
            .len()
            != headers.len()
    {
        return Err("supply 1 to 128 unique nonempty CSV headers".into());
    }
    let mut rows = Vec::new();
    let mut size = 0;
    for record in reader.records() {
        let record = record.map_err(|e| e.to_string())?;
        let mut row = serde_json::Map::new();
        for (k, v) in headers.iter().zip(record.iter()) {
            size += k.len() + v.len() + 6;
            if rows.len() >= 10000 || size > louvre_native::MAX_FRAME {
                return Err("CSV result too large".into());
            }
            row.insert(k.into(), json!(v));
        }
        rows.push(Value::Object(row));
    }
    Ok(Value::Array(rows))
}
fn handle(call: Call) -> Result<Value, String> {
    match call {
        Call::Parse { text } => parse(&text),
        Call::Encode { columns, rows } => {
            let mut writer = csv::Writer::from_writer(Vec::new());
            writer.write_record(columns).map_err(|e| e.to_string())?;
            for row in rows {
                writer.write_record(row).map_err(|e| e.to_string())?;
            }
            let bytes = writer.into_inner().map_err(|e| e.to_string())?;
            Ok(json!(String::from_utf8(bytes).map_err(|e| e.to_string())?))
        }
    }
}
pub fn serve() -> std::io::Result<()> {
    louvre_native::serve(handle)
}
