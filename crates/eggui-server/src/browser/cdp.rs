//! A minimal DevTools client: websocket framing over a loopback TCP socket,
//! request/response correlation by id, a bounded frame size and typed errors.
//!
//! No third-party websocket or CDP crate is involved. The surface is exactly
//! what the nine tools need, which keeps the protocol subset small enough to
//! read and to test against a fake server.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};
use tokio::sync::{mpsc, oneshot};
use url::Url;

/// One websocket frame. A page accessibility tree can be large; this is the
/// ceiling that keeps a hostile page from exhausting memory.
pub(crate) const MAX_FRAME_BYTES: usize = 8 * 1024 * 1024;
/// A fragmented message is assembled only up to this size.
pub(crate) const MAX_MESSAGE_BYTES: usize = 16 * 1024 * 1024;
/// Events are delivered to one consumer; a full channel is a protocol failure,
/// never a silent drop (a dropped `Fetch.requestPaused` would hang a page).
const EVENT_CHANNEL: usize = 512;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum CdpError {
    /// The socket closed or the handshake failed.
    Closed,
    Timeout,
    /// A frame or message was malformed or too large.
    Protocol(String),
    /// The browser answered with a protocol error.
    Remote {
        code: i64,
        message: String,
    },
}

impl std::fmt::Display for CdpError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Closed => write!(formatter, "the DevTools socket closed"),
            Self::Timeout => write!(formatter, "the DevTools call timed out"),
            Self::Protocol(reason) => write!(formatter, "DevTools protocol error: {reason}"),
            Self::Remote { code, message } => write!(formatter, "DevTools {code}: {message}"),
        }
    }
}

/// The reading half of the websocket, with any bytes already buffered from the
/// handshake.
pub(crate) struct WsReader {
    reader: OwnedReadHalf,
    pending: Vec<u8>,
}

impl WsReader {
    /// Connects, performs the upgrade and returns the reader plus the writer
    /// half. The two are split because the reader is owned by the CDP reader
    /// task while the writer is shared by every caller.
    pub(crate) async fn connect(url: &Url) -> Result<(Self, OwnedWriteHalf), CdpError> {
        let host = url.host_str().ok_or(CdpError::Closed)?;
        let port = url.port_or_known_default().ok_or(CdpError::Closed)?;
        let mut stream = TcpStream::connect((host, port))
            .await
            .map_err(|_| CdpError::Closed)?;
        let key = base64_key();
        let path = if url.path().is_empty() {
            "/".to_owned()
        } else {
            url.path().to_owned()
        };
        let request = format!(
            "GET {path} HTTP/1.1\r\nHost: {host}:{port}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n\r\n"
        );
        stream
            .write_all(request.as_bytes())
            .await
            .map_err(|_| CdpError::Closed)?;
        let (headers, leftover) = read_http_headers(&mut stream).await?;
        if !headers
            .lines()
            .next()
            .is_some_and(|line| line.contains(" 101 "))
        {
            return Err(CdpError::Closed);
        }
        let (reader, writer) = stream.into_split();
        Ok((
            Self {
                reader,
                pending: leftover,
            },
            writer,
        ))
    }

    /// One complete message. Ping/pong is handled in place; a close frame or
    /// EOF is `Closed`.
    async fn read_text(
        &mut self,
        writer: &tokio::sync::Mutex<OwnedWriteHalf>,
    ) -> Result<String, CdpError> {
        let mut message = Vec::new();
        loop {
            let (fin, opcode, payload) = read_frame(&mut self.reader, &mut self.pending).await?;
            match opcode {
                0x8 => return Err(CdpError::Closed),
                0x9 => {
                    // Pong with the same payload. The write lock is held only
                    // for this frame, never across a read.
                    let mut writer = writer.lock().await;
                    write_masked(&mut writer, 0xA, &payload).await?;
                    drop(writer);
                    continue;
                }
                0xA => continue,
                0x0..=0x2 => {}
                _ => return Err(CdpError::Protocol(format!("opcode {opcode}"))),
            }
            if message.len().saturating_add(payload.len()) > MAX_MESSAGE_BYTES {
                return Err(CdpError::Protocol("message too large".into()));
            }
            message.extend_from_slice(&payload);
            if fin {
                return String::from_utf8(message)
                    .map_err(|_| CdpError::Protocol("non-utf8 message".into()));
            }
        }
    }
}

