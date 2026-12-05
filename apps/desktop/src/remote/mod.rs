//! Phone remote: a small web server on the local network that serves the remote page and relays
//! between paired phones and the main window.
//!
//! The server knows nothing about playback. A phone's messages go to the main window as
//! `remote://in` events; the window runs them through the same code its own buttons use and
//! answers with `remote_send` (replies to one phone, or the state snapshot to all). So the remote
//! cannot drift from the player, and every session rule (CLAUDE rule 6) still holds.
//!
//! Security: the server only answers requests whose `Host` is an IP address (no DNS rebinding),
//! a phone pairs with the code from Settings (rate-limited, see `pairing`), and each paired phone
//! holds a random token in an HttpOnly cookie. Only the token's hash is kept, in the OS keychain.

pub mod firewall;
mod net;
pub mod pairing;
mod server;

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use axum::extract::ws::Message;
use downlink_core::auth::SecretString;
use downlink_core::service::Service;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::{mpsc, oneshot};

use crate::state::AppState;
use pairing::Pairing;

/// The device cookie's name.
pub const COOKIE: &str = "dl_remote";
pub const DEFAULT_PORT: u16 = 47821;
/// Keychain entry: device id -> token hash (JSON).
const KEYCHAIN_REF: &str = "downlink/remote/devices";
/// Settings keys (the UI round-trips them untouched).
const SET_ENABLED: &str = "remoteEnabled";
const SET_PORT: &str = "remotePort";
const SET_DEVICES: &str = "remoteDevices";

/// A paired phone as listed in Settings (no secret in here).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceMeta {
    pub id: String,
    pub name: String,
    pub created_utc: i64,
    pub last_seen_utc: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceDto {
    pub id: String,
    pub name: String,
    pub connected: bool,
    pub created_utc: i64,
    pub last_seen_utc: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteStatus {
    pub enabled: bool,
    pub running: bool,
    pub port: u16,
    /// Why the server is not running although enabled ("port in use").
    pub error: Option<String>,
    /// `http://192.168.1.42:47821`, when the LAN address is known.
    pub url: Option<String>,
    /// The QR code for `url`, as an SVG document.
    pub qr_svg: Option<String>,
    /// The current pairing code (only while running).
    pub code: Option<String>,
    pub host_name: String,
    pub devices: Vec<DeviceDto>,
}

fn now_utc() -> i64 {
    downlink_core::sync::now_utc()
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Default)]
struct Devices {
    meta: Vec<DeviceMeta>,
    /// token hash -> device id
    hashes: HashMap<String, String>,
    loaded: bool,
}

struct Conn {
    device: String,
    tx: mpsc::Sender<Message>,
}

struct Running {
    port: u16,
    shutdown: oneshot::Sender<()>,
}

/// State shared by the server tasks and the commands.
pub(crate) struct Shared {
    app: AppHandle,
    pairing: Mutex<Pairing>,
    devices: Mutex<Devices>,
    conns: Mutex<HashMap<u64, Conn>>,
    /// The latest state snapshot, sent to a phone as soon as it connects.
    last_state: Mutex<Option<String>>,
    next_conn: AtomicU64,
    host_name: String,
}

impl Shared {
    async fn service(&self) -> Option<Arc<Service>> {
        self.app.try_state::<AppState>()?.svc().await.ok()
    }

    /// The paired device holding `token`, if any.
    fn device_for(&self, token: &str) -> Option<String> {
        lock(&self.devices)
            .hashes
            .get(&pairing::token_hash(token))
            .cloned()
    }

    fn emit_status(&self) {
        let _ = self.app.emit("remote://status", ());
    }

    fn emit_clients(&self) {
        let count = lock(&self.conns).len();
        let _ = self.app.emit("remote://clients", json!({ "count": count }));
    }

    /// Register a phone's connection; returns its id and the messages to send first.
    fn connect(&self, device: String, tx: mpsc::Sender<Message>) -> u64 {
        let id = self.next_conn.fetch_add(1, Ordering::Relaxed) + 1;
        lock(&self.conns).insert(id, Conn { device, tx });
        self.emit_clients();
        self.emit_status();
        id
    }

