// The phone remote's view of the screens that are up. The player route and the multiview walls
// publish what they show (so the phone can mirror it) and register handlers that run a phone's
// action through their own code: the same seek coalescing, tile bookkeeping and session rules as
// their buttons. Nothing here runs unless a phone is connected.
import { useEffect, useRef } from 'react';
import { create } from 'zustand';
import type { CenterOp, CenterState, PlayerSurfaceState, WallOp, WallState } from '../../remote/protocol';

interface RemoteStore {
  /** Phones connected right now. */
  clients: number;
  player: PlayerSurfaceState | null;
  wall: WallState | null;
  center: CenterState | null;
  /** The last pause came from a phone: the player keeps its controls hidden. */
  quietPause: boolean;
  /** The next player route mount came from a phone: it starts with its controls hidden. */
  quietEntry: boolean;
}

export const useRemoteStore = create<RemoteStore>(() => ({
  clients: 0,
  player: null,
  wall: null,
  center: null,
  quietPause: false,
  quietEntry: false,
}));

export interface PlayerSurfaceHandlers {
  seekBy: (seconds: number) => void;
  /** Timeline (UTC seconds) seek, with the player's pending-seek display. */
  seekTo: (utc: number) => void;
  goLive: () => void;
  setInfo: (open: boolean) => void;
}

export interface WallHandlers {
  run: (op: WallOp) => void | Promise<void>;
  exit: () => void;
}

export interface CenterHandlers {
  run: (op: CenterOp) => void;
}

let playerHandlers: PlayerSurfaceHandlers | null = null;
let wallHandlers: WallHandlers | null = null;
let centerHandlers: CenterHandlers | null = null;

export const remoteHandlers = {
  player: () => playerHandlers,
  wall: () => wallHandlers,
  center: () => centerHandlers,
};

type Slot = 'player' | 'wall' | 'center';

/** Publish `state` (when it changed) while mounted and a phone is connected; clear it on unmount. */
function usePublish<K extends Slot>(slot: K, state: RemoteStore[K]) {
  const active = useRemoteStore((s) => s.clients > 0);
  const last = useRef('');
  useEffect(() => {
    if (!active) {
      last.current = '';
      return;
    }
    const key = JSON.stringify(state);
    // Skip unchanged state, but only while it is still in the store: an unmount (or React mounting the
    // screen twice) clears it, and it must go out again.
    if (key === last.current && useRemoteStore.getState()[slot] !== null) return;
    last.current = key;
    useRemoteStore.setState({ [slot]: state } as Partial<RemoteStore>);
  });
  useEffect(
    () => () => {
      last.current = '';
      useRemoteStore.setState({ [slot]: null } as Partial<RemoteStore>);
    },
    [slot],
  );
}

/** Keeps the latest handlers registered while mounted. */
function useHandlers<T>(set: (h: T | null) => void, handlers: T) {
  const ref = useRef(handlers);
  useEffect(() => {
    ref.current = handlers;
  });
  useEffect(() => {
    set(new Proxy({} as object, { get: (_, k) => (ref.current as Record<string | symbol, unknown>)[k] }) as T);
    return () => set(null);
  }, [set]);
}

const setPlayer = (h: PlayerSurfaceHandlers | null) => (playerHandlers = h);
const setWall = (h: WallHandlers | null) => (wallHandlers = h);
const setCenter = (h: CenterHandlers | null) => (centerHandlers = h);

export function useRemotePlayerSurface(state: PlayerSurfaceState, handlers: PlayerSurfaceHandlers): void {
  usePublish('player', state);
  useHandlers(setPlayer, handlers);
}

export function useRemoteWall(state: WallState, handlers: WallHandlers): void {
  usePublish('wall', state);
  useHandlers(setWall, handlers);
}

export function useRemoteCenter(state: CenterState, handlers: CenterHandlers): void {
  usePublish('center', state);
  useHandlers(setCenter, handlers);
}

/** A phone paused: keep the player's controls hidden until someone touches the computer. */
export function markQuietPause(on: boolean): void {
  if (useRemoteStore.getState().quietPause !== on) useRemoteStore.setState({ quietPause: on });
}

/** A phone is about to open the player: start it with the controls hidden. */
export function markQuietEntry(): void {
  useRemoteStore.setState({ quietEntry: true });
}
