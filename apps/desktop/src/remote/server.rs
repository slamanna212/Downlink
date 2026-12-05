//! The remote's HTTP routes and WebSocket loop.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::Router;
use axum::body::Body;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{ConnectInfo, Path, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use serde::Deserialize;
use serde_json::{Value, json};
use tauri::Emitter;
use tokio::net::TcpListener;
use tokio::sync::{mpsc, oneshot};

use super::pairing::{self, Attempt};
use super::{COOKIE, Shared, lock};

/// Largest message a phone may send (commands are small).
const MAX_MESSAGE: usize = 64 * 1024;
/// A phone that has not answered a ping for this long is gone (sleeping phones drop silently).
const PING_EVERY: Duration = Duration::from_secs(20);
const COOKIE_MAX_AGE: u64 = 60 * 60 * 24 * 365;

pub async fn bind(port: u16) -> Result<TcpListener, String> {
    TcpListener::bind((std::net::Ipv4Addr::UNSPECIFIED, port))
        .await
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::AddrInUse => {
                format!("Port {port} is already in use by another app. Pick another port.")
            }
            std::io::ErrorKind::PermissionDenied => {
                format!("This system does not allow Downlink to use port {port}.")
            }
            _ => format!("The remote could not start on port {port}."),
        })
}

pub async fn serve(shared: Arc<Shared>, listener: TcpListener, stop: oneshot::Receiver<()>) {
    let app = Router::new()
        .route("/api/session", get(session))
        .route("/api/pair", post(pair))
        .route("/api/unpair", post(unpair))
        .route("/ws", get(ws))
        .route("/img/{hash}/{size}", get(image))
        .fallback(asset)
        .with_state(shared);
    let r = axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(async {
        let _ = stop.await;
    })
    .await;
    if let Err(e) = r {
        tracing::warn!("phone remote server ended: {e}");
    }
}

fn status(code: StatusCode) -> Response {
    code.into_response()
}

fn json_response(code: StatusCode, body: Value) -> Response {
    (code, axum::Json(body)).into_response()
}

fn host(headers: &HeaderMap) -> &str {
    headers
        .get(header::HOST)
        .and_then(|h| h.to_str().ok())
        .unwrap_or("")
}

/// Every route: the Host must be an address (see `pairing::host_allowed`).
fn host_ok(headers: &HeaderMap) -> bool {
    pairing::host_allowed(host(headers))
}

fn device(shared: &Shared, headers: &HeaderMap) -> Option<String> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .find_map(pairing::cookie_token)
        .and_then(|t| shared.device_for(t))
}

fn cookie(value: &str, max_age: u64) -> HeaderValue {
    HeaderValue::from_str(&format!(
        "{COOKIE}={value}; Path=/; HttpOnly; SameSite=Strict; Max-Age={max_age}"
    ))
    .unwrap_or_else(|_| HeaderValue::from_static(""))
}

async fn session(State(sh): State<Arc<Shared>>, headers: HeaderMap) -> Response {
    if !host_ok(&headers) {
        return status(StatusCode::MISDIRECTED_REQUEST);
    }
    if let Some(svc) = sh.service().await {
        sh.load_devices(&svc).await;
    }
    match device(&sh, &headers) {
        Some(_) => json_response(
            StatusCode::OK,
            json!({ "paired": true, "hostName": sh.host_name }),
        ),
        None => json_response(StatusCode::UNAUTHORIZED, json!({ "paired": false })),
    }
}

#[derive(Deserialize)]
struct PairBody {
    code: String,
}

