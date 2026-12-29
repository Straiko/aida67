//! JNI bridge exposing AIDA67 core logic and proxy engine to Android (`io.straiko.aida67.NativeBridge`).

use std::collections::BTreeSet;
use std::ffi::CString;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::Duration;

use aida67_core::{
    encode_share_url, fetch_subscription, import_any, load_state, pick_fastest, ping_profiles,
    save_state, AppState, BypassCategoryId, ImportOutcome, RoutingMode, SharePayload,
};
use aida67_engine::{AidaEngine, EngineConfig};
use jni::objects::{JClass, JString};
use jni::sys::{jboolean, jint, jstring};
use jni::JNIEnv;
use serde::Serialize;
use serde_json::json;
use tokio::runtime::Runtime;

type HevMainFromStrFn = unsafe extern "C" fn(*const u8, u32, libc::c_int) -> libc::c_int;
type HevQuitFn = unsafe extern "C" fn();

struct HevTunnelSession {
    running: Arc<AtomicBool>,
    quit_fn: HevQuitFn,
    join_handle: Option<JoinHandle<()>>,
}

struct BridgeContext {
    rt: Runtime,
    config_dir: PathBuf,
    native_lib_dir: PathBuf,
    state: Mutex<AppState>,
    engine: Arc<AidaEngine>,
    hev_tunnel: Mutex<Option<HevTunnelSession>>,
}

static CTX: OnceLock<BridgeContext> = OnceLock::new();

#[derive(Serialize)]
struct Envelope<T: Serialize> {
    ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    data: Option<T>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

fn ok_json<T: Serialize>(data: T) -> String {
    serde_json::to_string(&Envelope {
        ok: true,
        data: Some(data),
        error: None,
    })
    .unwrap_or_else(|e| format!("{{\"ok\":false,\"error\":\"{e}\"}}"))
}

fn err_json(msg: impl Into<String>) -> String {
    serde_json::to_string(&Envelope::<serde_json::Value> {
        ok: false,
        data: None,
        error: Some(msg.into()),
    })
    .unwrap_or_else(|_| "{\"ok\":false,\"error\":\"serialization error\"}".to_string())
}

fn to_jstring(env: &mut JNIEnv, text: &str) -> jstring {
    match env.new_string(text) {
        Ok(s) => s.into_raw(),
        Err(_) => std::ptr::null_mut(),
    }
}

fn read_jstring(env: &mut JNIEnv, s: &JString) -> Result<String, String> {
    env.get_string(s)
        .map(|js| js.into())
        .map_err(|e| format!("invalid java string: {e}"))
}

fn ctx() -> Result<&'static BridgeContext, String> {
    CTX.get()
        .ok_or_else(|| "NativeBridge не инициализирован".to_string())
}

fn persist(context: &BridgeContext, state: &AppState) -> Result<(), String> {
    save_state(&context.config_dir, state).map_err(|e| e.to_string())
}

/// Initializes the Rust Tokio runtime, configures writable `TMPDIR` and `AIDA67_NATIVE_LIB_DIR`,
/// and loads persisted state from Android `filesDir`.
#[no_mangle]
pub extern "system" fn Java_io_straiko_aida67_NativeBridge_nativeInit(
    mut env: JNIEnv,
    _class: JClass,
    config_dir: JString,
    native_lib_dir: JString,
) -> jstring {
    let dir_str = match read_jstring(&mut env, &config_dir) {
        Ok(s) => s,
        Err(e) => return to_jstring(&mut env, &err_json(e)),
    };
    let lib_dir_str = read_jstring(&mut env, &native_lib_dir).unwrap_or_default();

    // Android has no writable /tmp; point TMPDIR to app filesDir so sing-box temp configs succeed.
    std::env::set_var("TMPDIR", &dir_str);
    if !lib_dir_str.is_empty() {
        std::env::set_var("AIDA67_NATIVE_LIB_DIR", &lib_dir_str);
    }

    if let Some(existing) = CTX.get() {
        let state = existing.state.lock().map(|s| s.clone()).unwrap_or_default();
        return to_jstring(&mut env, &ok_json(state));
    }

    let path = PathBuf::from(&dir_str);
    let mut loaded = load_state(&path).unwrap_or_default();
    if loaded.local_socks_port == 10808 && loaded.local_http_port == 10809 {
        loaded.local_socks_port = aida67_core::models::DEFAULT_SOCKS_PORT;
        loaded.local_http_port = aida67_core::models::DEFAULT_HTTP_PORT;
        let _ = save_state(&path, &loaded);
    }

    let rt = match tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
    {
        Ok(r) => r,
        Err(e) => return to_jstring(&mut env, &err_json(format!("runtime error: {e}"))),
    };

    let _ = CTX.set(BridgeContext {
        rt,
        config_dir: path,
        native_lib_dir: PathBuf::from(lib_dir_str),
        state: Mutex::new(loaded.clone()),
        engine: Arc::new(AidaEngine::new()),
        hev_tunnel: Mutex::new(None),
    });

    to_jstring(&mut env, &ok_json(loaded))
}

