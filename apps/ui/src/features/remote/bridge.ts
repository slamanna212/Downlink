// The main window's side of the phone remote (see apps/desktop/src/remote). Phones' messages arrive
// as `remote://in`; calls run allowlisted read-only commands, actions run through the same code the
// on-screen controls use. While a phone is connected, a state snapshot goes out whenever something it
// shows changes (throttled). Remote actions never wake the on-screen controls: the player is told the
// pause or the navigation came from a phone (see ./surface).
import { useEffect, useRef } from 'react';
import { useLocation, useNavigate } from 'react-router';
import { useQueryClient } from '@tanstack/react-query';
import { invoke, listen, toAppError } from '../../api/ipc';
import type { Commands } from '../../api/ipc';
import type { SessionStats } from '../../api/types';
import { notifyInfo } from '../../components/Notify/notify';
import { t } from '../../lib/i18n';
import { getDisplayZone } from '../../lib/time';
import { usePlayerStore } from '../../store/player';
import { useUiStore } from '../../store/ui';
import { isRemoteCall, type DesktopMessage, type PhoneMessage, type RemoteAction, type RemoteSnapshot } from '../../remote/protocol';
import { playCatchup, playChannel, playRecording, playVod, restartProgramme } from '../player/actions';
import { setFullscreen } from '../player/fullscreen';
import { setMiniPlayer } from '../player/mini';
import { acquireStats, releaseStats } from '../player/statsGate';
import { markQuietEntry, markQuietPause, remoteHandlers, useRemoteStore } from './surface';
import { REMOTE_STATUS_KEY } from './keys';

/** Snapshots go out at most this often. */
const PUBLISH_MS = 150;
/** Rapid channel up/down taps settle into one play after this pause (as on the keyboard). */
const ZAP_SETTLE_MS = 300;
const BUFFER_SLOTS = 30;
const DROP_WINDOW = 10;

type Navigate = ReturnType<typeof useNavigate>;

function send(conn: number | null, msg: DesktopMessage): void {
  void invoke('remote_send', { conn, msg }).catch(() => undefined);
}

export function viewOf(path: string): RemoteSnapshot['view'] {
  if (path.startsWith('/player')) return 'player';
  if (path.startsWith('/multiview/c/') || path.startsWith('/multiview/sports')) return 'command';
  if (path.startsWith('/multiview')) return 'multiview';
  return 'other';
}

/** Live stats for phones with the info sheet open. */
const stats = {
  wanted: new Set<number>(),
  latest: null as SessionStats | null,
  history: [] as number[],
  drops: [] as number[],
  off: null as (() => void) | null,
  reset() {
    this.latest = null;
    this.history = [];
    this.drops = [];
  },
};

function setStatsWanted(conn: number, on: boolean, onChange: () => void): void {
  const before = stats.wanted.size;
  if (on) stats.wanted.add(conn);
  else stats.wanted.delete(conn);
  if (before === 0 && stats.wanted.size > 0) {
    stats.reset();
    acquireStats();
    void listen('session://stats', (s) => {
      stats.latest = s;
      if (s.bufferSecs != null) stats.history = [...stats.history, s.bufferSecs].slice(-BUFFER_SLOTS);
      if (s.droppedFrames != null) stats.drops = [...stats.drops, s.droppedFrames].slice(-(DROP_WINDOW + 1));
      onChange();
    }).then((u) => {
      if (stats.wanted.size === 0) u();
      else stats.off = u;
    });
  } else if (before > 0 && stats.wanted.size === 0) {
    stats.off?.();
    stats.off = null;
    stats.reset();
    releaseStats();
  }
}

function snapshot(route: string, multiviewAvailable: boolean): RemoteSnapshot {
  const ui = useUiStore.getState();
  const r = useRemoteStore.getState();
  const view = viewOf(route);
  const drops = stats.drops;
  return {
    route,
    view,
    zone: getDisplayZone(),
    player: usePlayerStore.getState().player,
    fullscreen: ui.fullscreen,
    mini: ui.mini,
    multiviewAvailable,
    surface: view === 'player' ? r.player : null,
    wall: view === 'multiview' || view === 'command' ? r.wall : null,
    center: view === 'command' ? r.center : null,
    stats: stats.wanted.size > 0 ? stats.latest : null,
    bufferHistory: stats.wanted.size > 0 ? stats.history : [],
    recentDrops: drops.length > 1 ? Math.max(0, (drops.at(-1) ?? 0) - (drops[0] ?? 0)) : 0,
  };
}