fn base64_key() -> String {
    use base64::Engine;
    use sha2::{Digest, Sha256};
    // Not a security boundary; the handshake only needs 16 unpredictable bytes.
    let seed = format!("{}", std::process::id()) + &uuid::Uuid::new_v4().to_string();
    let digest = Sha256::digest(seed.as_bytes());
    base64::engine::general_purpose::STANDARD.encode(&digest[..16])
}

async fn read_http_headers(stream: &mut TcpStream) -> Result<(String, Vec<u8>), CdpError> {
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 2048];
    loop {
        let read = stream
            .read(&mut chunk)
            .await
            .map_err(|_| CdpError::Closed)?;
        if read == 0 {
            return Err(CdpError::Closed);
        }
        buffer.extend_from_slice(&chunk[..read]);
        if buffer.len() > 16 * 1024 {
            return Err(CdpError::Protocol("handshake too large".into()));
        }
        if let Some(position) = buffer.windows(4).position(|window| window == b"\r\n\r\n") {
            let headers = String::from_utf8_lossy(&buffer[..position]).into_owned();
            let leftover = buffer[position + 4..].to_vec();
            return Ok((headers, leftover));
        }
    }
}

async fn write_frame(writer: &mut OwnedWriteHalf, payload: &[u8]) -> Result<(), CdpError> {
    write_masked(writer, 0x1, payload).await
}

async fn write_masked(
    writer: &mut OwnedWriteHalf,
    opcode: u8,
    payload: &[u8],
) -> Result<(), CdpError> {
    if payload.len() > MAX_FRAME_BYTES {
        return Err(CdpError::Protocol("outgoing frame too large".into()));
    }
    let mask: [u8; 4] = uuid::Uuid::new_v4().as_bytes()[..4]
        .try_into()
        .unwrap_or([0x21, 0x43, 0x65, 0x87]);
    let mut header = Vec::with_capacity(14);
    header.push(0x80 | opcode);
    let length = payload.len();
    if length < 126 {
        header.push(0x80 | length as u8);
    } else if length <= u16::MAX as usize {
        header.push(0x80 | 126);
        header.extend_from_slice(&(length as u16).to_be_bytes());
    } else {
        header.push(0x80 | 127);
        header.extend_from_slice(&(length as u64).to_be_bytes());
    }
    header.extend_from_slice(&mask);
    let mut masked = Vec::with_capacity(payload.len());
    for (index, byte) in payload.iter().enumerate() {
        masked.push(byte ^ mask[index % 4]);
    }
    writer
        .write_all(&header)
        .await
        .map_err(|_| CdpError::Closed)?;
    writer
        .write_all(&masked)
        .await
        .map_err(|_| CdpError::Closed)?;
    writer.flush().await.map_err(|_| CdpError::Closed)
}

async fn read_frame(
    reader: &mut OwnedReadHalf,
    pending: &mut Vec<u8>,
) -> Result<(bool, u8, Vec<u8>), CdpError> {
    let mut header = [0u8; 2];
    read_exact(reader, pending, &mut header).await?;
    let fin = header[0] & 0x80 != 0;
    let opcode = header[0] & 0x0F;
    let masked = header[1] & 0x80 != 0;
    let mut length = u64::from(header[1] & 0x7F);
    if length == 126 {
        let mut extended = [0u8; 2];
        read_exact(reader, pending, &mut extended).await?;
        length = u64::from(u16::from_be_bytes(extended));
    } else if length == 127 {
        let mut extended = [0u8; 8];
        read_exact(reader, pending, &mut extended).await?;
        length = u64::from_be_bytes(extended);
    }
    // Checked before any allocation so a hostile length cannot cost memory.
    if length > MAX_FRAME_BYTES as u64 {
        return Err(CdpError::Protocol("frame too large".into()));
    }
    let mut mask = [0u8; 4];
    if masked {
        read_exact(reader, pending, &mut mask).await?;
    }
    let mut payload = vec![0u8; length as usize];
    read_exact(reader, pending, &mut payload).await?;
    if masked {
        for (index, byte) in payload.iter_mut().enumerate() {
            *byte ^= mask[index % 4];
        }
    }
    Ok((fin, opcode, payload))
}