/// Returns the full serialized [`AppState`].
#[no_mangle]
pub extern "system" fn Java_io_straiko_aida67_NativeBridge_nativeGetState(
    mut env: JNIEnv,
    _class: JClass,
) -> jstring {
    let out = match ctx() {
        Ok(c) => match c.state.lock() {
            Ok(st) => ok_json(st.clone()),
            Err(_) => err_json("state lock poisoned"),
        },
        Err(e) => err_json(e),
    };
    to_jstring(&mut env, &out)
}

/// Imports a subscription URL, `aida67://` deep link, or single server URI.
#[no_mangle]
pub extern "system" fn Java_io_straiko_aida67_NativeBridge_nativeImport(
    mut env: JNIEnv,
    _class: JClass,
    input: JString,
) -> jstring {
    let raw = match read_jstring(&mut env, &input) {
        Ok(s) => s,
        Err(e) => return to_jstring(&mut env, &err_json(e)),
    };
    let out = (|| {
        let c = ctx()?;
        let outcome = c.rt.block_on(import_any(&raw)).map_err(|e| e.to_string())?;
        let mut st = c.state.lock().map_err(|_| "state lock poisoned".to_string())?;
        let message = match outcome {
            ImportOutcome::Subscription {
                subscription,
                profiles,
            } => {
                let msg = format!("Подписка добавлена: {} ({} серверов)", subscription.title, profiles.len());
                st.upsert_subscription(subscription, profiles);
                msg
            }
            ImportOutcome::Profile(profile) => {
                let msg = format!("Сервер добавлен: {}", profile.name);
                st.add_standalone_profile(profile);
                msg
            }
        };
        persist(c, &st)?;
        Ok::<serde_json::Value, String>(json!({ "message": message, "state": st.clone() }))
    })();
    let json = match out {
        Ok(val) => ok_json(val),
        Err(e) => err_json(e),
    };
    to_jstring(&mut env, &json)
}

/// Refreshes an existing subscription by ID.
#[no_mangle]
pub extern "system" fn Java_io_straiko_aida67_NativeBridge_nativeRefreshSubscription(
    mut env: JNIEnv,
    _class: JClass,
    sub_id: JString,
) -> jstring {
    let id = match read_jstring(&mut env, &sub_id) {
        Ok(s) => s,
        Err(e) => return to_jstring(&mut env, &err_json(e)),
    };
    let out = (|| {
        let c = ctx()?;
        let (url, title) = {
            let st = c.state.lock().map_err(|_| "state lock poisoned".to_string())?;
            let sub = st
                .subscriptions
                .iter()
                .find(|s| s.id == id)
                .ok_or_else(|| "Подписка не найдена".to_string())?;
            (sub.url.clone(), sub.title.clone())
        };
        let (updated_sub, profiles) = c
            .rt
            .block_on(fetch_subscription(&url, Some(&id), Some(&title)))
            .map_err(|e| e.to_string())?;
        let mut st = c.state.lock().map_err(|_| "state lock poisoned".to_string())?;
        st.upsert_subscription(updated_sub, profiles);
        persist(c, &st)?;
        Ok::<AppState, String>(st.clone())
    })();
    let json = match out {
        Ok(st) => ok_json(st),
        Err(e) => err_json(e),
    };
    to_jstring(&mut env, &json)
}

