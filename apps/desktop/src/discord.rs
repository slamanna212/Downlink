//! Discord Rich Presence: "Watching Downlink" with what is on.
//!
//! One thread owns the local Discord IPC socket (no network). It connects when the setting is on
//! and Discord is running, retries quietly every [`RETRY`] while it is not, coalesces updates
//! (Discord rate-limits activity changes) and clears the activity when turned off or on quit.
//!
//! Privacy: artwork is only ever a public `image.tmdb.org` URL (checked again here); source logos
//! and posters can name the user's server and are never sent. Adult titles and the "hide details"
//! setting show a generic line instead of names.

use std::sync::Mutex;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use discord_rich_presence::activity::{Activity, ActivityType, Assets, Button, Timestamps};
use discord_rich_presence::{DiscordIpc, DiscordIpcClient};
use serde_json::Value;

/// The Downlink application on Discord (not a secret).
pub const APP_ID: &str = "1573516123943608370";
const REPO_URL: &str = "https://github.com/slamanna212/Downlink";
const BUTTON_LABEL: &str = "Get Downlink";

/// Art asset keys uploaded to the Discord application.
const ASSET_LOGO: &str = "downlink";
const ASSET_LIVE: &str = "live";
const ASSET_VOD: &str = "vod";
const ASSET_PAUSED: &str = "paused";

/// How often to look for Discord again while it is not running.
const RETRY: Duration = Duration::from_secs(15);
/// Re-send an unchanged activity this often: a write is the only way to notice that Discord was
/// restarted (the old socket is dead), and it brings the activity back on the new one.
const REFRESH: Duration = Duration::from_secs(60);
/// Minimum gap between activity updates (Discord allows 5 per 20 s).
const MIN_GAP: Duration = Duration::from_secs(4);
/// Timestamps closer than this to the last ones sent are not worth an update.
const TIMESTAMP_SLACK_MS: i64 = 5_000;
/// Discord's limits for `details` / `state` and image text.
const MAX_TEXT: usize = 128;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Live,
    Catchup,
    Movie,
    Episode,
    Recording,
}

/// What is on, as the player glue sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Watching {
    pub kind: Kind,
    /// Channel name, movie / series title or recording title.
    pub title: Option<String>,
    /// Programme or episode label.
    pub subtitle: Option<String>,
    /// Public TMDB artwork (anything else is ignored).
    pub art: Option<String>,
    pub adult: bool,
    pub paused: bool,
    /// Unix milliseconds, for the time bar.
    pub start_ms: Option<i64>,
    pub end_ms: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    /// Downlink is open, nothing is playing.
    Browsing,
    Watching(Watching),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Prefs {
    pub enabled: bool,
    pub hide_details: bool,
    pub button: bool,
}

impl Default for Prefs {
    /// Off until the settings are read at start-up.
    fn default() -> Self {
        Self {
            enabled: false,
            hide_details: false,
            button: true,
        }
    }
}

impl Prefs {
    pub fn from_settings(v: &Value) -> Self {
        let flag = |k: &str, d: bool| v.get(k).and_then(Value::as_bool).unwrap_or(d);
        Self {
            enabled: flag("discordPresence", true),
            hide_details: flag("discordPresenceHideDetails", false),
            button: flag("discordPresenceButton", true),
        }
    }
}

/// The activity as plain data: what [`build`] decides and what gets compared before sending.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Payload {
    pub details: Option<String>,
    pub state: Option<String>,
    pub large_image: String,
    pub large_text: Option<String>,
    pub small_image: Option<&'static str>,
    pub small_text: Option<&'static str>,
    pub start_ms: Option<i64>,
    pub end_ms: Option<i64>,
    pub button: bool,
}

impl Payload {
    /// Equal but for timestamps that moved less than [`TIMESTAMP_SLACK_MS`] (playback position is
    /// sampled, so a recomputed start drifts by a few hundred ms).
    fn same(&self, o: &Payload) -> bool {
        let near = |a: Option<i64>, b: Option<i64>| match (a, b) {
            (Some(a), Some(b)) => (a - b).abs() < TIMESTAMP_SLACK_MS,
            (None, None) => true,
            _ => false,
        };
        self.details == o.details
            && self.state == o.state
            && self.large_image == o.large_image
            && self.large_text == o.large_text
            && self.small_image == o.small_image
            && self.small_text == o.small_text
            && self.button == o.button
            && near(self.start_ms, o.start_ms)
            && near(self.end_ms, o.end_ms)
    }

