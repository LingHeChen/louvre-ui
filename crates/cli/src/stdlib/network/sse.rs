//! Incremental event-stream parser. Handles CR/LF across chunks, a leading
//! BOM, comments, repeated data lines and persistent last-event IDs.
use super::{FRAME, Network, Result, Value, json};
use bytes::{Buf, Bytes};
use reqwest::Response;

pub(super) struct Events {
    response: Response,
    bytes: Vec<u8>,
    pending: Bytes,
    parser: Parser,
}
#[derive(Default)]
struct Parser {
    event: String,
    data: String,
    id: String,
    retry: Option<u64>,
    first: bool,
    skip_lf: bool,
}
impl Parser {
    fn line(&mut self, bytes: &[u8]) -> Result<Option<Value>> {
        let line = String::from_utf8_lossy(bytes);
        let line = if !self.first {
            self.first = true;
            line.strip_prefix('\u{feff}').unwrap_or(&line)
        } else {
            &line
        };
        if line.is_empty() {
            let event = std::mem::take(&mut self.event);
            if self.data.is_empty() {
                return Ok(None);
            }
            let mut data = std::mem::take(&mut self.data);
            data.pop();
            return Ok(Some(crate::stdlib::record(
                json!({"event":if event.is_empty(){"message"}else{&event},
                "data":data,"id":self.id,"retry":self.retry}),
            )));
        }
        let (key, value) = line.split_once(':').unwrap_or((line, ""));
        let value = value.strip_prefix(' ').unwrap_or(value);
        match key {
            "event" => self.event = value.into(),
            "id" if !value.contains('\0') => self.id = value.into(),
            "data" => {
                self.data.push_str(value);
                self.data.push('\n');
                if self.data.len() > FRAME {
                    return Err("event exceeds 1 MiB".into());
                }
            }
            "retry" if value.bytes().all(|b| b.is_ascii_digit()) => {
                if let Ok(ms) = value.parse() {
                    self.retry = Some(ms)
                }
            }
            _ => {}
        }
        Ok(None)
    }
}
impl Events {
    pub async fn connect(net: &Network, req: &Value) -> Result<Self> {
        let mut builder = net
            .request(req, reqwest::Method::GET)?
            .header("accept", "text/event-stream");
        if let Some(id) = req["lastEventId"].as_str() {
            builder = builder.header("last-event-id", id)
        }
        let response = builder.send().await.map_err(|e| e.without_url())?;
        if response.status() != reqwest::StatusCode::OK
            || !response
                .headers()
                .get("content-type")
                .and_then(|s| s.to_str().ok())
                .and_then(|s| s.split(';').next())
                .is_some_and(|s| s.trim().eq_ignore_ascii_case("text/event-stream"))
        {
            return Err(format!("expected text/event-stream, HTTP {}", response.status()).into());
        }
        Ok(Self {
            response,
            bytes: Vec::new(),
            pending: Bytes::new(),
            parser: Parser {
                id: req["lastEventId"].as_str().unwrap_or_default().into(),
                ..Default::default()
            },
        })
    }
    pub async fn next(&mut self) -> Result<Value> {
        loop {
            if self.pending.is_empty() {
                let Some(chunk) = self.response.chunk().await.map_err(|e| e.without_url())? else {
                    return Ok(json!({"eof":true}));
                };
                self.pending = chunk;
            }
            while self.pending.has_remaining() {
                let b = self.pending.get_u8();
                if std::mem::take(&mut self.parser.skip_lf) && b == b'\n' {
                    continue;
                }
                if b == b'\r' || b == b'\n' {
                    let event = self.parser.line(&self.bytes)?;
                    self.bytes.clear();
                    self.parser.skip_lf = b == b'\r';
                    if let Some(event) = event {
                        return Ok(event);
                    }
                } else {
                    self.bytes.push(b);
                    if self.bytes.len() > FRAME {
                        return Err("SSE line exceeds 1 MiB".into());
                    }
                }
            }
        }
    }
}