    async fn disconnect(&self, id: u64) {
        let device = lock(&self.conns).remove(&id).map(|c| c.device);
        if let Some(device) = device {
            {
                let mut d = lock(&self.devices);
                if let Some(m) = d.meta.iter_mut().find(|m| m.id == device) {
                    m.last_seen_utc = now_utc();
                }
            }
            if let Some(svc) = self.service().await {
                let _ = self.save_meta(&svc).await;
            }
        }
        self.emit_clients();
        self.emit_status();
    }

    fn hello(&self, device: &str) -> String {
        let name = lock(&self.devices)
            .meta
            .iter()
            .find(|m| m.id == device)
            .map(|m| m.name.clone())
            .unwrap_or_default();
        json!({ "t": "hello", "hostName": self.host_name, "deviceName": name }).to_string()
    }

    async fn load_devices(&self, svc: &Service) {
        if lock(&self.devices).loaded {
            return;
        }
        let meta: Vec<DeviceMeta> = svc
            .get_settings()
            .await
            .ok()
            .and_then(|s| s.get(SET_DEVICES).cloned())
            .and_then(|v| serde_json::from_value(v).ok())
            .unwrap_or_default();
        let secrets = svc.secret_store();
        let stored: HashMap<String, String> =
            tokio::task::spawn_blocking(move || secrets.get(KEYCHAIN_REF))
                .await
                .ok()
                .and_then(Result::ok)
                .flatten()
                .and_then(|s| serde_json::from_str(s.expose()).ok())
                .unwrap_or_default();
        let mut d = lock(&self.devices);
        if d.loaded {
            return;
        }
        // A device needs both halves: a name in settings and a token hash in the keychain.
        d.meta = meta
            .into_iter()
            .filter(|m| stored.contains_key(&m.id))
            .collect();
        d.hashes = stored
            .into_iter()
            .filter(|(id, _)| d.meta.iter().any(|m| &m.id == id))
            .map(|(id, hash)| (hash, id))
            .collect();
        d.loaded = true;
    }

    async fn save_meta(&self, svc: &Service) -> Result<(), String> {
        let meta = lock(&self.devices).meta.clone();
        svc.set_settings(json!({ SET_DEVICES: meta }))
            .await
            .map(|_| ())
            .map_err(|e| e.message)
    }

    /// Persist both halves of the device list.
    async fn save_devices(&self, svc: &Service) -> Result<(), String> {
        let by_id: HashMap<String, String> = lock(&self.devices)
            .hashes
            .iter()
            .map(|(hash, id)| (id.clone(), hash.clone()))
            .collect();
        let secrets = svc.secret_store();
        let body = serde_json::to_string(&by_id).map_err(|e| e.to_string())?;
        tokio::task::spawn_blocking(move || {
            if by_id.is_empty() {
                secrets.delete(KEYCHAIN_REF)
            } else {
                secrets.set(KEYCHAIN_REF, &SecretString::new(body))
            }
        })
        .await
        .map_err(|_| "The keychain is unavailable.".to_owned())?
        .map_err(|_| "Couldn't save the pairing in the system keychain.".to_owned())?;
        self.save_meta(svc).await
    }

    /// Add a paired device; returns the token for its cookie.
    async fn add_device(&self, name: String) -> Result<String, String> {
        let svc = self
            .service()
            .await
            .ok_or_else(|| "Downlink is still starting.".to_owned())?;
        self.load_devices(&svc).await;
        let token = pairing::new_token();
        let id = pairing::new_device_id();
        let now = now_utc();
        {
            let mut d = lock(&self.devices);
            d.meta.push(DeviceMeta {
                id: id.clone(),
                name: name.clone(),
                created_utc: now,
                last_seen_utc: now,
            });
            d.hashes.insert(pairing::token_hash(&token), id.clone());
        }
        if let Err(e) = self.save_devices(&svc).await {
            let mut d = lock(&self.devices);
            d.meta.retain(|m| m.id != id);
            d.hashes.retain(|_, v| *v != id);
            return Err(e);
        }
        let _ = self.app.emit("remote://paired", json!({ "name": name }));
        self.emit_status();
        Ok(token)
    }

