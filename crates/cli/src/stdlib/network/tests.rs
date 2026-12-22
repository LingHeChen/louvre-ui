use super::*;
use crate::{deps, project::Project, stdlib::tests::drain};
use std::{
    fs,
    io::{Read, Write},
    net::{TcpListener, TcpStream, UdpSocket},
    thread,
    time::Instant,
};
use tokio_tungstenite::tungstenite;
const WAIT: Duration = Duration::from_secs(5);

fn project(
    root: &std::path::Path,
    packages: &[&str],
    allowed: &[String],
    code: &str,
) -> Result<Project> {
    fs::create_dir_all(root.join("src"))?;
    let packages = packages
        .iter()
        .map(|name| format!("{name}=\"1\""))
        .collect::<Vec<_>>()
        .join("\n");
    fs::write(
        root.join("louvre.toml"),
        format!(
            "[permissions]\nnetwork={}\n[native-dependencies]\n{packages}\n",
            serde_json::to_string(allowed)?
        ),
    )?;
    fs::write(
        root.join("src/main.luau"),
        format!(
            r#"
        local ui=require("ui")
        local text=ui.state("pending")
        async(function()
            {code}
            text:set("done")
        end)
        return ui.Text{{text=text}}"#
        ),
    )?;
    deps::run(
        "install",
        [root.as_os_str().to_owned(), "--offline".into()].into_iter(),
    )?;
    Project::read(root, false)
}

