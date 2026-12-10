//! Glue between the core `Service` (play plans, catch-up sessions) and the `Player`.
//!
//! Rules enforced here: play plans come from SQLite (the one allowed play-time request is the
//! redirect probe inside `Service::play_channel`), auth headers go to mpv per file only, and every
//! catch-up session is stopped on zap, navigate-away, sleep and quit (CLAUDE.md rules 4-6).

use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::Duration;

use downlink_core::catchup::{CatchupPlay, PositionReporter};
use downlink_core::service::{ProgrammeDto, Service};
use downlink_core::source::{Caps, PlayPlan, PlayProfile};
use downlink_core::{AppError, ErrorCode};
use downlink_platform::{MediaSession, MediaState, PlaybackInhibitor};
use downlink_player::{
    PlayMode, PlayRequest, Player, PlayerCommand, PlayerEvent, PlayerSnapshot, Profile,
    SessionState,
};
use std::sync::OnceLock;
use tauri::{AppHandle, Emitter};

use crate::dto::{SeekRoute, SessionInfo, player_state, seek_route, timeline};

#[derive(Debug, Clone)]
pub enum LastPlay {
    Vod { kind: String, id: i64 },
    Recording(i64),
    Channel(i64),
    Catchup(String),
    Restart(i64),
}

#[derive(Default)]
struct Active {
    info: SessionInfo,
    catchup: Option<CatchupPlay>,
    last: Option<LastPlay>,
    last_phase: Option<SessionState>,
    /// Bumped on every new playback so background reporters of old ones exit.
    generation: u64,
    /// Server-side failover attempts since the user's last play (PLAN §4.5).
    failover_count: u32,
    /// The current live plan is an opt-in HLS session (minted URL, no headers).
    live_hls: bool,
    /// The one allowed re-mint after a 410 / dead session was used.
    hls_reminted: bool,
    /// VOD / recording being played, for position reports.
    media: Option<Media>,
    /// Loopback proxy for the current authenticated playback.
    hls: Option<crate::hls_proxy::HlsProxy>,
    /// 1-based provider stream in use and how many the channel has (0 = unknown).
    source_index: u32,
    source_count: u32,
}

#[derive(Debug, Clone, Copy)]
enum Media {
    Vod(i64),
    Recording(i64),
}

pub struct Playback {
    /// Self-reference for background tasks that start new playbacks (catch-up roll-over).
    me: Weak<Playback>,
    service: Arc<Service>,
    app: AppHandle,
    player: Arc<Player>,
    active: Arc<Mutex<Active>>,
    extras: Arc<Extras>,
    /// Multiview tiles (PLAN §4.11); set once at boot.
    pub multiview: OnceLock<Arc<crate::multiview::Multiview>>,
}

fn lock(a: &Mutex<Active>) -> MutexGuard<'_, Active> {
    match a.lock() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
    }
}

async fn prepare_playback_proxy(
    active: &Mutex<Active>,
    app: &AppHandle,
    plan: &mut PlayPlan,
    recording: bool,
    generation: u64,
) -> Result<bool, AppError> {
    if lock(active).generation != generation {
        return Ok(false);
    }
    let prepared = crate::hls_proxy::prepare(plan, recording, Some(app.clone())).await;
    let mut state = lock(active);
    if state.generation != generation {
        return Ok(false);
    }
    state.hls = prepared?;
    Ok(true)
}

pub(crate) fn plan_request(plan: &PlayPlan, mode: PlayMode, failover: bool) -> PlayRequest {
    PlayRequest {
        url: plan.url.clone(),
        headers: plan
            .headers
            .iter()
            .map(|(k, v)| (k.clone(), v.expose().to_owned()))
            .collect(),
        profile: match plan.profile {
            PlayProfile::Live => Profile::Live,
            PlayProfile::Seekable => Profile::Seekable,
        },
        start_secs: None,
        start_paused: false,
        failover_capable: failover,
        mode,
        source_index: 0,
    }
}

/// Live plays use the timeshift profile when the buffer is on (single view only; multiview tiles
/// build their own requests).
fn live_request(player: &Player, plan: &PlayPlan, failover: bool) -> PlayRequest {
    let mut req = plan_request(plan, PlayMode::Live, failover);
    if req.profile == Profile::Live && player.preferences().timeshift_secs_effective().is_some() {
        req.profile = Profile::Timeshift;
    }
    req
}

fn now_utc() -> f64 {
    now_ms() as f64 / 1000.0
}

async fn report_media(svc: &Service, m: Media, pos: f64, duration: Option<f64>) {
    let (pos, dur) = (pos.max(0.0) as i64, duration.map(|d| d as i64));
    let r = match m {
        Media::Vod(id) => svc.report_vod_position(id, pos, dur).await,
        Media::Recording(id) => svc.report_recording_position(id, pos, dur).await,
    };
    if let Err(e) = r {
        tracing::debug!("position report failed: {}", e.message);
    }
}

fn lock_plain<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    match m.lock() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
    }
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn player_err(e: downlink_player::PlayerError) -> AppError {
    AppError::new(ErrorCode::Media, e.to_string())
}

/// What `Player::new` needs for its sink; created before the `Player` exists.
/// OS integrations driven by player state: screen-awake inhibitor, the media session and
/// Discord Rich Presence.
pub struct Extras {
    pub inhibitor: PlaybackInhibitor,
    pub media: OnceLock<MediaSession>,
    /// Set once the player exists; the failover loop needs it from the event sink.
    pub player: OnceLock<Arc<Player>>,
    last_title: Mutex<String>,
    /// Discord Rich Presence and the nudge that makes the presence driver look again.
    pub presence: Arc<crate::discord::Presence>,
    presence_wake: tokio::sync::Notify,
}

