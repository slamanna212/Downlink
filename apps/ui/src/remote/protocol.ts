// Messages between the phone remote and the main window (relayed unchanged by the Rust server, see
// apps/desktop/src/remote). The phone sends `call` (an allowlisted read-only command) and `act` (a
// remote action the main window runs through its own code); the window answers with `reply` and
// pushes `state` snapshots to every phone.
import type { CommandName, Commands } from '../api/ipc';
import type { AppError, MultiviewTile, PlayerState, SessionStats } from '../api/types';
import type { LayoutStyle } from '../features/multiview/layout';

/** Read-only commands a phone may call. Everything that changes something is an action. */
export const REMOTE_CALLS = [
  'list_groups',
  'list_channels',
  'get_channel',
  'channel_neighbours',
  'find_channel_number',
  'get_now_next',
  'get_programmes',
  'get_programme_window',
  'programme_art',
  'list_vod_categories',
  'list_movies',
  'list_series',
  'get_series',
  'get_movie',
  'list_recordings',
  'get_channel_streams',
  'get_multiview',
  'command_centers_list',
  'list_sources',
] as const satisfies readonly CommandName[];
export type RemoteCall = (typeof REMOTE_CALLS)[number];

export const isRemoteCall = (cmd: string): cmd is RemoteCall => (REMOTE_CALLS as readonly string[]).includes(cmd);

export type RemoteAction =
  | { kind: 'playChannel'; channelId: number }
  | { kind: 'playCatchup'; programmeId: string }
  | { kind: 'playVod'; vodKind: 'movie' | 'episode'; id: number; resume: boolean }
  | { kind: 'playRecording'; id: number }
  | { kind: 'togglePause' }
  | { kind: 'setVolume'; volume: number }
  | { kind: 'volumeStep'; delta: number }
  | { kind: 'toggleMute' }
  | { kind: 'seekBy'; seconds: number }
  /** Tap on the bar: a fraction 0..1 of what the bar shows (timeline window or the file). */
  | { kind: 'seekFraction'; fraction: number }
  /** Live/catch-up timeline: seek to a wall-clock moment (UTC seconds), as the desktop bar does. */
  | { kind: 'seekToUtc'; utc: number }
  | { kind: 'restart' }
  | { kind: 'goLive' }
  | { kind: 'zap'; dir: 1 | -1 }
  | { kind: 'tuneNumber'; number: number }
  | { kind: 'setAudioTrack'; id: number }
  | { kind: 'setSubtitleTrack'; id: number | null }
  | { kind: 'switchStream'; index: number }
  | { kind: 'setInfo'; open: boolean }
  | { kind: 'setFullscreen'; on: boolean }
  | { kind: 'setMini'; on: boolean }
  | { kind: 'wantStats'; on: boolean }
  | { kind: 'openMultiview' }
  | { kind: 'openCenter'; id: number | 'sports' }
  | { kind: 'exitWall' }
  | { kind: 'wall'; op: WallOp }
  | { kind: 'center'; op: CenterOp };

export type WallOp =
  | { op: 'focus'; slot: number }
  | { op: 'listen'; slot: number }
  | { op: 'makeMain'; slot: number }
  | { op: 'fullScreen'; slot: number }
  | { op: 'remove'; slot: number }
  | { op: 'replace'; slot: number; channelId: number }
  | { op: 'toggle'; channelId: number; on: boolean }
  | { op: 'style'; style: LayoutStyle }
  | { op: 'follows'; on: boolean }
  | { op: 'save'; name: string | null };

export type CenterOp =
  | { op: 'rail'; on: boolean }
  | { op: 'ticker'; on: boolean }
  | { op: 'swap'; channelId: number }
  | { op: 'add'; channelId: number };

/** What the player route shows right now (null off the player route). */
export interface PlayerSurfaceState {
  infoOpen: boolean;
  canRestart: boolean;
  canSkip: boolean;
  showGoLive: boolean;
  /** Seconds behind the live edge (0 at the edge). */
  behindLive: number;
  canSwitchStream: boolean;
  sourceName: string;
  /** A timeline seek not yet reached (UTC seconds). */
  pendingUtc: number | null;
}

/** A multiview wall (plain multiview or a command center). */
export interface WallState {
  tiles: MultiviewTile[];
  /** Slots in grid order. */
  order: number[];
  focused: number;
  audible: number;
  style: LayoutStyle;
  styles: LayoutStyle[];
  follows: boolean;
  budget: number;
  maxTiles: number;
  title: string | null;
  /** The wall was saved (or is a saved center) and has unsaved edits. */
  edited: boolean;
  saved: { id: number; name: string } | null;
}

/** Extra state of a command center wall. */
export interface CenterState {
  id: number | 'sports';
  name: string;
  rail: boolean;
  /** Null: the center has no news feeds (no ticker switch). */
  ticker: boolean | null;
  /** Channels of the center not on screen (saved centers). */
  overflow: number[];
  canAdd: boolean;
}

export interface RemoteSnapshot {
  /** Router path in the main window. */
  route: string;
  view: 'player' | 'multiview' | 'command' | 'other';
  /** Display zone of the main window (times on the phone match the screen). */
  zone: string;
  player: PlayerState;
  fullscreen: boolean;
  mini: boolean;
  multiviewAvailable: boolean;
  surface: PlayerSurfaceState | null;
  wall: WallState | null;
  center: CenterState | null;
  /** Live stats while a phone has the info sheet open. */
  stats: SessionStats | null;
  bufferHistory: number[];
  recentDrops: number;
}

export type PhoneMessage =
  | { t: 'call'; id: number; cmd: RemoteCall; args: unknown }
  | { t: 'act'; id: number; action: RemoteAction };

export type DesktopMessage =
  | { t: 'hello'; hostName: string; deviceName: string }
  | { t: 'state'; state: RemoteSnapshot }
  | { t: 'reply'; id: number; ok: true; data: unknown }
  | { t: 'reply'; id: number; ok: false; error: AppError }
  | { t: 'toast'; text: string };

export type CallResult<C extends RemoteCall> = Commands[C]['result'];