async fn read_exact(
    reader: &mut OwnedReadHalf,
    pending: &mut Vec<u8>,
    target: &mut [u8],
) -> Result<(), CdpError> {
    let mut filled = 0;
    if !pending.is_empty() {
        let take = pending.len().min(target.len());
        target[..take].copy_from_slice(&pending[..take]);
        pending.drain(..take);
        filled = take;
    }
    while filled < target.len() {
        let read = reader
            .read(&mut target[filled..])
            .await
            .map_err(|_| CdpError::Closed)?;
        if read == 0 {
            return Err(CdpError::Closed);
        }
        filled += read;
    }
    Ok(())
}

/// One CDP connection. Cloneable: the reader task, the request map and the
/// writer are shared behind an `Arc`.
#[derive(Clone)]
pub(crate) struct Cdp {
    inner: Arc<Inner>,
}

struct Inner {
    writer: tokio::sync::Mutex<OwnedWriteHalf>,
    next_id: AtomicU64,
    pending: Mutex<HashMap<u64, oneshot::Sender<Result<Value, CdpError>>>>,
    closed: AtomicBool,
}

impl Cdp {
    /// Connects and starts the reader. Events (messages without an `id`) are
    /// delivered on the returned channel; requests are resolved by id.
    pub(crate) async fn connect(url: &Url) -> Result<(Self, mpsc::Receiver<Value>), CdpError> {
        let (mut stream, writer) = WsReader::connect(url).await?;
        let (events_tx, events_rx) = mpsc::channel(EVENT_CHANNEL);
        let inner = Arc::new(Inner {
            writer: tokio::sync::Mutex::new(writer),
            next_id: AtomicU64::new(0),
            pending: Mutex::new(HashMap::new()),
            closed: AtomicBool::new(false),
        });
        let cdp = Self {
            inner: Arc::clone(&inner),
        };
        let reader_inner = Arc::clone(&inner);
        tokio::spawn(async move {
            loop {
                let message = match stream.read_text(&reader_inner.writer).await {
                    Ok(message) => message,
                    Err(_) => break,
                };
                let Ok(value) = serde_json::from_str::<Value>(&message) else {
                    continue;
                };
                match value.get("id").and_then(Value::as_u64) {
                    Some(id) => {
                        let sender = reader_inner
                            .pending
                            .lock()
                            .expect("cdp pending lock")
                            .remove(&id);
                        if let Some(sender) = sender {
                            let result = match value.get("error") {
                                Some(error) => Err(CdpError::Remote {
                                    code: error.get("code").and_then(Value::as_i64).unwrap_or(0),
                                    message: error
                                        .get("message")
                                        .and_then(Value::as_str)
                                        .unwrap_or("unknown error")
                                        .to_owned(),
                                }),
                                None => Ok(value.get("result").cloned().unwrap_or(Value::Null)),
                            };
                            let _ = sender.send(result);
                        }
                    }
                    None => {
                        if events_tx.send(value).await.is_err() {
                            break;
                        }
                    }
                }
            }
            reader_inner.closed.store(true, Ordering::SeqCst);
            // Nothing can answer a pending call after the reader stops.
            for (_, sender) in reader_inner
                .pending
                .lock()
                .expect("cdp pending lock")
                .drain()
            {
                let _ = sender.send(Err(CdpError::Closed));
            }
        });
        Ok((cdp, events_rx))
    }

    /// One request/response round trip, bounded by `timeout`.
    pub(crate) async fn call(
        &self,
        method: &str,
        params: Value,
        session_id: Option<&str>,
        timeout: Duration,
    ) -> Result<Value, CdpError> {
        if self.inner.closed.load(Ordering::SeqCst) {
            return Err(CdpError::Closed);
        }
        let id = self.inner.next_id.fetch_add(1, Ordering::SeqCst) + 1;
        let (sender, receiver) = oneshot::channel();
        self.inner
            .pending
            .lock()
            .expect("cdp pending lock")
            .insert(id, sender);
        let mut message = json!({ "id": id, "method": method, "params": params });
        if let Some(session_id) = session_id {
            message["sessionId"] = Value::String(session_id.to_owned());
        }
        let text = message.to_string();
        let write = {
            let mut writer = self.inner.writer.lock().await;
            write_frame(&mut writer, text.as_bytes()).await
        };
        if let Err(error) = write {
            self.inner
                .pending
                .lock()
                .expect("cdp pending lock")
                .remove(&id);
            return Err(error);
        }
        match tokio::time::timeout(timeout, receiver).await {
            Ok(Ok(result)) => result,
            Ok(Err(_)) => Err(CdpError::Closed),
            Err(_) => {
                self.inner
                    .pending
                    .lock()
                    .expect("cdp pending lock")
                    .remove(&id);
                Err(CdpError::Timeout)
            }
        }
    }

