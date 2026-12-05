//! The pre-warmed player: one libmpv instance reused across zaps, an event thread driving the
//! session state machine, the failover/retry policy and the throttled `player://state` stream.

use std::collections::VecDeque;
use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, RwLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::Serialize;

use crate::engine::{EndReason, Engine, EngineEvent, PropValue};
use crate::error::PlayerError;
use crate::ffi;
use crate::loader::{LoadSource, LoadedMpv};
use crate::options::{self, Preferences, Profile, RenderBackend};
use crate::retry::{FailureCause, NO_FRAME_TIMEOUT, RetryDecision, RetryPolicy};
use crate::state::{SessionState, StateMachine, Throttle, Transition};

/// What to play. The URL and headers are secrets: `Debug` never prints them.
#[derive(Clone)]
pub struct PlayRequest {
    pub url: String,
    /// Sent to mpv as per-file `http-header-fields`, never globally (CLAUDE.md rule 5).
    pub headers: Vec<(String, String)>,
    pub profile: Profile,
    pub start_secs: Option<f64>,
    /// Load the file paused (`pause=yes`), so nothing plays until the caller sends `Resume`. Used while the
    /// UI asks whether to resume or start over. Applies to the first load only.
    pub start_paused: bool,
    /// `Caps::FAILOVER` present on the source.
    pub failover_capable: bool,
    pub mode: PlayMode,
    /// Index of the stream within the channel's failover list (0 = primary), for the info panel.
    pub source_index: u32,
}

/// What kind of session this is (drives UI chrome, not mpv options; those follow [`Profile`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, serde::Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum PlayMode {
    #[default]
    Live,
    Catchup,
    Vod,
    Recording,
}

/// What a long buffering state is waiting on (shown after 3 s, PLAN §4.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum WaitingOn {
    Connection,
    FirstData,
    FirstKeyframe,
}

pub const WAITING_AFTER: Duration = Duration::from_secs(3);

/// Pure rule for [`WaitingOn`]: only after `WAITING_AFTER` in a connecting/buffering state.
pub fn waiting_on(
    state: SessionState,
    in_state: Duration,
    file_loaded: bool,
    first_frame_seen: bool,
) -> Option<WaitingOn> {
    if in_state < WAITING_AFTER {
        return None;
    }
    match state {
        SessionState::Connecting => Some(WaitingOn::Connection),
        SessionState::Buffering if !first_frame_seen && file_loaded => {
            Some(WaitingOn::FirstKeyframe)
        }
        SessionState::Buffering if !first_frame_seen => Some(WaitingOn::Connection),
        SessionState::Buffering => Some(WaitingOn::FirstData),
        _ => None,
    }
}

/// One audio/video/subtitle track.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Track {
    pub id: i64,
    pub kind: String,
    pub lang: Option<String>,
    pub title: Option<String>,
    pub codec: Option<String>,
    /// Audio layout ("stereo", "5.1", "6 ch"); audio tracks only.
    pub channels: Option<String>,
    /// The container's default-track flag.
    pub default: bool,
    pub selected: bool,
}

/// Human layout for an audio track: mpv's `demux-channels` string, else a name from the channel count.
fn channel_layout(t: &serde_json::Value) -> Option<String> {
    if let Some(l) = t
        .get("demux-channels")
        .and_then(|x| x.as_str())
        .filter(|l| !l.is_empty())
    {
        return Some(l.to_owned());
    }
    let n = t.get("demux-channel-count")?.as_i64().filter(|n| *n > 0)?;
    Some(match n {
        1 => "mono".to_owned(),
        2 => "stereo".to_owned(),
        6 => "5.1".to_owned(),
        8 => "7.1".to_owned(),
        n => format!("{n} ch"),
    })
}

/// Parse mpv's `track-list` JSON.
pub fn parse_tracks(json: &str) -> Vec<Track> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(json) else {
        return Vec::new();
    };
    let Some(arr) = v.as_array() else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|t| {
            let str_of = |k: &str| t.get(k).and_then(|x| x.as_str()).map(str::to_owned);
            Some(Track {
                id: t.get("id")?.as_i64()?,
                kind: str_of("type")?,
                lang: str_of("lang"),
                title: str_of("title"),
                codec: str_of("codec"),
                channels: channel_layout(t),
                default: t.get("default").and_then(|x| x.as_bool()).unwrap_or(false),
                selected: t.get("selected").and_then(|x| x.as_bool()).unwrap_or(false),
            })
        })
        .collect()
}

/// The audio track the user chose, kept so a reconnect (which reloads the file and lets mpv pick
/// its default again) can restore it by language and title rather than by id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioPick {
    pub id: i64,
    pub lang: Option<String>,
    pub title: Option<String>,
}

impl AudioPick {
    /// The pick for track `id` of `tracks`; `None` when it is not an audio track in the list.
    pub fn of(id: i64, tracks: &[Track]) -> Option<Self> {
        tracks
            .iter()
            .find(|t| t.kind == "audio" && t.id == id)
            .map(|t| Self {
                id,
                lang: t.lang.clone(),
                title: t.title.clone(),
            })
    }
}

/// The audio track of a (re)loaded file that matches `pick`: same language and title, then same
/// language, then same id. `None` when nothing matches (the stream's own default stays).
pub fn match_audio_pick(pick: &AudioPick, tracks: &[Track]) -> Option<i64> {
    let audio: Vec<&Track> = tracks.iter().filter(|t| t.kind == "audio").collect();
    let same_lang = |t: &Track| pick.lang.is_some() && t.lang == pick.lang;
    audio
        .iter()
        .find(|t| same_lang(t) && t.title == pick.title)
        .or_else(|| audio.iter().find(|t| same_lang(t)))
        .or_else(|| {
            audio
                .iter()
                .find(|t| pick.lang.is_none() && t.id == pick.id)
        })
        .map(|t| t.id)
}

/// An output device from `audio-device-list`.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AudioDevice {
    pub name: String,
    pub description: String,
    pub supports_passthrough: bool,
}

pub fn parse_audio_devices(json: &str) -> Vec<AudioDevice> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(json) else {
        return Vec::new();
    };
    let Some(arr) = v.as_array() else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|d| {
            let name = d.get("name")?.as_str()?.to_owned();
            let description = d
                .get("description")
                .and_then(|x| x.as_str())
                .unwrap_or(&name)
                .to_owned();
            Some(AudioDevice {
                supports_passthrough: crate::options::device_supports_passthrough(&name),
                name,
                description,
            })
        })
        .collect()
}

/// Payload of `session://stats` (1 Hz, only while the info panel is open).
#[derive(Debug, Clone, Serialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct StatsSnapshot {
    pub resolution: Option<String>,
    pub video_codec: Option<String>,
    pub audio_codec: Option<String>,
    pub bitrate_kbps: Option<u32>,
    pub dropped_frames: Option<i64>,
    pub buffer_secs: Option<f64>,
    pub deinterlace: Option<String>,
    pub hwdec_current: Option<String>,
    pub source_index: u32,
    pub fps: Option<f64>,
    /// Source transfer is PQ or HLG. `None` until video params are known.
    pub hdr: Option<bool>,
    /// mpv `video-params/gamma`, e.g. "pq", "hlg", "bt.1886".
    pub transfer: Option<String>,
    /// HDR source rendered to an SDR target. `None` unless `hdr` is true and the target is known.
    pub tone_mapped: Option<bool>,
    /// mpv `video-params/primaries`, e.g. "bt.709", "bt.2020".
    pub primaries: Option<String>,
    /// RTX Super Resolution upscale factor requested from the driver; `None` when not in use.
    /// The driver never reports whether it engaged, so this is the request only.
    pub rtx_upscale: Option<f64>,
    /// RTX HDR was requested for this video.
    pub rtx_hdr_requested: bool,
    /// RTX HDR is on in the preferences but held off because the window is on an SDR monitor.
    pub rtx_hdr_sdr_display: bool,
    /// RTX HDR is converting this SDR video to HDR: the filter tagged its output HDR, which it
    /// only does once the driver accepted the request. `None` unless requested and params known.
    pub rtx_hdr_active: Option<bool>,
    pub bit_depth: Option<u8>,
    /// e.g. "stereo", "5.1".
    pub audio_channels: Option<String>,
    pub audio_sample_rate: Option<u32>,
    /// Network read rate into the demuxer cache.
    pub download_kbps: Option<u32>,
    pub avsync_ms: Option<f64>,
    /// mpv `file-format`, e.g. "mpegts", "hls".
    pub container: Option<String>,
    /// Picture size after the video filters (`video-out-params/dw`×`dh`), e.g. "3840x2160" once
    /// RTX Super Resolution scales it.
    pub output_resolution: Option<String>,
    /// Transfer mpv renders to (`video-target-params/gamma`), e.g. "pq", "hlg", "bt.1886".
    pub display_transfer: Option<String>,
    /// Peak brightness mpv targets (`video-target-params/max-luma`), in nits.
    pub display_peak_nits: Option<f64>,
    /// Codec profiles of the playing tracks (`current-tracks/*/codec-profile`), e.g. "High", "LC".
    pub video_profile: Option<String>,
    pub audio_profile: Option<String>,
    /// Short random id of this playback session, for matching a report to the logs. Not a server id.
    pub session_tag: Option<String>,
    /// Seconds since this playback session started.
    pub session_secs: Option<u64>,
}

