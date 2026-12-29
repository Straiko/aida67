//! Concurrent TCP latency probes using Tokio `JoinSet` and bounded concurrency.

use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio::net::TcpStream;
use tokio::sync::Semaphore;
use tokio::task::JoinSet;
use tokio::time::timeout;

use crate::models::ServerProfile;

/// Default maximum concurrent probes to avoid exhausting mobile file descriptors.
pub const MAX_CONCURRENT_PINGS: usize = 16;

/// Measures TCP handshake latency to `host:port` within `limit`.
pub async fn ping_single_tcp(host: &str, port: u16, limit: Duration) -> Option<u32> {
    let target = format!("{host}:{port}");
    let start = Instant::now();
    let result = timeout(limit, TcpStream::connect(target)).await;
    match result {
        Ok(Ok(_stream)) => {
            let ms = start.elapsed().as_millis();
            Some(u32::try_from(ms).unwrap_or(u32::MAX))
        }
        _ => None,
    }
}

/// Probes all profiles in parallel and updates each profile's `last_ping_ms` in place.
/// Returns the number of reachable profiles.
pub async fn ping_profiles(profiles: &mut [ServerProfile], limit: Duration) -> usize {
    let semaphore = Arc::new(Semaphore::new(MAX_CONCURRENT_PINGS));
    let mut set = JoinSet::new();

    for (idx, profile) in profiles.iter().enumerate() {
        let mut endpoints = vec![(profile.host.clone(), profile.port)];
        for extra in profile.balancer_nodes.iter().take(4) {
            endpoints.push((extra.host.clone(), extra.port));
        }
        let sem = Arc::clone(&semaphore);
        set.spawn(async move {
            let Ok(_permit) = sem.acquire_owned().await else {
                return (idx, None);
            };
            let mut best: Option<u32> = None;
            for (host, port) in endpoints {
                if let Some(ms) = ping_single_tcp(&host, port, limit).await {
                    best = Some(match best {
                        Some(cur) => cur.min(ms),
                        None => ms,
                    });
                }
            }
            (idx, best)
        });
    }

    let mut reachable = 0usize;
    while let Some(res) = set.join_next().await {
        if let Ok((idx, latency)) = res {
            if let Some(slot) = profiles.get_mut(idx) {
                slot.last_ping_ms = latency;
                if latency.is_some() {
                    reachable += 1;
                }
            }
        }
    }
    reachable
}

/// Returns the ID of the reachable profile with the lowest measured ping.
pub fn pick_fastest(profiles: &[ServerProfile]) -> Option<String> {
    profiles
        .iter()
        .filter_map(|p| p.last_ping_ms.map(|ms| (ms, p.id.as_str())))
        .min_by_key(|(ms, _)| *ms)
        .map(|(_, id)| id.to_string())
}

#[cfg(test)]
mod tests {
    use tokio::net::TcpListener;

    use super::*;
    use crate::models::{Protocol, Security, Transport};

    fn make_profile(id: &str, host: &str, port: u16, ping: Option<u32>) -> ServerProfile {
        ServerProfile {
            id: id.to_string(),
            name: id.to_string(),
            protocol: Protocol::Vless,
            host: host.to_string(),
            port,
            auth: "uuid".to_string(),
            method: None,
            security: Security::None,
            sni: None,
            pbk: None,
            sid: None,
            fp: None,
            flow: None,
            transport: Transport::Tcp,
            path: None,
            host_header: None,
            alpn: Vec::new(),
            allow_insecure: false,
            raw_uri: "vless://uuid@127.0.0.1:1#test".to_string(),
            subtitle: None,
            country_code: None,
            balancer_nodes: Vec::new(),
            last_ping_ms: ping,
            subscription_id: None,
        }
    }

    #[tokio::test]
    async fn tcp_ping_succeeds_against_local_listener() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let latency = ping_single_tcp("127.0.0.1", port, Duration::from_secs(1)).await;
        assert!(latency.is_some());
    }

    #[test]
    fn pick_fastest_selects_lowest_reachable_profile() {
        let profiles = vec![
            make_profile("slow", "1.1.1.1", 443, Some(140)),
            make_profile("offline", "1.1.1.2", 443, None),
            make_profile("fast", "1.1.1.3", 443, Some(22)),
        ];
        assert_eq!(pick_fastest(&profiles).as_deref(), Some("fast"));
    }
}
