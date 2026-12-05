// The phone's link to Downlink: pairing over plain HTTP, then one WebSocket for everything else.
// `remoteBackend` plugs into api/ipc, so the shared query hooks work on the phone unchanged: their
// commands become `call` messages that the main window answers.
import { create } from 'zustand';
import type { Backend, Commands } from '../api/ipc';
import type { AppError } from '../api/types';
import { setDisplayZone } from '../lib/time';
import type { DesktopMessage, PhoneMessage, RemoteAction, RemoteSnapshot } from './protocol';

export type LinkStatus = 'checking' | 'unpaired' | 'connecting' | 'connected' | 'offline';

interface RemoteState {
  status: LinkStatus;
  hostName: string;
  snapshot: RemoteSnapshot | null;
  toast: string | null;
}

export const useRemote = create<RemoteState>(() => ({ status: 'checking', hostName: '', snapshot: null, toast: null }));

const CALL_TIMEOUT_MS = 15_000;
const RETRY_MS = [1000, 2000, 3000, 5000];

let ws: WebSocket | null = null;
let nextId = 1;
let retry = 0;
let retryTimer: ReturnType<typeof setTimeout> | null = null;
let toastTimer: ReturnType<typeof setTimeout> | null = null;
let zone = '';
const pending = new Map<number, { resolve: (v: unknown) => void; reject: (e: AppError) => void; timer: ReturnType<typeof setTimeout> }>();
const stateListeners = new Set<(s: RemoteSnapshot) => void>();

const appError = (message: string, code: AppError['code'] = 'network'): AppError => ({ code, message, retryAfter: null });

export function showToast(text: string): void {
  if (toastTimer) clearTimeout(toastTimer);
  useRemote.setState({ toast: text });
  toastTimer = setTimeout(() => useRemote.setState({ toast: null }), 1800);
}

function failPending(): void {
  for (const [, p] of pending) {
    clearTimeout(p.timer);
    p.reject(appError('Lost the connection to Downlink.'));
  }
  pending.clear();
}

function onMessage(raw: string): void {
  let msg: DesktopMessage;
  try {
    msg = JSON.parse(raw) as DesktopMessage;
  } catch {
    return;
  }
  if (msg.t === 'hello') {
    useRemote.setState({ hostName: msg.hostName });
  } else if (msg.t === 'state') {
    if (msg.state.zone && msg.state.zone !== zone) {
      zone = msg.state.zone;
      setDisplayZone(zone);
    }
    useRemote.setState({ snapshot: msg.state });
    stateListeners.forEach((l) => l(msg.state));
  } else if (msg.t === 'reply') {
    const p = pending.get(msg.id);
    if (!p) return;
    pending.delete(msg.id);
    clearTimeout(p.timer);
    if (msg.ok) p.resolve(msg.data);
    else p.reject(msg.error);
  } else if (msg.t === 'toast') {
    showToast(msg.text);
  }
}

function scheduleReconnect(): void {
  if (retryTimer) return;
  const delay = RETRY_MS[Math.min(retry, RETRY_MS.length - 1)] ?? 5000;
  retry += 1;
  retryTimer = setTimeout(() => {
    retryTimer = null;
    void checkSession();
  }, delay);
}

function connect(): void {
  if (ws && (ws.readyState === WebSocket.OPEN || ws.readyState === WebSocket.CONNECTING)) return;
  if (useRemote.getState().status !== 'offline') useRemote.setState({ status: 'connecting' });
  const sock = new WebSocket(`ws://${location.host}/ws`);
  ws = sock;
  sock.onopen = () => {
    retry = 0;
    useRemote.setState({ status: 'connected' });
  };
  sock.onmessage = (e) => onMessage(String(e.data));
  sock.onclose = () => {
    if (ws !== sock) return;
    ws = null;
    failPending();
    if (useRemote.getState().status !== 'unpaired') {
      useRemote.setState({ status: 'offline' });
      scheduleReconnect();
    }
  };
}

