#[cfg(feature = "net-http")]
use super::{B64, Engine, MAX, json};
#[cfg(any(feature = "net-http", feature = "net-sse"))]
use super::{Network, string};
use super::{Result, Value};
#[cfg(feature = "net-http")]
use reqwest::multipart;
#[cfg(any(feature = "net-http", feature = "net-sse"))]
use reqwest::{
    Client, Method, RequestBuilder,
    header::{HeaderMap, HeaderName, HeaderValue},
};
use std::collections::BTreeMap;
#[cfg(feature = "net-http")]
use std::path::Path;
#[cfg(not(any(feature = "net-http", feature = "net-sse")))]
use tokio_tungstenite::tungstenite::http::header::{HeaderMap, HeaderName, HeaderValue};

fn header_values(req: &Value, key: &str) -> Result<BTreeMap<String, String>> {
    let Some(value) = req.get(key) else {
        return Ok(BTreeMap::new());
    };
    let map: BTreeMap<String, String> = serde_json::from_value(value.clone())?;
    if map.len() > 128 || map.iter().map(|(k, v)| k.len() + v.len()).sum::<usize>() > 64 * 1024 {
        return Err("header limit exceeded".into());
    }
    Ok(map)
}
pub(super) fn headers(req: &Value) -> Result<HeaderMap> {
    let mut out = HeaderMap::new();
    for (name, value) in header_values(req, "headers")? {
        let name = HeaderName::from_bytes(name.as_bytes())?;
        if matches!(
            name.as_str(),
            "content-length"
                | "transfer-encoding"
                | "host"
                | "connection"
                | "upgrade"
                | "proxy-authorization"
        ) || name.as_str().starts_with("sec-websocket-")
        {
            return Err(format!("reserved header {name}").into());
        }
        out.insert(name, HeaderValue::from_str(&value)?);
    }
    let mut cookies = Vec::new();
    for (k, v) in header_values(req, "cookies")? {
        if k.is_empty() || k.contains([';', '=', ' ', ',']) || v.contains([';', ',']) {
            return Err("invalid cookie".into());
        }
        cookies.push(format!("{k}={v}"))
    }
    if !cookies.is_empty() {
        out.insert("cookie", HeaderValue::from_str(&cookies.join("; "))?);
    }
    Ok(out)
}