impl Extras {
    fn new(presence: Arc<crate::discord::Presence>) -> Self {
        Self {
            inhibitor: PlaybackInhibitor::default(),
            media: OnceLock::new(),
            player: OnceLock::new(),
            last_title: Mutex::default(),
            presence,
            presence_wake: tokio::sync::Notify::new(),
        }
    }

    fn wake_presence(&self) {
        self.presence_wake.notify_one();
    }
}

#[derive(Clone)]
pub struct SinkContext {
    active: Arc<Mutex<Active>>,
    app: AppHandle,
    service: Arc<Service>,
    pub extras: Arc<Extras>,
}

impl SinkContext {
    pub fn new(
        app: AppHandle,
        service: Arc<Service>,
        presence: Arc<crate::discord::Presence>,
    ) -> Self {
        Self {
            active: Arc::new(Mutex::new(Active::default())),
            app,
            service,
            extras: Arc::new(Extras::new(presence)),
        }
    }

    /// PLAN §4.5, after the player's own same-URL reconnect failed: ask the core for the next
    /// provider stream (attempts 2 and 3), play it, and surface a plain failure after that.
    /// The state stays visible throughout (Resolving, then Connecting).
    async fn run_failover(&self) {
        let Some(player) = self.extras.player.get().cloned() else {
            return;
        };
        // The user may zap or stop while the server round trips below are in flight; their play
        // owns the player then, and a stale failover must not replace it.
        let generation = lock(&self.active).generation;
        let superseded = || lock(&self.active).generation != generation;
        // Live HLS: a dead session (410) is fixed by minting a new one, once per play.
        let remint = {
            let mut a = lock(&self.active);
            let r = a.live_hls && !a.hls_reminted && a.info.mode == Some(PlayMode::Live);
            if r {
                a.hls_reminted = true;
                a.info.failure = None;
                a.info.failover_active = true;
            }
            r.then_some(a.info.channel_id).flatten()
        };
        if let Some(channel) = remint {
            player.begin_resolving();
            match self.service.remint_hls(channel).await {
                _ if superseded() => {}
                Ok(plan) => {
                    tracing::info!("live HLS session re-minted after a failure");
                    if let Err(e) = player.play(live_request(&player, &plan, true)) {
                        self.publish_failure(
                            &player,
                            AppError::new(ErrorCode::Media, e.to_string()),
                        );
                    }
                }
                Err(e) => self.publish_failure(&player, e),
            }
            return;
        }
        let (channel, attempt, live) = {
            let mut a = lock(&self.active);
            a.failover_count += 1;
            (
                a.info.channel_id,
                a.failover_count + 1,
                a.info.mode == Some(PlayMode::Live),
            )
        };
        let Some(channel) = channel.filter(|_| live) else {
            self.publish_failure(
                &player,
                AppError::new(ErrorCode::Stream, "Source unavailable. Try again."),
            );
            return;
        };
        {
            let mut a = lock(&self.active);
            a.info.failure = None;
            a.info.failover_active = true;
        }
        player.begin_resolving();
        match self.service.failover_next(channel, attempt).await {
            _ if superseded() => {}
            Ok(mut step) => {
                match prepare_playback_proxy(
                    &self.active,
                    &self.app,
                    &mut step.plan,
                    false,
                    generation,
                )
                .await
                {
                    Ok(true) => {}
                    Ok(false) => return,
                    Err(error) => {
                        self.publish_failure(&player, error);
                        return;
                    }
                }
                {
                    let mut a = lock(&self.active);
                    a.source_index = u32::try_from(step.source_index).unwrap_or(0);
                    a.source_count = u32::try_from(step.source_count).unwrap_or(0);
                }
                tracing::info!(
                    "failover attempt {attempt}: stream {}/{}{}",
                    step.source_index,
                    step.source_count,
                    if step.switched {
                        " (server switched)"
                    } else {
                        ""
                    }
                );
                if let Err(e) = player.play(live_request(&player, &step.plan, true)) {
                    self.publish_failure(&player, AppError::new(ErrorCode::Media, e.to_string()));
                }
            }
            Err(e) => self.publish_failure(&player, e),
        }
    }

    fn publish_failure(&self, player: &Player, e: AppError) {
        // Keep a specific reason (limit, codec, engine) over core's generic "no working stream".
        let e = player
            .snapshot()
            .failure
            .filter(|f| f.kind != downlink_player::FailureKind::Stream)
            .map_or(e, |f| crate::dto::failure_error(&f));
        lock(&self.active).info.failover_active = false;
        lock(&self.active).info.failure = Some(e.clone());
        player.mark_failed(e.message);
        let dto = {
            let a = lock(&self.active);
            player_state(&player.snapshot(), &a.info)
        };
        let _ = self.app.emit("player://state", dto);
    }

