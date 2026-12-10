# Discord Rich Presence art assets

Upload these PNGs in the Discord Developer Portal, under the application's Rich Presence → Art
Assets. The asset key is the file name without `.png`, and it must match exactly. See
`docs/DISCORD.md`.

| File | Key | Use |
|---|---|---|
| `downlink.png` (1024×1024) | `downlink` | Large image when there is no TMDB art (the app icon) |
| `live.png` (512×512) | `live` | Small badge: live TV |
| `vod.png` (512×512) | `vod` | Small badge: on demand, catch-up, recordings |
| `paused.png` (512×512) | `paused` | Small badge: paused |

The sources are in `src/`. To re-render them:

```bash
inkscape src/downlink.svg -w 1024 -h 1024 -o downlink.png
for n in live vod paused; do inkscape src/$n.svg -w 512 -h 512 -o $n.png; done
```