/// Parse `mpv-version` ("mpv v0.42.0-...", "mpv 0.40.0") into (major, minor).
fn parse_mpv_version(v: &str) -> Option<(u32, u32)> {
    let t = v.split_whitespace().nth(1)?.trim_start_matches('v');
    let mut it = t.split(['.', '-']);
    Some((it.next()?.parse().ok()?, it.next()?.parse().ok()?))
}

/// Log which libmpv really runs; older than the 0.42 bundle means a system fallback or a stale
/// `DOWNLINK_MPV_PATH`, where colour handling differs.
fn log_mpv_version(engine: &Engine, source: &LoadSource) {
    let version = engine.get_property("mpv-version").unwrap_or_default();
    tracing::info!(%version, source = ?source, "mpv engine version");
    if parse_mpv_version(&version).is_some_and(|v| v < (0, 42)) {
        tracing::warn!(
            "mpv {version} is older than the supported 0.42; HDR/colour behaviour may differ"
        );
    }
}

fn is_hdr_transfer(gamma: &str) -> bool {
    matches!(gamma, "pq" | "hlg")
}

/// Bit depth from an FFmpeg pixel format name (`yuv420p10le`, `p010`, `nv12`, ...).
/// `None` for opaque hardware surface formats.
fn bit_depth(pixfmt: &str) -> Option<u8> {
    const OPAQUE: [&str; 8] = [
        "vaapi",
        "vdpau",
        "cuda",
        "d3d11",
        "dxva2_vld",
        "videotoolbox_vld",
        "drm_prime",
        "vulkan",
    ];
    let f = pixfmt
        .strip_suffix("le")
        .or_else(|| pixfmt.strip_suffix("be"))
        .unwrap_or(pixfmt);
    if f.is_empty() || OPAQUE.contains(&f) {
        return None;
    }
    if f.starts_with("nv") {
        return Some(8);
    }
    let start = f.trim_end_matches(|c: char| c.is_ascii_digit()).len();
    let digits = &f[start..];
    // p010 / p210 / y210: the last two digits are the depth.
    let depth = if digits.len() == 3 {
        &digits[1..]
    } else {
        digits
    };
    match depth.parse::<u8>() {
        Ok(n @ 9..=16) => Some(n),
        _ => Some(8),
    }
}

impl fmt::Debug for PlayRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PlayRequest")
            .field("url", &"<redacted>")
            .field(
                "headers",
                &format_args!("<{} redacted>", self.headers.len()),
            )
            .field("profile", &self.profile)
            .field("start_secs", &self.start_secs)
            .field("start_paused", &self.start_paused)
            .field("failover_capable", &self.failover_capable)
            .finish()
    }
}

/// Typed transport commands. The UI never sends mpv strings (CLAUDE.md rule 3).
#[derive(Debug, Clone, PartialEq, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum PlayerCommand {
    Pause,
    Resume,
    TogglePause,
    SeekRelative { secs: f64 },
    SeekAbsolute { secs: f64 },
    Volume { percent: u8 },
    Mute { muted: bool },
    AudioTrack { id: i64 },
    SubtitleTrack { id: Option<i64> },
}

/// Payload of `player://state`.
#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct PlayerSnapshot {
    pub state: Option<SessionState>,
    pub session: u64,
    pub attempt: u32,
    pub position_secs: Option<f64>,
    pub duration_secs: Option<f64>,
    pub buffering_on_cache: bool,
    pub hwdec_current: Option<String>,
    pub video_codec: Option<String>,
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub fps: Option<f64>,
    pub dropped_frames: Option<i64>,
    /// Time from `loadfile` to the first frame of the current session, in milliseconds.
    pub first_frame_ms: Option<u64>,
    pub error: Option<String>,
    pub mode: Option<PlayMode>,
    /// Seconds of media buffered ahead (`demuxer-cache-time` minus position).
    pub buffered_secs: Option<f64>,
    pub volume: Option<f64>,
    pub muted: bool,
    pub tracks: Vec<Track>,
    /// Set after 3 s of connecting/buffering.
    pub waiting_on: Option<WaitingOn>,
    /// An automatic same-URL retry is in progress ("Reconnecting…").
    pub reconnecting: bool,
    /// Classification of the failure when `state` is `failed`.
    pub failure: Option<FailureInfo>,
    /// Seekable range of the demuxer cache (media seconds) around the position.
    pub seek_range: Option<(f64, f64)>,
    /// Live sessions: media time ↔ wall clock (see [`crate::timeshift`]).
    pub live_anchor: Option<crate::timeshift::LiveAnchor>,
    /// Live sessions: seconds behind the cache end playback joined at (see
    /// [`crate::timeshift::join_lag`]). Being this far behind still counts as live.
    pub join_lag_secs: Option<f64>,
}

#[derive(Debug, Clone)]
pub enum PlayerEvent {
    /// 1 Hz while enabled with [`Player::set_stats_enabled`].
    Stats(StatsSnapshot),
    /// Throttled to <= 10 Hz.
    State(PlayerSnapshot),
    /// The retry policy wants the channel's stream list (then call [`Player::play_alternate`]).
    FailoverNeeded { session: u64, last_error: String },
    /// An mpv log line, already scrubbed of URLs.
    Log { level: String, text: String },
}

pub type EventSink = Arc<dyn Fn(PlayerEvent) + Send + Sync>;

/// Why a session failed, for the UI's plain-language copy (PLAN §4.9).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum FailureKind {
    /// The server refused because of a stream/connection limit (HTTP 429, or 503 "no stream").
    Limit,
    /// The stream opened but mpv has no decoder for it.
    Codec,
    /// The mpv instance died twice in one session.
    Engine,
    /// Anything else: provider failure, dead stream.
    Stream,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FailureInfo {
    pub kind: FailureKind,
    pub http_status: Option<u16>,
    pub codec: Option<String>,
    /// Short id for bug reports (engine failures).
    pub crash_id: Option<String>,
}

/// `HTTP error 429 Too Many Requests` in an mpv log line.
pub fn parse_http_status(text: &str) -> Option<u16> {
    let rest = text.split("HTTP error ").nth(1)?;
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().ok().filter(|c| (100..600).contains(c))
}

/// Codec name from mpv's decoder-failure lines (`Failed to initialize a decoder for codec 'hevc'`).
pub fn parse_decoder_codec(text: &str) -> Option<String> {
    let lower = text.to_ascii_lowercase();
    let decoder_fail = lower.contains("failed to initialize a decoder")
        || lower.contains("could not open codec")
        || lower.contains("no decoder")
        || lower.contains("unsupported codec")
        || lower.contains("unknown codec")
        || lower.contains("decoder not found");
    if !decoder_fail {
        return None;
    }
    let start = text.find('\'')? + 1;
    let end = text[start..].find('\'')? + start;
    let name = &text[start..end];
    (!name.is_empty() && name.len() < 40).then(|| name.to_owned())
}

/// Pure classification of a failed session.
pub fn classify_failure(
    http_status: Option<u16>,
    decoder_codec: Option<&str>,
    tracks: &[Track],
) -> FailureInfo {
    if matches!(http_status, Some(429 | 503)) {
        return FailureInfo {
            kind: FailureKind::Limit,
            http_status,
            codec: None,
            crash_id: None,
        };
    }
    if let Some(c) = decoder_codec {
        return FailureInfo {
            kind: FailureKind::Codec,
            http_status,
            codec: Some(c.to_owned()),
            crash_id: None,
        };
    }
    let _ = tracks;
    FailureInfo {
        kind: FailureKind::Stream,
        http_status,
        codec: None,
        crash_id: None,
    }
}

/// 8 hex chars, unique enough to quote in a bug report.
pub fn new_crash_id() -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos()),
    );
    h.write_u32(std::process::id());
    format!("{:08x}", h.finish() as u32)
}

pub type EngineReplaced = Box<dyn Fn(Arc<Engine>) + Send + Sync>;

#[derive(Default)]
struct Stats {
    cache_time: Option<f64>,
    volume: Option<f64>,
    muted: bool,
    tracks: Vec<Track>,
    position: Option<f64>,
    duration: Option<f64>,
    hwdec: Option<String>,
    codec: Option<String>,
    width: Option<i64>,
    height: Option<i64>,
    fps: Option<f64>,
    dropped: Option<i64>,
    seek_range: Option<(f64, f64)>,
    live_anchor: Option<crate::timeshift::LiveAnchor>,
    join_lag: Option<f64>,
}