    /// The event sink: `player://state` (already throttled by the player), `session://stats`.
    pub fn sink(&self) -> downlink_player::EventSink {
        let ctx = self.clone();
        Arc::new(move |e| match e {
            PlayerEvent::State(snap) => {
                let (dto, title) = {
                    let mut a = lock(&ctx.active);
                    if snap.state != a.last_phase {
                        a.last_phase = snap.state;
                        a.info.transitioned_at = now_ms();
                        ctx.extras.wake_presence();
                    }
                    let title = a
                        .info
                        .programme
                        .as_ref()
                        .and_then(|p| p.title.clone())
                        .unwrap_or_else(|| "Live TV".to_owned());
                    (player_state(&snap, &a.info), title)
                };
                let phase = snap.state.unwrap_or(SessionState::Idle);
                if phase == SessionState::Playing {
                    let mut a = lock(&ctx.active);
                    a.failover_count = 0;
                    a.info.failover_active = false;
                }
                ctx.extras
                    .inhibitor
                    .set_active(phase == SessionState::Playing);
                if let Some(m) = ctx.extras.media.get() {
                    let mut last = lock_plain(&ctx.extras.last_title);
                    if *last != title && phase != SessionState::Idle {
                        m.set_now_playing(&title, None, None);
                        last.clone_from(&title);
                    }
                    m.set_state(
                        match phase {
                            SessionState::Playing | SessionState::Buffering => MediaState::Playing,
                            SessionState::Paused => MediaState::Paused,
                            _ => MediaState::Stopped,
                        },
                        snap.position_secs
                            .filter(|p| *p >= 0.0)
                            .map(Duration::from_secs_f64),
                    );
                }
                let _ = ctx.app.emit("player://state", dto);
            }
            PlayerEvent::Stats(s) => {
                let (idx, count) = {
                    let a = lock(&ctx.active);
                    let nz = |n: u32| (n > 0).then_some(n);
                    (nz(a.source_index), nz(a.source_count))
                };
                let _ = ctx.app.emit(
                    "session://stats",
                    serde_json::json!({
                        "resolution": s.resolution,
                        "videoCodec": s.video_codec,
                        "audioCodec": s.audio_codec,
                        "bitrateKbps": s.bitrate_kbps,
                        "droppedFrames": s.dropped_frames,
                        "bufferSecs": s.buffer_secs,
                        "deinterlace": s.deinterlace,
                        "hwdecCurrent": s.hwdec_current,
                        "sourceIndex": idx,
                        "sourceCount": count,
                        "fps": s.fps,
                        "hdr": s.hdr,
                        "transfer": s.transfer,
                        "toneMapped": s.tone_mapped,
                        "primaries": s.primaries,
                        "rtxUpscale": s.rtx_upscale,
                        "rtxHdrRequested": s.rtx_hdr_requested,
                        "rtxHdrActive": s.rtx_hdr_active,
                        "rtxHdrSdrDisplay": s.rtx_hdr_sdr_display,
                        "bitDepth": s.bit_depth,
                        "audioChannels": s.audio_channels,
                        "audioSampleRate": s.audio_sample_rate,
                        "downloadKbps": s.download_kbps,
                        "avsyncMs": s.avsync_ms,
                        "container": s.container,
                        "outputResolution": s.output_resolution,
                        "displayTransfer": s.display_transfer,
                        "displayPeakNits": s.display_peak_nits,
                        "videoProfile": s.video_profile,
                        "audioProfile": s.audio_profile,
                        "sessionTag": s.session_tag,
                        "sessionSecs": s.session_secs,
                    }),
                );
            }
            PlayerEvent::FailoverNeeded { last_error, .. } => {
                tracing::warn!("playback failed after a reconnect: {last_error}");
                let c = ctx.clone();
                tauri::async_runtime::spawn(async move { c.run_failover().await });
            }
            PlayerEvent::Log { level, text } => match level.as_str() {
                "debug" | "v" | "trace" => tracing::debug!(target: "mpv", "{text}"),
                "error" | "fatal" => tracing::warn!(target: "mpv", "{text}"),
                _ => tracing::info!(target: "mpv", "{text}"),
            },
        })
    }
}

impl Playback {
    pub fn new(service: Arc<Service>, player: Arc<Player>, ctx: &SinkContext) -> Arc<Self> {
        Arc::new_cyclic(|me| Self {
            me: me.clone(),
            service,
            app: ctx.app.clone(),
            player,
            active: ctx.active.clone(),
            extras: ctx.extras.clone(),
            multiview: OnceLock::new(),
        })
    }

    pub fn snapshot_dto(&self) -> crate::dto::PlayerStateDto {
        let snap = self.player.snapshot();
        let a = lock(&self.active);
        player_state(&snap, &a.info)
    }

    #[cfg(feature = "e2e")]
    pub fn snapshot_wait(
        &self,
        pred: impl Fn(SessionState) -> bool,
        t: Duration,
    ) -> PlayerSnapshot {
        self.player.wait_for(pred, t)
    }

    pub fn snapshot(&self) -> PlayerSnapshot {
        self.player.snapshot()
    }

    /// Notable player events (reconnects, HTTP classifications, decoder and engine failures).
    pub fn notes(&self) -> Vec<String> {
        self.player.notes()
    }

    pub fn transitions(&self) -> Vec<downlink_player::Transition> {
        self.player.history()
    }

    fn to_request(&self, plan: &PlayPlan, mode: PlayMode, failover: bool) -> PlayRequest {
        plan_request(plan, mode, failover)
    }

    async fn failover_capable(&self, source_id: i64) -> bool {
        match self.service.store().source(source_id).await {
            Ok(r) => Caps::from_db(r.caps).contains(Caps::FAILOVER),
            Err(_) => false,
        }
    }

    /// Stop the previous catch-up session in the background (zap must not wait for it).
    fn stop_previous_catchup(&self) {
        let prev = lock(&self.active).catchup.take();
        if let Some(play) = prev {
            let svc = self.service.clone();
            tauri::async_runtime::spawn(async move {
                if let Err(e) = svc.stop_catchup(&play).await {
                    tracing::warn!("could not stop the catch-up session: {}", e.message);
                }
            });
        }
    }

