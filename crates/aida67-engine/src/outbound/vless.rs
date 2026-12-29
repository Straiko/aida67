//! Pure-Rust VLESS v0 client supporting TCP, TLS, and WebSocket transports.

use std::io;
use std::net::IpAddr;
use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::Duration;

use aida67_core::{ServerProfile, Transport};
use futures_util::{Sink, Stream};
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt, ReadBuf};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::WebSocketStream;
use uuid::Uuid;

use crate::error::EngineError;
use crate::outbound::{
    connect_tcp, connect_tls, effective_sni, ensure_rustls_provider, needs_tls, BoxStream,
    TargetAddr,
};

struct VlessClientStream {
    inner: BoxStream,
    response_consumed: bool,
}

impl VlessClientStream {
    fn new(inner: BoxStream) -> Self {
        Self {
            inner,
            response_consumed: false,
        }
    }
}

impl AsyncRead for VlessClientStream {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        if !self.response_consumed {
            let mut header = [0u8; 2];
            let mut filled = 0usize;
            while filled < 2 {
                let mut rb = ReadBuf::new(&mut header[filled..]);
                match Pin::new(&mut self.inner).poll_read(cx, &mut rb) {
                    Poll::Ready(Ok(())) => {
                        let n = rb.filled().len();
                        if n == 0 {
                            return Poll::Ready(Ok(()));
                        }
                        filled += n;
                    }
                    Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
                    Poll::Pending => return Poll::Pending,
                }
            }
            let addon_len = header[1] as usize;
            if addon_len > 0 {
                let mut addons = vec![0u8; addon_len];
                let mut af = 0usize;
                while af < addon_len {
                    let mut rb = ReadBuf::new(&mut addons[af..]);
                    match Pin::new(&mut self.inner).poll_read(cx, &mut rb) {
                        Poll::Ready(Ok(())) => {
                            let n = rb.filled().len();
                            if n == 0 {
                                return Poll::Ready(Err(io::Error::new(
                                    io::ErrorKind::UnexpectedEof,
                                    "truncated vless addon response",
                                )));
                            }
                            af += n;
                        }
                        Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
                        Poll::Pending => return Poll::Pending,
                    }
                }
            }
            self.response_consumed = true;
        }
        Pin::new(&mut self.inner).poll_read(cx, buf)
    }
}

impl AsyncWrite for VlessClientStream {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.inner).poll_write(cx, buf)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}

struct WsByteStream<S> {
    ws: WebSocketStream<S>,
    read_buf: Vec<u8>,
    read_pos: usize,
}

impl<S: AsyncRead + AsyncWrite + Unpin + Send> AsyncRead for WsByteStream<S> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        loop {
            if self.read_pos < self.read_buf.len() {
                let avail = self.read_buf.len() - self.read_pos;
                let take = avail.min(buf.remaining());
                buf.put_slice(&self.read_buf[self.read_pos..self.read_pos + take]);
                self.read_pos += take;
                if self.read_pos >= self.read_buf.len() {
                    self.read_buf.clear();
                    self.read_pos = 0;
                }
                return Poll::Ready(Ok(()));
            }

            match Pin::new(&mut self.ws).poll_next(cx) {
                Poll::Ready(Some(Ok(Message::Binary(data)))) => {
                    self.read_buf = data;
                    self.read_pos = 0;
                }
                Poll::Ready(Some(Ok(Message::Close(_)))) | Poll::Ready(None) => {
                    return Poll::Ready(Ok(()));
                }
                Poll::Ready(Some(Ok(_))) => continue,
                Poll::Ready(Some(Err(e))) => {
                    return Poll::Ready(Err(io::Error::new(io::ErrorKind::Other, e.to_string())));
                }
                Poll::Pending => return Poll::Pending,
            }
        }
    }
}