fn execute(packages: &[&str], allowed: &[String], code: &str) -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let app = project(tmp.path(), packages, allowed, code)?;
    let mut rt = app.start_with(&Pool::for_test(&tmp.path().join("storage")))?;
    drain(&mut rt)?;
    assert_eq!(rt.frame().root.text, "done");
    assert_eq!(rt.resources().guards, 0);
    Ok(())
}
fn accept(listener: &TcpListener) -> Result<TcpStream> {
    listener.set_nonblocking(true)?;
    let end = Instant::now() + WAIT;
    loop {
        match listener.accept() {
            Ok((socket, _)) => {
                socket.set_nonblocking(false)?;
                socket.set_read_timeout(Some(WAIT))?;
                socket.set_write_timeout(Some(WAIT))?;
                return Ok(socket);
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock && Instant::now() < end => {
                thread::sleep(Duration::from_millis(1))
            }
            Err(e) => return Err(e.into()),
        }
    }
}

fn request(socket: &mut TcpStream) -> Result<(String, Vec<u8>)> {
    let mut header = Vec::new();
    while !header.ends_with(b"\r\n\r\n") {
        let mut b = [0u8];
        socket.read_exact(&mut b)?;
        header.push(b[0]);
        assert!(header.len() < 65536);
    }
    let header = String::from_utf8(header)?;
    let n = header
        .to_ascii_lowercase()
        .lines()
        .find_map(|l| l.strip_prefix("content-length: "))
        .unwrap_or("0")
        .parse::<usize>()?;
    let mut body = vec![0u8; n];
    socket.read_exact(&mut body)?;
    Ok((header, body))
}
#[test]
fn http_json_form_cookies_redirects_upload_download_proxy_and_deadline() -> Result<()> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let url = format!("http://{}", listener.local_addr()?);
    let server = thread::spawn(move || -> Result<()> {
        for i in 0..9 {
            let mut socket = accept(&listener)?;
            let (h, body) = request(&mut socket)?;
            let h = h.to_ascii_lowercase();
            let mut status = "200 OK";
            let mut response = b"{\"ok\":true}".to_vec();
            match i {
                0 => {
                    assert!(
                        h.starts_with("get /me?q=one+two ")
                            && h.contains("cookie: foo=bar")
                            && h.contains("x-client: louvre"),
                        "{h}"
                    );
                }
                1 => {
                    assert!(h.starts_with("post "));
                    assert_eq!(serde_json::from_slice::<Value>(&body)?["value"], 42);
                }
                2 => {
                    assert!(h.starts_with("patch "));
                    assert_eq!(body, b"f=two+words");
                }
                3 => {
                    assert!(h.starts_with("put "));
                    assert_eq!(body, b"\0\xFFdata");
                }
                4 => {
                    assert!(h.starts_with("delete "));
                    status = "302 Found";
                }
                5 => {
                    assert!(h.contains("multipart/form-data"));
                    assert!(body.windows(6).any(|s| s == b"\0\xFFdata"));
                }
                6 => response = b"abc\xff\0".to_vec(),
                7 => assert!(h.starts_with("get http://example.invalid/proxy ")),
                _ => {
                    thread::sleep(Duration::from_millis(160));
                    continue;
                }
            }
            write!(
                socket,
                "HTTP/1.1 {status}\r\nConnection: close\r\nContent-length: {}\r\nSet-Cookie: a=b; Path=/\r\nSet-Cookie: c=d\r\nLocation: http://example.invalid/blocked\r\n\r\n",
                response.len()
            )?;
            socket.write_all(&response)?;
        }
        Ok(())
    });
    let result=execute(&["http"],&[url.clone(),"http://example.invalid".into()],&r#"
        local http,fs=require("http"),require("fs")
        local url="$URL"
        local res=await(http.get(url.."/me",{query={q="one two"},cookies={foo="bar"},headers={["X-Client"]="Louvre"}}))
        assert(res.ok and res.status==200 and res.cookies.a=="b" and res.cookies.c=="d" and #res.setCookies==2)
        assert(res:json().ok and res.json().ok and res.body==res.text)
        assert(await(http.post(url,{json={value=42}})).ok)
        assert(await(http.patch(url,{form={f="two words"}})).ok)
        local bytes="\000\255data"
        assert(await(http.put(url,{body=bytes})).ok)
        local redirect=await(http.delete(url))
        assert(not redirect.ok and redirect.status==302 and redirect.headers.location)
        await(fs.write("test.bin",bytes))
        assert(await(http.upload(url,"test.bin",{fields={tag="a"}})).ok)
        assert(await(http.download(url,"data.bin")).size==5 and await(fs.read("data.bin"))=="abc\255\000")
        assert(await(http.get("http://example.invalid/proxy",{proxy=url})).ok)
        local ok,err=pcall(function() await(http.get(url,{timeout=80})) end)
        assert(not ok and string.find(tostring(err),"timed out"),tostring(err))
    "#.replace("$URL",&url));
    result?;
    server.join().expect("HTTP server")?;
    Ok(())
}

#[test]
fn stream_incremental_events_and_real_socket_echo() -> Result<()> {
    let server = TcpListener::bind("127.0.0.1:0")?;
    let tcp = format!("tcp://{}", server.local_addr()?);
    let ws = format!("ws://{}", server.local_addr()?);
    let http = format!("http://{}", server.local_addr()?);
    let socket = UdpSocket::bind("127.0.0.1:0")?;
    socket.set_read_timeout(Some(WAIT))?;
    let udp = format!("udp://{}", socket.local_addr()?);
    let thread = thread::spawn(move || -> Result<()> {
        let mut tcp = accept(&server)?;
        let mut bytes = [0u8; 3];
        tcp.read_exact(&mut bytes)?;
        tcp.write_all(&bytes)?;
        let (n, peer) = socket.recv_from(&mut bytes)?;
        socket.send_to(&bytes[..n], peer)?;
        let mut ws = tungstenite::accept(accept(&server)?).map_err(|e| e.to_string())?;
        for _ in 0..2 {
            let msg = ws.read()?;
            ws.send(msg)?;
        }
        let mut sse = accept(&server)?;
        let (h, _) = request(&mut sse)?;
        assert!(h.to_ascii_lowercase().contains("last-event-id: prev"));
        sse.write_all("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream; charset=utf-8\r\nConnection: close\r\n\r\n\u{feff}: hello\r\ndata: intro\r\n\r\nid: 1\r\nretry: 10\r\nevent: note\r\ndata: 你\r".as_bytes())?;
        sse.write_all("\ndata: 好\r\n\r\n".as_bytes())?;
        // The client must receive the first event while the stream remains open.
        assert_eq!(socket.recv_from(&mut bytes)?.0, 2);
        sse.write_all(b"data: two\n\n")?;
        Ok(())
    });
    execute(
        &["tcp", "udp", "ws", "sse"],
        &[tcp.clone(), ws.clone(), http.clone(), udp.clone()],
        &r#"
        local packet="\255A\000"
        local tcp=await(require("tcp").connect("$TCP"))
        local reading=tcp:read()
        assert(await(tcp:write(packet))==3 and await(reading)==packet)
        await(tcp:close())
        local udp=await(require("udp").connect("$UDP"))
        assert(await(udp:send(packet))==3 and await(udp:receive())==packet)
        local ws=await(require("ws").connect("$WS/chat"))
        await(ws:send("你好"))
        local message,binary=await(ws:receive())
        assert(message=="你好" and not binary)
        await(ws:send(packet,true))
        local raw,isBytes=await(ws:receive())
        assert(raw==packet and isBytes)
        await(ws:close())
        local stream=await(require("sse").connect("$HTTP/events",{lastEventId="prev"}))
        local intro=await(stream:next())
        assert(intro.data=="intro" and intro.retry==nil and intro.id=="prev")
        local first=await(stream:next())
        assert(first.event=="note" and first.id=="1" and first.retry==10 and first.data=="你\n好")
        await(udp:send("ok"))
        await(udp:close())
        local second=await(stream:next())
        assert(second.event=="message" and second.data=="two" and second.id=="1")
        assert(await(stream:next())==nil)
        await(stream:close())
    "#
        .replace("$TCP", &tcp)
        .replace("$WS", &ws)
        .replace("$HTTP", &http)
        .replace("$UDP", &udp),
    )?;
    thread.join().expect("socket echo server")?;
    Ok(())
}
#[test]
fn permissions_and_previews_reject_before_any_connection() -> Result<()> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let url = format!("http://{}", listener.local_addr()?);
    execute(
        &["http", "ws"],
        std::slice::from_ref(&url),
        &r#"
        local http=require("http")
        local function refuses(t)
            local ok,why=pcall(function() await(t) end)
            assert(not ok,tostring(why))
        end
        refuses(http.get("https://127.0.0.1"))
        refuses(http.get("$URL",{proxy="http://127.0.0.1:3128"}))
        refuses(http.get("$URL",{headers={host="other"}}))
        refuses(require("ws").connect("$WS"))
        refuses(require("task").run("std.net",{service="tcp",op="connect",url="$URL"}))
    "#
        .replace("$WS", &url.replace("http:", "ws:"))
        .replace("$URL", &url),
    )?;
    let temp = tempfile::tempdir()?;
    let app = project(
        temp.path(),
        &["http"],
        std::slice::from_ref(&url),
        &r#"
        local ok,why=pcall(function() await(require("http").get("$URL")) end)
        assert(not ok and string.find(tostring(why),"preview"))
    "#
        .replace("$URL", &url),
    )?;
    let mut rt = app.start()?;
    drain(&mut rt)?;
    assert_eq!(rt.frame().root.text, "done");
    listener.set_nonblocking(true)?;
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    Ok(())
}

#[test]
fn replacing_the_vm_closes_pending_http_and_stream_reads() -> Result<()> {
    for is_stream in [false, true] {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let url = format!("http://{}", listener.local_addr()?);
        let tmp = tempfile::tempdir()?;
        let code = if is_stream {
            r#"local s=await(require("sse").connect("$URL"))
               assert(await(s:next()).data=="first")
               text:set("receiving")
               await(s:next())"#
        } else {
            r#"await(require("http").get("$URL"))"#
        };
        let project = project(
            tmp.path(),
            &["sse", "http"],
            std::slice::from_ref(&url),
            &code.replace("$URL", &url),
        )?;
        let mut app = project.start_with(&Pool::for_test(&tmp.path().join("storage")))?;
        let mut connection = accept(&listener)?;
        let (headers, _) = request(&mut connection)?;
        assert!(headers.starts_with("GET / "));
        if is_stream {
            connection.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\ndata: first\n\n")?;
            let deadline = Instant::now() + WAIT;
            while app.frame().root.text != "receiving" {
                app.poll()?;
                assert!(Instant::now() < deadline, "event did not arrive");
                thread::sleep(Duration::from_millis(1));
            }
            assert_eq!(app.resources().guards, 1);
        }
        assert!(app.pending_tasks() > 0);
        app.reload(r#"return require("ui").Text{"replacement"}"#)?;
        assert_eq!(app.resources().guards, 0);
        assert_eq!(app.pending_tasks(), 0);
        let mut buf = [0u8; 1];
        match connection.read(&mut buf) {
            Ok(0) => {}
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::ConnectionReset | std::io::ErrorKind::ConnectionAborted
                ) => {}
            result => panic!("cancelled request still holds its socket: {result:?}"),
        }
        app.poll()?;
        assert_eq!(app.frame().root.text, "replacement");
    }
    Ok(())
}