    /// Release the live HLS session in the background (navigate-away, non-live playback).
    fn stop_live_hls_bg(&self) {
        let svc = self.service.clone();
        tauri::async_runtime::spawn(async move { svc.stop_live_hls().await });
    }

    fn begin(
        &self,
        channel_id: Option<i64>,
        mode: PlayMode,
        programme: Option<ProgrammeDto>,
        last: LastPlay,
    ) -> u64 {
        self.stop_previous_catchup();
        if mode != PlayMode::Live {
            self.stop_live_hls_bg();
        }
        let mut a = lock(&self.active);
        a.generation += 1;
        a.failover_count = 0;
        a.live_hls = false;
        a.hls_reminted = false;
        a.media = None;
        a.hls = None;
        a.source_index = 0;
        a.source_count = 0;
        a.info = SessionInfo {
            channel_id,
            mode: Some(mode),
            programme,
            title: None,
            media_id: None,
            resume_at: None,
            failure: None,
            failover_active: false,
            transitioned_at: now_ms(),
            archive_days: 0,
            timeshift: false,
            catchup_start_utc: None,
        };
        a.last = Some(last);
        let generation = a.generation;
        drop(a);
        self.player.begin_resolving();
        self.extras.wake_presence();
        generation
    }

    fn fail(&self, e: &AppError) {
        lock(&self.active).info.failure = Some(e.clone());
        self.player.mark_failed(e.message.clone());
    }

    async fn prepare_current_proxy(
        &self,
        plan: &mut PlayPlan,
        recording: bool,
        generation: u64,
    ) -> Result<bool, AppError> {
        prepare_playback_proxy(&self.active, &self.app, plan, recording, generation)
            .await
            .inspect_err(|error| self.fail(error))
    }

    pub async fn play_channel(&self, channel_id: i64) -> Result<(), AppError> {
        let generation = self.begin(
            Some(channel_id),
            PlayMode::Live,
            None,
            LastPlay::Channel(channel_id),
        );
        let mut plan = match self.service.play_channel(channel_id).await {
            Ok(p) => p,
            Err(e) => {
                self.fail(&e);
                return Err(e);
            }
        };
        let live_hls =
            plan.surface == downlink_core::source::Surface::Hls && plan.headers.is_empty();
        let row = self
            .service
            .store()
            .channel(channel_id)
            .await
            .ok()
            .flatten();
        let failover = match row.as_ref().map(|c| c.source_id) {
            Some(s) => self.failover_capable(s).await,
            None => false,
        };
        if !self
            .prepare_current_proxy(&mut plan, false, generation)
            .await?
        {
            return Ok(());
        }
        let req = live_request(&self.player, &plan, failover);
        {
            let mut a = lock(&self.active);
            if a.generation != generation {
                return Ok(());
            }
            a.live_hls = live_hls;
            a.info.timeshift = req.profile == Profile::Timeshift;
            a.info.archive_days = row.as_ref().map_or(0, |c| c.catchup_days.max(0));
        }
        self.player
            .play(req)
            .map_err(player_err)
            .inspect_err(|e| self.fail(e))?;
        // Zap path: nothing above awaits the programme lookup; fill it in after loadfile went out.
        let programme = self
            .service
            .get_now_next(&[channel_id])
            .await
            .ok()
            .and_then(|v| v.into_iter().next())
            .and_then(|nn| nn.now);
        lock(&self.active).info.programme = programme;
        self.extras.wake_presence();
        if let Ok((i, c)) = self.service.live_source_position(channel_id).await {
            let mut a = lock(&self.active);
            a.source_index = u32::try_from(i).unwrap_or(0);
            a.source_count = u32::try_from(c).unwrap_or(0);
        }
        Ok(())
    }

    async fn start_catchup(
        &self,
        play: CatchupPlay,
        programme: Option<ProgrammeDto>,
        last: LastPlay,
        start_secs: Option<f64>,
    ) -> Result<(), AppError> {
        let archive_days = self
            .service
            .store()
            .channel(play.channel_id)
            .await
            .ok()
            .flatten()
            .map_or(0, |c| c.catchup_days.max(0));
        let generation = self.begin(Some(play.channel_id), PlayMode::Catchup, programme, last);
        {
            let mut a = lock(&self.active);
            a.info.archive_days = archive_days;
            a.info.catchup_start_utc = Some(play.start_utc);
        }
        let failover = self.failover_capable(play.source_id).await;
        let mut plan = play.plan.clone();
        let ready = self
            .prepare_current_proxy(&mut plan, false, generation)
            .await;
        if !matches!(ready, Ok(true)) {
            let _ = self.service.stop_catchup(&play).await;
            return ready.map(|_| ());
        }
        let mut req = self.to_request(&plan, PlayMode::Catchup, failover);
        req.start_secs = start_secs;
        lock(&self.active).catchup = Some(play.clone());
        if let Err(e) = self.player.play(req) {
            let e = player_err(e);
            self.fail(&e);
            let _ = self.service.stop_catchup(&play).await;
            lock(&self.active).catchup = None;
            return Err(e);
        }
        self.spawn_reporter(play, generation);
        Ok(())
    }