    pub fn activity(&self) -> Activity<'_> {
        let mut assets = Assets::new().large_image(self.large_image.as_str());
        if let Some(t) = &self.large_text {
            assets = assets.large_text(t.as_str());
        }
        if let Some(i) = self.small_image {
            assets = assets.small_image(i);
        }
        if let Some(t) = self.small_text {
            assets = assets.small_text(t);
        }
        let mut a = Activity::new()
            .activity_type(ActivityType::Watching)
            .assets(assets);
        if let Some(d) = &self.details {
            a = a.details(d.as_str());
        }
        if let Some(s) = &self.state {
            a = a.state(s.as_str());
        }
        if self.start_ms.is_some() || self.end_ms.is_some() {
            let mut ts = Timestamps::new();
            if let Some(s) = self.start_ms {
                ts = ts.start(s);
            }
            if let Some(e) = self.end_ms {
                ts = ts.end(e);
            }
            a = a.timestamps(ts);
        }
        if self.button {
            a = a.buttons(vec![Button::new(BUTTON_LABEL, REPO_URL)]);
        }
        a
    }
}

/// Discord wants 2..=128 characters; longer text is cut with an ellipsis, shorter is dropped.
fn text(s: Option<&str>) -> Option<String> {
    let s = s?.trim();
    if s.chars().count() < 2 {
        return None;
    }
    if s.chars().count() <= MAX_TEXT {
        return Some(s.to_owned());
    }
    let mut cut: String = s.chars().take(MAX_TEXT - 1).collect();
    cut.truncate(cut.trim_end().len());
    cut.push('…');
    Some(cut)
}

fn generic_line(kind: Kind) -> &'static str {
    match kind {
        Kind::Live | Kind::Catchup => "Watching live TV",
        Kind::Movie => "Watching a movie",
        Kind::Episode => "Watching a show",
        Kind::Recording => "Watching a recording",
    }
}

/// The activity for a status. Pure, so every rule here is unit-tested without Discord.
pub fn build(status: &Status, prefs: &Prefs) -> Payload {
    let w = match status {
        Status::Browsing => {
            return Payload {
                details: Some("Browsing".to_owned()),
                state: None,
                large_image: ASSET_LOGO.to_owned(),
                large_text: Some("Downlink".to_owned()),
                small_image: None,
                small_text: None,
                start_ms: None,
                end_ms: None,
                button: prefs.button,
            };
        }
        Status::Watching(w) => w,
    };
    let generic = prefs.hide_details || w.adult;
    let (details, state) = if generic {
        (
            Some(generic_line(w.kind).to_owned()),
            w.paused.then(|| "Paused".to_owned()),
        )
    } else {
        let fallback = match w.kind {
            Kind::Recording => "Recording",
            k => generic_line(k),
        };
        let sub = match (w.kind, w.subtitle.as_deref()) {
            (_, Some(s)) => Some(s.to_owned()),
            (Kind::Recording, None) => Some("Recording".to_owned()),
            _ => None,
        };
        let state = match (w.paused, sub) {
            (true, Some(s)) => Some(format!("Paused · {s}")),
            (true, None) => Some("Paused".to_owned()),
            (false, s) => s,
        };
        (
            text(w.title.as_deref()).or_else(|| Some(fallback.to_owned())),
            state,
        )
    };
    let art = (!generic)
        .then(|| w.art.as_deref().and_then(downlink_core::tmdb::public_image))
        .flatten();
    let large_text = if generic {
        Some("Downlink".to_owned())
    } else {
        text(w.title.as_deref())
    };
    let (small_image, small_text) = if w.paused {
        (ASSET_PAUSED, "Paused")
    } else {
        match w.kind {
            Kind::Live => (ASSET_LIVE, "Live"),
            Kind::Catchup => (ASSET_VOD, "Catch-up"),
            Kind::Movie | Kind::Episode => (ASSET_VOD, "On demand"),
            Kind::Recording => (ASSET_VOD, "Recording"),
        }
    };
    Payload {
        details: text(details.as_deref()),
        state: text(state.as_deref()),
        large_image: art.unwrap_or_else(|| ASSET_LOGO.to_owned()),
        large_text,
        small_image: Some(small_image),
        small_text: Some(small_text),
        start_ms: if w.paused { None } else { w.start_ms },
        end_ms: if w.paused {
            None
        } else {
            w.end_ms.filter(|e| w.start_ms.is_none_or(|s| *e > s))
        },
        button: prefs.button,
    }
}

enum Msg {
    Status(Option<Status>),
    Prefs(Prefs),
    Shutdown,
}

/// Handle to the presence thread. Every call is non-blocking and infallible.
pub struct Presence {
    tx: Mutex<Sender<Msg>>,
    thread: Mutex<Option<JoinHandle<()>>>,
}

impl Presence {
    pub fn new() -> Self {
        let (tx, rx) = channel();
        let thread = std::thread::Builder::new()
            .name("discord-presence".into())
            .spawn(move || Worker::default().run(&rx))
            .map_err(|e| tracing::warn!("Discord presence unavailable: {e}"))
            .ok();
        Self {
            tx: Mutex::new(tx),
            thread: Mutex::new(thread),
        }
    }

    fn send(&self, m: Msg) {
        if let Ok(tx) = self.tx.lock() {
            let _ = tx.send(m);
        }
    }

