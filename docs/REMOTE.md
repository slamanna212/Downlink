# Phone remote

Control Downlink from a phone browser on the same network. Nothing to install on the phone.

## Pieces

| Where | What |
|---|---|
| `apps/desktop/src/remote/` | axum server (HTTP + WebSocket), pairing, device tokens, firewall checks |
| `apps/desktop/src/commands/remote.rs` | Tauri commands for Settings → Remote and `remote_send` |
| `apps/ui/src/features/remote/` | The main window's side: `useRemoteBridge` (in Shell) and the surface hooks screens register through |
| `apps/ui/remote.html`, `apps/ui/src/remote/` | The phone page (second Vite entry) |
| `apps/ui/src/features/settings/RemoteSection.tsx` | Settings → Remote |

## How a command flows

1. The phone sends `{t:'act', id, action}` or `{t:'call', id, cmd, args}` over `/ws`.
2. The Rust server checks nothing about the message beyond size; it relays it to the main window as
   `remote://in {conn, msg}`. The server is a dumb pipe and holds no playback logic.
3. `useRemoteBridge` runs calls only from the `REMOTE_CALLS` allowlist (read-only catalog commands) and
   runs actions through the same code the on-screen controls use (`playChannel`, player commands,
   the multiview/command center handlers registered by those pages).
4. It answers with `remote_send(conn, reply)`, and while any phone is connected it broadcasts a
   throttled `state` snapshot (150 ms). The server caches the last snapshot for phones that connect later.

Because actions run in the window, the stream rules (no preflight, session cleanup on zap) hold
unchanged: the phone never sees or requests a stream URL.

## Security

- Binds `0.0.0.0:<port>` (default 47821, Settings can change it; ≥ 1024). Off by default.
- `Host` must be an IP literal or `localhost` (blocks DNS rebinding); the WebSocket `Origin` must be
  `http://<host>`.
- Pairing: a 4-digit code shown in Settings. 5 wrong tries lock that IP for 60 s; 20 wrong tries, or a
  successful pair, rotate the code.
- A paired phone gets a random 32-byte token in an `HttpOnly; SameSite=Strict` cookie (`dl_remote`).
  Only SHA-256 hashes are stored, in the OS keychain (`downlink/remote/devices`); device names and
  last-used times live in settings (`remoteDevices`). Removing a phone deletes its hash and closes
  its sockets.
- `Cookie`/`Set-Cookie` headers are redacted in logs (test in `remote/mod.rs`).
- Plain HTTP on the LAN: a self-signed certificate would only add a browser warning. The token never
  leaves the cookie; the page has a strict CSP.

## Firewall

`remote_firewall_status` / `remote_fix_firewall`:

- **Windows:** checks for an inbound allow rule for the Downlink executable on Private/Domain. Turning the remote
  on adds it (one UAC prompt) when missing, since the per-user installer isn't elevated. On a Public
  network the rule doesn't apply; Settings says so.
- **macOS:** reads the application firewall (`socketfilterfw`); the fix adds and unblocks the app with
  an administrator prompt. macOS also shows its own "accept incoming connections" prompt.
- **Linux:** detects firewalld or ufw; the fix opens the port through `pkexec`, and Settings shows the
  command to run by hand.

## Dev

In `pnpm tauri dev` the server proxies the phone page from the Vite dev server (`devUrl`), so the page
hot-reloads; release builds serve the embedded `dist/remote.html` and assets. Open
`http://<lan-ip>:47821` on a phone, or `http://localhost:47821` on the same machine.