#[cfg(feature = "net-http")]
async fn data(files: std::sync::Arc<super::Storage>, path: String) -> Result<Vec<u8>> {
    tokio::task::spawn_blocking(move || files.read(&path)).await?
}
#[cfg(any(feature = "net-http", feature = "net-sse"))]
impl Network {
    fn client(&self, req: &Value) -> Result<Client> {
        let builder = Client::builder()
            .user_agent(concat!("Louvre-UI/", env!("CARGO_PKG_VERSION")))
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none());
        if let Some(proxy) = req.get("proxy") {
            let proxy = self.endpoint(
                proxy.as_str().ok_or("invalid proxy")?,
                &["http", "https", "socks5", "socks5h"],
                true,
            )?;
            return Ok(builder.proxy(reqwest::Proxy::all(proxy)?).build()?);
        }
        if let Some(client) = self.client.get() {
            return Ok(client.clone());
        }
        let client = builder.build()?;
        let _ = self.client.set(client.clone());
        Ok(client)
    }
    pub(super) fn request(&self, req: &Value, method: Method) -> Result<RequestBuilder> {
        let url = self.endpoint(string(req, "url")?, &["http", "https"], false)?;
        let mut builder = self
            .client(req)?
            .request(method, url)
            .headers(headers(req)?);
        if let Some(query) = req.get("query") {
            builder = builder.query(query);
        }
        Ok(builder)
    }
    #[cfg(feature = "net-http")]
    async fn body(&self, builder: RequestBuilder, req: &Value) -> Result<RequestBuilder> {
        if ["body", "json", "form", "upload"]
            .iter()
            .filter(|k| req.get(**k).is_some())
            .count()
            > 1
        {
            return Err("choose one of body, json, form or upload".into());
        }
        if let Some(json) = req.get("json") {
            return Ok(builder.json(json));
        }
        if let Some(form) = req.get("form") {
            return Ok(builder.form(form));
        }
        if let Some(bytes) = req.get("body") {
            return Ok(builder.body(B64.decode(bytes.as_str().ok_or("expected body string")?)?));
        }
        if let Some(upload) = req.get("upload") {
            let path = upload.as_str().ok_or("expected upload path")?;
            let bytes = data(self.files.clone(), path.to_owned()).await?;
            if req["raw"].as_bool() == Some(true) {
                return Ok(builder.body(bytes));
            }
            let file = req["filename"]
                .as_str()
                .or_else(|| Path::new(path).file_name()?.to_str())
                .ok_or("missing filename")?;
            let field = req["field"].as_str().unwrap_or("file");
            let mut part = multipart::Part::bytes(bytes).file_name(file.to_owned());
            if let Some(mime) = req["mime"].as_str() {
                part = part.mime_str(mime)?
            }
            let mut form = multipart::Form::new().part(field.to_owned(), part);
            for (k, v) in header_values(req, "fields")? {
                form = form.text(k, v);
            }
            return Ok(builder.multipart(form));
        }
        Ok(builder)
    }
    #[cfg(feature = "net-http")]
    pub(super) async fn http(
        &self,
        req: &Value,
        token: super::Cancellation,
        deadline: std::time::Instant,
    ) -> Result<Value> {
        let method = Method::from_bytes(string(req, "method")?.as_bytes())?;
        if !matches!(
            method,
            Method::GET
                | Method::POST
                | Method::PUT
                | Method::DELETE
                | Method::PATCH
                | Method::HEAD
                | Method::OPTIONS
        ) {
            return Err("unsupported HTTP method".into());
        }
        let builder = self.body(self.request(req, method)?, req).await?;
        let (client, request) = builder.build_split();
        let request = request.map_err(|e| e.without_url())?;
        if request
            .body()
            .and_then(|v| v.as_bytes())
            .is_some_and(|b| b.len() > MAX)
            || request.url().as_str().len() > 16384
        {
            return Err("request URL or body too large".into());
        }
        // Do not follow redirects. Handle 3xx as data so every destination
        // requires another independently authorized request.
        let mut res = client.execute(request).await.map_err(|e| e.without_url())?;
        let mut cookies = BTreeMap::new();
        let mut headers = BTreeMap::new();
        let mut set_cookies = Vec::new();
        for (name, raw) in res.headers() {
            let value = String::from_utf8_lossy(raw.as_bytes()).to_string();
            if name == "set-cookie" {
                if let Some((key, val)) = value.split(';').next().and_then(|s| s.split_once('=')) {
                    cookies.insert(key.trim().to_owned(), val.trim().to_owned());
                }
                set_cookies.push(value.clone());
            }
            headers.insert(name.as_str().to_owned(), value);
        }
        let mut bytes = vec![];
        while let Some(chunk) = res.chunk().await.map_err(|e| e.without_url())? {
            if chunk.len() > MAX - bytes.len() {
                return Err("HTTP response exceeds 8 MiB".into());
            }
            bytes.extend_from_slice(&chunk);
        }
        let mut result = json!({"status":res.status().as_u16(),"ok":res.status().is_success(),
            "headers":headers,"cookies":cookies,"setCookies":set_cookies,"size":bytes.len()});
        if let Some(path) = req.get("download").filter(|_| res.status().is_success()) {
            let path = path.as_str().ok_or("invalid download path")?.to_owned();
            let storage = self.files.clone();
            result["path"] = path.clone().into();
            tokio::task::spawn_blocking(move || {
                storage.write(&path, &bytes, || {
                    !token.is_cancelled() && std::time::Instant::now() < deadline
                })
            })
            .await??;
        } else {
            result["body"] = B64.encode(&bytes).into()
        }
        Ok(result)
    }
}
