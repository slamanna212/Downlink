// Tauri serves custom protocols as `http://<scheme>.localhost/...` on Windows, `<scheme>://...` elsewhere.
// The phone remote has no custom protocol: it loads the same images from its server's `/img/` route.
export const isWindows = (): boolean => typeof navigator !== 'undefined' && /Windows/i.test(navigator.userAgent);

let viaRemote = false;

/** The phone remote page: `dlimg://` images come from the remote server (`/img/<hash>/<size>`). */
export function setRemoteImages(): void {
  viaRemote = true;
}

/** Rewrites `dlimg://hash/size` to the form the current platform's webview can load. Other URLs pass through. */
export function resolveImg(src: string | null | undefined, windows: boolean = isWindows()): string | null {
  if (!src) return null;
  if (!src.startsWith('dlimg://')) return src;
  const rest = src.slice('dlimg://'.length);
  if (viaRemote) return `/img/${rest}`;
  return windows ? `http://dlimg.localhost/${rest}` : src;
}