/// Deletes a subscription and its child profiles.
#[no_mangle]
pub extern "system" fn Java_io_straiko_aida67_NativeBridge_nativeDeleteSubscription(
    mut env: JNIEnv,
    _class: JClass,
    sub_id: JString,
) -> jstring {
    let id = match read_jstring(&mut env, &sub_id) {
        Ok(s) => s,
        Err(e) => return to_jstring(&mut env, &err_json(e)),
    };
    let out = (|| {
        let c = ctx()?;
        let mut st = c.state.lock().map_err(|_| "state lock poisoned".to_string())?;
        st.remove_subscription(&id);
        persist(c, &st)?;
        Ok::<AppState, String>(st.clone())
    })();
    let json = match out {
        Ok(st) => ok_json(st),
        Err(e) => err_json(e),
    };
    to_jstring(&mut env, &json)
}

/// Selects the active server profile.
#[no_mangle]
pub extern "system" fn Java_io_straiko_aida67_NativeBridge_nativeSelectProfile(
    mut env: JNIEnv,
    _class: JClass,
    profile_id: JString,
) -> jstring {
    let id = match read_jstring(&mut env, &profile_id) {
        Ok(s) => s,
        Err(e) => return to_jstring(&mut env, &err_json(e)),
    };
    let out = (|| {
        let c = ctx()?;
        let mut st = c.state.lock().map_err(|_| "state lock poisoned".to_string())?;
        st.active_profile_id = Some(id);
        persist(c, &st)?;
        Ok::<AppState, String>(st.clone())
    })();
    let json = match out {
        Ok(st) => ok_json(st),
        Err(e) => err_json(e),
    };
    to_jstring(&mut env, &json)
}

/// Pings all servers concurrently and returns updated state.
#[no_mangle]
pub extern "system" fn Java_io_straiko_aida67_NativeBridge_nativePingAll(
    mut env: JNIEnv,
    _class: JClass,
) -> jstring {
    let out = (|| {
        let c = ctx()?;
        let mut profiles = {
            let st = c.state.lock().map_err(|_| "state lock poisoned".to_string())?;
            st.profiles.clone()
        };
        let reachable = c
            .rt
            .block_on(ping_profiles(&mut profiles, Duration::from_secs(3)));
        let mut st = c.state.lock().map_err(|_| "state lock poisoned".to_string())?;
        st.profiles = profiles;
        persist(c, &st)?;
        Ok::<serde_json::Value, String>(json!({ "reachable": reachable, "state": st.clone() }))
    })();
    let json = match out {
        Ok(v) => ok_json(v),
        Err(e) => err_json(e),
    };
    to_jstring(&mut env, &json)
}

/// Picks the fastest reachable profile and makes it active.
#[no_mangle]
pub extern "system" fn Java_io_straiko_aida67_NativeBridge_nativePickFastest(
    mut env: JNIEnv,
    _class: JClass,
) -> jstring {
    let out = (|| {
        let c = ctx()?;
        let mut st = c.state.lock().map_err(|_| "state lock poisoned".to_string())?;
        let fastest = pick_fastest(&st.profiles)
            .ok_or_else(|| "Сначала выполните пинг серверов".to_string())?;
        st.active_profile_id = Some(fastest);
        persist(c, &st)?;
        Ok::<AppState, String>(st.clone())
    })();
    let json = match out {
        Ok(st) => ok_json(st),
        Err(e) => err_json(e),
    };
    to_jstring(&mut env, &json)
}