/** Runs a phone's action; resolves to the reply data. Throws an AppError-like value on failure. */
async function runAction(a: RemoteAction, conn: number, ctx: { navigate: Navigate; route: () => string; zap: (dir: 1 | -1) => void; publish: () => void }): Promise<unknown> {
  const player = () => usePlayerStore.getState().player;
  const cmd = (command: Commands['player_command']['args']['command']) => invoke('player_command', { command });
  // Show the picture: phones that start something expect it on screen, without the controls popping up.
  const toPlayer = () => {
    if (ctx.route().startsWith('/player')) return;
    markQuietEntry();
    void ctx.navigate('/player');
  };
  const failIf = (err: unknown) => {
    if (err) throw err;
  };
  switch (a.kind) {
    case 'playChannel':
      failIf(await playChannel(a.channelId));
      toPlayer();
      return null;
    case 'playCatchup':
      failIf(await playCatchup(a.programmeId));
      toPlayer();
      return null;
    case 'playVod':
      failIf(await playVod(a.vodKind, a.id, a.resume));
      toPlayer();
      return null;
    case 'playRecording':
      failIf(await playRecording(a.id));
      toPlayer();
      return null;
    case 'togglePause': {
      const paused = player().state === 'Paused';
      markQuietPause(!paused);
      return cmd({ kind: paused ? 'resume' : 'pause' });
    }
    case 'setVolume':
      return cmd({ kind: 'setVolume', volume: Math.max(0, Math.min(100, Math.round(a.volume))) });
    case 'volumeStep': {
      const p = player();
      const volume = Math.max(0, Math.min(100, Math.round(p.volume + a.delta)));
      if (p.muted && a.delta > 0) await cmd({ kind: 'setMuted', muted: false });
      return cmd({ kind: 'setVolume', volume });
    }
    case 'toggleMute':
      return cmd({ kind: 'setMuted', muted: !player().muted });
    case 'seekBy': {
      const h = remoteHandlers.player();
      if (h) return h.seekBy(a.seconds);
      const p = player();
      if (!p.seekable || p.mode === 'live' || p.mode === null) return null;
      return cmd({ kind: 'seek', seconds: Math.max(0, Math.min((p.position ?? 0) + a.seconds, p.duration ?? 0)) });
    }
    case 'seekFraction': {
      const p = player();
      const f = Math.max(0, Math.min(1, a.fraction));
      if (p.timeline) {
        const tl = p.timeline;
        const oldest = tl.archiveStartUtc ?? tl.bufferStartUtc ?? tl.playheadUtc;
        const utc = oldest + (tl.liveEdgeUtc - oldest) * f;
        const h = remoteHandlers.player();
        if (h) return h.seekTo(utc);
        return cmd({ kind: 'seekTo', utc });
      }
      if (!p.seekable || !p.duration) return null;
      return cmd({ kind: 'seek', seconds: p.duration * f });
    }
    case 'seekToUtc': {
      const tl = player().timeline;
      if (!tl || !Number.isFinite(a.utc)) return null;
      const oldest = tl.archiveStartUtc ?? tl.bufferStartUtc ?? tl.playheadUtc;
      const utc = Math.max(oldest, Math.min(tl.liveEdgeUtc, a.utc));
      const h = remoteHandlers.player();
      if (h) return h.seekTo(utc);
      return cmd({ kind: 'seekTo', utc });
    }
    case 'restart': {
      const p = player();
      if (p.mode === 'vod' || p.mode === 'recording') return p.seekable ? cmd({ kind: 'seek', seconds: 0 }) : null;
      if (p.channelId != null) failIf(await restartProgramme(p.channelId));
      return null;
    }
    case 'goLive': {
      const h = remoteHandlers.player();
      if (h) return h.goLive();
      return cmd({ kind: 'goLive' });
    }
    case 'zap':
      ctx.zap(a.dir);
      return null;
    case 'tuneNumber': {
      const id = await invoke('find_channel_number', { number: a.number });
      if (id == null) throw { code: 'local', message: t('player.noSuchChannel', { number: a.number }), retryAfter: null };
      failIf(await playChannel(id));
      toPlayer();
      return id;
    }
    case 'setAudioTrack':
      return cmd({ kind: 'setAudioTrack', id: a.id });
    case 'setSubtitleTrack':
      return cmd({ kind: 'setSubtitleTrack', id: a.id });
    case 'switchStream': {
      const p = player();
      if (p.mode !== 'live' || p.channelId == null) return null;
      const id = p.channelId;
      return invoke('switch_stream', { channelId: id, index: a.index });
    }
    case 'setInfo':
      remoteHandlers.player()?.setInfo(a.open);
      return null;
    case 'setFullscreen':
      setFullscreen(a.on);
      return null;
    case 'setMini':
      if (a.on) toPlayer();
      await setMiniPlayer(a.on);
      return null;
    case 'wantStats':
      setStatsWanted(conn, a.on, ctx.publish);
      return null;
    case 'openMultiview':
      void ctx.navigate('/multiview');
      return null;
    case 'openCenter':
      void ctx.navigate(a.id === 'sports' ? '/multiview/sports' : `/multiview/c/${a.id}`);
      return null;
    case 'exitWall': {
      const h = remoteHandlers.wall();
      if (h) h.exit();
      return null;
    }
    case 'wall': {
      const h = remoteHandlers.wall();
      if (h) await h.run(a.op);
      return null;
    }
    case 'center': {
      remoteHandlers.center()?.run(a.op);
      return null;
    }
  }
}

