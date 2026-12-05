// Live session stats (`session://stats`, 1 Hz) cost a little; Rust sends them only while enabled. The
// on-screen info panel and phones with the info sheet open each hold the gate, so one closing never
// turns the stats off under the other.
import { invoke } from '../../api/ipc';

let holders = 0;

export function acquireStats(): void {
  holders += 1;
  if (holders === 1) void invoke('set_stats_enabled', { enabled: true }).catch(() => undefined);
}

export function releaseStats(): void {
  if (holders === 0) return;
  holders -= 1;
  if (holders === 0) void invoke('set_stats_enabled', { enabled: false }).catch(() => undefined);
}