struct Shared {
    sm: StateMachine,
    request: Option<PlayRequest>,
    policy: RetryPolicy,
    session: u64,
    stats: Stats,
    load_started: Option<Instant>,
    retry_at: Option<Instant>,
    first_frame_ms: Option<u64>,
    /// Live: the join latency is still being measured until then (first frame + a few seconds).
    join_lag_until: Option<Instant>,
    error: Option<String>,
    cache_buffering: bool,
    paused: bool,
    throttle: Throttle,
    outbox: Vec<PlayerEvent>,
    state_since: Instant,
    file_loaded: bool,
    last_stats: Option<Instant>,
    /// Random tag and start time of the current playback session (stream info footer).
    session_tag: u32,
    session_started: Option<Instant>,
    /// No audio output could be opened and mpv was switched to `ao=null`. Per session: the next
    /// `play` (and one in-session retry) tries the real device again, so a transient failure (a
    /// WASAPI endpoint busy or being reset during a zap) never leaves the app silent for good.
    audio_fell_back: bool,
    /// When to try the real audio output again in this session.
    audio_retry_at: Option<Instant>,
    /// The in-session retry has been used.
    audio_retried: bool,
    /// The user's audio choice for this session, and whether it still has to be restored on the
    /// file mpv just (re)loaded.
    audio_pick: Option<AudioPick>,
    audio_pick_pending: bool,
    last_http_status: Option<u16>,
    decoder_codec: Option<String>,
    /// Engine deaths in the current session (one restart is allowed).
    engine_restarts: u32,
    engine_failure: Option<String>,
    /// Source video size (`video-params/dw`×`dh`), before any filter scales it.
    video_size: (i64, i64),
    /// Render output size in pixels (`osd-width`×`osd-height`).
    output_size: (i64, i64),
    /// The RTX Video `vf` chain last set on the engine ("" = none).
    rtx_vf: String,
    /// mpv accepted `rtx_vf`.
    rtx_applied: bool,
    /// [`crate::surface::display_hdr`] when the RTX filter was last evaluated.
    display_hdr_seen: bool,
}

struct Inner {
    engine: RwLock<Arc<Engine>>,
    recipe: (LoadedMpv, Vec<(String, String)>),
    replaced: Mutex<Vec<EngineReplaced>>,
    notes: Mutex<VecDeque<String>>,
    prefs: Mutex<Preferences>,
    shared: Mutex<Shared>,
    cv: Condvar,
    stop: AtomicBool,
    stats_enabled: AtomicBool,
    sink: EventSink,
    epoch: Instant,
    source: LoadSource,
}

impl Inner {
    fn eng(&self) -> Arc<Engine> {
        match self.engine.read() {
            Ok(g) => g.clone(),
            Err(p) => p.into_inner().clone(),
        }
    }
}

pub struct Player {
    inner: Arc<Inner>,
    thread: Option<JoinHandle<()>>,
}

