#[cfg(feature = "net-ws")]
use super::http;
#[cfg(feature = "net-sse")]
use super::sse::Events;
#[cfg(any(feature = "net-ws", feature = "net-udp", feature = "net-tcp"))]
use super::{B64, Engine, FRAME, json};
use super::{Network, Result, Slot, Value, string};
#[cfg(feature = "net-ws")]
use futures_util::{
    SinkExt, StreamExt,
    stream::{SplitSink, SplitStream},
};
#[cfg(any(feature = "net-tcp", feature = "net-ws"))]
use tokio::net::TcpStream;
#[cfg(feature = "net-udp")]
use tokio::net::{UdpSocket, lookup_host};
#[cfg(any(feature = "net-tcp", feature = "net-ws", feature = "net-sse"))]
use tokio::sync::Mutex;
#[cfg(feature = "net-tcp")]
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::tcp::{OwnedReadHalf, OwnedWriteHalf},
};
#[cfg(feature = "net-ws")]
use tokio_tungstenite::{
    MaybeTlsStream, WebSocketStream, connect_async_with_config,
    tungstenite::{Message, client::IntoClientRequest, protocol::WebSocketConfig},
};
#[cfg(feature = "net-ws")]
type Ws = WebSocketStream<MaybeTlsStream<TcpStream>>;
pub(super) enum Socket {
    #[cfg(feature = "net-tcp")]
    Tcp(Mutex<OwnedReadHalf>, Mutex<OwnedWriteHalf>),
    #[cfg(feature = "net-udp")]
    Udp(UdpSocket),
    #[cfg(feature = "net-ws")]
    Ws(Mutex<SplitStream<Ws>>, Mutex<SplitSink<Ws, Message>>),
    #[cfg(feature = "net-sse")]
    Sse(Box<Mutex<Events>>),
}
impl Network {
    async fn open(&self, service: &str, req: &Value) -> Result<Socket> {
        #[cfg(any(feature = "net-ws", feature = "net-tcp", feature = "net-udp"))]
        let address = string(req, "url")?;
        #[cfg(feature = "net-sse")]
        if service == "sse" {
            return Ok(Socket::Sse(Box::new(Mutex::new(
                Events::connect(self, req).await?,
            ))));
        }
        #[cfg(feature = "net-ws")]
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
        #[cfg(any(feature = "net-tcp", feature = "net-udp"))]
        let url = self.endpoint(address, &[service], true)?;
        #[cfg(any(feature = "net-tcp", feature = "net-udp"))]
        let addr = (
            url.host_str()
                .ok_or("missing address")?
                .trim_matches(['[', ']']),
            url.port().ok_or("missing port")?,
        );
        match service {
            #[cfg(feature = "net-tcp")]
            "tcp" => {
                let tcp = TcpStream::connect(addr).await?;
                tcp.set_nodelay(true)?;
                let (read, write) = tcp.into_split();
                Ok(Socket::Tcp(Mutex::new(read), Mutex::new(write)))
            }
            #[cfg(feature = "net-udp")]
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
            #[cfg(any(feature = "net-tcp", feature = "net-udp", feature = "net-ws"))]
            "send" => socket.send(req).await,
            #[cfg(not(any(feature = "net-tcp", feature = "net-udp", feature = "net-ws")))]
            "send" => Err("SSE is read-only".into()),
            "close" => {
                match socket {
                    #[cfg(feature = "net-tcp")]
                    Socket::Tcp(_, write) => write.lock().await.shutdown().await?,
                    #[cfg(feature = "net-ws")]
                    Socket::Ws(_, write) => {
                        let _ = write.lock().await.close().await;
                    }
                    #[cfg(any(feature = "net-sse", feature = "net-udp"))]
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
            #[cfg(feature = "net-tcp")]
            Self::Tcp(..) => "tcp",
            #[cfg(feature = "net-udp")]
            Self::Udp(..) => "udp",
            #[cfg(feature = "net-ws")]
            Self::Ws(..) => "ws",
            #[cfg(feature = "net-sse")]
            Self::Sse(..) => "sse",
        }
    }
    #[cfg(any(feature = "net-tcp", feature = "net-udp", feature = "net-ws"))]
    async fn send(&self, req: &Value) -> Result<Value> {
        let bytes = B64.decode(string(req, "bytes")?)?;
        let size = bytes.len();
        if size > FRAME {
            return Err("message exceeds 1 MiB".into());
        }
        match self {
            #[cfg(feature = "net-tcp")]
            Self::Tcp(_, write) => write.lock().await.write_all(&bytes).await?,
            #[cfg(feature = "net-udp")]
            Self::Udp(socket) => {
                socket.send(&bytes).await?;
            }
            #[cfg(feature = "net-ws")]
            Self::Ws(_, write) => {
                let msg = if req["binary"].as_bool() == Some(true) {
                    Message::binary(bytes)
                } else {
                    Message::text(String::from_utf8(bytes)?)
                };
                write.lock().await.send(msg).await?;
            }
            #[cfg(feature = "net-sse")]
            Self::Sse(_) => return Err("SSE is read-only".into()),
        }
        Ok(size.into())
    }
    async fn receive(&self, req: &Value) -> Result<Value> {
        #[cfg(not(feature = "net-tcp"))]
        let _ = req;
        #[cfg(any(feature = "net-tcp", feature = "net-ws"))]
        let eof = json!({"eof":true});
        #[cfg(any(feature = "net-tcp", feature = "net-udp", feature = "net-ws"))]
        let msg = |b: &[u8], binary: bool| json!({"bytes":B64.encode(b),"binary":binary});
        match self {
            #[cfg(feature = "net-tcp")]
            Self::Tcp(read, _) => {
                let limit = req["limit"].as_u64().unwrap_or(65536);
                if !(1..=FRAME as u64).contains(&limit) {
                    return Err("invalid read limit".into());
                }
                let mut bytes = vec![0u8; limit as usize];
                let n = read.lock().await.read(&mut bytes).await?;
                Ok(if n == 0 { eof } else { msg(&bytes[..n], true) })
            }
            #[cfg(feature = "net-udp")]
            Self::Udp(socket) => {
                let mut bytes = vec![0; 65536];
                let n = socket.recv(&mut bytes).await?;
                Ok(msg(&bytes[..n], true))
            }
            #[cfg(feature = "net-ws")]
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
            #[cfg(feature = "net-sse")]
            Self::Sse(stream) => stream.lock().await.next().await,
        }
    }
}