    /// Archive playback of the programme airing at `utc`, starting at that moment. Times come from
    /// the programme row (rule 12); no guide entry means no archive request.
    async fn play_archive_at(&self, channel_id: i64, utc: i64) -> Result<(), AppError> {
        let progs = self
            .service
            .get_programmes(channel_id, utc, utc + 1)
            .await?;
        let p = progs
            .into_iter()
            .find(|p| p.start_utc <= utc && utc < p.end_utc)
            .ok_or_else(|| AppError::stream("There is no guide entry for that time."))?;
        let play = self.service.play_catchup(&p.id).await?;
        let offset = (utc - play.start_utc).max(0) as f64;
        let id = p.id.clone();
        self.start_catchup(play, Some(p), LastPlay::Catchup(id), Some(offset))
            .await
    }

    /// Move to a wall-clock moment on the channel timeline: inside the live buffer, inside the
    /// current archive file, into another archive programme, or back to live.
    pub async fn seek_to(&self, utc: f64) -> Result<(), AppError> {
        if !utc.is_finite() {
            return Err(AppError::local("That time is not valid."));
        }
        let snap = self.player.snapshot();
        let (info, catchup_end) = {
            let a = lock(&self.active);
            (a.info.clone(), a.catchup.as_ref().map(|c| c.end_utc))
        };
        let Some(tl) = timeline(&snap, &info, now_utc()) else {
            return Err(AppError::local("Nothing seekable is playing."));
        };
        match seek_route(&snap, &info, &tl, catchup_end, utc) {
            SeekRoute::Media(secs) => self.command(PlayerCommand::SeekAbsolute {
                secs: secs.max(0.0),
            }),
            SeekRoute::Live => self.go_live().await,
            SeekRoute::Archive(at) => {
                let ch = info
                    .channel_id
                    .ok_or_else(|| AppError::local("Nothing is playing."))?;
                self.play_archive_at(ch, at).await
            }
        }
    }

    /// Relative seek on the channel timeline (live buffer and archive alike).
    pub async fn seek_by(&self, secs: f64) -> Result<(), AppError> {
        let snap = self.player.snapshot();
        let info = lock(&self.active).info.clone();
        match timeline(&snap, &info, now_utc()) {
            Some(tl) => self.seek_to(tl.playhead_utc + secs).await,
            None => self.command(PlayerCommand::SeekRelative { secs }),
        }
    }

    /// The archive file ended: keep going with the next programme, or return to live once the
    /// archive has caught up with now.
    async fn roll_over(&self, play: &CatchupPlay) {
        let now = now_utc() as i64;
        let next = if play.end_utc >= now - 5 {
            None
        } else {
            self.service
                .get_programmes(play.channel_id, play.end_utc, play.end_utc + 1)
                .await
                .ok()
                .and_then(|v| v.into_iter().find(|p| p.start_utc >= play.end_utc))
                .filter(|p| p.start_utc < now)
        };
        let r = match next {
            Some(p) => self.play_archive_at(play.channel_id, p.start_utc).await,
            None => self.go_live().await,
        };
        if let Err(e) = r {
            tracing::warn!("archive roll-over failed: {}", e.message);
        }
    }

    /// Reports position to the server (throttled by `PositionReporter`; forced on pause/seek).
    fn spawn_reporter(&self, play: CatchupPlay, generation: u64) {
        let svc = self.service.clone();
        let player = self.player.clone();
        let active = self.active.clone();
        let me = self.me.clone();
        tauri::async_runtime::spawn(async move {
            let mut reporter = PositionReporter::new(play.session.clone());
            let mut started = false;
            let mut last_phase: Option<SessionState> = None;
            let mut last_pos: Option<f64> = None;
            let start = std::time::Instant::now();
            loop {
                tokio::time::sleep(Duration::from_secs(1)).await;
                if lock(&active).generation != generation {
                    break;
                }
                let snap = player.snapshot();
                // End of the archive file (a user stop or zap bumps the generation first).
                if started && snap.state == Some(SessionState::Stopped) {
                    if let Some(pb) = me.upgrade() {
                        pb.roll_over(&play).await;
                    }
                    break;
                }
                let (Some(state), Some(pos)) = (snap.state, snap.position_secs) else {
                    continue;
                };
                if !matches!(state, SessionState::Playing | SessionState::Paused) {
                    continue;
                }
                started = true;
                // Playing an airing programme from the archive and caught up with now: go live.
                if state == SessionState::Playing && play.start_utc as f64 + pos >= now_utc() - 3.0
                {
                    if let Some(pb) = me.upgrade()
                        && let Err(e) = pb.go_live().await
                    {
                        tracing::warn!("could not return to live: {}", e.message);
                    }
                    break;
                }
                let jumped = last_pos.is_some_and(|p| (pos - p).abs() > 5.0);
                let force = last_phase.is_some_and(|p| p != state) || jumped;
                last_phase = Some(state);
                last_pos = Some(pos);
                let now = start.elapsed().as_millis() as u64;
                if let Err(e) = svc
                    .report_catchup_position(&play, &mut reporter, now, pos.max(0.0) as u64, force)
                    .await
                {
                    tracing::debug!("position report failed: {}", e.message);
                }
            }
        });
    }

    /// Saved catch-up position (seconds) for this programme, when one is resumable.
    async fn catchup_resume_secs(&self, play: &CatchupPlay) -> Option<f64> {
        let ch = self.service.store().channel(play.channel_id).await.ok()??;
        let key = downlink_core::catchup::resume_key(&ch.ext_id, play.start_utc);
        let r = self
            .service
            .store()
            .resume(play.source_id, "catchup", &key)
            .await
            .ok()??;
        r.resumable().then_some((r.position_ms / 1000) as f64)
    }