fn unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Replace anything URL-shaped in an mpv log line. Rule 8: nothing credential-bearing may reach
/// logs; the app layer additionally runs `redact/` over whatever this crate emits.
pub fn scrub_urls(text: &str) -> String {
    text.split(' ')
        .map(|w| if w.contains("://") { "<url>" } else { w })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Expected hardware-decode probe failures: mpv tries several hwdec backends and logs an error for
/// each one the machine lacks. They are noise unless every backend fails (`hwdec-current=no`).
pub fn is_expected_probe_noise(text: &str) -> bool {
    const MARKERS: &[&str] = &[
        "hwdec",
        "hwaccel",
        "libcuda",
        "CUDA",
        "libva",
        "vaapi",
        "VK_KHR_video_decode",
        "vdpau",
        "VDPAU",
        "Unable to set hw-parameters",
        "Suspected software renderer",
    ];
    MARKERS.iter().any(|m| text.contains(m))
}

/// mpv's message when no audio output could be opened; playback continues silently.
pub fn is_audio_open_failure(text: &str) -> bool {
    text.contains("Could not open/initialize audio device")
        || text.contains("Failed to initialize audio driver")
}

const OBSERVED: &[(&str, i32)] = &[
    ("pause", ffi::FORMAT_FLAG),
    ("paused-for-cache", ffi::FORMAT_FLAG),
    ("time-pos", ffi::FORMAT_DOUBLE),
    ("duration", ffi::FORMAT_DOUBLE),
    ("hwdec-current", ffi::FORMAT_STRING),
    ("video-codec", ffi::FORMAT_STRING),
    // Source size, not `dwidth`/`dheight`: those are after filters, so RTX Super Resolution would
    // report the upscaled size.
    ("video-params/dw", ffi::FORMAT_INT64),
    ("video-params/dh", ffi::FORMAT_INT64),
    ("osd-width", ffi::FORMAT_INT64),
    ("osd-height", ffi::FORMAT_INT64),
    ("estimated-vf-fps", ffi::FORMAT_DOUBLE),
    ("frame-drop-count", ffi::FORMAT_INT64),
    ("demuxer-cache-time", ffi::FORMAT_DOUBLE),
    ("demuxer-cache-state", ffi::FORMAT_STRING),
    ("volume", ffi::FORMAT_DOUBLE),
    ("mute", ffi::FORMAT_FLAG),
    ("track-list", ffi::FORMAT_STRING),
    // Logged on change only: shows in a bug report when (and whether) the audio output went away.
    ("current-ao", ffi::FORMAT_STRING),
];

impl Player {
    /// Create and pre-warm the single mpv instance.
    pub fn new(
        loaded: &LoadedMpv,
        prefs: Preferences,
        backend: RenderBackend,
        sink: EventSink,
    ) -> Result<Self, PlayerError> {
        crate::surface::set_hdr_output(prefs.hdr_output);
        let mut opts = options::base_options(&prefs, backend);
        // Developer-only override used by the M0 spike to probe `gpu-next` via the render API.
        if let Ok(vo) = std::env::var("DOWNLINK_MPV_VO") {
            opts.retain(|(k, _)| k != "vo");
            opts.push(("vo".to_owned(), vo));
        }
        let engine = Arc::new(Engine::new(loaded, &opts)?);
        log_mpv_version(&engine, &loaded.source);
        let recipe = (loaded.clone(), opts.clone());
        if let Err(e) = engine.request_log_messages("warn") {
            tracing::warn!("could not request mpv log messages: {e}");
        }
        for (i, (name, fmt)) in OBSERVED.iter().enumerate() {
            engine.observe(i as u64 + 1, name, *fmt)?;
        }
        let inner = Arc::new(Inner {
            engine: RwLock::new(engine),
            recipe,
            replaced: Mutex::new(Vec::new()),
            notes: Mutex::new(VecDeque::new()),
            prefs: Mutex::new(prefs),
            shared: Mutex::new(Shared {
                sm: StateMachine::new(),
                request: None,
                policy: RetryPolicy::new(false),
                session: 0,
                stats: Stats::default(),
                load_started: None,
                retry_at: None,
                first_frame_ms: None,
                join_lag_until: None,
                error: None,
                cache_buffering: false,
                paused: false,
                throttle: Throttle::new(Duration::from_millis(100)),
                outbox: Vec::new(),
                state_since: Instant::now(),
                file_loaded: false,
                last_stats: None,
                session_tag: 0,
                session_started: None,
                audio_fell_back: false,
                audio_retry_at: None,
                audio_retried: false,
                audio_pick: None,
                audio_pick_pending: false,
                last_http_status: None,
                decoder_codec: None,
                engine_restarts: 0,
                engine_failure: None,
                video_size: (0, 0),
                output_size: (0, 0),
                rtx_vf: String::new(),
                rtx_applied: false,
                display_hdr_seen: false,
            }),
            cv: Condvar::new(),
            stop: AtomicBool::new(false),
            stats_enabled: AtomicBool::new(false),
            sink,
            epoch: Instant::now(),
            source: loaded.source.clone(),
        });
        let t_inner = inner.clone();
        let thread = std::thread::Builder::new()
            .name("downlink-mpv-events".into())
            .spawn(move || event_loop(&t_inner))
            .map_err(|e| PlayerError::Load(format!("event thread: {e}")))?;
        Ok(Self {
            inner,
            thread: Some(thread),
        })
    }

    /// The engine, for attaching a video surface.
    pub fn engine(&self) -> Arc<Engine> {
        self.inner.eng()
    }

    /// Register a callback run (on the event thread) after the supervisor replaced a dead engine:
    /// the video surface must be re-bound to the new instance.
    pub fn on_engine_replaced(&self, cb: impl Fn(Arc<Engine>) + Send + Sync + 'static) {
        if let Ok(mut v) = self.inner.replaced.lock() {
            v.push(Box::new(cb));
        }
    }

    /// Last 50 notable events (reconnects, HTTP classifications, decoder failures, engine
    /// restarts) for the debug panel and the diagnostics bundle.
    pub fn notes(&self) -> Vec<String> {
        match self.inner.notes.lock() {
            Ok(n) => n.iter().cloned().collect(),
            Err(p) => p.into_inner().iter().cloned().collect(),
        }
    }

    pub fn load_source(&self) -> &LoadSource {
        &self.inner.source
    }

    /// Update preferences. Everything that can change on a running instance is applied now
    /// (hwdec, deinterlace, languages, audio device and mode, subtitle style); the live buffer
    /// applies from the next `play`.
    pub fn set_preferences(&self, prefs: Preferences) {
        crate::surface::set_hdr_output(prefs.hdr_output);
        let engine = self.inner.eng();
        for (k, v) in prefs.live_options() {
            if let Err(e) = engine.set_property(&k, &v) {
                tracing::warn!("preference `{k}` not applied: {e}");
            }
        }
        if !prefs.performance_mode && self.preferences().performance_mode {
            restore_option_defaults(&engine, crate::options::PERFORMANCE_OPTIONS);
        }
        if let Ok(mut p) = self.inner.prefs.lock() {
            *p = prefs;
        }
        let mut s = lock(&self.inner);
        apply_rtx_filter(&self.inner, &mut s);
    }

    pub fn preferences(&self) -> Preferences {
        match self.inner.prefs.lock() {
            Ok(p) => p.clone(),
            Err(p) => p.into_inner().clone(),
        }
    }

    /// Output devices (`audio-device-list`).
    pub fn audio_devices(&self) -> Vec<AudioDevice> {
        self.inner
            .eng()
            .get_property("audio-device-list")
            .map(|j| parse_audio_devices(&j))
            .unwrap_or_default()
    }

    /// Choose an output device (`None` = auto) and re-evaluate the audio mode for it. Returns
    /// the mode actually in effect (passthrough falls back to surround on unsupported devices).
    pub fn set_audio_device(&self, name: Option<String>) -> crate::options::AudioMode {
        let mut prefs = self.preferences();
        prefs.audio_device = name;
        let mode = prefs.audio_mode_effective();
        self.set_preferences(prefs);
        mode
    }

    /// Turn the 1 Hz `session://stats` stream on or off (only on while the info panel is open).
    pub fn set_stats_enabled(&self, on: bool) {
        self.inner.stats_enabled.store(on, Ordering::SeqCst);
    }

    fn lock(&self) -> MutexGuard<'_, Shared> {
        lock(&self.inner)
    }

    /// Enter `Resolving` (the caller is resolving a play plan). Optional before [`Player::play`].
    pub fn begin_resolving(&self) {
        let mut s = self.lock();
        go(&self.inner, &mut s, SessionState::Resolving, None);
    }

    /// Zap: `loadfile <url> replace` on the pre-warmed instance. Starts a new session.
    pub fn play(&self, req: PlayRequest) -> Result<u64, PlayerError> {
        let mut s = self.lock();
        s.session += 1;
        s.session_tag = session_tag(s.session);
        s.session_started = Some(Instant::now());
        s.policy = RetryPolicy::new(req.failover_capable);
        s.request = Some(req);
        s.error = None;
        s.first_frame_ms = None;
        s.retry_at = None;
        s.cache_buffering = false;
        s.paused = false;
        s.file_loaded = false;
        s.last_http_status = None;
        s.decoder_codec = None;
        s.engine_restarts = 0;
        s.engine_failure = None;
        s.audio_pick = None;
        s.audio_pick_pending = false;
        restore_audio_output(&self.inner, &mut s);
        s.audio_retried = false;
        s.stats = Stats::default();
        go(
            &self.inner,
            &mut s,
            SessionState::Connecting,
            Some("loadfile".into()),
        );
        let session = s.session;
        match load_current(&self.inner, &mut s) {
            Ok(()) => Ok(session),
            Err(e) => {
                s.error = Some(e.to_string());
                go(
                    &self.inner,
                    &mut s,
                    SessionState::Failed,
                    Some(e.to_string()),
                );
                Err(e)
            }
        }
    }

    /// Load an alternate stream after [`PlayerEvent::FailoverNeeded`]; counts as the final attempt.
    pub fn play_alternate(&self, req: PlayRequest) -> Result<(), PlayerError> {
        let mut s = self.lock();
        s.policy.on_escalated();
        s.request = Some(req);
        s.error = None;
        s.retry_at = None;
        go(
            &self.inner,
            &mut s,
            SessionState::Connecting,
            Some("alternate stream".into()),
        );
        load_current(&self.inner, &mut s)
    }

    /// Fail the session without touching mpv (play plan could not be built, for example).
    pub fn mark_failed(&self, message: String) {
        let mut s = self.lock();
        s.request = None;
        s.retry_at = None;
        s.load_started = None;
        s.error = Some(message.clone());
        go(&self.inner, &mut s, SessionState::Failed, Some(message));
    }

    /// Stop and release the stream (zap away, navigate away, sleep, quit).
    pub fn stop(&self) -> Result<(), PlayerError> {
        let mut s = self.lock();
        s.request = None;
        s.retry_at = None;
        s.load_started = None;
        let r = self.inner.eng().command(&["stop"]);
        go(&self.inner, &mut s, SessionState::Stopped, None);
        r
    }

    pub fn command(&self, cmd: PlayerCommand) -> Result<(), PlayerError> {
        let eng = self.inner.eng();
        let e = &eng;
        match cmd {
            PlayerCommand::Pause => e.set_property("pause", "yes"),
            PlayerCommand::Resume => e.set_property("pause", "no"),
            PlayerCommand::TogglePause => e.command(&["cycle", "pause"]),
            PlayerCommand::SeekRelative { secs } => {
                self.lock().join_lag_until = None;
                seek(e, secs, "relative")
            }
            PlayerCommand::SeekAbsolute { secs } => {
                self.lock().join_lag_until = None;
                seek(e, secs, "absolute")
            }
            PlayerCommand::Volume { percent } => {
                e.set_property("volume", &percent.min(130).to_string())
            }
            PlayerCommand::Mute { muted } => {
                e.set_property("mute", if muted { "yes" } else { "no" })
            }
            PlayerCommand::AudioTrack { id } => {
                {
                    let mut s = self.lock();
                    s.audio_pick = AudioPick::of(id, &s.stats.tracks);
                    s.audio_pick_pending = false;
                }
                e.set_property("aid", &id.to_string())
            }
            PlayerCommand::SubtitleTrack { id } => {
                e.set_property("sid", &id.map_or("no".to_owned(), |i| i.to_string()))
            }
        }
    }

    pub fn snapshot(&self) -> PlayerSnapshot {
        snapshot(&self.lock())
    }

    /// Last 50 timestamped transitions (debug panel).
    pub fn history(&self) -> Vec<Transition> {
        self.lock().sm.history().cloned().collect()
    }

    /// Block until `pred(state)` holds or `timeout` elapses. Returns the final snapshot.
    pub fn wait_for(
        &self,
        pred: impl Fn(SessionState) -> bool,
        timeout: Duration,
    ) -> PlayerSnapshot {
        let deadline = Instant::now() + timeout;
        let mut s = self.lock();
        while !pred(s.sm.state()) {
            let now = Instant::now();
            if now >= deadline {
                break;
            }
            s = match self.inner.cv.wait_timeout(s, deadline - now) {
                Ok((g, _)) => g,
                Err(p) => p.into_inner().0,
            };
        }
        snapshot(&s)
    }

    /// A few mpv properties for the info panel and bug reports (`hwdec-current` etc.).
    pub fn diagnostics(&self) -> Vec<(String, String)> {
        const NAMES: &[&str] = &[
            "mpv-version",
            "ffmpeg-version",
            "current-vo",
            "hwdec-current",
            "hwdec",
            "video-codec",
            "video-format",
            "hw-pixelformat",
            "video-params/pixelformat",
            "video-params/colormatrix",
            "video-params/gamma",
            "video-params/primaries",
            "estimated-vf-fps",
            "container-fps",
            "frame-drop-count",
            "decoder-frame-drop-count",
            "avsync",
            "audio-codec-name",
            "cache-secs",
            "demuxer-readahead-secs",
            "demuxer-max-bytes",
        ];
        NAMES
            .iter()
            .filter_map(|n| {
                self.inner
                    .eng()
                    .get_property(n)
                    .map(|v| ((*n).to_owned(), v))
            })
            .collect()
    }
}

/// How long after the first frame the join latency keeps being measured.
const JOIN_LAG_WINDOW: Duration = Duration::from_secs(5);

/// After an audio output failed to open, how long to play silent before trying it once more.
const AUDIO_RETRY_AFTER: Duration = Duration::from_secs(3);

/// Undo an `ao=null` fallback: hand mpv the real output list again (setting `ao` reloads the audio
/// chain on a playing file). No-op unless the session fell back.
fn restore_audio_output(inner: &Inner, s: &mut Shared) {
    s.audio_retry_at = None;
    if !s.audio_fell_back {
        return;
    }
    s.audio_fell_back = false;
    match inner.eng().set_property("ao", options::AUDIO_OUTPUTS) {
        Ok(()) => tracing::info!("retrying the audio output"),
        Err(e) => tracing::warn!("could not restore the audio output: {e}"),
    }
}

/// Inside the measuring window, while live and actually playing (a pause, an underrun or a user
/// seek would be counted as latency), fold the current gap to the cache end into the join latency.
fn update_join_lag(s: &mut Shared) {
    let Some(until) = s.join_lag_until else {
        return;
    };
    if Instant::now() > until {
        s.join_lag_until = None;
        return;
    }
    let live = s.request.as_ref().is_some_and(|r| r.profile.is_live());
    if !live || s.sm.state() != SessionState::Playing {
        return;
    }
    if let (Some(pos), Some((_, end))) = (s.stats.position, s.stats.seek_range) {
        s.stats.join_lag = Some(crate::timeshift::join_lag(s.stats.join_lag, end, pos));
    }
}

fn seek(e: &Engine, secs: f64, mode: &str) -> Result<(), PlayerError> {
    if !secs.is_finite() {
        return Err(PlayerError::InvalidArgument("seek position".into()));
    }
    e.command(&["seek", &format!("{secs:.3}"), mode])
}

impl Drop for Player {
    fn drop(&mut self) {
        self.inner.stop.store(true, Ordering::SeqCst);
        self.inner.eng().wakeup();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn lock(inner: &Inner) -> MutexGuard<'_, Shared> {
    match inner.shared.lock() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
    }
}

