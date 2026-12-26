use super::{Host, Result, Value, error, json, string};
use base64::{Engine, engine::general_purpose::STANDARD};
use url::Url;

const UNRESERVED: &percent_encoding::AsciiSet = &percent_encoding::NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');
fn url_op(data: Value) -> Result<Value> {
    let op = string(&data, "op")?;
    let text = string(&data, "text")?;
    match op {
        "encode" => Ok(percent_encoding::utf8_percent_encode(text, UNRESERVED)
            .to_string()
            .into()),
        "decode" => Ok(percent_encoding::percent_decode_str(text)
            .decode_utf8()?
            .to_string()
            .into()),
        "query" => Ok(serde_json::to_value(
            url::form_urlencoded::parse(text.trim_start_matches('?').as_bytes())
                .collect::<std::collections::BTreeMap<_, _>>(),
        )?),
        "join" => Ok(Url::parse(text)?
            .join(string(&data, "path")?)?
            .to_string()
            .into()),
        "parse" => {
            let object = Url::parse(text)?;
            let params = object
                .query_pairs()
                .collect::<std::collections::BTreeMap<_, _>>();
            Ok(super::record(
                json!({"scheme":object.scheme(),"host":object.host_str(),"port":object.port_or_known_default(),
                "origin":object.origin().ascii_serialization(),"path":object.path(),"query":object.query(),
                "params":params,"fragment":object.fragment(),"href":object.as_str()}),
            ))
        }
        _ => Err("unknown URL operation".into()),
    }
}
pub fn install(host: &mut Host) -> Result<()> {
    if cfg!(louvre_cap = "url") {
        host.register("std.url", |input| url_op(input).map_err(error))?;
    }
    if cfg!(louvre_cap = "uuid") {
        host.register("std.uuid", |_: ()| Ok(uuid::Uuid::new_v4().to_string()))?;
    }
    if cfg!(louvre_cap = "base64") {
        host.register_bytes("std.base64.encode", |data| {
            Ok(STANDARD.encode(data).into_bytes())
        })?;
        host.register_bytes("std.base64.decode", |data| {
            STANDARD.decode(data).map_err(error)
        })?;
    }
    if cfg!(louvre_cap = "toml") {
        host.register("std.toml.parse", |s: String| {
            let value: toml::Value = toml::from_str(&s).map_err(error)?;
            serde_json::to_value(value).map_err(error)
        })?;
        host.register("std.toml.stringify", |v: Value| {
            toml::to_string_pretty(&v).map_err(error)
        })?;
    }
    Ok(())
}
