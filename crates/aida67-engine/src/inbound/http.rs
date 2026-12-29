//! Local HTTP/HTTPS CONNECT inbound proxy server.

use std::net::SocketAddr;

use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio_util::sync::CancellationToken;

use crate::error::EngineError;
use crate::inbound::{relay_bidirectional, RouteContext};
use crate::outbound::{BoxStream, TargetAddr};

/// Runs the local HTTP proxy listener until `cancel` is triggered.
pub async fn serve(
    listener: TcpListener,
    ctx: RouteContext,
    cancel: CancellationToken,
) -> Result<(), EngineError> {
    loop {
        tokio::select! {
            _ = cancel.cancelled() => {
                break;
            }
            accepted = listener.accept() => {
                let (stream, peer) = accepted?;
                let conn_ctx = ctx.clone();
                let conn_cancel = cancel.clone();
                tokio::spawn(async move {
                    if let Err(err) = handle_client(stream, peer, conn_ctx.clone(), conn_cancel).await {
                        conn_ctx.telemetry.warn(format!("HTTP {peer}: {err}"));
                    }
                });
            }
        }
    }
    Ok(())
}

async fn handle_client(
    stream: TcpStream,
    peer: SocketAddr,
    ctx: RouteContext,
    cancel: CancellationToken,
) -> Result<(), EngineError> {
    let _ = stream.set_nodelay(true);
    let mut reader = BufReader::new(stream);
    let mut request_line = String::new();
    let read_n = reader.read_line(&mut request_line).await?;
    if read_n == 0 {
        return Ok(());
    }

    let mut headers = Vec::new();
    loop {
        let mut line = String::new();
        let n = reader.read_line(&mut line).await?;
        if n == 0 || line == "\r\n" || line == "\n" {
            break;
        }
        headers.push(line);
    }

    let mut parts = request_line.split_whitespace();
    let Some(method) = parts.next() else {
        return Err(EngineError::Protocol("missing HTTP method".to_string()));
    };
    let Some(uri) = parts.next() else {
        return Err(EngineError::Protocol("missing HTTP target".to_string()));
    };
    let version = parts.next().unwrap_or("HTTP/1.1");

    if method.eq_ignore_ascii_case("CONNECT") {
        let target = parse_authority(uri, 443)?;
        let (mut outbound, _decision) = match ctx.connect_target(peer, &target).await {
            Ok(pair) => pair,
            Err(err) => {
                let mut raw = reader.into_inner();
                let _ = raw
                    .write_all(b"HTTP/1.1 502 Bad Gateway\r\nConnection: close\r\n\r\n")
                    .await;
                return Err(err);
            }
        };

        let mut raw = reader.into_inner();
        raw.write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
            .await?;

        let mut inbound: BoxStream = Box::new(raw);
        ctx.telemetry.inc_conn();
        let res = tokio::select! {
            _ = cancel.cancelled() => Ok((0, 0)),
            r = relay_bidirectional(&mut inbound, &mut outbound, &ctx.telemetry) => r,
        };
        ctx.telemetry.dec_conn();
        let _ = res?;
        return Ok(());
    }

    // Plain HTTP proxy request (e.g. GET http://example.com/path HTTP/1.1).
    let (target, path) = parse_http_url(uri)?;
    let (mut outbound, _decision) = ctx.connect_target(peer, &target).await?;

    let mut forwarded = format!("{method} {path} {version}\r\n");
    for header in headers {
        if header.to_ascii_lowercase().starts_with("proxy-connection:") {
            continue;
        }
        forwarded.push_str(&header);
    }
    forwarded.push_str("\r\n");
    outbound.write_all(forwarded.as_bytes()).await?;
    outbound.flush().await?;

    let raw = reader.into_inner();
    let mut inbound: BoxStream = Box::new(raw);
    ctx.telemetry.inc_conn();
    let res = tokio::select! {
        _ = cancel.cancelled() => Ok((0, 0)),
        r = relay_bidirectional(&mut inbound, &mut outbound, &ctx.telemetry) => r,
    };
    ctx.telemetry.dec_conn();
    let _ = res?;
    Ok(())
}

fn parse_authority(authority: &str, default_port: u16) -> Result<TargetAddr, EngineError> {
    let trimmed = authority.trim();
    if let Some(rest) = trimmed.strip_prefix('[') {
        if let Some((host, after)) = rest.split_once("]:") {
            let port = after
                .parse::<u16>()
                .map_err(|_| EngineError::Protocol(format!("invalid port: {after}")))?;
            return Ok(TargetAddr::new(host, port));
        }
        return Err(EngineError::Protocol(format!("invalid IPv6 authority: {trimmed}")));
    }
    if let Some((host, port_str)) = trimmed.rsplit_once(':') {
        let port = port_str
            .parse::<u16>()
            .map_err(|_| EngineError::Protocol(format!("invalid port: {port_str}")))?;
        return Ok(TargetAddr::new(host, port));
    }
    Ok(TargetAddr::new(trimmed, default_port))
}

fn parse_http_url(uri: &str) -> Result<(TargetAddr, String), EngineError> {
    let without_scheme = uri
        .strip_prefix("http://")
        .ok_or_else(|| EngineError::Protocol(format!("unsupported HTTP proxy URI: {uri}")))?;
    let (authority, path) = match without_scheme.find('/') {
        Some(idx) => (&without_scheme[..idx], without_scheme[idx..].to_string()),
        None => (without_scheme, "/".to_string()),
    };
    let target = parse_authority(authority, 80)?;
    Ok((target, path))
}
