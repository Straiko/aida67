//! Pure-Rust Shadowsocks AEAD client (`aes-256-gcm`, `chacha20-ietf-poly1305`).

use std::io;
use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::Duration;

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce as AesNonce};
use aida67_core::ServerProfile;
use chacha20poly1305::{ChaCha20Poly1305, Nonce as ChaChaNonce};
use hkdf::Hkdf;
use md5::{Digest as _, Md5};
use rand::RngCore;
use sha1::Sha1;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::TcpStream;

use crate::error::EngineError;
use crate::outbound::{connect_tcp, BoxStream, TargetAddr};

const MAX_CHUNK_SIZE: usize = 0x3FFF;
const TAG_LEN: usize = 16;
const SALT_LEN: usize = 32;
const KEY_LEN: usize = 32;

#[derive(Clone, Copy)]
enum SsCipher {
    Aes256Gcm,
    ChaCha20Poly1305,
}

impl SsCipher {
    fn parse(method: &str) -> Result<Self, EngineError> {
        match method.trim().to_ascii_lowercase().as_str() {
            "aes-256-gcm" => Ok(Self::Aes256Gcm),
            "chacha20-ietf-poly1305" | "chacha20-poly1305" => Ok(Self::ChaCha20Poly1305),
            other => Err(EngineError::Unsupported(format!(
                "shadowsocks cipher '{other}' requires sing-box/xray"
            ))),
        }
    }
}

struct AeadKeyState {
    cipher: SsCipher,
    subkey: [u8; KEY_LEN],
    nonce: u64,
}

impl AeadKeyState {
    fn new(cipher: SsCipher, master_key: &[u8; KEY_LEN], salt: &[u8; SALT_LEN]) -> Result<Self, EngineError> {
        let hk = Hkdf::<Sha1>::new(Some(salt), master_key);
        let mut subkey = [0u8; KEY_LEN];
        hk.expand(b"ss-subkey", &mut subkey)
            .map_err(|_| EngineError::Crypto("HKDF expand failed".to_string()))?;
        Ok(Self {
            cipher,
            subkey,
            nonce: 0,
        })
    }

    fn next_nonce(&mut self) -> [u8; 12] {
        let mut n = [0u8; 12];
        // Shadowsocks AEAD increments the little-endian 96-bit nonce after each seal/open.
        n[..8].copy_from_slice(&self.nonce.to_le_bytes());
        self.nonce = self.nonce.wrapping_add(1);
        n
    }

    fn seal(&mut self, plaintext: &[u8]) -> Result<Vec<u8>, EngineError> {
        let nonce_bytes = self.next_nonce();
        match self.cipher {
            SsCipher::Aes256Gcm => {
                let cipher = Aes256Gcm::new_from_slice(&self.subkey)
                    .map_err(|e| EngineError::Crypto(e.to_string()))?;
                cipher
                    .encrypt(AesNonce::from_slice(&nonce_bytes), Payload { msg: plaintext, aad: &[] })
                    .map_err(|_| EngineError::Crypto("aes-256-gcm encrypt failed".to_string()))
            }
            SsCipher::ChaCha20Poly1305 => {
                let cipher = ChaCha20Poly1305::new_from_slice(&self.subkey)
                    .map_err(|e| EngineError::Crypto(e.to_string()))?;
                cipher
                    .encrypt(ChaChaNonce::from_slice(&nonce_bytes), Payload { msg: plaintext, aad: &[] })
                    .map_err(|_| EngineError::Crypto("chacha20-poly1305 encrypt failed".to_string()))
            }
        }
    }

    fn open(&mut self, ciphertext: &[u8]) -> Result<Vec<u8>, EngineError> {
        let nonce_bytes = self.next_nonce();
        match self.cipher {
            SsCipher::Aes256Gcm => {
                let cipher = Aes256Gcm::new_from_slice(&self.subkey)
                    .map_err(|e| EngineError::Crypto(e.to_string()))?;
                cipher
                    .decrypt(AesNonce::from_slice(&nonce_bytes), Payload { msg: ciphertext, aad: &[] })
                    .map_err(|_| EngineError::Crypto("aes-256-gcm decrypt failed".to_string()))
            }
            SsCipher::ChaCha20Poly1305 => {
                let cipher = ChaCha20Poly1305::new_from_slice(&self.subkey)
                    .map_err(|e| EngineError::Crypto(e.to_string()))?;
                cipher
                    .decrypt(ChaChaNonce::from_slice(&nonce_bytes), Payload { msg: ciphertext, aad: &[] })
                    .map_err(|_| EngineError::Crypto("chacha20-poly1305 decrypt failed".to_string()))
            }
        }
    }
}