    /// `resume`: start at the saved position instead of the programme start.
    pub async fn play_catchup(&self, programme_id: &str, resume: bool) -> Result<(), AppError> {
        let play = self.service.play_catchup(programme_id).await?;
        let programme = self.programme_dto(play.channel_id, play.start_utc).await;
        let start_secs = if resume {
            self.catchup_resume_secs(&play).await
        } else {
            None
        };
        self.start_catchup(
            play,
            programme,
            LastPlay::Catchup(programme_id.to_owned()),
            start_secs,
        )
        .await
    }

    pub async fn restart_programme(&self, channel_id: i64) -> Result<(), AppError> {
        let play = self.service.restart_programme(channel_id).await?;
        let programme = self.programme_dto(play.channel_id, play.start_utc).await;
        self.start_catchup(play, programme, LastPlay::Restart(channel_id), None)
            .await
    }

    async fn report_media(&self, m: Media, pos: f64, duration: Option<f64>) {
        report_media(&self.service, m, pos, duration).await;
    }

    pub async fn play_vod(&self, kind: &str, id: i64, resume: bool) -> Result<(), AppError> {
        let generation = self.begin(
            None,
            PlayMode::Vod,
            None,
            LastPlay::Vod {
                kind: kind.to_owned(),
                id,
            },
        );
        let vp = match self
            .service
            .play_vod(downlink_core::service::PlayVodArgs {
                kind: kind.to_owned(),
                id,
                resume,
            })
            .await
        {
            Ok(v) => v,
            Err(e) => {
                self.fail(&e);
                return Err(e);
            }
        };
        let start = vp.resume_secs.map(|s| s as f64);
        let mut plan = vp.plan;
        if !self
            .prepare_current_proxy(&mut plan, false, generation)
            .await?
        {
            return Ok(());
        }
        self.start_media(&plan, PlayMode::Vod, vp.title, start, Media::Vod(vp.id))
    }

    pub async fn play_recording(&self, id: i64) -> Result<(), AppError> {
        let generation = self.begin(None, PlayMode::Recording, None, LastPlay::Recording(id));
        let rp = match self.service.play_recording(id).await {
            Ok(v) => v,
            Err(e) => {
                self.fail(&e);
                return Err(e);
            }
        };
        let start = rp.resume_secs.map(|s| s as f64);
        let mut plan = rp.plan;
        if !self
            .prepare_current_proxy(&mut plan, true, generation)
            .await?
        {
            return Ok(());
        }
        self.start_media(
            &plan,
            PlayMode::Recording,
            rp.title,
            start,
            Media::Recording(rp.id),
        )
    }

    fn start_media(
        &self,
        plan: &PlayPlan,
        mode: PlayMode,
        title: String,
        start_secs: Option<f64>,
        media: Media,
    ) -> Result<(), AppError> {
        let generation = {
            let mut a = lock(&self.active);
            a.info.title = Some(title);
            a.info.media_id = Some(match media {
                Media::Vod(id) | Media::Recording(id) => id,
            });
            a.info.resume_at = start_secs;
            a.media = Some(media);
            a.generation
        };
        self.extras.wake_presence();
        let mut req = self.to_request(plan, mode, false);
        req.start_secs = start_secs;
        // The UI asks "keep watching or start over" for a recording with a saved position; hold playback
        // until it answers (it sends `Resume`). Keep the threshold equal to `resumeUseful` in the UI.
        req.start_paused = mode == PlayMode::Recording && start_secs.is_some_and(|s| s > 2.0);
        self.player
            .play(req)
            .map_err(player_err)
            .inspect_err(|e| self.fail(e))?;
        self.spawn_media_reporter(media, generation);
        Ok(())
    }

    /// Saves the watch position every 10 s and right away on pause, resume or seek.
    fn spawn_media_reporter(&self, media: Media, generation: u64) {
        let svc = self.service.clone();
        let player = self.player.clone();
        let active = self.active.clone();
        tauri::async_runtime::spawn(async move {
            let (mut last_phase, mut last_pos): (Option<SessionState>, Option<f64>) = (None, None);
            let mut last_report = std::time::Instant::now();
            loop {
                tokio::time::sleep(Duration::from_secs(1)).await;
                if lock(&active).generation != generation {
                    break;
                }
                let snap = player.snapshot();
                let (Some(state), Some(pos)) = (snap.state, snap.position_secs) else {
                    continue;
                };
                if !matches!(state, SessionState::Playing | SessionState::Paused) {
                    continue;
                }
                let jumped = last_pos.is_some_and(|p| (pos - p).abs() > 5.0);
                let force = last_phase.is_some_and(|p| p != state) || jumped;
                last_phase = Some(state);
                last_pos = Some(pos);
                if force || last_report.elapsed() >= Duration::from_secs(10) {
                    last_report = std::time::Instant::now();
                    report_media(&svc, media, pos, snap.duration_secs).await;
                }
            }
        });
    }

    async fn programme_dto(&self, channel_id: i64, start_utc: i64) -> Option<ProgrammeDto> {
        let w = downlink_core::source::TimeWindow {
            start_utc,
            end_utc: start_utc + 1,
        };
        let rows = downlink_core::epg::window(self.service.store(), &[channel_id], w)
            .await
            .ok()?;
        rows.iter()
            .find(|r| r.start_utc == start_utc)
            .map(ProgrammeDto::from)
    }

    pub async fn go_live(&self) -> Result<(), AppError> {
        let ch = lock(&self.active)
            .info
            .channel_id
            .ok_or_else(|| AppError::local("Nothing is playing."))?;
        self.stop_previous_catchup();
        self.play_channel(ch).await
    }

