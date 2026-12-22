use super::{B64, Engine, FRAME, Network, Result, Slot, Value, http, json, sse::Events, string};
use futures_util::{
    SinkExt, StreamExt,
    stream::{SplitSink, SplitStream},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{
        TcpStream, UdpSocket, lookup_host,
        tcp::{OwnedReadHalf, OwnedWriteHalf},
    },
    sync::Mutex,
};
use tokio_tungstenite::{
    MaybeTlsStream, WebSocketStream, connect_async_with_config,
    tungstenite::{Message, client::IntoClientRequest, protocol::WebSocketConfig},
};
type Ws = WebSocketStream<MaybeTlsStream<TcpStream>>;
pub(super) enum Socket {
    Tcp(Mutex<OwnedReadHalf>, Mutex<OwnedWriteHalf>),
    Udp(UdpSocket),
    Ws(Mutex<SplitStream<Ws>>, Mutex<SplitSink<Ws, Message>>),
    Sse(Box<Mutex<Events>>),
}
impl Network {
    async fn open(&self, service: &str, req: &Value) -> Result<Socket> {
        let address = string(req, "url")?;
        if service == "sse" {
            return Ok(Socket::Sse(Box::new(Mutex::new(
                Events::connect(self, req).await?,
            ))));
        }
        if service == "ws" {
            let url = self.endpoint(address, &["ws", "wss"], false)?;
            let mut request = url.as_str().into_client_request()?;
            request.headers_mut().extend(http::headers(req)?);
            let cfg = WebSocketConfig::default()
                .max_message_size(Some(FRAME))
                .max_frame_size(Some(FRAME));
            let (socket, _) = connect_async_with_config(request, Some(cfg), true).await?;
            let (write, read) = socket.split();
            return Ok(Socket::Ws(Mutex::new(read), Mutex::new(write)));
        }
        let url = self.endpoint(address, &[service], true)?;
        let host = url
            .host_str()
            .ok_or("missing address")?
            .trim_matches(['[', ']']);
        let addr = (host, url.port().ok_or("missing port")?);
        match service {
            "tcp" => {
                let tcp = TcpStream::connect(addr).await?;
                tcp.set_nodelay(true)?;
                let (read, write) = tcp.into_split();
                Ok(Socket::Tcp(Mutex::new(read), Mutex::new(write)))
            }
            "udp" => {
                let peer = lookup_host(addr).await?.next().ok_or("address not found")?;
                let udp = UdpSocket::bind(if peer.is_ipv4() {
                    "0.0.0.0:0"
                } else {
                    "[::]:0"
                })
                .await?;
                udp.connect(peer).await?;
                Ok(Socket::Udp(udp))
            }
            _ => Err("unsupported protocol".into()),
        }
    }
    pub(super) async fn stream(&self, req: &Value, slot: &Slot, service: &str) -> Result<Value> {
        let op = string(req, "op")?;
        if op == "connect" {
            if slot.socket.get().is_some() {
                return Err("connection already open".into());
            }
            slot.socket
                .set(self.open(service, req).await?)
                .map_err(|_| "connection already open")?;
            return Ok(true.into());
        }
        let socket = slot.socket.get().ok_or("not connected")?;
        if service != socket.scheme() {
            return Err("incorrect network service".into());
        }
        match op {
            "receive" => socket.receive(req).await,
            "send" => socket.send(req).await,
            "close" => {
                match socket {
                    Socket::Tcp(_, write) => write.lock().await.shutdown().await?,
                    Socket::Ws(_, write) => {
                        let _ = write.lock().await.close().await;
                    }
                    _ => {}
                }
                slot.closed.send_replace(true);
                Ok(true.into())
            }
            _ => Err("unknown socket operation".into()),
        }
    }
}
impl Socket {
    fn scheme(&self) -> &str {
        match self {
            Self::Tcp(..) => "tcp",
            Self::Udp(..) => "udp",
            Self::Ws(..) => "ws",
            Self::Sse(..) => "sse",
        }
    }
    async fn send(&self, req: &Value) -> Result<Value> {
        let bytes = B64.decode(string(req, "bytes")?)?;
        let size = bytes.len();
        if size > FRAME {
            return Err("message exceeds 1 MiB".into());
        }
        match self {
            Self::Tcp(_, write) => write.lock().await.write_all(&bytes).await?,
            Self::Udp(socket) => {
                socket.send(&bytes).await?;
            }
            Self::Ws(_, write) => {
                let msg = if req["binary"].as_bool() == Some(true) {
                    Message::binary(bytes)
                } else {
                    Message::text(String::from_utf8(bytes)?)
                };
                write.lock().await.send(msg).await?;
            }
            Self::Sse(_) => return Err("SSE is read-only".into()),
        }
        Ok(size.into())
    }
    async fn receive(&self, req: &Value) -> Result<Value> {
        let eof = json!({"eof":true});
        let msg = |b: &[u8], binary: bool| json!({"bytes":B64.encode(b),"binary":binary});
        match self {
            Self::Tcp(read, _) => {
                let limit = req["limit"].as_u64().unwrap_or(65536);
                if !(1..=FRAME as u64).contains(&limit) {
                    return Err("invalid read limit".into());
                }
                let mut bytes = vec![0u8; limit as usize];
                let n = read.lock().await.read(&mut bytes).await?;
                Ok(if n == 0 { eof } else { msg(&bytes[..n], true) })
            }
            Self::Udp(socket) => {
                let mut bytes = vec![0; 65536];
                let n = socket.recv(&mut bytes).await?;
                Ok(msg(&bytes[..n], true))
            }
            Self::Ws(read, write) => {
                let mut read = read.lock().await;
                while let Some(message) = read.next().await {
                    match message? {
                        Message::Text(text) => return Ok(msg(text.as_bytes(), false)),
                        Message::Binary(bytes) => return Ok(msg(&bytes, true)),
                        Message::Close(_) => {
                            let _ = write.lock().await.flush().await;
                            return Ok(eof);
                        }
                        Message::Ping(_) => write.lock().await.flush().await?,
                        _ => {}
                    }
                }
                Ok(eof)
            }
            Self::Sse(stream) => stream.lock().await.next().await,
        }
    }
}