fn snapshot(s: &Shared) -> PlayerSnapshot {
    PlayerSnapshot {
        state: Some(s.sm.state()),
        session: s.session,
        attempt: s.policy.attempts(),
        position_secs: s.stats.position,
        duration_secs: s.stats.duration,
        buffering_on_cache: s.cache_buffering,
        hwdec_current: s.stats.hwdec.clone(),
        video_codec: s.stats.codec.clone(),
        width: s.stats.width,
        height: s.stats.height,
        fps: s.stats.fps,
        dropped_frames: s.stats.dropped,
        first_frame_ms: s.first_frame_ms,
        error: s.error.clone(),
        mode: s.request.as_ref().map(|r| r.mode),
        buffered_secs: match (s.stats.cache_time, s.stats.position) {
            (Some(c), Some(p)) => Some((c - p).max(0.0)),
            _ => None,
        },
        volume: s.stats.volume,
        muted: s.stats.muted,
        tracks: s.stats.tracks.clone(),
        reconnecting: s.policy.attempts() > 1
            && matches!(
                s.sm.state(),
                SessionState::Resolving | SessionState::Connecting | SessionState::Buffering
            ),
        failure: (s.sm.state() == SessionState::Failed).then(|| {
            if let Some(id) = &s.engine_failure {
                FailureInfo {
                    kind: FailureKind::Engine,
                    http_status: None,
                    codec: None,
                    crash_id: Some(id.clone()),
                }
            } else {
                let mut f = classify_failure(
                    s.last_http_status,
                    s.decoder_codec.as_deref(),
                    &s.stats.tracks,
                );
                if f.kind == FailureKind::Codec && f.codec.is_none() {
                    f.codec = s.stats.codec.clone();
                }
                f
            }
        }),
        waiting_on: waiting_on(
            s.sm.state(),
            s.state_since.elapsed(),
            s.file_loaded,
            s.first_frame_ms.is_some(),
        ),
        seek_range: s.stats.seek_range,
        live_anchor: s.stats.live_anchor,
        join_lag_secs: s.stats.join_lag,
    }
}

fn go(inner: &Inner, s: &mut Shared, to: SessionState, note: Option<String>) -> bool {
    let ok = s.sm.transition(to, note, unix_ms()).is_ok();
    if ok {
        s.state_since = Instant::now();
        s.throttle.mark_dirty();
        inner.cv.notify_all();
    }
    ok
}

/// Issue `loadfile` for the current request (per-file headers and profile options only).
fn load_current(inner: &Inner, s: &mut Shared) -> Result<(), PlayerError> {
    let Some(req) = s.request.clone() else {
        return Err(PlayerError::NotPlaying);
    };
    let prefs = match inner.prefs.lock() {
        Ok(p) => p.clone(),
        Err(p) => p.into_inner().clone(),
    };
    let opts = options::loadfile_options(
        req.profile,
        &prefs,
        &req.headers,
        req.start_secs,
        req.start_paused,
    );
    // Only the first load starts paused; a reload (retry) must not freeze a session the user resumed.
    if let Some(r) = s.request.as_mut() {
        r.start_paused = false;
    }
    s.load_started = Some(Instant::now());
    s.first_frame_ms = None;
    // A new file starts a new timeline and a new cache.
    s.stats.seek_range = None;
    s.stats.live_anchor = None;
    s.stats.join_lag = None;
    s.join_lag_until = None;
    s.audio_pick_pending = s.audio_pick.is_some();
    // The new file's size is unknown until its video params arrive; the profile may differ.
    s.video_size = (0, 0);
    rtx_filter_for(inner, s, &prefs, req.profile);
    inner.eng().command_named(
        "loadfile",
        &[("url", &req.url), ("flags", "replace"), ("options", &opts)],
    )
}

/// Bring the engine's RTX Video filter in line with the preferences, the current profile and the
/// video/output sizes. No-op unless the chain actually changes (changing `vf` rebuilds the filter).
fn apply_rtx_filter(inner: &Inner, s: &mut Shared) {
    let Some(profile) = s.request.as_ref().map(|r| r.profile) else {
        return;
    };
    let prefs = match inner.prefs.lock() {
        Ok(p) => p.clone(),
        Err(p) => p.into_inner().clone(),
    };
    rtx_filter_for(inner, s, &prefs, profile);
}

fn rtx_filter_for(inner: &Inner, s: &mut Shared, prefs: &Preferences, profile: Profile) {
    let caps = crate::gpu::video_caps();
    let scale = options::rtx_scale(s.video_size, s.output_size);
    let display_hdr = crate::surface::display_hdr();
    s.display_hdr_seen = display_hdr;
    let vf = options::rtx_video_filter(prefs, profile, scale, caps.rtx_video, display_hdr);
    if vf == s.rtx_vf {
        return;
    }
    match inner.eng().set_property("vf", &vf) {
        Ok(()) => {
            tracing::info!(filter = %vf, "RTX Video filter");
            s.rtx_vf = vf;
            s.rtx_applied = true;
        }
        Err(e) => {
            tracing::warn!("RTX Video filter `{vf}` not applied: {e}");
            // Remember it anyway so a failing chain is not retried on every resize.
            s.rtx_vf = vf;
            s.rtx_applied = false;
        }
    }
}

fn on_failure(inner: &Inner, s: &mut Shared, cause: FailureCause) {
    s.load_started = None;
    match s.policy.on_failure(&cause) {
        RetryDecision::RetrySame { after, attempt } => {
            go(
                inner,
                s,
                SessionState::Connecting,
                Some(format!("retry {attempt}: {}", cause.describe())),
            );
            s.retry_at = Some(Instant::now() + after);
            note(
                inner,
                format!("reconnecting (attempt {attempt}): {}", cause.describe()),
            );
        }
        RetryDecision::AskForStreamList { last_error } => {
            note(
                inner,
                format!("reconnect failed, asking for the next stream: {last_error}"),
            );
            s.error = Some(last_error.clone());
            release_engine(inner);
            go(inner, s, SessionState::Failed, Some(last_error.clone()));
            s.outbox.push(PlayerEvent::FailoverNeeded {
                session: s.session,
                last_error,
            });
        }
        RetryDecision::GiveUp { last_error } => {
            note(inner, format!("giving up: {last_error}"));
            s.error = Some(last_error.clone());
            release_engine(inner);
            go(inner, s, SessionState::Failed, Some(last_error));
        }
    }
}

/// A session gave up: make sure mpv is not still half-way through the failed load. Without this a
/// slow stream can start playing behind the error overlay (the state machine rightly ignores
/// first-frame events once `Failed`), and the engine is not idle for the next `loadfile`.
fn release_engine(inner: &Inner) {
    if let Err(e) = inner.eng().command(&["stop"]) {
        tracing::debug!("stop after a failed session: {e}");
    }
}

fn handle_event(inner: &Inner, ev: EngineEvent) {
    let mut s = lock(inner);
    match ev {
        EngineEvent::StartFile => {
            if s.request.is_some() {
                s.file_loaded = false;
                go(inner, &mut s, SessionState::Connecting, None);
            }
        }
        EngineEvent::FileLoaded => {
            if s.request.is_some() {
                s.file_loaded = true;
                go(
                    inner,
                    &mut s,
                    SessionState::Buffering,
                    Some("first data".into()),
                );
            }
        }
        EngineEvent::PlaybackRestart => {
            if s.request.is_some()
                && matches!(
                    s.sm.state(),
                    SessionState::Connecting | SessionState::Buffering
                )
            {
                if let Some(t) = s.load_started.take() {
                    s.first_frame_ms = Some(t.elapsed().as_millis() as u64);
                    s.join_lag_until = Some(Instant::now() + JOIN_LAG_WINDOW);
                }
                s.policy.on_playing();
                let target = if s.paused {
                    SessionState::Paused
                } else {
                    SessionState::Playing
                };
                go(inner, &mut s, target, Some("first frame".into()));
                update_join_lag(&mut s);
            }
        }
        EngineEvent::EndFile { reason, error } => match reason {
            EndReason::Error if s.request.is_some() => {
                let e = if error.is_empty() {
                    "playback failed".to_owned()
                } else {
                    error
                };
                on_failure(inner, &mut s, FailureCause::EndFileError(e));
            }
            EndReason::Eof if s.request.is_some() => {
                if s.request.as_ref().is_some_and(|r| r.profile.is_live()) {
                    on_failure(inner, &mut s, FailureCause::UnexpectedEof);
                } else {
                    s.request = None;
                    go(
                        inner,
                        &mut s,
                        SessionState::Stopped,
                        Some("end of media".into()),
                    );
                }
            }
            // Stop/redirect/quit are our own `loadfile replace` and `stop`; nothing to do.
            _ => {}
        },
        EngineEvent::Property { name, value } => handle_property(inner, &mut s, &name, value),
        EngineEvent::Log { level, text, .. } => {
            let text = scrub_urls(text.trim_end());
            if let Some(code) = parse_http_status(&text) {
                s.last_http_status = Some(code);
                note(inner, format!("server answered HTTP {code}"));
            }
            if let Some(codec) = parse_decoder_codec(&text) {
                note(inner, format!("no decoder for codec {codec}"));
                s.decoder_codec = Some(codec);
            }
            if is_audio_open_failure(&text) && !s.audio_fell_back {
                // No usable audio device right now (VM, headless, or a Windows endpoint that is
                // busy or being reset): play silent instead of failing, then try again once in
                // this session and again on the next play.
                s.audio_fell_back = true;
                if s.request.is_some() && !s.audio_retried {
                    s.audio_retry_at = Some(Instant::now() + AUDIO_RETRY_AFTER);
                }
                note(
                    inner,
                    "audio output could not be opened; playing without sound".into(),
                );
                match inner.eng().set_property("ao", "null") {
                    Ok(()) => tracing::warn!(
                        "audio output could not be opened; continuing without sound (ao=null)"
                    ),
                    Err(e) => tracing::warn!("could not switch to ao=null: {e}"),
                }
            }
            let level = if is_expected_probe_noise(&text)
                || (s.audio_fell_back && level == "error") && is_audio_open_failure(&text)
            {
                "debug".to_owned()
            } else {
                level
            };
            s.outbox.push(PlayerEvent::Log { level, text });
        }
        _ => {}
    }
}