    /// Stream picker (Dispatcharr admin). The server swaps the upstream under the same proxy
    /// connection, so mpv keeps its URL; only the info-panel position changes.
    pub async fn switch_stream(&self, channel_id: i64, index: usize) -> Result<(), AppError> {
        let playing = {
            let a = lock(&self.active);
            a.info.channel_id == Some(channel_id) && a.info.mode == Some(PlayMode::Live)
        };
        if !playing {
            return Err(AppError::local(
                "Switch streams while the channel is playing live.",
            ));
        }
        let (i, c) = self.service.switch_stream(channel_id, index).await?;
        let mut a = lock(&self.active);
        a.source_index = u32::try_from(i).unwrap_or(0);
        a.source_count = u32::try_from(c).unwrap_or(0);
        Ok(())
    }

    pub async fn retry(&self) -> Result<(), AppError> {
        let last = lock(&self.active)
            .last
            .clone()
            .ok_or_else(|| AppError::local("Nothing to retry."))?;
        match last {
            LastPlay::Channel(id) => self.play_channel(id).await,
            LastPlay::Catchup(p) => self.play_catchup(&p, true).await,
            LastPlay::Vod { kind, id } => self.play_vod(&kind, id, true).await,
            LastPlay::Recording(id) => self.play_recording(id).await,
            LastPlay::Restart(id) => self.restart_programme(id).await,
        }
    }

    /// Navigate away / stop button: stop playback and any open session.
    pub async fn stop(&self) -> Result<(), AppError> {
        // A stop that is slow (network round trips below) must never tear down a playback the
        // user started after asking for it: bail out as soon as a newer play owns the player.
        let start_generation = lock(&self.active).generation;
        // Save the final position of VOD / recordings before the player forgets it.
        let (media, snap) = (lock(&self.active).media, self.player.snapshot());
        if let (Some(m), Some(pos)) = (media, snap.position_secs) {
            self.report_media(m, pos, snap.duration_secs).await;
        }
        let generation = {
            let mut a = lock(&self.active);
            if a.generation != start_generation {
                return Ok(());
            }
            a.generation += 1;
            a.media = None;
            a.hls = None;
            a.generation
        };
        let r = self.player.stop().map_err(player_err);
        let still_ours = || lock(&self.active).generation == generation;
        // A play that started meanwhile released the previous sessions itself (`begin`, HLS mint).
        if still_ours() {
            self.service.stop_live_hls().await;
        }
        if still_ours() {
            let prev = lock(&self.active).catchup.take();
            if let Some(play) = prev
                && let Err(e) = self.service.stop_catchup(&play).await
            {
                tracing::warn!("could not stop the catch-up session: {}", e.message);
            }
        }
        r
    }

    /// The channel the main player is on (live or catch-up), if any.
    pub fn channel_id(&self) -> Option<i64> {
        lock(&self.active).info.channel_id
    }

    /// Sleep / quit: pause and release the stream, delete every open session.
    pub async fn release_all(&self) {
        if let Some(mv) = self.multiview.get() {
            mv.clear().await;
        }
        let _ = self.stop().await;
        match self.service.stop_all_sessions().await {
            Ok(r) => tracing::info!(
                "sessions released: {} stopped, {} failed",
                r.stopped,
                r.failed
            ),
            Err(e) => tracing::warn!("session cleanup failed: {}", e.message),
        }
    }

    pub fn command(&self, c: PlayerCommand) -> Result<(), AppError> {
        self.player.command(c).map_err(player_err)
    }

    /// Discord presence driver: looks again on every phase change and new play (nudged), and
    /// every [`PRESENCE_TICK`] so a live programme change or a seek shows. Lookups are SQLite,
    /// plus a cached TMDB artwork lookup; nothing here touches a stream (rule 4).
    pub fn spawn_presence(self: &Arc<Self>) {
        let me = Arc::downgrade(self);
        let extras = self.extras.clone();
        tauri::async_runtime::spawn(async move {
            let mut cache = PresenceCache::default();
            loop {
                let Some(pb) = me.upgrade() else { break };
                pb.publish_presence(&mut cache).await;
                drop(pb);
                tokio::select! {
                    () = extras.presence_wake.notified() => {}
                    () = tokio::time::sleep(PRESENCE_TICK) => {}
                }
                // Let a zap's burst of state changes settle into one look.
                tokio::time::sleep(Duration::from_millis(300)).await;
            }
        });
    }

