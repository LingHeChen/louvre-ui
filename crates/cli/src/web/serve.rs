//! Local preview of the exact build in memory. The server has no filesystem
//! route. A failed edit leaves the previous set of fingerprinted assets live.
use super::{Application, Files, Options, Result, mime};
use std::{
    collections::BTreeMap,
    fs,
    io::{self, BufRead, BufReader, Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    sync::{Arc, RwLock},
    thread,
    time::{Duration, SystemTime},
};

type Watch = BTreeMap<PathBuf, Option<(SystemTime, u64)>>;
type Current = Arc<RwLock<Arc<Files>>>;

fn stamp(file: &Path) -> Option<(SystemTime, u64)> {
    let attr = fs::symlink_metadata(file).ok()?;
    Some((attr.modified().ok()?, attr.len()))
}

fn build(input: &Path, revision: Option<u64>) -> Result<(Files, Watch)> {
    let app = Application::read(input, &Options::default(), false, revision.is_some())?;
    let mut files = app.render(false, revision)?;
    let mut paths = Watch::new();
    if let Some(id) = revision {
        files.insert("_louvre/revision".to_string(), id.to_string().into_bytes());
        for file in app.watch {
            paths.insert(file.clone(), stamp(&file));
        }
    }
    Ok((files, paths))
}

fn watch(input: PathBuf, current: Current, mut paths: Watch) {
    let mut id = 1;
    let mut retry = false;
    let mut last_error = String::new();
    loop {
        thread::sleep(Duration::from_millis(if retry { 1000 } else { 300 }));
        if !retry && paths.iter().all(|(file, old)| stamp(file) == *old) {
            continue;
        }
        match build(&input, Some(id + 1)) {
            Ok((files, next)) => {
                *current.write().expect("preview lock") = Arc::new(files);
                paths = next;
                id += 1;
                retry = false;
                last_error.clear();
                println!("Web preview reloaded (revision {id})");
            }
            Err(err) => {
                retry = true;
                if err.to_string() != last_error {
                    last_error = err.to_string();
                    eprintln!("Web build failed. Keeping the last working preview.\n{err}");
                }
            }
        }
    }
}

fn content_type(name: &str) -> &'static str {
    if name.ends_with(".js") {
        "text/javascript; charset=utf-8"
    } else if name == "index.html" {
        "text/html; charset=utf-8"
    } else if name.ends_with(".md") || name.ends_with(".txt") || name == "_louvre/revision" {
        "text/plain; charset=utf-8"
    } else if name.starts_with("asset-") {
        mime(name).unwrap_or("application/octet-stream")
    } else {
        "application/octet-stream"
    }
}

fn response(mut stream: TcpStream, files: &Files) -> io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(3)))?;
    stream.set_write_timeout(Some(Duration::from_secs(10)))?;
    let expected = stream.local_addr()?.to_string();
    let mut input = BufReader::new((&stream).take(16384));
    let mut request = String::new();
    let mut host = None;
    input.read_line(&mut request)?;
    loop {
        let mut header = String::new();
        if input.read_line(&mut header)? == 0 {
            return Ok(());
        }
        if header == "\r\n" {
            break;
        }
        if let Some((name, value)) = header.split_once(':')
            && name.eq_ignore_ascii_case("host")
            && host.replace(value.trim().to_string()).is_some()
        {
            return Ok(());
        }
    }
    let mut words = request.split_ascii_whitespace();
    let method = words.next().unwrap_or("");
    let path = words.next().unwrap_or("").split('?').next().unwrap_or("");
    let name = if path == "/" {
        "index.html"
    } else {
        path.strip_prefix('/').unwrap_or("")
    };
    let (code, data) = if host.as_deref() != Some(&expected) {
        ("403 Forbidden", &[][..])
    } else if !matches!(method, "GET" | "HEAD") {
        ("405 Method Not Allowed", &[][..])
    } else if let Some(data) = files.get(name) {
        ("200 OK", data.as_slice())
    } else {
        ("404 Not Found", &[][..])
    };
    write!(
        stream,
        "HTTP/1.1 {code}\r\nContent-Length: {}\r\nContent-Type: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\nCross-Origin-Resource-Policy: same-origin\r\nConnection: close\r\n\r\n",
        data.len(),
        content_type(name)
    )?;
    if method != "HEAD" {
        stream.write_all(data)?;
    }
    Ok(())
}

pub(crate) fn serve(input: &Path, development: bool, port: u16) -> Result<()> {
    let input = std::path::absolute(input)?;
    let (files, paths) = build(&input, development.then_some(1))?;
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port))?;
    let current = Arc::new(RwLock::new(Arc::new(files)));
    if development {
        let state = current.clone();
        thread::spawn(move || watch(input, state, paths));
    }
    println!(
        "Louvre Web · http://{}/ · {} · Ctrl+C to stop",
        listener.local_addr()?,
        if development { "watching" } else { "preview" }
    );
    io::stdout().flush()?;
    // Browsers may preconnect before sending any request. Do not let an idle
    // socket block loading the worker or an image. Bound concurrent clients.
    let clients = Arc::new(());
    for stream in listener.incoming() {
        let stream = stream?;
        if Arc::strong_count(&clients) > 32 {
            continue;
        }
        let guard = clients.clone();
        let files = current.read().expect("preview lock").clone();
        thread::spawn(move || {
            let _ = response(stream, &files);
            drop(guard);
        });
    }
    Ok(())
}