async fn pair(
    State(sh): State<Arc<Shared>>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    if !host_ok(&headers) {
        return status(StatusCode::MISDIRECTED_REQUEST);
    }
    let Ok(PairBody { code }) = serde_json::from_slice::<PairBody>(&body) else {
        return status(StatusCode::BAD_REQUEST);
    };
    let (attempt, rotated) = lock(&sh.pairing).attempt(addr.ip(), &code, Instant::now());
    if rotated {
        sh.emit_status();
    }
    match attempt {
        Attempt::Paired => {
            let ua = headers
                .get(header::USER_AGENT)
                .and_then(|h| h.to_str().ok())
                .unwrap_or("");
            match sh.add_device(pairing::device_name(ua)).await {
                Ok(token) => {
                    let mut r = json_response(StatusCode::OK, json!({ "paired": true }));
                    r.headers_mut()
                        .insert(header::SET_COOKIE, cookie(&token, COOKIE_MAX_AGE));
                    r
                }
                Err(message) => json_response(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    json!({ "error": "failed", "message": message }),
                ),
            }
        }
        Attempt::Wrong => json_response(StatusCode::FORBIDDEN, json!({ "error": "wrong" })),
        Attempt::Locked(secs) => json_response(
            StatusCode::TOO_MANY_REQUESTS,
            json!({ "error": "locked", "retryAfter": secs }),
        ),
    }
}

async fn unpair(State(sh): State<Arc<Shared>>, headers: HeaderMap) -> Response {
    if !host_ok(&headers) {
        return status(StatusCode::MISDIRECTED_REQUEST);
    }
    if let Some(id) = device(&sh, &headers) {
        let _ = sh.remove_device(&id).await;
    }
    let mut r = status(StatusCode::NO_CONTENT);
    r.headers_mut().insert(header::SET_COOKIE, cookie("", 0));
    r
}

async fn ws(State(sh): State<Arc<Shared>>, headers: HeaderMap, up: WebSocketUpgrade) -> Response {
    if !host_ok(&headers) {
        return status(StatusCode::MISDIRECTED_REQUEST);
    }
    let origin = headers.get(header::ORIGIN).and_then(|h| h.to_str().ok());
    if !pairing::origin_allowed(origin, host(&headers)) {
        return status(StatusCode::FORBIDDEN);
    }
    let Some(device) = device(&sh, &headers) else {
        return status(StatusCode::UNAUTHORIZED);
    };
    up.max_message_size(MAX_MESSAGE)
        .on_upgrade(move |socket| connection(sh, device, socket))
}

async fn connection(sh: Arc<Shared>, device: String, mut socket: WebSocket) {
    let (tx, mut rx) = mpsc::channel::<Message>(64);
    let hello = sh.hello(&device);
    let id = sh.connect(device, tx);
    let mut first = vec![hello];
    if let Some(state) = lock(&sh.last_state).clone() {
        first.push(state);
    }
    for text in first {
        if socket.send(Message::Text(text.into())).await.is_err() {
            sh.disconnect(id).await;
            return;
        }
    }
    let mut ping = tokio::time::interval(PING_EVERY);
    ping.tick().await;
    let mut awaiting_pong = false;
    loop {
        tokio::select! {
            out = rx.recv() => {
                let Some(msg) = out else { break };
                let closing = matches!(msg, Message::Close(_));
                if socket.send(msg).await.is_err() || closing {
                    break;
                }
            }
            incoming = socket.recv() => {
                match incoming {
                    Some(Ok(Message::Text(text))) => {
                        match serde_json::from_str::<Value>(text.as_str()) {
                            Ok(msg) => {
                                let _ = sh.app.emit("remote://in", json!({ "conn": id, "msg": msg }));
                            }
                            Err(_) => tracing::debug!("remote: ignored a malformed message"),
                        }
                    }
                    Some(Ok(Message::Pong(_))) => awaiting_pong = false,
                    Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                    Some(Ok(_)) => {}
                }
            }
            _ = ping.tick() => {
                if awaiting_pong || socket.send(Message::Ping(Vec::new().into())).await.is_err() {
                    break;
                }
                awaiting_pong = true;
            }
        }
    }
    sh.disconnect(id).await;
}