    async fn publish_presence(&self, cache: &mut PresenceCache) {
        use crate::discord::{Kind, Status, Watching};
        let presence = &self.extras.presence;
        let (generation, info) = {
            let a = lock(&self.active);
            (a.generation, a.info.clone())
        };
        let snap = self.player.snapshot();
        let on = matches!(
            snap.state,
            Some(
                SessionState::Resolving
                    | SessionState::Connecting
                    | SessionState::Buffering
                    | SessionState::Playing
                    | SessionState::Paused
            )
        );
        let Some(mode) = info.mode.filter(|_| on) else {
            presence.set(Some(Status::Browsing));
            return;
        };
        let key = (generation, info.channel_id, info.media_id);
        if cache.key != Some(key) {
            *cache = PresenceCache {
                key: Some(key),
                meta: self.presence_meta(mode, &info).await,
                ..PresenceCache::default()
            };
        }
        let now = now_ms();
        let pos_ms = snap
            .position_secs
            .filter(|p| p.is_finite() && *p >= 0.0)
            .map(|p| (p * 1000.0) as i64);
        let programme = match mode {
            PlayMode::Live => self.live_programme(&info, cache, now / 1000).await,
            _ => info.programme.clone(),
        };
        let meta = cache.meta.clone().unwrap_or_default();
        let paused = snap.state == Some(SessionState::Paused);
        let kind = match mode {
            PlayMode::Live => Kind::Live,
            PlayMode::Catchup => Kind::Catchup,
            PlayMode::Vod if meta.is_episode => Kind::Episode,
            PlayMode::Vod => Kind::Movie,
            PlayMode::Recording => Kind::Recording,
        };
        let (start_ms, end_ms) = match mode {
            PlayMode::Live => programme.as_ref().map_or((None, None), |p| {
                (Some(p.start_utc * 1000), Some(p.end_utc * 1000))
            }),
            PlayMode::Catchup => {
                let start = pos_ms.map(|p| now - p);
                let len = programme.as_ref().map(|p| (p.end_utc - p.start_utc) * 1000);
                (start, start.zip(len).map(|(s, l)| s + l))
            }
            PlayMode::Vod | PlayMode::Recording => {
                let start = pos_ms.map(|p| now - p);
                let len = snap
                    .duration_secs
                    .filter(|d| d.is_finite() && *d > 0.0)
                    .map(|d| (d * 1000.0) as i64);
                (start, start.zip(len).map(|(s, l)| s + l))
            }
        };
        let (title, subtitle) = match mode {
            PlayMode::Live | PlayMode::Catchup => (
                meta.title.clone(),
                programme.as_ref().and_then(programme_label),
            ),
            PlayMode::Vod => (
                meta.title.clone().or_else(|| info.title.clone()),
                meta.episode.clone(),
            ),
            PlayMode::Recording => (meta.title.clone().or_else(|| info.title.clone()), None),
        };
        let art_key = match (mode, &programme) {
            (PlayMode::Live | PlayMode::Catchup, Some(p)) => {
                info.channel_id.map(|c| (c, p.start_utc))
            }
            _ => None,
        };
        let watching = |art: Option<String>| {
            Status::Watching(Watching {
                kind,
                title: title.clone(),
                subtitle: subtitle.clone(),
                art,
                adult: meta.adult,
                paused,
                start_ms,
                end_ms,
            })
        };
        match art_key {
            // A programme's artwork may need a TMDB round trip: show the text first.
            Some(k) if cache.art_key != Some(k) => {
                presence.set(Some(watching(None)));
                cache.art = self.service.presence_programme_art(k.0, k.1).await;
                cache.art_key = Some(k);
                if lock(&self.active).generation == generation {
                    presence.set(Some(watching(cache.art.clone())));
                }
            }
            Some(_) => presence.set(Some(watching(cache.art.clone()))),
            None => presence.set(Some(watching(meta.art.clone()))),
        }
    }

    async fn presence_meta(
        &self,
        mode: PlayMode,
        info: &SessionInfo,
    ) -> Option<downlink_core::service::PresenceMeta> {
        let r = match mode {
            PlayMode::Live | PlayMode::Catchup => {
                self.service.presence_channel(info.channel_id?).await
            }
            PlayMode::Vod => self.service.presence_vod(info.media_id?).await,
            PlayMode::Recording => self.service.presence_recording(info.media_id?).await,
        };
        r.inspect_err(|e| tracing::debug!("presence lookup failed: {}", e.message))
            .ok()
            .flatten()
    }

    /// The programme airing now on a live channel: the one the play started with, then a fresh
    /// guide lookup once it has ended (at most once a minute while the guide has nothing).
    async fn live_programme(
        &self,
        info: &SessionInfo,
        cache: &mut PresenceCache,
        now: i64,
    ) -> Option<ProgrammeDto> {
        let airing = |p: &&ProgrammeDto| p.start_utc <= now && now < p.end_utc;
        if let Some(p) = cache.live.as_ref().filter(airing) {
            return Some(p.clone());
        }
        if let Some(p) = info.programme.as_ref().filter(airing) {
            return Some(p.clone());
        }
        let channel = info.channel_id?;
        if cache.live_checked.is_some_and(|t| now - t < 60) {
            return None;
        }
        cache.live_checked = Some(now);
        cache.live = self
            .service
            .get_now_next(&[channel])
            .await
            .ok()
            .and_then(|v| v.into_iter().next())
            .and_then(|nn| nn.now);
        cache.live.clone()
    }
}

const PRESENCE_TICK: Duration = Duration::from_secs(15);

/// What the presence driver looked up for the current playback.
#[derive(Default)]
struct PresenceCache {
    /// Generation, channel and media id the lookups are for.
    key: Option<(u64, Option<i64>, Option<i64>)>,
    meta: Option<downlink_core::service::PresenceMeta>,
    /// Programme artwork, for this channel and programme start.
    art_key: Option<(i64, i64)>,
    art: Option<String>,
    /// Live: the programme that followed the one the play started with.
    live: Option<ProgrammeDto>,
    live_checked: Option<i64>,
}

/// `Evening News · S2E5 · The Tide`: title, episode numbers, subtitle (whichever exist).
fn programme_label(p: &ProgrammeDto) -> Option<String> {
    let num = match (p.season, p.episode) {
        (Some(s), Some(e)) => Some(format!("S{s}E{e}")),
        (None, Some(e)) => Some(format!("E{e}")),
        _ => None,
    };
    let parts: Vec<String> = [p.title.clone(), num, p.subtitle.clone()]
        .into_iter()
        .flatten()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .collect();
    (!parts.is_empty()).then(|| parts.join(" · "))
}
