//! Lock-free traffic counters, throughput sampling, and bounded in-memory log ring buffer.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use chrono::Local;
use serde::{Deserialize, Serialize};

const MAX_LOG_ENTRIES: usize = 500;

/// Severity level for engine log entries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LogLevel {
    /// Informational event.
    Info,
    /// Non-fatal warning.
    Warn,
    /// Connection or runtime error.
    Error,
}

/// Structured log line exposed to Linux GUI, CLI, and Android.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogEntry {
    /// Formatted local timestamp (`HH:MM:SS`).
    pub timestamp: String,
    /// Log severity.
    pub level: LogLevel,
    /// Message text.
    pub message: String,
}

/// Point-in-time snapshot serialized across JNI / UI refreshes.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TelemetrySnapshot {
    /// Whether the engine is currently running.
    pub running: bool,
    /// Active backend name (`pure-rust`, `sing-box`, `xray`, or `stopped`).
    pub backend: String,
    /// Total downloaded bytes in the current session.
    pub rx_bytes: u64,
    /// Total uploaded bytes in the current session.
    pub tx_bytes: u64,
    /// Approximate download speed in bytes/sec.
    pub rx_bps: u64,
    /// Approximate upload speed in bytes/sec.
    pub tx_bps: u64,
    /// Currently open proxied/direct TCP connections.
    pub active_connections: usize,
    /// Session uptime in seconds.
    pub uptime_secs: u64,
    /// Count of requests routed directly via bypass rules in this session.
    pub bypass_hits: u64,
    /// Count of requests forwarded through VPN in this session.
    pub proxy_hits: u64,
    /// Active node endpoint selected by `urltest` balancer (when available).
    #[serde(default)]
    pub active_node: Option<String>,
    /// Real end-to-end HTTP 204 round-trip latency in milliseconds (when measured).
    #[serde(default)]
    pub http_rtt_ms: Option<u32>,
}

struct SpeedSample {
    ts_ms: u64,
    rx: u64,
    tx: u64,
}

/// Shared telemetry collector cloned cheaply across async tasks.
#[derive(Clone)]
pub struct Telemetry {
    inner: Arc<TelemetryInner>,
}

struct TelemetryInner {
    running: AtomicBool,
    backend: Mutex<String>,
    started_at_secs: AtomicU64,
    rx_bytes: AtomicU64,
    tx_bytes: AtomicU64,
    last_rx_bps: AtomicU64,
    last_tx_bps: AtomicU64,
    active_connections: AtomicUsize,
    bypass_hits: AtomicU64,
    proxy_hits: AtomicU64,
    active_node: Mutex<Option<String>>,
    http_rtt_ms: AtomicU64,
    last_sample: Mutex<SpeedSample>,
    logs: Mutex<VecDeque<LogEntry>>,
}

impl Default for Telemetry {
    fn default() -> Self {
        Self::new()
    }
}

impl Telemetry {
    /// Creates a fresh stopped telemetry collector.
    pub fn new() -> Self {
        Self {
            inner: Arc::new(TelemetryInner {
                running: AtomicBool::new(false),
                backend: Mutex::new("stopped".to_string()),
                started_at_secs: AtomicU64::new(0),
                rx_bytes: AtomicU64::new(0),
                tx_bytes: AtomicU64::new(0),
                last_rx_bps: AtomicU64::new(0),
                last_tx_bps: AtomicU64::new(0),
                active_connections: AtomicUsize::new(0),
                bypass_hits: AtomicU64::new(0),
                proxy_hits: AtomicU64::new(0),
                active_node: Mutex::new(None),
                http_rtt_ms: AtomicU64::new(0),
                last_sample: Mutex::new(SpeedSample {
                    ts_ms: now_ms(),
                    rx: 0,
                    tx: 0,
                }),
                logs: Mutex::new(VecDeque::with_capacity(MAX_LOG_ENTRIES)),
            }),
        }
    }

    /// Resets session counters and marks the engine as running.
    pub fn mark_started(&self, backend_label: &str) {
        self.inner.running.store(true, Ordering::Release);
        self.inner.started_at_secs.store(now_secs(), Ordering::Release);
        self.inner.rx_bytes.store(0, Ordering::Release);
        self.inner.tx_bytes.store(0, Ordering::Release);
        self.inner.last_rx_bps.store(0, Ordering::Release);
        self.inner.last_tx_bps.store(0, Ordering::Release);
        self.inner.active_connections.store(0, Ordering::Release);
        self.inner.bypass_hits.store(0, Ordering::Release);
        self.inner.proxy_hits.store(0, Ordering::Release);
        self.inner.http_rtt_ms.store(0, Ordering::Release);
        if let Ok(mut n) = self.inner.active_node.lock() {
            *n = None;
        }
        if let Ok(mut b) = self.inner.backend.lock() {
            *b = backend_label.to_string();
        }
        if let Ok(mut s) = self.inner.last_sample.lock() {
            *s = SpeedSample {
                ts_ms: now_ms(),
                rx: 0,
                tx: 0,
            };
        }
        self.info(format!("Движок запущен ({backend_label})"));
    }

    /// Marks the engine as stopped.
    pub fn mark_stopped(&self) {
        self.inner.running.store(false, Ordering::Release);
        self.inner.active_connections.store(0, Ordering::Release);
        self.inner.last_rx_bps.store(0, Ordering::Release);
        self.inner.last_tx_bps.store(0, Ordering::Release);
        self.inner.http_rtt_ms.store(0, Ordering::Release);
        if let Ok(mut n) = self.inner.active_node.lock() {
            *n = None;
        }
        if let Ok(mut b) = self.inner.backend.lock() {
            *b = "stopped".to_string();
        }
        self.info("Соединение остановлено");
    }

