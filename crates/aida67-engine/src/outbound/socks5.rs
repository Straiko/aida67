//! Outbound SOCKS5 (RFC 1928) client connector.

use std::time::Duration;

use aida67_core::ServerProfile;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::error::EngineError;
use crate::outbound::{connect_tcp, BoxStream, TargetAddr};

/// Connects to `target` via an upstream SOCKS5 proxy.
pub async fn connect(
    profile: &ServerProfile,
    target: &TargetAddr,
    limit: Duration,
) -> Result<BoxStream, EngineError> {
    let mut stream = connect_tcp(&profile.host, profile.port, limit).await?;

    let has_auth = profile.auth.contains(':');
    if has_auth {
        stream.write_all(&[0x05, 0x02, 0x00, 0x02]).await?;
    } else {
        stream.write_all(&[0x05, 0x01, 0x00]).await?;
    }

    let mut method_resp = [0u8; 2];
    stream.read_exact(&mut method_resp).await?;
    if method_resp[0] != 0x05 {
        return Err(EngineError::Protocol("upstream is not SOCKS5".to_string()));
    }

    match method_resp[1] {
        0x00 => {}
        0x02 => {
            let Some((user, pass)) = profile.auth.split_once(':') else {
                return Err(EngineError::Protocol("SOCKS5 requires username:password".to_string()));
            };
            let ub = user.as_bytes();
            let pb = pass.as_bytes();
            let mut auth_req = Vec::with_capacity(3 + ub.len() + pb.len());
            auth_req.push(0x01);
            auth_req.push(ub.len() as u8);
            auth_req.extend_from_slice(ub);
            auth_req.push(pb.len() as u8);
            auth_req.extend_from_slice(pb);
            stream.write_all(&auth_req).await?;

            let mut auth_resp = [0u8; 2];
            stream.read_exact(&mut auth_resp).await?;
            if auth_resp[1] != 0x00 {
                return Err(EngineError::Protocol("SOCKS5 authentication failed".to_string()));
            }
        }
        other => {
            return Err(EngineError::Protocol(format!(
                "SOCKS5 unsupported auth method: {other:#x}"
            )));
        }
    }

    let mut req = Vec::with_capacity(target.host.len() + 10);
    req.extend_from_slice(&[0x05, 0x01, 0x00]);
    req.extend_from_slice(&target.encode_socks_style()?);
    stream.write_all(&req).await?;

    let mut head = [0u8; 4];
    stream.read_exact(&mut head).await?;
    if head[0] != 0x05 || head[1] != 0x00 {
        return Err(EngineError::Protocol(format!(
            "SOCKS5 CONNECT rejected with code {:#x}",
            head[1]
        )));
    }

    match head[3] {
        0x01 => {
            let mut skip = [0u8; 6];
            stream.read_exact(&mut skip).await?;
        }
        0x04 => {
            let mut skip = [0u8; 18];
            stream.read_exact(&mut skip).await?;
        }
        0x03 => {
            let mut len = [0u8; 1];
            stream.read_exact(&mut len).await?;
            let mut skip = vec![0u8; len[0] as usize + 2];
            stream.read_exact(&mut skip).await?;
        }
        atyp => {
            return Err(EngineError::Protocol(format!("SOCKS5 invalid bind atyp: {atyp:#x}")));
        }
    }

    Ok(Box::new(stream))
}