    /// What is on now; `None` clears the activity (sleep).
    pub fn set(&self, status: Option<Status>) {
        self.send(Msg::Status(status));
    }

    pub fn configure(&self, prefs: Prefs) {
        self.send(Msg::Prefs(prefs));
    }

    /// Quit: clear the activity and close the socket, waiting at most `wait`.
    pub fn shutdown(&self, wait: Duration) {
        self.send(Msg::Shutdown);
        let Some(handle) = self.thread.lock().ok().and_then(|mut t| t.take()) else {
            return;
        };
        let deadline = Instant::now() + wait;
        while !handle.is_finished() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        if handle.is_finished() {
            let _ = handle.join();
        }
    }
}

#[derive(Default)]
struct Worker {
    prefs: Prefs,
    status: Option<Status>,
    client: Option<DiscordIpcClient>,
    /// What Discord shows now (`None`: nothing, or not known after a reconnect).
    sent: Option<Option<Payload>>,
    last_send: Option<Instant>,
    next_connect: Option<Instant>,
}

impl Worker {
    fn run(mut self, rx: &Receiver<Msg>) {
        loop {
            let timeout = self.step();
            match rx.recv_timeout(timeout) {
                Ok(Msg::Status(s)) => self.status = s,
                Ok(Msg::Prefs(p)) => self.prefs = p,
                Ok(Msg::Shutdown) | Err(RecvTimeoutError::Disconnected) => break,
                Err(RecvTimeoutError::Timeout) => {}
            }
            // Take everything queued so a burst (zap, settings) becomes one update.
            while let Ok(m) = rx.try_recv() {
                match m {
                    Msg::Status(s) => self.status = s,
                    Msg::Prefs(p) => self.prefs = p,
                    Msg::Shutdown => {
                        self.disconnect();
                        return;
                    }
                }
            }
        }
        self.disconnect();
    }

    fn desired(&self) -> Option<Payload> {
        self.status.as_ref().map(|s| build(s, &self.prefs))
    }

    /// Bring Discord in line with the wanted state; returns how long to wait for the next step.
    fn step(&mut self) -> Duration {
        if !self.prefs.enabled {
            self.disconnect();
            return Duration::from_secs(3600);
        }
        if self.client.is_none() {
            let now = Instant::now();
            if self.next_connect.is_some_and(|t| now < t) {
                return self.next_connect.map_or(RETRY, |t| t - now);
            }
            self.connect();
            if self.client.is_none() {
                return RETRY;
            }
        }
        let want = self.desired();
        let up_to_date = match (&self.sent, &want) {
            (Some(Some(a)), Some(b)) => a.same(b),
            (Some(None), None) => true,
            _ => false,
        };
        let since = self.last_send.map(|t| t.elapsed());
        if up_to_date {
            match since {
                Some(s) if s < REFRESH => return REFRESH - s,
                _ => {}
            }
        }
        if let Some(s) = since
            && s < MIN_GAP
        {
            return MIN_GAP - s;
        }
        self.push(want);
        if self.client.is_some() {
            REFRESH
        } else {
            RETRY
        }
    }

    fn connect(&mut self) {
        let mut c = DiscordIpcClient::new(APP_ID);
        match c.connect() {
            Ok(()) => {
                tracing::info!("Discord presence connected");
                self.client = Some(c);
                self.sent = None;
                self.next_connect = None;
            }
            Err(_) => {
                // Discord is closed or not installed: normal, try again later.
                self.next_connect = Some(Instant::now() + RETRY);
            }
        }
    }

    fn push(&mut self, want: Option<Payload>) {
        let Some(c) = self.client.as_mut() else {
            return;
        };
        self.last_send = Some(Instant::now());
        let r = match &want {
            Some(p) => c.set_activity(p.activity()),
            None => c.clear_activity(),
        }
        // Discord answers every command; read it so replies never pile up in the socket.
        .and_then(|()| c.recv());
        match r {
            Ok((_, reply)) => {
                if reply.get("evt").and_then(Value::as_str) == Some("ERROR") {
                    let msg = reply
                        .pointer("/data/message")
                        .and_then(Value::as_str)
                        .unwrap_or("unknown error");
                    tracing::debug!("Discord rejected the activity: {msg}");
                }
                self.sent = Some(want);
            }
            Err(e) => {
                tracing::debug!("Discord presence lost: {e}");
                let _ = c.close();
                self.client = None;
                self.sent = None;
                self.next_connect = Some(Instant::now() + RETRY);
            }
        }
    }

    fn disconnect(&mut self) {
        if let Some(mut c) = self.client.take() {
            if c.clear_activity().and_then(|()| c.recv()).is_err() {
                tracing::debug!("Discord presence: could not clear the activity");
            }
            let _ = c.close();
            tracing::info!("Discord presence disconnected");
        }
        self.sent = None;
        self.next_connect = None;
    }
}

#[cfg(test)]
mod tests;