    /// Updates active balancer node label and real HTTP 204 RTT reported by `sing-box` Clash API.
    pub fn set_route_health(&self, node: Option<String>, http_rtt_ms: Option<u32>) {
        if let Ok(mut n) = self.inner.active_node.lock() {
            *n = node;
        }
        self.inner
            .http_rtt_ms
            .store(u64::from(http_rtt_ms.unwrap_or(0)), Ordering::Relaxed);
    }

    /// Adds downloaded bytes.
    pub fn add_rx(&self, bytes: u64) {
        self.inner.rx_bytes.fetch_add(bytes, Ordering::Relaxed);
    }

    /// Adds uploaded bytes.
    pub fn add_tx(&self, bytes: u64) {
        self.inner.tx_bytes.fetch_add(bytes, Ordering::Relaxed);
    }

    /// Increments the active connection counter.
    pub fn inc_conn(&self) {
        self.inner.active_connections.fetch_add(1, Ordering::Relaxed);
    }

    /// Decrements the active connection counter.
    pub fn dec_conn(&self) {
        self.inner.active_connections.fetch_sub(1, Ordering::Relaxed);
    }

    /// Records a direct bypass routing decision.
    pub fn record_bypass(&self) {
        self.inner.bypass_hits.fetch_add(1, Ordering::Relaxed);
    }

    /// Records a proxied VPN routing decision.
    pub fn record_proxy(&self) {
        self.inner.proxy_hits.fetch_add(1, Ordering::Relaxed);
    }

    /// Appends an informational log entry.
    pub fn info(&self, message: impl Into<String>) {
        self.push_log(LogLevel::Info, message.into());
    }

    /// Appends a warning log entry.
    pub fn warn(&self, message: impl Into<String>) {
        self.push_log(LogLevel::Warn, message.into());
    }

    /// Appends an error log entry.
    pub fn error(&self, message: impl Into<String>) {
        self.push_log(LogLevel::Error, message.into());
    }

    /// Pushes a structured log entry, dropping the oldest entry when full.
    pub fn push_log(&self, level: LogLevel, message: String) {
        let entry = LogEntry {
            timestamp: Local::now().format("%H:%M:%S").to_string(),
            level,
            message,
        };
        if let Ok(mut logs) = self.inner.logs.lock() {
            if logs.len() >= MAX_LOG_ENTRIES {
                logs.pop_front();
            }
            logs.push_back(entry);
        }
    }

    /// Returns a point-in-time snapshot including smoothed speed calculation.
    pub fn snapshot(&self) -> TelemetrySnapshot {
        let running = self.inner.running.load(Ordering::Acquire);
        let rx = self.inner.rx_bytes.load(Ordering::Relaxed);
        let tx = self.inner.tx_bytes.load(Ordering::Relaxed);
        let now = now_ms();

        let (rx_bps, tx_bps) = if !running {
            (0, 0)
        } else if let Ok(mut sample) = self.inner.last_sample.lock() {
            let dt = now.saturating_sub(sample.ts_ms);
            if dt >= 400 {
                let rx_rate = rx.saturating_sub(sample.rx).saturating_mul(1000) / dt;
                let tx_rate = tx.saturating_sub(sample.tx).saturating_mul(1000) / dt;
                sample.ts_ms = now;
                sample.rx = rx;
                sample.tx = tx;
                self.inner.last_rx_bps.store(rx_rate, Ordering::Relaxed);
                self.inner.last_tx_bps.store(tx_rate, Ordering::Relaxed);
                (rx_rate, tx_rate)
            } else {
                // Return cached rate between samples so UI never flickers to 0 B/s on fast redraws.
                (
                    self.inner.last_rx_bps.load(Ordering::Relaxed),
                    self.inner.last_tx_bps.load(Ordering::Relaxed),
                )
            }
        } else {
            (0, 0)
        };

        let started = self.inner.started_at_secs.load(Ordering::Acquire);
        let uptime_secs = if running && started > 0 {
            now_secs().saturating_sub(started)
        } else {
            0
        };

        let backend = self
            .inner
            .backend
            .lock()
            .map(|b| b.clone())
            .unwrap_or_else(|_| "unknown".to_string());

        let active_node = self
            .inner
            .active_node
            .lock()
            .ok()
            .and_then(|n| n.clone());
        let rtt_raw = self.inner.http_rtt_ms.load(Ordering::Relaxed);
        let http_rtt_ms = u32::try_from(rtt_raw).ok().filter(|v| *v > 0);

        TelemetrySnapshot {
            running,
            backend,
            rx_bytes: rx,
            tx_bytes: tx,
            rx_bps,
            tx_bps,
            active_connections: self.inner.active_connections.load(Ordering::Relaxed),
            uptime_secs,
            bypass_hits: self.inner.bypass_hits.load(Ordering::Relaxed),
            proxy_hits: self.inner.proxy_hits.load(Ordering::Relaxed),
            active_node,
            http_rtt_ms,
        }
    }

    /// Returns a copy of all buffered log entries in chronological order.
    pub fn logs(&self) -> Vec<LogEntry> {
        self.inner
            .logs
            .lock()
            .map(|q| q.iter().cloned().collect())
            .unwrap_or_default()
    }

    /// Clears all buffered log entries.
    pub fn clear_logs(&self) {
        if let Ok(mut logs) = self.inner.logs.lock() {
            logs.clear();
        }
    }
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
        .unwrap_or(0)
}
