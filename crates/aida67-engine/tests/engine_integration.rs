use aida67_core::{
    parse_profile_uri, BypassConfig, EnginePreference, RoutingMode,
};
use aida67_engine::{
    generate_singbox_config, generate_singbox_config_with_api, generate_xray_config, AidaEngine,
    EngineConfig,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

async fn spawn_echo_server() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((mut sock, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut buf = [0u8; 1024];
                while let Ok(n) = sock.read(&mut buf).await {
                    if n == 0 {
                        break;
                    }
                    if sock.write_all(&buf[..n]).await.is_err() {
                        break;
                    }
                }
            });
        }
    });
    port
}

#[tokio::test]
async fn local_socks5_and_http_connect_relay_echo_and_count_bytes() {
    let echo_port = spawn_echo_server().await;
    let profile = parse_profile_uri("socks5://127.0.0.1:1#dummy", None).unwrap();

    let engine = AidaEngine::new();
    let (socks_addr, http_addr, _backend) = engine
        .start(EngineConfig {
            profile,
            routing_mode: RoutingMode::Direct,
            bypass: BypassConfig::default(),
            preference: EnginePreference::NativeRust,
            socks_port: 0,
            http_port: 0,
            tun_enabled: false,
            tun_fd: None,
            protect_fn: None,
        })
        .await
        .unwrap();

    // Verify SOCKS5 tunnel to localhost echo server.
    let mut s = TcpStream::connect(socks_addr).await.unwrap();
    s.write_all(&[0x05, 0x01, 0x00]).await.unwrap();
    let mut greet = [0u8; 2];
    s.read_exact(&mut greet).await.unwrap();
    assert_eq!(greet, [0x05, 0x00]);

    let mut req = vec![0x05, 0x01, 0x00, 0x01, 127, 0, 0, 1];
    req.extend_from_slice(&echo_port.to_be_bytes());
    s.write_all(&req).await.unwrap();
    let mut rep = [0u8; 10];
    s.read_exact(&mut rep).await.unwrap();
    assert_eq!(rep[1], 0x00);

    let msg = b"aida67-socks5-ok";
    s.write_all(msg).await.unwrap();
    let mut echoed = vec![0u8; msg.len()];
    s.read_exact(&mut echoed).await.unwrap();
    assert_eq!(&echoed, msg);
    drop(s);

    // Verify HTTP CONNECT tunnel to localhost echo server.
    let mut h = TcpStream::connect(http_addr).await.unwrap();
    let connect_req = format!("CONNECT 127.0.0.1:{echo_port} HTTP/1.1\r\nHost: 127.0.0.1:{echo_port}\r\n\r\n");
    h.write_all(connect_req.as_bytes()).await.unwrap();
    let mut hdr = [0u8; 39];
    h.read_exact(&mut hdr).await.unwrap();
    assert!(std::str::from_utf8(&hdr).unwrap().contains("200 Connection Established"));

    let http_msg = b"aida67-http-ok";
    h.write_all(http_msg).await.unwrap();
    let mut http_echo = vec![0u8; http_msg.len()];
    h.read_exact(&mut http_echo).await.unwrap();
    assert_eq!(&http_echo, http_msg);
    drop(h);

    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    let snap = engine.snapshot();
    assert!(snap.tx_bytes >= (msg.len() + http_msg.len()) as u64);
    assert!(snap.rx_bytes >= (msg.len() + http_msg.len()) as u64);
    assert!(snap.bypass_hits >= 2);

    engine.stop().await;
    assert!(!engine.snapshot().running);
}