fn evp_bytes_to_key(password: &[u8]) -> [u8; KEY_LEN] {
    let mut out = [0u8; KEY_LEN];
    let mut prev: Vec<u8> = Vec::new();
    let mut offset = 0usize;
    while offset < KEY_LEN {
        let mut hasher = Md5::new();
        hasher.update(&prev);
        hasher.update(password);
        let digest = hasher.finalize();
        let copy = (KEY_LEN - offset).min(digest.len());
        out[offset..offset + copy].copy_from_slice(&digest[..copy]);
        offset += copy;
        prev = digest.to_vec();
    }
    out
}

fn encode_chunk(state: &mut AeadKeyState, data: &[u8]) -> Result<Vec<u8>, EngineError> {
    let len_bytes = (data.len() as u16).to_be_bytes();
    let enc_len = state.seal(&len_bytes)?;
    let enc_payload = state.seal(data)?;
    let mut frame = Vec::with_capacity(enc_len.len() + enc_payload.len());
    frame.extend_from_slice(&enc_len);
    frame.extend_from_slice(&enc_payload);
    Ok(frame)
}

enum ReadState {
    NeedSalt,
    NeedLen { buf: [u8; 2 + TAG_LEN], filled: usize },
    NeedPayload { buf: Vec<u8>, filled: usize },
    Buffered { data: Vec<u8>, pos: usize },
}

/// Duplex AEAD-encrypted Shadowsocks stream wrapping a `TcpStream`.
pub struct ShadowsocksStream {
    inner: TcpStream,
    cipher: SsCipher,
    master_key: [u8; KEY_LEN],
    enc: AeadKeyState,
    dec: Option<AeadKeyState>,
    read_salt_buf: [u8; SALT_LEN],
    read_salt_filled: usize,
    read_state: ReadState,
    write_buf: Vec<u8>,
    write_pos: usize,
}

impl ShadowsocksStream {
    fn new(
        inner: TcpStream,
        cipher: SsCipher,
        master_key: [u8; KEY_LEN],
        send_salt: [u8; SALT_LEN],
        enc: AeadKeyState,
        initial_frame: Vec<u8>,
    ) -> Self {
        let mut write_buf = Vec::with_capacity(SALT_LEN + initial_frame.len());
        write_buf.extend_from_slice(&send_salt);
        write_buf.extend_from_slice(&initial_frame);
        Self {
            inner,
            cipher,
            master_key,
            enc,
            dec: None,
            read_salt_buf: [0u8; SALT_LEN],
            read_salt_filled: 0,
            read_state: ReadState::NeedSalt,
            write_buf,
            write_pos: 0,
        }
    }

    fn flush_write_buf(&mut self, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        while self.write_pos < self.write_buf.len() {
            match Pin::new(&mut self.inner).poll_write(cx, &self.write_buf[self.write_pos..]) {
                Poll::Ready(Ok(0)) => {
                    return Poll::Ready(Err(io::Error::new(
                        io::ErrorKind::WriteZero,
                        "shadowsocks peer closed while writing",
                    )));
                }
                Poll::Ready(Ok(n)) => self.write_pos += n,
                Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
                Poll::Pending => return Poll::Pending,
            }
        }
        self.write_buf.clear();
        self.write_pos = 0;
        Poll::Ready(Ok(()))
    }
}