/// After a reload, select the audio track the user had chosen (once per load).
fn restore_audio_pick(inner: &Inner, s: &mut Shared) {
    if !s.audio_pick_pending || s.request.is_none() {
        return;
    }
    let Some(pick) = s.audio_pick.clone() else {
        return;
    };
    if !s.stats.tracks.iter().any(|t| t.kind == "audio") {
        return;
    }
    s.audio_pick_pending = false;
    let Some(id) = match_audio_pick(&pick, &s.stats.tracks) else {
        return;
    };
    if s.stats
        .tracks
        .iter()
        .any(|t| t.kind == "audio" && t.id == id && t.selected)
    {
        return;
    }
    if let Err(e) = inner.eng().set_property("aid", &id.to_string()) {
        tracing::debug!("could not restore the audio track: {e}");
    }
}

fn handle_property(inner: &Inner, s: &mut Shared, name: &str, value: PropValue) {
    match (name, value) {
        ("pause", PropValue::Flag(p)) => {
            s.paused = p;
            if p && matches!(
                s.sm.state(),
                SessionState::Playing | SessionState::Buffering
            ) {
                go(inner, s, SessionState::Paused, None);
            } else if !p && s.sm.state() == SessionState::Paused {
                go(inner, s, SessionState::Playing, None);
            }
        }
        ("paused-for-cache", PropValue::Flag(b)) => {
            s.cache_buffering = b;
            if b && s.sm.state() == SessionState::Playing {
                go(
                    inner,
                    s,
                    SessionState::Buffering,
                    Some("cache underrun".into()),
                );
            } else if !b && s.sm.state() == SessionState::Buffering && s.load_started.is_none() {
                go(inner, s, SessionState::Playing, None);
            }
            s.throttle.mark_dirty();
        }
        ("time-pos", PropValue::Double(v)) => {
            s.stats.position = Some(v);
            update_join_lag(s);
            s.throttle.mark_dirty();
        }
        ("duration", v) => {
            s.stats.duration = if let PropValue::Double(d) = v {
                Some(d)
            } else {
                None
            };
            s.throttle.mark_dirty();
        }
        ("demuxer-cache-time", v) => {
            s.stats.cache_time = if let PropValue::Double(d) = v {
                Some(d)
            } else {
                None
            };
            s.throttle.mark_dirty();
        }
        ("demuxer-cache-state", v) => {
            let range = if let PropValue::Str(j) = v {
                crate::timeshift::parse_seek_range(&j, s.stats.position)
            } else {
                None
            };
            s.stats.seek_range = range;
            let live = s.request.as_ref().is_some_and(|r| r.profile.is_live());
            if let (true, Some((_, end))) = (live, range) {
                s.stats.live_anchor = Some(crate::timeshift::advance_anchor(
                    s.stats.live_anchor,
                    end,
                    unix_ms(),
                ));
            }
            update_join_lag(s);
            s.throttle.mark_dirty();
        }
        ("volume", PropValue::Double(v)) => {
            s.stats.volume = Some(v);
            s.throttle.mark_dirty();
        }
        ("mute", PropValue::Flag(m)) => {
            s.stats.muted = m;
            s.throttle.mark_dirty();
        }
        ("track-list", v) => {
            s.stats.tracks = if let PropValue::Str(j) = v {
                parse_tracks(&j)
            } else {
                Vec::new()
            };
            restore_audio_pick(inner, s);
            s.throttle.mark_dirty();
        }
        ("current-ao", v) => {
            let ao = if let PropValue::Str(t) = v {
                t
            } else {
                "none".to_owned()
            };
            tracing::info!(ao = %ao, playing = s.request.is_some(), "audio output");
        }
        ("hwdec-current", v) => {
            s.stats.hwdec = if let PropValue::Str(t) = v {
                Some(t)
            } else {
                None
            };
            s.throttle.mark_dirty();
        }
        ("video-codec", v) => {
            s.stats.codec = if let PropValue::Str(t) = v {
                Some(t)
            } else {
                None
            };
            s.throttle.mark_dirty();
        }
        ("video-params/dw", v) => {
            s.stats.width = if let PropValue::Int(i) = v {
                Some(i)
            } else {
                None
            };
            s.video_size.0 = s.stats.width.unwrap_or(0);
            apply_rtx_filter(inner, s);
            s.throttle.mark_dirty();
        }
        ("video-params/dh", v) => {
            s.stats.height = if let PropValue::Int(i) = v {
                Some(i)
            } else {
                None
            };
            s.video_size.1 = s.stats.height.unwrap_or(0);
            apply_rtx_filter(inner, s);
            s.throttle.mark_dirty();
        }
        ("osd-width", v) => {
            s.output_size.0 = if let PropValue::Int(i) = v { i } else { 0 };
            apply_rtx_filter(inner, s);
        }
        ("osd-height", v) => {
            s.output_size.1 = if let PropValue::Int(i) = v { i } else { 0 };
            apply_rtx_filter(inner, s);
        }
        ("estimated-vf-fps", v) => {
            s.stats.fps = if let PropValue::Double(d) = v {
                Some(d)
            } else {
                None
            };
            s.throttle.mark_dirty();
        }
        ("frame-drop-count", v) => {
            s.stats.dropped = if let PropValue::Int(i) = v {
                Some(i)
            } else {
                None
            };
            s.throttle.mark_dirty();
        }
        _ => {}
    }
}

fn tick(inner: &Inner) {
    let mut s = lock(inner);
    let now = Instant::now();
    // The window moved to a monitor with HDR on/off (or HDR was toggled): RTX HDR follows.
    if crate::surface::display_hdr() != s.display_hdr_seen {
        apply_rtx_filter(inner, &mut s);
        s.throttle.mark_dirty();
    }
    if let Some(t) = s.audio_retry_at
        && now >= t
    {
        s.audio_retried = true;
        restore_audio_output(inner, &mut s);
    }
    if let Some(t) = s.retry_at
        && now >= t
    {
        s.retry_at = None;
        if let Err(e) = load_current(inner, &mut s) {
            let msg = e.to_string();
            s.error = Some(msg.clone());
            go(inner, &mut s, SessionState::Failed, Some(msg));
        }
    }
    if let Some(t) = s.load_started
        && now.duration_since(t) >= NO_FRAME_TIMEOUT
        && matches!(
            s.sm.state(),
            SessionState::Connecting | SessionState::Buffering
        )
    {
        on_failure(inner, &mut s, FailureCause::NoFrameTimeout);
    }
    if matches!(
        s.sm.state(),
        SessionState::Connecting | SessionState::Buffering
    ) && s.state_since.elapsed() >= WAITING_AFTER
        && s.state_since.elapsed() < WAITING_AFTER + Duration::from_millis(250)
    {
        // Crossed the 3 s mark: let the UI say what it is waiting on.
        s.throttle.mark_dirty();
    }
    if inner.stats_enabled.load(Ordering::SeqCst)
        && s.last_stats
            .is_none_or(|t| now.duration_since(t) >= Duration::from_secs(1))
    {
        s.last_stats = Some(now);
        let stats = collect_stats(inner, &s);
        s.outbox.push(PlayerEvent::Stats(stats));
    }
    if s.throttle.poll(now.duration_since(inner.epoch)) {
        let snap = snapshot(&s);
        s.outbox.push(PlayerEvent::State(snap));
    }
}

fn note(inner: &Inner, msg: String) {
    tracing::debug!(target: "player", "{msg}");
    if let Ok(mut n) = inner.notes.lock() {
        if n.len() >= 50 {
            n.pop_front();
        }
        n.push_back(format!("{} {msg}", unix_ms()));
    }
}

/// Dropped frames shown in the info panel: VO drops (`frame-drop-count`) plus decoder drops
/// (`decoder-frame-drop-count`). `None` only when mpv exposes neither.
fn total_dropped(vo: Option<i64>, decoder: Option<i64>) -> Option<i64> {
    match (vo, decoder) {
        (None, None) => None,
        (a, b) => Some(a.unwrap_or(0).saturating_add(b.unwrap_or(0))),
    }
}

/// A random 32-bit tag for a playback session (no RNG dependency: std's randomly keyed hasher).
fn session_tag(session: u64) -> u32 {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u64(session);
    h.write_i64(unix_ms());
    (h.finish() & 0xffff_ffff) as u32
}

