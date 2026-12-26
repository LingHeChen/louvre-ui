//! Protocol shared by third-party workers and the CLI. The transport is
//! newline-delimited UTF-8 JSON. Stdout belongs exclusively to the protocol.
#![forbid(unsafe_code)]
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;
use std::io::{self, BufRead, Read, Write};

pub const PROTOCOL: u32 = 1;
pub const MAX_FRAME: usize = 1024 * 1024;

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub protocol: u32,
    pub id: u64,
    pub method: String,
    pub params: Value,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Response {
    pub protocol: u32,
    pub id: u64,
    pub outcome: Outcome,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Ok(Value),
    Error(String),
}

pub fn read_frame(input: &mut impl BufRead) -> io::Result<Option<Vec<u8>>> {
    let mut data = Vec::new();
    input
        .take(MAX_FRAME as u64 + 1)
        .read_until(b'\n', &mut data)?;
    if data.is_empty() {
        return Ok(None);
    }
    if data.len() > MAX_FRAME || data.pop() != Some(b'\n') {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid or oversized RPC frame",
        ));
    }
    Ok(Some(data))
}

pub fn frame(value: &impl Serialize) -> io::Result<Vec<u8>> {
    let mut data = serde_json::to_vec(value)?;
    data.push(b'\n');
    if data.len() > MAX_FRAME {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "RPC frame exceeds 1 MiB",
        ));
    }
    Ok(data)
}

/// Use the same typed request validation and bounded result for either
/// an isolated worker or a trusted, statically linked built-in handler.
pub fn reply<T: DeserializeOwned>(
    request: Request,
    handler: &mut impl FnMut(T) -> Result<Value, String>,
) -> io::Result<Vec<u8>> {
    let mut response = Response {
        protocol: PROTOCOL,
        id: request.id,
        outcome: if request.protocol != PROTOCOL {
            Outcome::Error("incompatible native protocol".into())
        } else {
            let call = serde_json::json!({"method":request.method, "params":request.params});
            match serde_json::from_value(call)
                .map_err(|e| e.to_string())
                .and_then(handler)
            {
                Ok(value) => Outcome::Ok(value),
                Err(message) => Outcome::Error(message),
            }
        },
    };
    frame(&response).or_else(|_| {
        response.outcome = Outcome::Error("response exceeds 1 MiB".into());
        frame(&response)
    })
}

/// Decode calls into the author's enum, tagged with method and params.
/// A single worker serves requests serially until the hosting app closes the pipe.
pub fn serve<T: DeserializeOwned>(
    mut handle: impl FnMut(T) -> Result<Value, String>,
) -> io::Result<()> {
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    while let Some(bytes) = read_frame(&mut input)? {
        let request: Request = serde_json::from_slice(&bytes)?;
        output.write_all(&reply(request, &mut handle)?)?;
        output.flush()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn malformed_messages_are_bounded() {
        assert!(read_frame(&mut &b"partial"[..]).is_err());
        assert!(read_frame(&mut vec![0; MAX_FRAME + 1].as_slice()).is_err());
        assert!(frame(&"x".repeat(MAX_FRAME)).is_err());
        let req = Request {
            protocol: 0,
            id: 42,
            method: "a".into(),
            params: Value::Null,
        };
        let got: Response =
            serde_json::from_slice(&reply::<Value>(req, &mut |_| panic!()).unwrap()).unwrap();
        assert_eq!(got.id, 42);
        assert!(matches!(got.outcome, Outcome::Error(_)));
    }
}