/// Generates a GitHub Pages share URL (`https://straiko.github.io/aida67/#share=...`).
#[no_mangle]
pub extern "system" fn Java_io_straiko_aida67_NativeBridge_nativeGenerateShareLink(
    mut env: JNIEnv,
    _class: JClass,
    target_id: JString,
) -> jstring {
    let id = read_jstring(&mut env, &target_id).unwrap_or_default();
    let out = (|| {
        let c = ctx()?;
        let st = c.state.lock().map_err(|_| "state lock poisoned".to_string())?;
        let payload = if !id.is_empty() {
            if let Some(sub) = st.subscriptions.iter().find(|s| s.id == id) {
                SharePayload::subscription(&sub.title, &sub.url)
            } else if let Some(p) = st.profiles.iter().find(|x| x.id == id) {
                SharePayload::profile_uri(&p.name, &p.raw_uri)
            } else {
                return Err("Подписка не найдена".to_string());
            }
        } else if let Some(active) = st.active_profile() {
            if let Some(sub_id) = active.subscription_id.as_deref() {
                if let Some(sub) = st.subscriptions.iter().find(|s| s.id == sub_id) {
                    SharePayload::subscription(&sub.title, &sub.url)
                } else {
                    SharePayload::profile_uri(&active.name, &active.raw_uri)
                }
            } else {
                SharePayload::profile_uri(&active.name, &active.raw_uri)
            }
        } else if let Some(first) = st.subscriptions.first() {
            SharePayload::subscription(&first.title, &first.url)
        } else {
            return Err("Добавьте подписку или сервер, чтобы поделиться".to_string());
        };
        encode_share_url(&payload).map_err(|e| e.to_string())
    })();
    let json = match out {
        Ok(url) => ok_json(url),
        Err(e) => err_json(e),
    };
    to_jstring(&mut env, &json)
}

/// Switches routing mode (`smart_bypass`, `global`, `direct`).
#[no_mangle]
pub extern "system" fn Java_io_straiko_aida67_NativeBridge_nativeSetRoutingMode(
    mut env: JNIEnv,
    _class: JClass,
    mode: JString,
) -> jstring {
    let raw = match read_jstring(&mut env, &mode) {
        Ok(s) => s,
        Err(e) => return to_jstring(&mut env, &err_json(e)),
    };
    let out = (|| {
        let c = ctx()?;
        let mut st = c.state.lock().map_err(|_| "state lock poisoned".to_string())?;
        st.routing_mode = match raw.as_str() {
            "global" => RoutingMode::Global,
            "direct" => RoutingMode::Direct,
            _ => RoutingMode::SmartBypass,
        };
        persist(c, &st)?;
        Ok::<AppState, String>(st.clone())
    })();
    let json = match out {
        Ok(st) => ok_json(st),
        Err(e) => err_json(e),
    };
    to_jstring(&mut env, &json)
}

/// Toggles the master Russian auto-bypass flag.
#[no_mangle]
pub extern "system" fn Java_io_straiko_aida67_NativeBridge_nativeSetSmartRuBypass(
    mut env: JNIEnv,
    _class: JClass,
    enabled: jboolean,
) -> jstring {
    let out = (|| {
        let c = ctx()?;
        let mut st = c.state.lock().map_err(|_| "state lock poisoned".to_string())?;
        st.bypass_config.smart_ru_enabled = enabled != 0;
        persist(c, &st)?;
        Ok::<AppState, String>(st.clone())
    })();
    let json = match out {
        Ok(st) => ok_json(st),
        Err(e) => err_json(e),
    };
    to_jstring(&mut env, &json)
}

/// Toggles one built-in bypass category (`gov`, `banks`, `marketplaces`, `telecom`, `lan`).
#[no_mangle]
pub extern "system" fn Java_io_straiko_aida67_NativeBridge_nativeSetBypassCategory(
    mut env: JNIEnv,
    _class: JClass,
    category: JString,
    enabled: jboolean,
) -> jstring {
    let cat_str = match read_jstring(&mut env, &category) {
        Ok(s) => s,
        Err(e) => return to_jstring(&mut env, &err_json(e)),
    };
    let out = (|| {
        let cat = BypassCategoryId::parse(&cat_str)
            .ok_or_else(|| format!("Неизвестная категория: {cat_str}"))?;
        let c = ctx()?;
        let mut st = c.state.lock().map_err(|_| "state lock poisoned".to_string())?;
        st.bypass_config.set_category(cat, enabled != 0);
        persist(c, &st)?;
        Ok::<AppState, String>(st.clone())
    })();
    let json = match out {
        Ok(st) => ok_json(st),
        Err(e) => err_json(e),
    };
    to_jstring(&mut env, &json)
}

