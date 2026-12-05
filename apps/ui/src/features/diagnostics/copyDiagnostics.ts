import { invoke, isAppError } from '../../api/ipc';
import type { AppError } from '../../api/types';
import { t } from '../../lib/i18n';

// WebKitGTK (Linux) only lets a page write the clipboard during the click that asked for it; awaiting
// `get_diagnostics` first can use that up. So screens with a copy button prefetch the bundle, the click
// copies what is already here, and a refused Clipboard API falls back to a selected-textarea copy.

let cached: string | null = null;
let inflight: Promise<string> | null = null;

/** Fetch the (already redacted) diagnostics bundle and keep it for the next copy. */
export function prefetchDiagnostics(): Promise<string> {
  inflight ??= invoke('get_diagnostics', {})
    .then((d) => (cached = JSON.stringify(d, null, 2)))
    .finally(() => (inflight = null));
  return inflight;
}

/** Older copy path: select the text in an off-screen textarea and run the copy command. */
function copyBySelection(text: string): boolean {
  const area = document.createElement('textarea');
  area.value = text;
  area.setAttribute('readonly', '');
  area.style.position = 'fixed';
  area.style.opacity = '0';
  area.style.pointerEvents = 'none';
  document.body.appendChild(area);
  const active = document.activeElement as HTMLElement | null;
  area.select();
  let ok: boolean;
  try {
    ok = document.execCommand('copy');
  } catch {
    ok = false;
  }
  area.remove();
  active?.focus?.();
  return ok;
}

async function copyText(text: string): Promise<boolean> {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    return copyBySelection(text);
  }
}

const failure = (message: string): AppError => ({ code: 'local', message, retryAfter: null });

/** Put the diagnostics bundle on the clipboard. Resolves to null on success, else what went wrong. */
export async function copyDiagnostics(): Promise<AppError | null> {
  let text = cached;
  if (text == null) {
    try {
      text = await prefetchDiagnostics();
    } catch (e) {
      return isAppError(e) ? e : failure(t('diagnostics.fetchFailed'));
    }
  }
  const ok = await copyText(text);
  // Refresh for the next copy (state, stats and logs move on).
  void prefetchDiagnostics().catch(() => undefined);
  return ok ? null : failure(t('diagnostics.copyFailed'));
}