    /// Sends without waiting. Only `Browser.close` uses this, because the
    /// browser may exit before it can answer.
    pub(crate) async fn call_without_reply(
        &self,
        method: &str,
        params: Value,
    ) -> Result<(), CdpError> {
        let id = self.inner.next_id.fetch_add(1, Ordering::SeqCst) + 1;
        let message = json!({ "id": id, "method": method, "params": params });
        let mut writer = self.inner.writer.lock().await;
        write_frame(&mut writer, message.to_string().as_bytes()).await
    }

    pub(crate) fn is_closed(&self) -> bool {
        self.inner.closed.load(Ordering::SeqCst)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    /// A server-side handshake, then unmasked frames. Enough to test the client
    /// without a browser.
    async fn accept(listener: &TcpListener) -> TcpStream {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut buffer = Vec::new();
        let mut chunk = [0u8; 1024];
        loop {
            let read = stream.read(&mut chunk).await.unwrap();
            assert!(read > 0);
            buffer.extend_from_slice(&chunk[..read]);
            if let Some(position) = buffer.windows(4).position(|window| window == b"\r\n\r\n") {
                assert!(buffer.starts_with(b"GET "));
                let text = String::from_utf8_lossy(&buffer[..position]).to_string();
                assert!(text.to_ascii_lowercase().contains("upgrade: websocket"));
                stream
                    .write_all(
                        b"HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\r\n",
                    )
                    .await
                    .unwrap();
                return stream;
            }
        }
    }

    async fn read_client_frame(stream: &mut TcpStream) -> String {
        let mut header = [0u8; 2];
        stream.read_exact(&mut header).await.unwrap();
        assert_eq!(header[0] & 0x0F, 1, "a client frame is text");
        assert_eq!(header[1] & 0x80, 0x80, "a client frame is masked");
        let mut length = u64::from(header[1] & 0x7F);
        if length == 126 {
            let mut extended = [0u8; 2];
            stream.read_exact(&mut extended).await.unwrap();
            length = u64::from(u16::from_be_bytes(extended));
        } else if length == 127 {
            let mut extended = [0u8; 8];
            stream.read_exact(&mut extended).await.unwrap();
            length = u64::from_be_bytes(extended);
        }
        let mut mask = [0u8; 4];
        stream.read_exact(&mut mask).await.unwrap();
        let mut payload = vec![0u8; length as usize];
        stream.read_exact(&mut payload).await.unwrap();
        for (index, byte) in payload.iter_mut().enumerate() {
            *byte ^= mask[index % 4];
        }
        String::from_utf8(payload).unwrap()
    }

    async fn write_server_frame(stream: &mut TcpStream, text: &str) {
        let bytes = text.as_bytes();
        let mut frame = vec![0x81u8];
        if bytes.len() < 126 {
            frame.push(bytes.len() as u8);
        } else {
            frame.push(126);
            frame.extend_from_slice(&(bytes.len() as u16).to_be_bytes());
        }
        frame.extend_from_slice(bytes);
        stream.write_all(&frame).await.unwrap();
    }

    async fn connect(address: std::net::SocketAddr) -> (Cdp, mpsc::Receiver<Value>) {
        let url = Url::parse(&format!(
            "ws://127.0.0.1:{}/devtools/browser/test",
            address.port()
        ))
        .unwrap();
        Cdp::connect(&url).await.unwrap()
    }

    #[tokio::test]
    async fn responses_are_correlated_by_id_not_by_order() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let mut stream = accept(&listener).await;
            let first = read_client_frame(&mut stream).await;
            let second = read_client_frame(&mut stream).await;
            let first: Value = serde_json::from_str(&first).unwrap();
            let second: Value = serde_json::from_str(&second).unwrap();
            // Answer the second request first.
            write_server_frame(
                &mut stream,
                &json!({ "id": second["id"], "result": { "which": "second" } }).to_string(),
            )
            .await;
            write_server_frame(
                &mut stream,
                &json!({ "id": first["id"], "result": { "which": "first" } }).to_string(),
            )
            .await;
            (first["method"].clone(), second["method"].clone())
        });
        let (cdp, _events) = connect(address).await;
        let a = cdp.clone();
        let first = tokio::spawn(async move {
            a.call("Page.enable", json!({}), None, Duration::from_secs(5))
                .await
        });
        tokio::task::yield_now().await;
        let second = cdp
            .call("Runtime.enable", json!({}), None, Duration::from_secs(5))
            .await
            .unwrap();
        let first = first.await.unwrap().unwrap();
        assert_eq!(second["which"], "second");
        assert_eq!(first["which"], "first");
        let (first_method, second_method) = server.await.unwrap();
        assert_eq!(first_method, "Page.enable");
        assert_eq!(second_method, "Runtime.enable");
    }

    #[tokio::test]
    async fn a_call_times_out_when_the_browser_never_answers() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let mut stream = accept(&listener).await;
            // Read the request and stay silent.
            let _ = read_client_frame(&mut stream).await;
            tokio::time::sleep(Duration::from_secs(5)).await;
        });
        let (cdp, _events) = connect(address).await;
        let started = std::time::Instant::now();
        let error = cdp
            .call("Page.navigate", json!({}), None, Duration::from_millis(120))
            .await
            .unwrap_err();
        assert_eq!(error, CdpError::Timeout);
        assert!(started.elapsed() < Duration::from_secs(3));
    }

    #[tokio::test]
    async fn an_oversized_frame_is_refused_before_it_is_read() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let mut stream = accept(&listener).await;
            let _ = read_client_frame(&mut stream).await;
            // A 16 MiB length with no body: the client must refuse on the header.
            let mut header = vec![0x81u8, 127];
            header.extend_from_slice(&(16u64 * 1024 * 1024).to_be_bytes());
            stream.write_all(&header).await.unwrap();
            tokio::time::sleep(Duration::from_secs(1)).await;
        });
        let (cdp, events) = connect(address).await;
        drop(events);
        let error = cdp
            .call("Page.enable", json!({}), None, Duration::from_secs(5))
            .await
            .unwrap_err();
        assert_eq!(error, CdpError::Closed);
        assert!(cdp.is_closed());
    }

    #[tokio::test]
    async fn a_closed_socket_fails_the_pending_and_every_later_call() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let mut stream = accept(&listener).await;
            let _ = read_client_frame(&mut stream).await;
            drop(stream);
        });
        let (cdp, _events) = connect(address).await;
        let error = cdp
            .call("Page.enable", json!({}), None, Duration::from_secs(5))
            .await
            .unwrap_err();
        assert_eq!(error, CdpError::Closed);
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert_eq!(
            cdp.call("Page.enable", json!({}), None, Duration::from_secs(1))
                .await
                .unwrap_err(),
            CdpError::Closed
        );
    }

    #[tokio::test]
    async fn a_remote_error_is_typed_and_an_event_still_arrives() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let mut stream = accept(&listener).await;
            let request: Value =
                serde_json::from_str(&read_client_frame(&mut stream).await).unwrap();
            write_server_frame(
                &mut stream,
                &json!({ "method": "Page.loadEventFired", "params": { "timestamp": 1 } })
                    .to_string(),
            )
            .await;
            write_server_frame(
                &mut stream,
                &json!({
                    "id": request["id"],
                    "error": { "code": -32000, "message": "Cannot navigate to invalid URL" }
                })
                .to_string(),
            )
            .await;
            tokio::time::sleep(Duration::from_millis(200)).await;
        });
        let (cdp, mut events) = connect(address).await;
        let error = cdp
            .call(
                "Page.navigate",
                json!({ "url": "x" }),
                Some("session-1"),
                Duration::from_secs(5),
            )
            .await
            .unwrap_err();
        assert_eq!(
            error,
            CdpError::Remote {
                code: -32000,
                message: "Cannot navigate to invalid URL".into()
            }
        );
        let event = tokio::time::timeout(Duration::from_secs(2), events.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(event["method"], "Page.loadEventFired");
    }
}