#[test]
fn singbox_and_xray_configs_include_reality_and_gosuslugi_bypass() {
    let uri = "vless://11111111-2222-3333-4444-555555555555@de.example.com:443?security=reality&sni=www.cloudflare.com&fp=chrome&pbk=AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA&sid=deadbeef&flow=xtls-rprx-vision#DE";
    let profile = parse_profile_uri(uri, None).unwrap();
    let mut bypass = BypassConfig::default();
    bypass.excluded_linux_apps.insert("chromium".to_string());

    let sb = generate_singbox_config(&profile, RoutingMode::SmartBypass, &bypass, 10867, 10868, false).unwrap();
    let sb_text = sb.to_string();
    assert!(sb_text.contains("gosuslugi.ru"));
    assert!(sb_text.contains("sberbank.ru"));
    assert!(sb_text.contains("chromium"));
    assert!(sb_text.contains("AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"));
    assert!(sb_text.contains("xtls-rprx-vision"));

    let sb_tun = generate_singbox_config_with_api(
        &profile,
        RoutingMode::SmartBypass,
        &bypass,
        10867,
        10868,
        true,
        Some(19090),
    )
    .unwrap();
    let sb_tun_text = sb_tun.to_string();
    assert!(sb_tun_text.contains("\"type\":\"tun\""));
    assert!(sb_tun_text.contains("aida67-tun"));
    assert!(sb_tun_text.contains("\"mtu\":1500"));
    assert!(sb_tun_text.contains("\"dns_mode\":\"disabled\""));
    assert!(sb_tun_text.contains("\"stack\":\"mixed\""));
    assert!(sb_tun_text.contains("clash_api"));
    assert!(sb_tun_text.contains("hijack-dns"));
    assert!(sb_tun_text.contains("\"network\":\"udp\""));
    assert!(sb_tun_text.contains("\"port\":443"));
    assert!(sb_tun_text.contains("\"action\":\"reject\""));
    assert!(sb_tun_text.contains("\"HTTPS\",\"SVCB\",\"AAAA\""));
    assert!(sb_tun_text.contains("\"action\":\"predefined\""));
    assert!(sb_tun_text.contains("\"timeout\":\"150ms\""));

    let sb_direct = generate_singbox_config(
        &profile,
        RoutingMode::Direct,
        &bypass,
        10867,
        10868,
        true,
    )
    .unwrap();
    assert!(!sb_direct.to_string().contains("\"action\":\"reject\""));

    // Validate generated configs against the installed sing-box binary when present.
    if let Some(bin) = aida67_engine::find_external_binary(aida67_engine::ExternalBackendKind::SingBox) {
        for (label, cfg) in [("proxy", &sb), ("tun", &sb_tun)] {
            let tmp = std::env::temp_dir().join(format!("aida67-check-{label}-{}.json", std::process::id()));
            std::fs::write(&tmp, serde_json::to_vec_pretty(cfg).unwrap()).unwrap();
            let out = std::process::Command::new(&bin)
                .args(["check", "-c"])
                .arg(&tmp)
                .output()
                .unwrap();
            let _ = std::fs::remove_file(&tmp);
            assert!(
                out.status.success(),
                "sing-box check ({label}) failed: {}",
                String::from_utf8_lossy(&out.stderr)
            );
        }
    }

    let xr = generate_xray_config(&profile, RoutingMode::SmartBypass, &bypass, 10867, 10868).unwrap();
    let xr_text = xr.to_string();
    assert!(xr_text.contains("domain:gosuslugi.ru"));
    assert!(xr_text.contains("realitySettings"));
}

#[test]
fn singbox_multi_node_location_generates_urltest_group() {
    let uri1 = "vless://11111111-2222-3333-4444-555555555555@pl1.example.com:443?security=reality&sni=www.cloudflare.com&pbk=PK1&sid=01#PL";
    let uri2 = "vless://11111111-2222-3333-4444-555555555555@pl2.example.com:443?security=reality&sni=www.cloudflare.com&pbk=PK2&sid=02#PL";
    let mut primary = parse_profile_uri(uri1, None).unwrap();
    primary.balancer_nodes.push(parse_profile_uri(uri2, None).unwrap());

    let sb = generate_singbox_config(&primary, RoutingMode::SmartBypass, &BypassConfig::default(), 10867, 10868, false).unwrap();
    let text = sb.to_string();
    assert!(text.contains("\"type\":\"urltest\""));
    assert!(text.contains("\"interval\":\"5m\""));
    assert!(text.contains("\"tolerance\":150"));
    assert!(text.contains("\"interrupt_exist_connections\":true"));
    assert!(text.contains("node-0"));
    assert!(text.contains("node-1"));
}

#[test]
fn strip_ansi_removes_terminal_color_codes() {
    let raw = "\u{1b}[31mFATAL\u{1b}[0m[0000] TUNSETIFF: device or resource busy";
    assert_eq!(
        aida67_engine::strip_ansi(raw),
        "FATAL[0000] TUNSETIFF: device or resource busy"
    );
}