    async fn remove_device(&self, id: &str) -> Result<(), String> {
        let svc = self
            .service()
            .await
            .ok_or_else(|| "Downlink is still starting.".to_owned())?;
        self.load_devices(&svc).await;
        {
            let mut d = lock(&self.devices);
            d.meta.retain(|m| m.id != id);
            d.hashes.retain(|_, v| v != id);
        }
        // Its open connections end now.
        let closing: Vec<mpsc::Sender<Message>> = lock(&self.conns)
            .values()
            .filter(|c| c.device == id)
            .map(|c| c.tx.clone())
            .collect();
        for tx in closing {
            let _ = tx.try_send(Message::Close(None));
        }
        let r = self.save_devices(&svc).await;
        self.emit_status();
        r
    }

    /// Send a message to one connection, or to all of them.
    fn send(&self, conn: Option<u64>, text: String) {
        let conns = lock(&self.conns);
        let targets: Vec<&Conn> = match conn {
            Some(id) => conns.get(&id).into_iter().collect(),
            None => conns.values().collect(),
        };
        for c in targets {
            // A phone that cannot keep up skips a snapshot; the next one replaces it anyway.
            let _ = c.tx.try_send(Message::Text(text.clone().into()));
        }
    }

    fn close_all(&self) {
        for c in lock(&self.conns).values() {
            let _ = c.tx.try_send(Message::Close(None));
        }
    }
}

/// Tauri-managed handle to the remote.
pub struct Remote {
    shared: Arc<Shared>,
    running: tokio::sync::Mutex<Option<Running>>,
    error: Mutex<Option<String>>,
}

impl Remote {
    pub fn new(app: AppHandle) -> Self {
        Self {
            shared: Arc::new(Shared {
                app,
                pairing: Mutex::new(Pairing::new()),
                devices: Mutex::new(Devices::default()),
                conns: Mutex::new(HashMap::new()),
                last_state: Mutex::new(None),
                next_conn: AtomicU64::new(0),
                host_name: net::host_name(),
            }),
            running: tokio::sync::Mutex::new(None),
            error: Mutex::new(None),
        }
    }

    async fn settings(svc: &Service) -> (bool, u16) {
        let s = svc.get_settings().await.unwrap_or_default();
        let enabled = s.get(SET_ENABLED).and_then(Value::as_bool).unwrap_or(false);
        let port = s
            .get(SET_PORT)
            .and_then(Value::as_u64)
            .and_then(|p| u16::try_from(p).ok())
            .filter(|p| *p >= 1024)
            .unwrap_or(DEFAULT_PORT);
        (enabled, port)
    }

    async fn start(&self, svc: &Service, port: u16) {
        self.shared.load_devices(svc).await;
        let mut running = self.running.lock().await;
        if running.as_ref().is_some_and(|r| r.port == port) {
            return;
        }
        if let Some(r) = running.take() {
            let _ = r.shutdown.send(());
            self.shared.close_all();
        }
        match server::bind(port).await {
            Ok(listener) => {
                let (tx, rx) = oneshot::channel();
                tauri::async_runtime::spawn(server::serve(self.shared.clone(), listener, rx));
                *running = Some(Running { port, shutdown: tx });
                *lock(&self.error) = None;
                tracing::info!("phone remote listening on port {port}");
            }
            Err(e) => {
                tracing::warn!("phone remote could not start: {e}");
                *lock(&self.error) = Some(e);
            }
        }
        self.shared.emit_status();
    }

    async fn stop(&self) {
        if let Some(r) = self.running.lock().await.take() {
            let _ = r.shutdown.send(());
            self.shared.close_all();
            tracing::info!("phone remote stopped");
        }
        *lock(&self.error) = None;
        self.shared.emit_status();
    }