fn collect_stats(inner: &Inner, s: &Shared) -> StatsSnapshot {
    let eng = inner.eng();
    let e = &eng;
    let num = |name: &str| e.get_property(name).and_then(|v| v.parse::<f64>().ok());
    let bitrate = match (num("video-bitrate"), num("audio-bitrate")) {
        (None, None) => None,
        (v, a) => Some(((v.unwrap_or(0.0) + a.unwrap_or(0.0)) / 1000.0).round() as u32),
    };
    let transfer = e.get_property("video-params/gamma").filter(|g| g != "auto");
    let hdr = transfer.as_deref().map(is_hdr_transfer);
    let (rtx_upscale, rtx_hdr_requested) = if s.rtx_applied {
        options::rtx_filter_parts(&s.rtx_vf)
    } else {
        (None, false)
    };
    // After filters: PQ out of an SDR source means RTX HDR is running.
    let rtx_hdr_active = match (rtx_hdr_requested, hdr) {
        (true, Some(false)) => e
            .get_property("video-out-params/gamma")
            .filter(|g| g != "auto")
            .map(|g| is_hdr_transfer(&g)),
        _ => None,
    };
    let shown_hdr = hdr == Some(true) || rtx_hdr_active == Some(true);
    let tone_mapped = match (shown_hdr, e.get_property("video-target-params/gamma")) {
        (true, Some(t)) if t != "auto" => Some(!is_hdr_transfer(&t)),
        _ => None,
    };
    StatsSnapshot {
        resolution: match (s.stats.width, s.stats.height) {
            (Some(w), Some(h)) => Some(format!("{w}x{h}")),
            _ => None,
        },
        // `video-format` is the short codec name ("h264"); `video-codec` is ffmpeg's long description
        // ("H.264 / AVC / MPEG-4 AVC / MPEG-4 part 10").
        video_codec: e
            .get_property("video-format")
            .filter(|f| !f.is_empty())
            .or_else(|| s.stats.codec.clone()),
        audio_codec: e.get_property("audio-codec-name"),
        bitrate_kbps: bitrate,
        dropped_frames: total_dropped(
            num("frame-drop-count")
                .map(|v| v as i64)
                .or(s.stats.dropped),
            num("decoder-frame-drop-count").map(|v| v as i64),
        ),
        buffer_secs: num("demuxer-cache-duration"),
        deinterlace: e.get_property("deinterlace"),
        hwdec_current: s.stats.hwdec.clone(),
        source_index: s.request.as_ref().map_or(0, |r| r.source_index),
        fps: s.stats.fps,
        hdr,
        transfer,
        tone_mapped,
        primaries: e
            .get_property("video-params/primaries")
            .filter(|v| v != "auto"),
        rtx_upscale,
        rtx_hdr_requested,
        rtx_hdr_active,
        rtx_hdr_sdr_display: crate::gpu::video_caps().rtx_video
            && cfg!(target_os = "windows")
            && !crate::surface::display_hdr()
            && match inner.prefs.lock() {
                Ok(p) => options::rtx_hdr_wanted(&p),
                Err(p) => options::rtx_hdr_wanted(&p.into_inner()),
            },
        bit_depth: e
            .get_property("video-params/hw-pixelformat")
            .or_else(|| e.get_property("video-params/pixelformat"))
            .and_then(|f| bit_depth(&f)),
        audio_channels: e.get_property("audio-params/hr-channels"),
        audio_sample_rate: num("audio-params/samplerate").map(|r| r.round() as u32),
        download_kbps: num("cache-speed").map(|b| (b * 8.0 / 1000.0).round() as u32),
        avsync_ms: num("avsync").map(|a| a * 1000.0),
        container: e.get_property("file-format"),
        output_resolution: match (num("video-out-params/dw"), num("video-out-params/dh")) {
            (Some(w), Some(h)) if w > 0.0 && h > 0.0 => Some(format!("{w:.0}x{h:.0}")),
            _ => None,
        },
        display_transfer: e
            .get_property("video-target-params/gamma")
            .filter(|g| g != "auto"),
        display_peak_nits: num("video-target-params/max-luma").filter(|n| *n > 0.0),
        video_profile: e
            .get_property("current-tracks/video/codec-profile")
            .filter(|p| !p.is_empty() && p != "unknown"),
        audio_profile: e
            .get_property("current-tracks/audio/codec-profile")
            .filter(|p| !p.is_empty() && p != "unknown"),
        session_tag: s.session_started.map(|_| format!("{:08x}", s.session_tag)),
        session_secs: s.session_started.map(|t| t.elapsed().as_secs()),
    }
}

fn flush(inner: &Inner) {
    let events = std::mem::take(&mut lock(inner).outbox);
    for e in events {
        (inner.sink)(e);
    }
}

fn event_loop(inner: &Arc<Inner>) {
    while !inner.stop.load(Ordering::SeqCst) {
        let ev = inner.eng().wait_event(0.05);
        if ev == EngineEvent::Shutdown {
            if inner.stop.load(Ordering::SeqCst) {
                break;
            }
            supervise_engine_death(inner);
            flush(inner);
            continue;
        }
        handle_event(inner, ev);
        tick(inner);
        flush(inner);
    }
}

/// The mpv instance shut down on its own. First death in a session: build a new engine, tell the
/// surface to rebind, replay the request. Second death: fail with an engine error and a crash id.
/// (A hard crash inside libmpv takes the whole process; only a clean shutdown is recoverable.)
fn supervise_engine_death(inner: &Arc<Inner>) {
    let crash_id = new_crash_id();
    let (restart, replay) = {
        let mut s = lock(inner);
        s.engine_restarts += 1;
        (s.engine_restarts == 1, s.request.is_some())
    };
    note(
        inner,
        format!("engine died (crash id {crash_id}, restart allowed: {restart})"),
    );
    tracing::error!("mpv engine shut down unexpectedly (crash id {crash_id})");
    if restart {
        match rebuild_engine(inner) {
            Ok(()) => {
                let mut s = lock(inner);
                // The new engine starts with the real audio outputs.
                s.audio_fell_back = false;
                s.audio_retry_at = None;
                note(inner, format!("engine restarted (crash id {crash_id})"));
                if replay {
                    go(
                        inner,
                        &mut s,
                        SessionState::Connecting,
                        Some("engine restarted".into()),
                    );
                    if let Err(e) = load_current(inner, &mut s) {
                        let msg = e.to_string();
                        s.error = Some(msg.clone());
                        s.engine_failure = Some(crash_id);
                        go(inner, &mut s, SessionState::Failed, Some(msg));
                    }
                }
                return;
            }
            Err(e) => tracing::error!("engine restart failed: {e}"),
        }
    }
    // Out of restarts for this session (or the rebuild failed). A dead handle reports shutdown
    // at once; do not spin on it until the next `play` resets the restart budget and rebuilds.
    std::thread::sleep(Duration::from_millis(250));
    let mut s = lock(inner);
    s.engine_failure = Some(crash_id.clone());
    s.error = Some("The playback engine stopped unexpectedly.".to_owned());
    s.request = None;
    s.retry_at = None;
    s.load_started = None;
    go(
        inner,
        &mut s,
        SessionState::Failed,
        Some(format!("engine failure {crash_id}")),
    );
}

/// Put the given options back to mpv's own defaults (read from `option-info`, so no default is
/// hard-coded and a newer mpv's defaults are honoured).
fn restore_option_defaults(engine: &Engine, options: &[(&str, &str)]) {
    for (k, _) in options {
        let Some(default) = engine.get_property(&format!("option-info/{k}/default-value")) else {
            tracing::warn!("no default for mpv option `{k}`");
            continue;
        };
        if let Err(e) = engine.set_property(k, &default) {
            tracing::warn!("could not restore `{k}`: {e}");
        }
    }
}

