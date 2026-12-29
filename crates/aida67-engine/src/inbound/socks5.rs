//! Local SOCKS5 inbound proxy server (RFC 1928 TCP CONNECT).

use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio_util::sync::CancellationToken;

use crate::error::EngineError;
use crate::inbound::{relay_bidirectional, RouteContext};
use crate::outbound::{BoxStream, TargetAddr};

/// Runs the local SOCKS5 listener until `cancel` is triggered.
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
                        conn_ctx.telemetry.warn(format!("SOCKS5 {peer}: {err}"));
                    }
                });
            }
        }
    }
    Ok(())
}

async fn handle_client(
    mut stream: TcpStream,
    peer: SocketAddr,
    ctx: RouteContext,
    cancel: CancellationToken,
) -> Result<(), EngineError> {
    let _ = stream.set_nodelay(true);
    let mut greeting = [0u8; 2];
    stream.read_exact(&mut greeting).await?;
    if greeting[0] != 0x05 {
        return Err(EngineError::Protocol("expected SOCKS5 greeting".to_string()));
    }
    let mut methods = vec![0u8; greeting[1] as usize];
    stream.read_exact(&mut methods).await?;
    // Local loopback proxy allows no-auth.
    stream.write_all(&[0x05, 0x00]).await?;

    let mut req_head = [0u8; 4];
    stream.read_exact(&mut req_head).await?;
    if req_head[0] != 0x05 || req_head[1] != 0x01 {
        let _ = stream.write_all(&[0x05, 0x07, 0x00, 0x01, 0, 0, 0, 0, 0, 0]).await;
        return Err(EngineError::Protocol("only SOCKS5 CONNECT is supported".to_string()));
    }

    let host = match req_head[3] {
        0x01 => {
            let mut addr = [0u8; 4];
            stream.read_exact(&mut addr).await?;
            Ipv4Addr::from(addr).to_string()
        }
        0x04 => {
            let mut addr = [0u8; 16];
            stream.read_exact(&mut addr).await?;
            Ipv6Addr::from(addr).to_string()
        }
        0x03 => {
            let mut len = [0u8; 1];
            stream.read_exact(&mut len).await?;
            let mut domain = vec![0u8; len[0] as usize];
            stream.read_exact(&mut domain).await?;
            String::from_utf8_lossy(&domain).into_owned()
        }
        other => {
            return Err(EngineError::Protocol(format!("unknown SOCKS5 atyp: {other:#x}")));
        }
    };

    let mut port_buf = [0u8; 2];
    stream.read_exact(&mut port_buf).await?;
    let port = u16::from_be_bytes(port_buf);
    let target = TargetAddr::new(host, port);

    let (mut outbound, _decision) = match ctx.connect_target(peer, &target).await {
        Ok(pair) => pair,
        Err(err) => {
            let _ = stream.write_all(&[0x05, 0x05, 0x00, 0x01, 0, 0, 0, 0, 0, 0]).await;
            return Err(err);
        }
    };

    stream
        .write_all(&[0x05, 0x00, 0x00, 0x01, 0, 0, 0, 0, 0, 0])
        .await?;

    let mut inbound: BoxStream = Box::new(stream);
    ctx.telemetry.inc_conn();
    let res = tokio::select! {
        _ = cancel.cancelled() => Ok((0, 0)),
        r = relay_bidirectional(&mut inbound, &mut outbound, &ctx.telemetry) => r,
    };
    ctx.telemetry.dec_conn();
    let _ = res?;
    Ok(())
}