/** Mounted once, in the shell. */
export function useRemoteBridge(): void {
  const navigate = useNavigate();
  const { pathname } = useLocation();
  const qc = useQueryClient();
  const route = useRef(pathname);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const zapFrom = useRef<number | null>(null);
  const zapTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const zapReset = useRef<ReturnType<typeof setTimeout> | null>(null);
  const mvAvailable = useRef(false);

  useEffect(() => {
    route.current = pathname;
  }, [pathname]);

  useEffect(() => {
    let cancelled = false;
    const offs: (() => void)[] = [];
    const publishNow = () => {
      timer.current = null;
      if (useRemoteStore.getState().clients === 0) return;
      send(null, { t: 'state', state: snapshot(route.current, mvAvailable.current) });
    };
    const publish = () => {
      if (useRemoteStore.getState().clients === 0 || timer.current) return;
      timer.current = setTimeout(publishNow, PUBLISH_MS);
    };
    // Up/down taps: the target moves at once, the play goes out once the taps pause (as on the keyboard).
    const zap = (dir: 1 | -1) => {
      const from = zapFrom.current ?? usePlayerStore.getState().player.channelId;
      if (from == null) return;
      void qc
        .fetchQuery({ queryKey: ['catalog', 'neighbours', from], queryFn: () => invoke('channel_neighbours', { channelId: from }), staleTime: 60_000 })
        .then((nb) => {
          const target = dir > 0 ? nb.next : nb.prev;
          if (!target) return;
          zapFrom.current = target.id;
          if (zapTimer.current) clearTimeout(zapTimer.current);
          zapTimer.current = setTimeout(() => {
            void playChannel(target.id).then((err) => {
              if (!err && !route.current.startsWith('/player') && !route.current.startsWith('/multiview')) {
                markQuietEntry();
                void navigate('/player');
              }
            });
          }, ZAP_SETTLE_MS);
          if (zapReset.current) clearTimeout(zapReset.current);
          zapReset.current = setTimeout(() => (zapFrom.current = null), 2000);
        })
        .catch(() => undefined);
    };
    const onMessage = (conn: number, raw: unknown) => {
      const msg = raw as PhoneMessage;
      if (!msg || typeof msg !== 'object' || typeof msg.id !== 'number') return;
      const reply = (p: Promise<unknown>) =>
        p.then(
          (data) => send(conn, { t: 'reply', id: msg.id, ok: true, data: data ?? null }),
          (e: unknown) => send(conn, { t: 'reply', id: msg.id, ok: false, error: toAppError(e) }),
        );
      if (msg.t === 'call') {
        if (!isRemoteCall(msg.cmd)) {
          reply(Promise.reject({ code: 'local', message: 'Not allowed from the remote.', retryAfter: null }));
          return;
        }
        reply(invoke(msg.cmd, msg.args as never));
      } else if (msg.t === 'act' && msg.action && typeof msg.action === 'object') {
        reply(runAction(msg.action, conn, { navigate, route: () => route.current, zap, publish }).finally(publish));
      }
    };
    const sub = (p: Promise<() => void>) =>
      void p.then((off) => {
        if (cancelled) off();
        else offs.push(off);
      });
    sub(listen('remote://in', ({ conn, msg }) => onMessage(conn, msg)));
    sub(
      listen('remote://clients', ({ count }) => {
        useRemoteStore.setState({ clients: count });
        if (count === 0) {
          for (const c of [...stats.wanted]) setStatsWanted(c, false, publish);
        } else {
          void qc
            .fetchQuery({ queryKey: ['multiview'], queryFn: () => invoke('get_multiview', {}), staleTime: 60_000 })
            .then((mv) => {
              mvAvailable.current = mv.maxTiles > 1;
              publish();
            })
            .catch(() => undefined);
          publishNow();
        }
      }),
    );
    sub(listen('remote://status', () => void qc.invalidateQueries({ queryKey: REMOTE_STATUS_KEY })));
    sub(listen('remote://paired', ({ name }) => notifyInfo(t('remote.paired', { name }))));
    // Anything a phone shows changed: player, window state, the screens' published state.
    offs.push(usePlayerStore.subscribe(publish));
    offs.push(useUiStore.subscribe(publish));
    offs.push(useRemoteStore.subscribe(publish));
    return () => {
      cancelled = true;
      offs.forEach((off) => off());
      if (timer.current) clearTimeout(timer.current);
      if (zapTimer.current) clearTimeout(zapTimer.current);
      if (zapReset.current) clearTimeout(zapReset.current);
    };
  }, [navigate, qc]);

  // The route is part of the snapshot.
  useEffect(() => {
    if (useRemoteStore.getState().clients === 0) return;
    send(null, { t: 'state', state: snapshot(pathname, mvAvailable.current) });
  }, [pathname]);
}