async fn image(
    State(sh): State<Arc<Shared>>,
    headers: HeaderMap,
    Path((hash, size)): Path<(String, String)>,
) -> Response {
    if !host_ok(&headers) {
        return status(StatusCode::MISDIRECTED_REQUEST);
    }
    if device(&sh, &headers).is_none() {
        return status(StatusCode::UNAUTHORIZED);
    }
    if hash.is_empty()
        || hash.len() > 128
        || !hash.chars().all(|c| c.is_ascii_hexdigit())
        || size.is_empty()
        || size.len() > 5
        || !size.chars().all(|c| c.is_ascii_digit())
    {
        return status(StatusCode::BAD_REQUEST);
    }
    let Some(svc) = sh.service().await else {
        return status(StatusCode::SERVICE_UNAVAILABLE);
    };
    match svc.image(&format!("dlimg://{hash}/{size}")).await {
        Ok(img) => Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, img.mime)
            .header(header::CACHE_CONTROL, "private, max-age=86400")
            .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
            .body(Body::from(img.bytes))
            .unwrap_or_else(|_| status(StatusCode::INTERNAL_SERVER_ERROR)),
        Err(_) => status(StatusCode::NOT_FOUND),
    }
}

/// The remote page's Content-Security-Policy: our own scripts, our own socket, our own images.
fn csp(host: &str) -> String {
    format!(
        "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; font-src 'self' data:; connect-src 'self' ws://{host}; base-uri 'none'; form-action 'none'; frame-ancestors 'none'"
    )
}

/// The remote page and its assets, from the app's embedded frontend (`remote.html` + chunks).
/// The main app's `index.html` is not served. In a dev build, assets come from the Vite server.
async fn asset(
    State(sh): State<Arc<Shared>>,
    method: Method,
    headers: HeaderMap,
    uri: Uri,
) -> Response {
    if !host_ok(&headers) {
        return status(StatusCode::MISDIRECTED_REQUEST);
    }
    if method != Method::GET && method != Method::HEAD {
        return status(StatusCode::METHOD_NOT_ALLOWED);
    }
    let path = match uri.path() {
        "/" | "/remote" | "/remote/" => "/remote.html",
        p => p,
    };
    if path == "/index.html" || path.contains("..") {
        return status(StatusCode::NOT_FOUND);
    }
    let html = path.ends_with(".html");
    if tauri::is_dev()
        && let Some(r) = dev_proxy(&sh, path, uri.query()).await
    {
        return r;
    }
    let Some(found) = sh.app.asset_resolver().get(path.to_owned()) else {
        return status(StatusCode::NOT_FOUND);
    };
    let mut r = Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, found.mime_type)
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        .header(header::REFERRER_POLICY, "no-referrer");
    r = if html {
        r.header(header::CACHE_CONTROL, "no-store")
            .header(header::CONTENT_SECURITY_POLICY, csp(host(&headers)))
    } else if path.starts_with("/assets/") {
        // Vite file names carry a content hash.
        r.header(header::CACHE_CONTROL, "public, max-age=31536000, immutable")
    } else {
        r.header(header::CACHE_CONTROL, "no-cache")
    };
    r.body(Body::from(found.bytes))
        .unwrap_or_else(|_| status(StatusCode::INTERNAL_SERVER_ERROR))
}

/// Dev builds only: fetch from the Vite dev server (`build.devUrl`), which serves `remote.html` with
/// its modules untransformed by Tauri. `None` falls back to the built files.
async fn dev_proxy(sh: &Shared, path: &str, query: Option<&str>) -> Option<Response> {
    let base = sh.app.config().build.dev_url.clone()?;
    let mut url = base.join(path.trim_start_matches('/')).ok()?;
    url.set_query(query);
    let resp = reqwest::get(url).await.ok()?;
    let code = StatusCode::from_u16(resp.status().as_u16()).ok()?;
    let mime = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("application/octet-stream")
        .to_owned();
    let bytes = resp.bytes().await.ok()?;
    Response::builder()
        .status(code)
        .header(header::CONTENT_TYPE, mime)
        .header(header::CACHE_CONTROL, "no-store")
        .body(Body::from(bytes))
        .ok()
}