/// Replaces the Android excluded apps set (`JSON array of package names`).
#[no_mangle]
pub extern "system" fn Java_io_straiko_aida67_NativeBridge_nativeSetExcludedApps(
    mut env: JNIEnv,
    _class: JClass,
    packages_json: JString,
) -> jstring {
    let raw = match read_jstring(&mut env, &packages_json) {
        Ok(s) => s,
        Err(e) => return to_jstring(&mut env, &err_json(e)),
    };
    let out = (|| {
        let list: Vec<String> = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
        let c = ctx()?;
        let mut st = c.state.lock().map_err(|_| "state lock poisoned".to_string())?;
        st.bypass_config.excluded_apps = list.into_iter().collect::<BTreeSet<_>>();
        persist(c, &st)?;
        Ok::<AppState, String>(st.clone())
    })();
    let json = match out {
        Ok(st) => ok_json(st),
        Err(e) => err_json(e),
    };
    to_jstring(&mut env, &json)
}

/// Adds a custom bypass domain suffix.
#[no_mangle]
pub extern "system" fn Java_io_straiko_aida67_NativeBridge_nativeAddCustomDomain(
    mut env: JNIEnv,
    _class: JClass,
    domain: JString,
) -> jstring {
    let raw = match read_jstring(&mut env, &domain) {
        Ok(s) => s,
        Err(e) => return to_jstring(&mut env, &err_json(e)),
    };
    let out = (|| {
        let trimmed = raw.trim().to_string();
        if trimmed.is_empty() {
            return Err("Пустой домен".to_string());
        }
        let c = ctx()?;
        let mut st = c.state.lock().map_err(|_| "state lock poisoned".to_string())?;
        if !st.bypass_config.custom_bypass_domains.contains(&trimmed) {
            st.bypass_config.custom_bypass_domains.push(trimmed);
        }
        persist(c, &st)?;
        Ok::<AppState, String>(st.clone())
    })();
    let json = match out {
        Ok(st) => ok_json(st),
        Err(e) => err_json(e),
    };
    to_jstring(&mut env, &json)
}

fn stop_hev_tunnel(c: &BridgeContext) {
    let session_opt = c.hev_tunnel.lock().ok().and_then(|mut g| g.take());
    if let Some(mut session) = session_opt {
        if session.running.load(Ordering::Acquire) {
            unsafe { (session.quit_fn)() };
        }
        if let Some(h) = session.join_handle.take() {
            let _ = h.join();
        }
    }
}

fn start_hev_tunnel(c: &BridgeContext, tun_fd: i32, socks_port: u16) -> Result<(), String> {
    let so_path = c.native_lib_dir.join("libhev-socks5-tunnel.so");
    let c_path = CString::new(so_path.to_string_lossy().as_bytes())
        .map_err(|_| "Некорректный путь к libhev-socks5-tunnel.so".to_string())?;

    let (main_fn, quit_fn): (HevMainFromStrFn, HevQuitFn) = unsafe {
        let handle = libc::dlopen(c_path.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL);
        if handle.is_null() {
            return Err(format!("Не найден модуль TUN ({})", so_path.display()));
        }
        // SAFETY: `libhev-socks5-tunnel.so` is bundled from heiher/hev-socks5-tunnel and exports
        // `hev_socks5_tunnel_main_from_str(const uint8_t*, uint32_t, int)` and
        // `hev_socks5_tunnel_quit(void)`.
        let m_ptr = libc::dlsym(handle, c"hev_socks5_tunnel_main_from_str".as_ptr());
        let q_ptr = libc::dlsym(handle, c"hev_socks5_tunnel_quit".as_ptr());
        if m_ptr.is_null() || q_ptr.is_null() {
            return Err("Не найдены символы hev_socks5_tunnel".to_string());
        }
        (
            std::mem::transmute::<*mut libc::c_void, HevMainFromStrFn>(m_ptr),
            std::mem::transmute::<*mut libc::c_void, HevQuitFn>(q_ptr),
        )
    };

    let dup_fd = unsafe { libc::dup(tun_fd) };
    if dup_fd < 0 {
        return Err("Не удалось дублировать дескриптор Android TUN".to_string());
    }

    let yaml = format!(
        "tunnel:\n  mtu: 1400\n  ipv4: 10.67.0.2\nsocks5:\n  port: {socks_port}\n  address: 127.0.0.1\n  udp: 'udp'\nmisc:\n  task-stack-size: 81920\n  log-level: warn\n"
    );
    let running = Arc::new(AtomicBool::new(true));
    let running_bg = Arc::clone(&running);

    let join_handle = std::thread::Builder::new()
        .name("aida67-hev-tun".to_string())
        .spawn(move || {
            let bytes = yaml.into_bytes();
            unsafe {
                let _ = main_fn(bytes.as_ptr(), bytes.len() as u32, dup_fd);
                let _ = libc::close(dup_fd);
            }
            running_bg.store(false, Ordering::Release);
        })
        .map_err(|e| format!("Ошибка потока TUN: {e}"))?;

    if let Ok(mut guard) = c.hev_tunnel.lock() {
        *guard = Some(HevTunnelSession {
            running,
            quit_fn,
            join_handle: Some(join_handle),
        });
    }
    Ok(())
}