impl<S: AsyncRead + AsyncWrite + Unpin + Send> AsyncWrite for WsByteStream<S> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        match Pin::new(&mut self.ws).poll_ready(cx) {
            Poll::Ready(Ok(())) => {
                if let Err(e) = Pin::new(&mut self.ws).start_send(Message::Binary(buf.to_vec())) {
                    return Poll::Ready(Err(io::Error::new(io::ErrorKind::Other, e.to_string())));
                }
                Poll::Ready(Ok(buf.len()))
            }
            Poll::Ready(Err(e)) => {
                Poll::Ready(Err(io::Error::new(io::ErrorKind::Other, e.to_string())))
            }
            Poll::Pending => Poll::Pending,
        }
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.ws)
            .poll_flush(cx)
            .map_err(|e| io::Error::new(io::ErrorKind::Other, e.to_string()))
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.ws)
            .poll_close(cx)
            .map_err(|e| io::Error::new(io::ErrorKind::Other, e.to_string()))
    }
}

fn build_vless_header(uuid_str: &str, target: &TargetAddr) -> Result<Vec<u8>, EngineError> {
    let uuid = Uuid::parse_str(uuid_str)
        .map_err(|e| EngineError::Protocol(format!("invalid vless uuid: {e}")))?;

    let mut out = Vec::with_capacity(target.host.len() + 26);
    out.push(0x00); // VLESS version 0
    out.extend_from_slice(uuid.as_bytes());
    out.push(0x00); // addons length
    out.push(0x01); // TCP command
    out.extend_from_slice(&target.port.to_be_bytes());

    if let Ok(ip) = target.host.parse::<IpAddr>() {
        match ip {
            IpAddr::V4(v4) => {
                out.push(0x01);
                out.extend_from_slice(&v4.octets());
            }
            IpAddr::V6(v6) => {
                out.push(0x03);
                out.extend_from_slice(&v6.octets());
            }
        }
    } else {
        let host_bytes = target.host.as_bytes();
        out.push(0x02);
        out.push(host_bytes.len() as u8);
        out.extend_from_slice(host_bytes);
    }

    Ok(out)
}

/// Connects to `target` via a VLESS v0 server (TCP/TLS or WebSocket).
pub async fn connect(
    profile: &ServerProfile,
    target: &TargetAddr,
    limit: Duration,
) -> Result<BoxStream, EngineError> {
    let header = build_vless_header(&profile.auth, target)?;

    let mut stream: BoxStream = match profile.transport {
        Transport::Tcp => {
            let tcp = connect_tcp(&profile.host, profile.port, limit).await?;
            if needs_tls(profile) {
                connect_tls(tcp, effective_sni(profile), &profile.alpn, profile.allow_insecure).await?
            } else {
                Box::new(tcp)
            }
        }
        Transport::Ws => {
            ensure_rustls_provider();
            let tcp = connect_tcp(&profile.host, profile.port, limit).await?;
            let underlying: BoxStream = if needs_tls(profile) {
                connect_tls(tcp, effective_sni(profile), &profile.alpn, profile.allow_insecure).await?
            } else {
                Box::new(tcp)
            };

            let scheme = if needs_tls(profile) { "wss" } else { "ws" };
            let path = profile.path.as_deref().unwrap_or("/");
            let normalized_path = if path.starts_with('/') {
                path.to_string()
            } else {
                format!("/{path}")
            };
            let host_hdr = profile
                .host_header
                .as_deref()
                .filter(|s| !s.is_empty())
                .unwrap_or(&profile.host);

            let url = format!("{scheme}://{}:{}{}", profile.host, profile.port, normalized_path);
            let mut req = url
                .into_client_request()
                .map_err(|e| EngineError::Protocol(format!("invalid ws url: {e}")))?;
            if let Ok(hv) = HeaderValue::from_str(host_hdr) {
                req.headers_mut().insert("Host", hv);
            }
            let (ws, _) = tokio_tungstenite::client_async(req, underlying)
                .await
                .map_err(|e| EngineError::Protocol(format!("ws handshake failed: {e}")))?;

            Box::new(WsByteStream {
                ws,
                read_buf: Vec::new(),
                read_pos: 0,
            })
        }
        Transport::Grpc | Transport::Xhttp => {
            return Err(EngineError::Unsupported(
                "gRPC/XHTTP transport requires sing-box or xray".to_string(),
            ));
        }
    };

    stream.write_all(&header).await?;
    stream.flush().await?;
    Ok(Box::new(VlessClientStream::new(stream)))
}