    /// Start the server at launch when the setting is on.
    pub fn spawn_autostart(app: &AppHandle) {
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            let (Some(st), Some(remote)) = (app.try_state::<AppState>(), app.try_state::<Remote>())
            else {
                return;
            };
            let Ok(svc) = st.svc().await else { return };
            let (enabled, port) = Self::settings(&svc).await;
            if enabled {
                remote.start(&svc, port).await;
            }
        });
    }

    pub async fn status(&self, svc: &Service) -> RemoteStatus {
        self.shared.load_devices(svc).await;
        let (enabled, port) = Self::settings(svc).await;
        let running = self.running.lock().await.as_ref().map(|r| r.port);
        let url = running
            .and_then(|p| net::lan_ip().map(|ip| (ip, p)))
            .map(|(ip, p)| match ip {
                std::net::IpAddr::V6(v6) => format!("http://[{v6}]:{p}"),
                std::net::IpAddr::V4(v4) => format!("http://{v4}:{p}"),
            });
        let connected: Vec<String> = lock(&self.shared.conns)
            .values()
            .map(|c| c.device.clone())
            .collect();
        let devices = lock(&self.shared.devices)
            .meta
            .iter()
            .map(|m| DeviceDto {
                id: m.id.clone(),
                name: m.name.clone(),
                connected: connected.contains(&m.id),
                created_utc: m.created_utc,
                last_seen_utc: m.last_seen_utc,
            })
            .collect();
        RemoteStatus {
            enabled,
            running: running.is_some(),
            port: running.unwrap_or(port),
            error: lock(&self.error).clone(),
            qr_svg: url.as_deref().and_then(qr_svg),
            url,
            code: running.map(|_| lock(&self.shared.pairing).code().to_owned()),
            host_name: self.shared.host_name.clone(),
            devices,
        }
    }

    pub async fn set_enabled(&self, svc: &Service, enabled: bool) -> Result<(), String> {
        svc.set_settings(json!({ SET_ENABLED: enabled }))
            .await
            .map_err(|e| e.message)?;
        let (_, port) = Self::settings(svc).await;
        if enabled {
            // On Windows, add the firewall rule before the first listen, so Windows' own prompt
            // (which creates a block rule when dismissed) never appears. Declining is fine: the
            // Fix button stays available.
            #[cfg(target_os = "windows")]
            if firewall::status(port).await.state != "ok" {
                let _ = firewall::fix(port).await;
            }
            self.start(svc, port).await;
        } else {
            self.stop().await;
        }
        Ok(())
    }

    pub async fn set_port(&self, svc: &Service, port: u16) -> Result<(), String> {
        if port < 1024 {
            return Err("Pick a port from 1024 to 65535.".into());
        }
        svc.set_settings(json!({ SET_PORT: port }))
            .await
            .map_err(|e| e.message)?;
        if self.running.lock().await.is_some() {
            self.start(svc, port).await;
        }
        Ok(())
    }

    pub fn new_code(&self) {
        lock(&self.shared.pairing).rotate();
        self.shared.emit_status();
    }

    pub async fn remove_device(&self, id: &str) -> Result<(), String> {
        self.shared.remove_device(id).await
    }

    /// From the main window: a reply to one phone, or (`conn` None) a message to all. A `state`
    /// broadcast is kept for phones that connect later.
    pub fn send(&self, conn: Option<u64>, msg: &Value) {
        let text = msg.to_string();
        if conn.is_none() && msg.get("t").and_then(Value::as_str) == Some("state") {
            *lock(&self.shared.last_state) = Some(text.clone());
        }
        self.shared.send(conn, text);
    }

    pub async fn port(&self, svc: &Service) -> u16 {
        match self.running.lock().await.as_ref() {
            Some(r) => r.port,
            None => Self::settings(svc).await.1,
        }
    }
}

fn qr_svg(url: &str) -> Option<String> {
    use qrcode::render::svg;
    let code = qrcode::QrCode::with_error_correction_level(url, qrcode::EcLevel::M).ok()?;
    Some(
        code.render::<svg::Color>()
            .min_dimensions(192, 192)
            .dark_color(svg::Color("#0C0E11"))
            .light_color(svg::Color("#F3F6F9"))
            .quiet_zone(true)
            .build(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_a_qr_code() {
        let svg = qr_svg("http://192.168.1.42:47821").unwrap_or_default();
        assert!(svg.starts_with("<?xml") || svg.starts_with("<svg"));
        assert!(svg.contains("<svg"));
    }

    #[test]
    fn device_cookie_is_redacted_in_logs() {
        let t = "ab".repeat(32);
        let line = format!("request Cookie: {COOKIE}={t}");
        let out = downlink_core::redact::redact(&line);
        assert!(!out.contains(&t), "{out}");
        let set = format!("Set-Cookie: {COOKIE}={t}; Path=/; HttpOnly");
        assert!(!downlink_core::redact::redact(&set).contains(&t));
    }
}