/// Starts the Rust/`sing-box` proxy engine and attaches `hev-socks5-tunnel` to Android `VpnService` TUN fd.
#[no_mangle]
pub extern "system" fn Java_io_straiko_aida67_NativeBridge_nativeStartVpn(
    mut env: JNIEnv,
    _class: JClass,
    tun_fd: jint,
    profile_id: JString,
) -> jstring {
    let id = read_jstring(&mut env, &profile_id).unwrap_or_default();
    let out = (|| {
        let c = ctx()?;
        // Cleanly tear down any previous engine or tun2socks session before reconnecting.
        stop_hev_tunnel(c);
        c.rt.block_on(c.engine.stop());

        let (profile, routing_mode, bypass, pref, socks_port, http_port) = {
            let st = c.state.lock().map_err(|_| "state lock poisoned".to_string())?;
            let found = if !id.is_empty() {
                st.profiles.iter().find(|p| p.id == id).cloned()
            } else {
                st.active_profile().cloned()
            };
            let profile = found.ok_or_else(|| "Сначала добавьте подписку или сервер".to_string())?;
            (
                profile,
                st.routing_mode,
                st.bypass_config.clone(),
                st.engine_pref,
                st.local_socks_port,
                st.local_http_port,
            )
        };

        let (socks, http, backend) = c
            .rt
            .block_on(c.engine.start(EngineConfig {
                profile,
                routing_mode,
                bypass,
                preference: pref,
                socks_port,
                http_port,
                tun_enabled: false,
                tun_fd: None,
                protect_fn: None,
            }))
            .map_err(|e| e.to_string())?;

        if tun_fd >= 0 {
            if let Err(err) = start_hev_tunnel(c, tun_fd, socks.port()) {
                c.rt.block_on(c.engine.stop());
                return Err(err);
            }
        }

        Ok::<serde_json::Value, String>(json!({
            "backend": backend.label(),
            "socks": socks.to_string(),
            "http": http.to_string()
        }))
    })();
    let json = match out {
        Ok(v) => ok_json(v),
        Err(e) => err_json(e),
    };
    to_jstring(&mut env, &json)
}

/// Stops `hev-socks5-tunnel` and the running proxy engine cleanly.
#[no_mangle]
pub extern "system" fn Java_io_straiko_aida67_NativeBridge_nativeStopVpn(
    mut env: JNIEnv,
    _class: JClass,
) -> jstring {
    let out = match ctx() {
        Ok(c) => {
            stop_hev_tunnel(c);
            c.rt.block_on(c.engine.stop());
            ok_json(json!({ "stopped": true }))
        }
        Err(e) => err_json(e),
    };
    to_jstring(&mut env, &out)
}

/// Returns live telemetry counters and buffered engine logs.
#[no_mangle]
pub extern "system" fn Java_io_straiko_aida67_NativeBridge_nativeGetTelemetry(
    mut env: JNIEnv,
    _class: JClass,
) -> jstring {
    let out = match ctx() {
        Ok(c) => ok_json(json!({
            "telemetry": c.engine.snapshot(),
            "logs": c.engine.logs()
        })),
        Err(e) => err_json(e),
    };
    to_jstring(&mut env, &out)
}