impl AsyncRead for ShadowsocksStream {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        dst: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let this = &mut *self;
        loop {
            match &mut this.read_state {
                ReadState::Buffered { data, pos } => {
                    let avail = data.len() - *pos;
                    let take = avail.min(dst.remaining());
                    dst.put_slice(&data[*pos..*pos + take]);
                    *pos += take;
                    if *pos >= data.len() {
                        this.read_state = ReadState::NeedLen {
                            buf: [0u8; 2 + TAG_LEN],
                            filled: 0,
                        };
                    }
                    return Poll::Ready(Ok(()));
                }
                ReadState::NeedSalt => {
                    while this.read_salt_filled < SALT_LEN {
                        let mut rb = ReadBuf::new(&mut this.read_salt_buf[this.read_salt_filled..]);
                        match Pin::new(&mut this.inner).poll_read(cx, &mut rb) {
                            Poll::Ready(Ok(())) => {
                                let n = rb.filled().len();
                                if n == 0 {
                                    return if this.read_salt_filled == 0 {
                                        Poll::Ready(Ok(()))
                                    } else {
                                        Poll::Ready(Err(io::Error::new(
                                            io::ErrorKind::UnexpectedEof,
                                            "truncated shadowsocks salt",
                                        )))
                                    };
                                }
                                this.read_salt_filled += n;
                            }
                            Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
                            Poll::Pending => return Poll::Pending,
                        }
                    }
                    let dec = AeadKeyState::new(this.cipher, &this.master_key, &this.read_salt_buf)
                        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
                    this.dec = Some(dec);
                    this.read_state = ReadState::NeedLen {
                        buf: [0u8; 2 + TAG_LEN],
                        filled: 0,
                    };
                }
                ReadState::NeedLen { buf, filled } => {
                    while *filled < buf.len() {
                        let mut rb = ReadBuf::new(&mut buf[*filled..]);
                        match Pin::new(&mut this.inner).poll_read(cx, &mut rb) {
                            Poll::Ready(Ok(())) => {
                                let n = rb.filled().len();
                                if n == 0 {
                                    return if *filled == 0 {
                                        Poll::Ready(Ok(()))
                                    } else {
                                        Poll::Ready(Err(io::Error::new(
                                            io::ErrorKind::UnexpectedEof,
                                            "truncated shadowsocks length",
                                        )))
                                    };
                                }
                                *filled += n;
                            }
                            Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
                            Poll::Pending => return Poll::Pending,
                        }
                    }
                    let Some(dec) = this.dec.as_mut() else {
                        return Poll::Ready(Err(io::Error::new(
                            io::ErrorKind::Other,
                            "missing shadowsocks decrypt state",
                        )));
                    };
                    let len_plain = dec
                        .open(buf)
                        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
                    if len_plain.len() != 2 {
                        return Poll::Ready(Err(io::Error::new(
                            io::ErrorKind::InvalidData,
                            "invalid shadowsocks decoded length",
                        )));
                    }
                    let payload_len = u16::from_be_bytes([len_plain[0], len_plain[1]]) as usize;
                    if payload_len > MAX_CHUNK_SIZE {
                        return Poll::Ready(Err(io::Error::new(
                            io::ErrorKind::InvalidData,
                            "shadowsocks chunk exceeds maximum size",
                        )));
                    }
                    this.read_state = ReadState::NeedPayload {
                        buf: vec![0u8; payload_len + TAG_LEN],
                        filled: 0,
                    };
                }
                ReadState::NeedPayload { buf, filled } => {
                    while *filled < buf.len() {
                        let mut rb = ReadBuf::new(&mut buf[*filled..]);
                        match Pin::new(&mut this.inner).poll_read(cx, &mut rb) {
                            Poll::Ready(Ok(())) => {
                                let n = rb.filled().len();
                                if n == 0 {
                                    return Poll::Ready(Err(io::Error::new(
                                        io::ErrorKind::UnexpectedEof,
                                        "truncated shadowsocks payload",
                                    )));
                                }
                                *filled += n;
                            }
                            Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
                            Poll::Pending => return Poll::Pending,
                        }
                    }
                    let Some(dec) = this.dec.as_mut() else {
                        return Poll::Ready(Err(io::Error::new(
                            io::ErrorKind::Other,
                            "missing shadowsocks decrypt state",
                        )));
                    };
                    let plain = dec
                        .open(buf)
                        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
                    this.read_state = ReadState::Buffered { data: plain, pos: 0 };
                }
            }
        }
    }
}

impl AsyncWrite for ShadowsocksStream {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        if let Poll::Pending = self.flush_write_buf(cx)? {
            return Poll::Pending;
        }
        let take = buf.len().min(MAX_CHUNK_SIZE);
        let frame = encode_chunk(&mut self.enc, &buf[..take])
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
        self.write_buf = frame;
        self.write_pos = 0;
        let _ = self.flush_write_buf(cx)?;
        Poll::Ready(Ok(take))
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        if let Poll::Pending = self.flush_write_buf(cx)? {
            return Poll::Pending;
        }
        Pin::new(&mut self.inner).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        if let Poll::Pending = self.flush_write_buf(cx)? {
            return Poll::Pending;
        }
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}

/// Connects to `target` via a Shadowsocks AEAD server.
pub async fn connect(
    profile: &ServerProfile,
    target: &TargetAddr,
    limit: Duration,
) -> Result<BoxStream, EngineError> {
    let method = profile.method.as_deref().unwrap_or("aes-256-gcm");
    let cipher = SsCipher::parse(method)?;
    let master_key = evp_bytes_to_key(profile.auth.as_bytes());
    let mut salt = [0u8; SALT_LEN];
    rand::thread_rng().fill_bytes(&mut salt);

    let mut enc = AeadKeyState::new(cipher, &master_key, &salt)?;
    let addr_payload = target.encode_socks_style()?;
    let initial_frame = encode_chunk(&mut enc, &addr_payload)?;
    let tcp = connect_tcp(&profile.host, profile.port, limit).await?;

    Ok(Box::new(ShadowsocksStream::new(
        tcp,
        cipher,
        master_key,
        salt,
        enc,
        initial_frame,
    )))
}