fn rebuild_engine(inner: &Arc<Inner>) -> Result<(), PlayerError> {
    let (loaded, opts) = &inner.recipe;
    // Volume and mute live on the engine: a multiview tile (or the main player while a tile has the
    // audio) is muted, and a fresh engine would come back audible next to the audible slot.
    let (volume, muted) = {
        let s = lock(inner);
        (s.stats.volume, s.stats.muted)
    };
    let engine = Arc::new(Engine::new(loaded, opts)?);
    if let Some(v) = volume {
        let _ = engine.set_property("volume", &v.to_string());
    }
    let _ = engine.set_property("mute", if muted { "yes" } else { "no" });
    if let Err(e) = engine.request_log_messages("warn") {
        tracing::warn!("could not request mpv log messages: {e}");
    }
    for (i, (name, fmt)) in OBSERVED.iter().enumerate() {
        engine.observe(i as u64 + 1, name, *fmt)?;
    }
    let prefs = match inner.prefs.lock() {
        Ok(p) => p.clone(),
        Err(p) => p.into_inner().clone(),
    };
    for (k, v) in prefs.live_options() {
        let _ = engine.set_property(&k, &v);
    }
    // The recipe holds the options from start-up, which may include a performance mode turned
    // off since.
    if !prefs.performance_mode {
        restore_option_defaults(&engine, crate::options::PERFORMANCE_OPTIONS);
    }
    // The new engine has no `vf`; the replayed `loadfile` re-applies the RTX chain.
    {
        let mut s = lock(inner);
        s.rtx_vf.clear();
        s.rtx_applied = false;
    }
    match inner.engine.write() {
        Ok(mut g) => *g = engine.clone(),
        Err(p) => *p.into_inner() = engine.clone(),
    }
    if let Ok(cbs) = inner.replaced.lock() {
        for cb in cbs.iter() {
            cb(engine.clone());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::total_dropped;

    #[test]
    fn dropped_frames_combine_vo_and_decoder() {
        assert_eq!(total_dropped(None, None), None);
        assert_eq!(total_dropped(Some(0), Some(0)), Some(0));
        assert_eq!(total_dropped(Some(3), None), Some(3));
        assert_eq!(total_dropped(None, Some(4)), Some(4));
        assert_eq!(total_dropped(Some(3), Some(4)), Some(7));
    }

    use super::*;

    #[test]
    fn mpv_version_parses() {
        assert_eq!(parse_mpv_version("mpv v0.42.0-dirty"), Some((0, 42)));
        assert_eq!(parse_mpv_version("mpv 0.40.0"), Some((0, 40)));
        assert_eq!(parse_mpv_version(""), None);
    }

    #[test]
    fn hdr_and_bit_depth_from_video_params() {
        assert!(is_hdr_transfer("pq"));
        assert!(is_hdr_transfer("hlg"));
        assert!(!is_hdr_transfer("bt.1886"));
        assert!(!is_hdr_transfer("srgb"));
        for (f, d) in [
            ("yuv420p", Some(8)),
            ("nv12", Some(8)),
            ("nv16", Some(8)),
            ("yuv420p10le", Some(10)),
            ("yuv420p10", Some(10)),
            ("p010", Some(10)),
            ("p210", Some(10)),
            ("p016", Some(16)),
            ("y210", Some(10)),
            ("yuv444p12be", Some(12)),
            ("gray10le", Some(10)),
            ("rgb24", Some(8)),
            ("vaapi", None),
            ("", None),
        ] {
            assert_eq!(bit_depth(f), d, "{f}");
        }
    }

    #[test]
    fn debug_never_prints_url_or_headers() {
        let r = PlayRequest {
            url: "http://example.invalid/live/user/pass/1.ts".into(),
            headers: vec![("X-API-Key".into(), "sekrit".into())],
            profile: Profile::Live,
            start_secs: None,
            start_paused: false,
            failover_capable: true,
            mode: PlayMode::Live,
            source_index: 0,
        };
        let d = format!("{r:?}");
        assert!(
            !d.contains("example")
                && !d.contains("pass")
                && !d.contains("sekrit")
                && !d.contains("X-API-Key")
        );
    }

    #[test]
    fn log_scrubbing_removes_urls() {
        let s = scrub_urls("Opening http://h/live/u/p/1.ts failed: 403");
        assert_eq!(s, "Opening <url> failed: 403");
    }

    #[test]
    fn classifies_log_noise() {
        assert!(is_expected_probe_noise(
            "AVHWDeviceContext: Cannot load libcuda.so.1"
        ));
        assert!(is_expected_probe_noise(
            "h264: Device does not support the VK_KHR_video_decode_queue extension!"
        ));
        assert!(!is_expected_probe_noise("http: HTTP error 403 Forbidden"));
        assert!(is_audio_open_failure(
            "Could not open/initialize audio device -> no sound."
        ));
        assert!(!is_audio_open_failure("Opening audio decoder"));
    }

    #[test]
    fn parses_http_status_and_decoder_lines() {
        assert_eq!(
            parse_http_status("http: HTTP error 429 Too Many Requests"),
            Some(429)
        );
        assert_eq!(
            parse_http_status("http: HTTP error 503 Service Unavailable"),
            Some(503)
        );
        assert_eq!(parse_http_status("something else"), None);
        assert_eq!(
            parse_decoder_codec("Failed to initialize a decoder for codec 'hevc'."),
            Some("hevc".into())
        );
        assert_eq!(
            parse_decoder_codec("Opening audio decoder: [ac3] AC-3"),
            None
        );
    }

    #[test]
    fn classifies_failures() {
        assert_eq!(
            classify_failure(Some(429), None, &[]).kind,
            FailureKind::Limit
        );
        assert_eq!(
            classify_failure(Some(503), None, &[]).kind,
            FailureKind::Limit
        );
        let c = classify_failure(None, Some("av1"), &[]);
        assert_eq!(
            (c.kind, c.codec.as_deref()),
            (FailureKind::Codec, Some("av1"))
        );
        assert_eq!(
            classify_failure(Some(404), None, &[]).kind,
            FailureKind::Stream
        );
        assert_eq!(classify_failure(None, None, &[]).kind, FailureKind::Stream);
        assert_eq!(new_crash_id().len(), 8);
    }

    #[test]
    fn waiting_on_rules() {
        let t = Duration::from_secs;
        assert_eq!(
            waiting_on(SessionState::Connecting, t(2), false, false),
            None
        );
        assert_eq!(
            waiting_on(SessionState::Connecting, t(3), false, false),
            Some(WaitingOn::Connection)
        );
        assert_eq!(
            waiting_on(SessionState::Buffering, t(4), true, false),
            Some(WaitingOn::FirstKeyframe)
        );
        assert_eq!(
            waiting_on(SessionState::Buffering, t(4), false, false),
            Some(WaitingOn::Connection)
        );
        assert_eq!(
            waiting_on(SessionState::Buffering, t(4), true, true),
            Some(WaitingOn::FirstData)
        );
        assert_eq!(waiting_on(SessionState::Playing, t(10), true, true), None);
    }

    #[test]
    fn parses_track_list() {
        let j = r#"[{"id":1,"type":"video","codec":"h264","selected":true},
                    {"id":2,"type":"audio","lang":"eng","title":"Main","codec":"ac3","selected":true},
                    {"id":3,"type":"sub","lang":"fra","selected":false}]"#;
        let t = parse_tracks(j);
        assert_eq!(t.len(), 3);
        assert_eq!(t[1].lang.as_deref(), Some("eng"));
        assert!(!t[2].selected);
        assert!(parse_tracks("not json").is_empty());
    }

    #[test]
    fn audio_tracks_carry_channels_and_default_flag() {
        let j = r#"[{"id":1,"type":"audio","lang":"eng","codec":"ac3","default":true,"selected":true,"demux-channels":"5.1(side)","demux-channel-count":6},
                    {"id":2,"type":"audio","lang":"spa","codec":"aac","demux-channel-count":2},
                    {"id":3,"type":"audio","demux-channel-count":0},
                    {"id":4,"type":"audio","demux-channel-count":3}]"#;
        let t = parse_tracks(j);
        assert_eq!(t[0].channels.as_deref(), Some("5.1(side)"));
        assert!(t[0].default && t[0].selected);
        assert_eq!(t[1].channels.as_deref(), Some("stereo"));
        assert!(!t[1].default);
        assert_eq!(t[2].channels, None);
        assert_eq!(t[3].channels.as_deref(), Some("3 ch"));
    }

    fn audio(id: i64, lang: Option<&str>, title: Option<&str>) -> Track {
        Track {
            id,
            kind: "audio".into(),
            lang: lang.map(Into::into),
            title: title.map(Into::into),
            codec: None,
            channels: None,
            default: false,
            selected: false,
        }
    }

    #[test]
    fn audio_pick_is_restored_by_language_then_title() {
        let before = [
            audio(1, Some("eng"), None),
            audio(2, Some("deu"), Some("Dub")),
        ];
        let pick = AudioPick::of(2, &before).expect("audio track");
        // Same tracks, different ids after a reconnect.
        let after = [
            audio(5, Some("eng"), None),
            audio(7, Some("deu"), Some("Dub")),
        ];
        assert_eq!(match_audio_pick(&pick, &after), Some(7));
        // Title changed: language still wins; unknown language: nothing to restore.
        let retitled = [audio(1, Some("eng"), None), audio(2, Some("deu"), None)];
        assert_eq!(match_audio_pick(&pick, &retitled), Some(2));
        let gone = [audio(1, Some("eng"), None)];
        assert_eq!(match_audio_pick(&pick, &gone), None);
        // No language: fall back to the same id.
        let anon = [audio(1, None, None), audio(2, None, None)];
        let pick = AudioPick::of(2, &anon).expect("audio track");
        assert_eq!(match_audio_pick(&pick, &anon), Some(2));
        assert!(AudioPick::of(9, &anon).is_none());
    }

    #[test]
    fn parses_audio_devices() {
        let j = r#"[{"name":"auto","description":"Autoselect device"},
                    {"name":"alsa/hdmi:CARD=PCH,DEV=0","description":"HDMI"}]"#;
        let d = parse_audio_devices(j);
        assert_eq!(d.len(), 2);
        assert!(!d[0].supports_passthrough);
        assert!(d[1].supports_passthrough);
    }

    #[test]
    fn command_json_shape() {
        let c: PlayerCommand = serde_json::from_str(r#"{"kind":"seekRelative","secs":10}"#)
            .unwrap_or(PlayerCommand::Pause);
        assert_eq!(c, PlayerCommand::SeekRelative { secs: 10.0 });
    }
}