/** Ask the server whether this phone is paired; connect if it is. */
export async function checkSession(): Promise<void> {
  try {
    const r = await fetch('/api/session', { cache: 'no-store', credentials: 'same-origin' });
    if (r.status === 401) {
      useRemote.setState({ status: 'unpaired' });
      return;
    }
    if (!r.ok) throw new Error(String(r.status));
    const body = (await r.json()) as { hostName?: string };
    if (body.hostName) useRemote.setState({ hostName: body.hostName });
    connect();
  } catch {
    // Server unreachable (computer asleep, remote turned off, firewall): keep trying.
    if (useRemote.getState().status !== 'unpaired') useRemote.setState({ status: 'offline' });
    scheduleReconnect();
  }
}

export type PairResult = { ok: true } | { ok: false; reason: 'wrong' } | { ok: false; reason: 'locked'; secs: number } | { ok: false; reason: 'failed'; message: string } | { ok: false; reason: 'unreachable' };

export async function pair(code: string): Promise<PairResult> {
  try {
    const r = await fetch('/api/pair', { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ code }), credentials: 'same-origin' });
    const body = (await r.json().catch(() => ({}))) as { error?: string; retryAfter?: number; message?: string };
    if (r.ok) {
      await checkSession();
      return { ok: true };
    }
    if (body.error === 'locked') return { ok: false, reason: 'locked', secs: body.retryAfter ?? 60 };
    if (body.error === 'wrong') return { ok: false, reason: 'wrong' };
    return { ok: false, reason: 'failed', message: body.message ?? '' };
  } catch {
    return { ok: false, reason: 'unreachable' };
  }
}

/** Forget this phone (the computer drops its pairing too). */
export async function unpair(): Promise<void> {
  useRemote.setState({ status: 'unpaired', snapshot: null });
  const sock = ws;
  ws = null;
  sock?.close();
  failPending();
  await fetch('/api/unpair', { method: 'POST', credentials: 'same-origin' }).catch(() => undefined);
}

function request(msg: Omit<PhoneMessage, 'id'>): Promise<unknown> {
  const sock = ws;
  if (!sock || sock.readyState !== WebSocket.OPEN) return Promise.reject(appError('Not connected to Downlink.'));
  const id = nextId++;
  return new Promise((resolve, reject) => {
    const timer = setTimeout(() => {
      pending.delete(id);
      reject(appError('Downlink did not answer.'));
    }, CALL_TIMEOUT_MS);
    pending.set(id, { resolve, reject, timer });
    sock.send(JSON.stringify({ ...msg, id }));
  });
}

/** Run an action in Downlink. Resolves with its result; rejects with an AppError. */
export function act(action: RemoteAction): Promise<unknown> {
  return request({ t: 'act', action } as Omit<PhoneMessage, 'id'>);
}

/** Fire and forget; failures show as a toast. */
export function send(action: RemoteAction): void {
  act(action).catch((e: AppError) => showToast(e.message));
}

/** api/ipc backend for the phone: commands go over the socket, `player://state` follows the snapshot. */
export const remoteBackend: Backend = {
  async invoke(cmd, args) {
    return (await request({ t: 'call', cmd, args } as Omit<PhoneMessage, 'id'>)) as Commands[typeof cmd]['result'];
  },
  async listen(event, handler) {
    if (event !== 'player://state') return () => undefined;
    const l = (s: RemoteSnapshot) => (handler as (p: RemoteSnapshot['player']) => void)(s.player);
    stateListeners.add(l);
    return () => stateListeners.delete(l);
  },
};

/** Reconnect as soon as the phone wakes or the tab comes back. */
export function watchVisibility(): void {
  document.addEventListener('visibilitychange', () => {
    if (document.visibilityState !== 'visible') return;
    if (retryTimer) clearTimeout(retryTimer);
    retryTimer = null;
    retry = 0;
    if (useRemote.getState().status !== 'unpaired') void checkSession();
  });
}
