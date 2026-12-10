# Discord Rich Presence

Downlink shows "Watching Downlink" on the user's Discord profile while the Discord desktop app is
running. It talks only to the local Discord IPC socket (named pipe on Windows); no network request
is made for it. Code: `apps/desktop/src/discord.rs` (IPC thread and activity builder) and the
presence driver in `apps/desktop/src/player_glue.rs`. Lookups are in `downlink-core`
(`Service::presence_*`, `catalog::vod_is_adult`, `tmdb::public_image`).

Application ID: `1573516123943608370` (hard-coded; not a secret).

## What is shown

The activity type is always **Watching** (type 3), never Playing.

| State | Line 1 | Line 2 | Large image | Small image | Time bar |
|---|---|---|---|---|---|
| Live | Channel name | Programme · S2E5 · subtitle | TMDB art, else `downlink` | `live` | Programme start to end |
| Catch-up / restart | Channel name | Programme | TMDB art, else `downlink` | `vod` | Position within the programme |
| Movie | Title | — | TMDB poster, else `downlink` | `vod` | Position and duration |
| Episode | Series title | S2E5 · episode name | TMDB poster/still, else `downlink` | `vod` | Position and duration |
| Recording | Title | "Recording" | `downlink` | `vod` | Position and duration |
| Paused | Same | "Paused · …" | Same | `paused` | None |
| Nothing playing | "Browsing" | — | `downlink` | — | None |

A "Get Downlink" button links to https://github.com/slamanna212/Downlink.

## Privacy

- Artwork is only ever a public `https://image.tmdb.org/...` URL, so it needs a TMDB key in
  Settings → Metadata (or a source that already supplies TMDB URLs). Channel logos and source
  posters are never sent, because their URLs can name the user's server.
- Adult channels and titles (the `catalog/` adult flag, or an adult VOD category or genre) and the
  "Hide what you're watching" setting show only "Watching live TV", "Watching a movie", "Watching a
  show" or "Watching a recording", with the Downlink logo and no names.

## Settings

| Key | Default | Meaning |
|---|---|---|
| `discordPresence` | `true` | Master switch |
| `discordPresenceHideDetails` | `false` | Generic text only |
| `discordPresenceButton` | `true` | "Get Downlink" button |

## Discord app art assets

Upload these in the Discord Developer Portal, under the application's Rich Presence → Art Assets.
The key names must match exactly. Ready-made PNGs, with their SVG sources, are in `discord-assets/` at the repo root.

| Key | Use | Size |
|---|---|---|
| `downlink` | Large image when there is no TMDB art | 1024×1024 PNG |
| `live` | Small badge: live TV | 512×512 PNG |
| `vod` | Small badge: on demand, catch-up, recordings | 512×512 PNG |
| `paused` | Small badge: paused | 512×512 PNG |
