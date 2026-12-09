# Downlink — design spec

Implements PLAN §8.5. Tokens and component styling live in `apps/ui/src/theme.ts`,
`apps/ui/src/styles/Button.module.css` and `apps/ui/src/styles/global.css`. Visual reference (open in a
browser): `docs/design/reference/`:
- `design-language-v1.html`: foundations (type, spacing, radius, density, motion, guide block states)
- `design-language-v2.html`: color detail, approved text pairs, buttons, uniformity rules
- `screens.html`: 12 screens at 1440×900 (home, channels, guide, player live/catch-up/error, add source,
  recordings, settings, 10-foot, multiview 2×2, multiview 1+3 + picker)

The reference uses synthetic channel names. Where this file and the reference disagree, this file wins.

**Decided 2026-11-19:** accent = **Iris violet `#9D8CFF`**, neutrals = **cool blue-grey**.

---

## 1. Principles
1. The content is the interface. Chrome recedes; logos, artwork and video supply color (~92% neutral UI).
2. One accent with one meaning: *focused, selected, or how far along*. Never decoration.
3. Status hues are reserved: red = live / recording / destructive, green = success, amber = degraded.
4. Elevation is a lighter surface, not a shadow.
5. Focus is always visible. Every screen works with keyboard and remote alone.

## 2. Color

### Neutrals (`colors.dark`)
| step | hex | token | role |
|---|---|---|---|
| 0 | #E8ECF1 | --dl-text | titles, body, values |
| 1 | #C3CAD3 | --dl-text-2 | section headings, secondary values |
| 2 | #A3ADB9 | --dl-text-dim | metadata, times, help, inactive nav |
| 3 | #7C8692 | --dl-text-faint | ≥ 12 px caps labels, column headers only |
| – | #5F6873 | --dl-text-disabled | disabled, past-without-archive |
| 4 | #2C323A | --dl-border | selected segment, hard dividers |
| 5 | #20252B | --dl-surface-3 | active nav, menus, secondary button, logo plate |
| 6 | #191D22 | --dl-surface-2 | inputs, program blocks, segmented track |
| – | #121519 | --dl-surface-1 | rail, panels, cards |
| 7 | #0C0E11 | --dl-surface-0 | app background, guide grid |
| 8 | #08090B | --dl-letterbox | video letterbox |
| 9 | #050607 | --dl-multiview-canvas | behind multiview tiles |

### Accent: Iris (`colors.iris`, primary)
`--dl-accent #9D8CFF` (focus ring, progress, selected indicator, primary fill) ·
`--dl-accent-hover #B5A8FF` · `--dl-accent-pressed #8571F5` · `--dl-accent-text #BDB2FF` (accent text/icons:
catch-up, playing row, links) · `--dl-on-accent #120A33` (text on accent fill, never elsewhere) ·
`--dl-accent-bar` (accent at 55%: info panel buffer graph bars only; a data mark, not a tint) ·
`--dl-check-locked #5442B8` (a checked checkbox that cannot be unchecked: the main channel in the multiview drawer) ·
`--dl-progress-track` (white 12%: multiview tile program progress track).

### Third-party brand
- Plex `--dl-plex` (`#E5A00D`): the Plex chevron mark on the player's open-in-Plex icon button (`IconPlex`). A
  brand color exception to the accent rules; used nowhere else.

### Status
- Live `#F2495C`: dot, now line, REC dot. Text `#FF8B97` on 18% tint. Never solid red with white text.
- OK `#34D399` (text `#6EE7B7`): connected, test passed.
- Warn `#F5B544`: offline, stale guide, name-matched EPG, stream limit.
- Notice `--dl-notice` (`#9D8CFF`, the Iris value): the 8 px "update waiting" dot on the rail's Settings item and
  the Settings → Updates nav row. Its only use. Iris, not green, so it never reads as the source "connected"
  dot directly below it in the rail. While an update waits, the rail item links straight to Settings → Updates,
  which shows an update card (surface-2 panel, hairline border, radius 12) holding the release notes and the
  view's single primary button, Restart and update.

### States and alpha
- Interaction = white overlays on any surface: hover 6%, pressed 10%, focus = ring + 4%. Selected = surface-3.
- Tokens added during M1 UI scaffold: `--dl-live-banner` (live 10%, error banners), `--dl-outline-badge` (white 18%, outline badges).
- Program badge hues: `--dl-badge-new` (#38BDF8 sky, text #8AD8FB) for NEW and `--dl-badge-event` (#E879F9 fuchsia,
  text #F3B5FB) for PREMIERE / FINALE / LAST CHANCE, each with a 14% tint. Not status colors: sky is kept clear of
  the ok green, fuchsia of the live red and of Iris.
- Guide genre hues `--dl-genre-*` (block stripe, washes at 6/10/18%, chip tint 14%): sports #4C8DF6 · movie #C77DEB ·
  kids #B6D84C · news #8FA6C4 · documentary #B58863 · educational #3FC1D9 · reality #F07FA8 · music #F59A62 ·
  scifi #6C7BDB · drama #5FA8A0 · comedy #E6D35C. The user may paint a genre with another genre's token, never a
  free color. They are category colors, not status: never red, green, amber or Iris.
- Hue tints at **6 / 10 / 14 / 18 % only**: wash (playing row, audio tile) / banner / badge + toggled
  icon / live badge. Glow 24% is for the focus halo only.
- Approved text pairs with computed contrast ratios are listed in design-language-v2 §04. Use only those.

### Window chrome and heroes
- `--dl-titlebar-close` (`#E5484D`) + `--dl-on-titlebar-close`: the title bar's close button on hover only.
- `--dl-scrollbar-thumb` (ink 22%) / `--dl-scrollbar-thumb-hover` (36%): overlay scrollbars (global.css).
- `--dl-guide-focus` (`#2A3140`): the focused guide block (no ring).
- `--dl-hero-scrim`: fades hero art into surface-0 (left, bottom, top). Guide and Recordings heroes only.
- `--dl-art-hover` (ink 35%): the wash behind the play disc on a hovered or focused home continue card.
- `--dl-player-scrim` / `--dl-player-top-scrim`: the player overlay's bottom and top scrims.
  `--dl-tile-scrim`: the guide mini player's control strip.
- Program art fallback (no picture): a radial + linear gradient tinted with the channel's logo palette
  color (`ProgrammeArt`). Never a gray box.

### Logo fallback
Initials (first letter of the first two words) on `logoPalette[hash(channelId) % 8]`, text `--dl-text`.
Real logos sit on a surface-3 plate. Never a gray box or a broken image.

## 3. Type
Hanken Grotesk 400/500/600/700 (UI), Geist Mono 400/500 (diagnostics, keys, URLs). Bundled via
`@fontsource`. `tabular-nums` on body.

| use | size / weight | color |
|---|---|---|
| Page title (h1) | 28 / 650, −1.5% | text |
| Player title | 30 / 650 | on-video |
| Zap number | 40 / 650 | on-video |
| Section heading | 15 / 600 | text-2 |
| Row title | 15 / 600 | text |
| Body | 14 / 500, lh 1.5 | text |
| Meta | 13 / 500 | text-dim |
| Caps label | 12 / 600, +6% | text-faint |
| Badge | 11 / 700, +5%, caps | per badge |

10-foot: everything × 1.25.

## 4. Space, radius, density
- Spacing 4 px base: xs 4 · sm 8 · md 12 · lg 16 · xl 24 (32, 40 for page padding).
- Radius: 4 badges · 6 buttons, inputs, rows · 8–10 tiles, menus · 12 panels, modals, popovers.
  Round only for status dots and the scrub thumb.
- Density (`theme.other.density`): channel row 44 / 64 / 88, guide row 68 / 84 / 120, logo 48×24 / 72×36 /
  112×56, guide logo 72×44 / 88×56 / 108×72 (bare, no plate), control 32 / 36 / 56 (compact / comfortable / 10-foot).

## 5. Focus and motion
- Ring `--dl-focus-ring` (2 px accent + 6 px glow). On primary fills: 2 px surface gap + 2 px accent. On
  video: `--dl-focus-ring-video` (dark gap ring underneath). 10-foot: `--dl-focus-ring-tv` (3 + 9).
- Applied via `:focus-visible` and norigin `data-focused="true"` (global.css). Mantine's own ring is off.
- Motion: 120 ms hover/press · 160 ms toggles/menus · 240 ms route (fade + 8 px) · 200 ms video fade-in ·
  ease `cubic-bezier(0.2,0,0,1)`. No bounce, nothing animates during scroll. Reduced motion → opacity only.
- Blur only on video overlays, gated by `theme.other.allowBlur` (false on Linux); fallback `--dl-glass-solid`.

## 6. Buttons
| variant | Mantine `variant` | use |
|---|---|---|
| Primary | `filled` | the one main action of a view |
| Secondary | `default` (default prop) | supporting actions |
| Subtle | `subtle` | cancel, tertiary, toolbars |
| Live | `live` + 7 px live dot | Go live, Record |
| Destructive | `danger` | delete, remove source, cancel series |
| Overlay | `overlay` | anything on video |

Sizes: xs 28 · sm 32 · **md 36 (default)** · lg 44 (on video, empty states) · tv 56 (automatic via
`<html data-density="tv">`). Spec per size in `theme.other.buttonSizes`.

- States: rest, hover, pressed (darker, never moves), focus-visible, disabled, loading (width locked, loader
  replaces icon, label stays).
- Label 600, sentence case, verb first, ≤ 3 words ("Watch live", "Add source", "Delete recording").
  Never "OK" / "Submit".
- Icon left only, 16 px at md. Filled glyph only for play/pause/star-on.
- Optional key hint (Geist Mono 11 px, 70% opacity), at most one per view.
- Placement: 8 px gap. Dialogs: primary last (right). Content/hero: primary first. One primary per view
  (a modal is its own view). Destructive is never filled and never the default Enter target.
- Icon buttons (ActionIcon): always with Tooltip + aria-label. Toggled = accent tint + accent-text,
  `aria-pressed`. On video: 44 px overlay ghost, play/pause has a resting 10% fill.
- Feature code uses thin wrappers `<DLButton>` / `<DLIconButton>` with typed `variant` and `size` enums,
  not Mantine's Button directly.

## 7. Other components
- **Badges** (20 px, 11/700 caps, radius 4): color means a kind of airing; technical facts stay outline.
  LIVE/REC = live tint + dot · CATCH-UP = accent tint + IconHistory · NEW = `--dl-badge-new` (sky) tint 14% +
  `--dl-badge-new-text` · PREMIERE/FINALE/LAST CHANCE = `--dl-badge-event` (fuchsia) tint 14% + `--dl-badge-event-text` ·
  HD/4K/RADIO = outline (hairline 18%) text-2 · INTERRUPTED (recording stopped early) = warn tint 10% + warn text ·
  content rating (`cert`, text as broadcast, e.g. TV-14) = outline · DRM/REPEAT/REPLAY = surface-3, text-dim ·
  LIKELY LIVE (sports: live inferred from a guide without LIVE flags) = outline + live dot. Program badge order
  everywhere: LIVE (the broadcast's live-event flag) · NEW · PREMIERE · FINALE · LAST CHANCE · REPEAT (never beside
  NEW). Settings → Guide can hide any of them (`lib/guidePrefs.ts`). Guide blocks use a span version of the same
  tones (`.tag`), fit by width (1 badge from 140 px, 2 from 220, 3 from 300) and never show REPEAT.
- **Genre chip** (`GenreChip`): a program's genre bucket in sentence case, 20 px, 11/700, radius 4, a 6 px dot
  of the genre token, genre tint 14% and text mixed 55% genre / 45% text. It sits in the preview and details badge
  rows and is the legend for the guide's colors.
- **Episode labels** (`lib/episode.ts`): `S2 E5`, and `S2 E5 · Episode title` wherever a program, recording or
  episode is listed (guide block time line, preview, channel rows, channel drawer, search, recordings, home, player).
- **Details modal** (`features/info`, one instance in the shell, opened via `store/info`): 880 px, radius 12,
  surface-1. Hero = episode still or backdrop under `--dl-scrim` (none: compact header with the channel logo
  plate); title or TMDB title logo; the **slate** (episode code 40/650 tabular, episode title 18/600 text-2) is the
  one large element; slot line (channel, day + range, minutes left). A 2 px ribbon on the hero's lower edge shows
  progress (accent) only while airing. Body: badge row, actions (one primary: Watch live / Play from start / Play
  recording, focused on open), then prose (tagline, description, About the show, crew, cast strip of 2:3
  portraits, radius 8, initials fallback) beside a 14 rem facts list (12/600 text-faint label, 14/500 text-2 value,
  hairline left rule). TMDB attribution line at the foot whenever TMDB contributed. Clicking a guide block opens
  it; Enter still plays; `I` opens it from the keyboard.
- **Inputs**: 40 px (md), surface-2, hairline 10% border; focused = accent border + 3 px glow.
- **Segmented**: track surface-2 (or surface-0 inside cards), 3 px padding, active `--dl-border` bg.
- **Nav rows** (rail, groups, settings): 36–40 px, radius 6, active = surface-3 + 600 + accent icon (rail).
- **Settings row**: label 15/600 + help 13 text-dim on the left, 260 px control on the right, hairline separators.
- **Banners**: 40 px strip, tint 10% of the status hue, icon, one sentence, one text action. Never modal.
- **Skeletons**: `#1A1E23` (`--dl-row-focus`) blocks in the real row grid; label after 300 ms.
- **Errors (player)**: centered 56 px tinted icon circle, 24/650 title, one sentence, primary + "Copy diagnostics".

## 8. Screens (see reference/screens.html)
- **Title bar**: one frameless layout. Windows/Linux: `decorations: false`; the top 36 px of the content area is a
  drag region (double-click maximizes) with three 46×36 window buttons top-right (minimize, maximize/restore,
  close; close turns `--dl-titlebar-close` on hover). macOS: native traffic lights over an overlay title bar
  (`tauri.macos.conf.json`); the rail keeps a clear 36 px strip for them. Home, Guide and video routes run
  under the strip (nothing interactive in it); other pages get it as its own row. Hidden in fullscreen and
  the mini window.
- **Scrollbars**: overlay style everywhere: no track or arrows, 6 px thumb inset 3 px, 10 px and brighter on hover.
- **Home**: no hero. Page header (28/650 *Home* + search field, under the title bar strip), then
  *Continue watching* (count, prev/next icon buttons when it overflows): an even row of 16:9 art cards,
  four across from 1100 px (three from 700, else two), scroll-snapped and paged by the arrows, up to
  nine. Card one is the last thing played. Art: badge top-left (LIVE, CATCH-UP, or a MOVIE / EPISODE /
  RECORDING tag), channel logo bottom-left for live and catch-up, 3 px progress; hover or focus shows a
  52 px accent play disc over `--dl-art-hover`. Title 15/600 and subtitle 13 text-dim below.
  *Your sports* (SPORTS §6) next, up to nine time-first match cards three across from 1100 px. Then
  *On now in your favorites* (96 px art header, logo plate on the edge, LIVE, progress, next), *Recently
  watched* (148 px logo tiles).
- **Sports match card** (time-first ticket, 84 px, surface-1): a 96 px time column on the left (on air:
  LIVE / LIKELY / REPLAY badge over the time left, or "On today" for event channels; upcoming: start
  time 19/650 over the day), then the program title 15/600 (subtitle after a dot in text-2, REPLAY
  badge when an upcoming broadcast is a replay) over a meta line (small channel logo, followed team or
  series, session, channel). 2 px progress along the bottom while on air. When other channels carry
  the event, a +N default button on the right opens *Choose a stream* (each channel with its logo,
  "Listed in guide" / "Same event", quality badge); picking one plays it. On air plays; upcoming opens
  the details modal. Settings → Sports reuses the card in its preview, grouped On now / Later today /
  Tomorrow beside a 120 px label column, two across.
- **Program art** (`programme_art`): the guide's own `<icon>` first, then the server's program details,
  then TMDB (backdrop before poster). The pick is cached per title in core; images in the image cache.
- **Rail** 224 expanded / 68 collapsed / 96 10-foot. Same size on every route for a given density; it collapses only when the user toggles it. Order:
  Search ⌘K, Home, Guide, Channels, Movies, Series, Recordings, Command center · Settings · source status dot.
  Hide Movies/Series/Recordings when no source has the cap. Recordings uses a custom Tabler-rules glyph
  (`IconRecordings`: screen on a stand + filled record dot); the dot turns `--dl-live` (120 ms, instant under
  reduced motion) while anything records, on every route, and the accessible name/tooltip becomes
  "Recordings · Recording now" (or "· n recording now").
- **Recordings**: 320 px show list (28/650 title + "n saved", filter input, *Coming up* entry, SHOWS caps label,
  rows of stacked channel marks · title · state line · live dot when recording · accent-tint new count) beside a
  detail pane (max 1040). A show: 208 px hero (program art under `--dl-hero-scrim`, else surface stripes;
  channels, 28/650 title, repeat icon + rule line, one primary: Watch live / Resume / Play latest, then Edit rule
  menu or Record series), *Episodes* (112×63 thumb with REC and 3 px progress, episode line + NEW/INTERRUPTED,
  channel · day · length · watched/left, Play/Resume/Play partial + delete with inline confirm; running ones get
  Stop + an Extend menu), *Coming up* (Skip under a rule, else Cancel). *Coming up* view: all scheduled by day.
  Selection is remembered for the session (`store/viewState`).
- **Channels**: group sidebar 220 + virtualised rows (logo 72×36 · number · name + badges · now + 2 px
  progress · next · catch-up days + fav). Playing row: accent wash, accent-text name, speaker icon.
- **Guide**: 288 px hero (program art under `--dl-hero-scrim`): meta
  line, 48/800 title, episode line, one-line description, primary (Watch live / Play from start / More info)
  + info and favorite icon buttons. Recording lives in the details modal and the right-click menu, not the
  hero. While something plays, a 384×216 mini player sits top-right in the hero (the art is masked around it)
  with LIVE and a 2 px progress bar for live playback, plus hover controls (mute, mini window, fullscreen).
  The hero describes the active playback, and its primary action is *Full screen* (OS fullscreen).
  With no active playback the hero follows grid focus after a 300 ms dwell. Below: a 52 px toolbar (day stepper with
  menu, Now, channel filter, 3/6/12/24 h). 40 px sticky time header · 224 px sticky channel column · 84 px
  rows (title, description line when present, time) · red now line + time pill. Blocks: past+archive `--dl-guide-past` + history icon · past no archive
  dashed, disabled text · now `--dl-guide-now` + 10% fill + 2 px bar · future `--dl-guide-future` ·
  scheduled red dot · focused = `--dl-guide-focus`, no ring. **Genre color** (Settings → Guide, on by default for
  Sports, Movies, Kids, News): a 3 px stripe of `--dl-genre-<key>` on the block's leading edge in every state
  (45% opacity when past), plus a wash of the same hue over the state surface: 10% future, now and hover, 6% past,
  18% focused. The now fill and 2 px bar stay on top. Core picks one bucket per program from its guide
  categories (`catalog/genre.rs`: longest whole-word alias per category, then bucket priority kids > sports > news
  > documentary > movie > educational > reality > music > sci-fi > drama > comedy; user rules first).
- **Player**: full-bleed video, top scrim + back pill top-left named after where the player was opened from
  (Guide, Home, Channels…; Back if unknown), bottom `--dl-player-scrim` with a 64 px logo tile, badge row,
  32/700 title with the episode on the same line, an Up next card (art, time, title) on the right for live,
  timeline, 44 px controls. One control bar for live, catch-up, VOD and recordings, a
  `minmax(0,1fr) auto minmax(0,1fr)` grid of three groups: left = mute + volume (slider hidden below 900 px),
  subtitles/CC, audio; center = transport, with play/pause (48 px Iris primary) dead center whatever else is
  shown (start over, −10 s on its left; +10 s, go live on its right); right = stream, open in Plex, stream
  info, multiview, mini player, full screen. **Channel change**: ↑/PgUp next, ↓/PgDn previous (wrapping,
  `channel_neighbours`), tuned once presses settle (300 ms); a 300 px list (previous / current / next with
  what is on, current in accent tint) shows at the left while zapping or typing a number and fades after 3 s. A control that does nothing for the current content is not rendered
  (never shown disabled): skip needs a seekable stream, start over needs a channel or a VOD/recording past
  its start, go live needs catch-up or live behind the edge, stream and multiview are live only, audio and
  subtitles/CC need tracks. The seek slot holds the channel timeline (live/catch-up) or a position bar (VOD/recording).
  Live and catch-up share one channel timeline: a 1 h window of wall-clock time sliding under a thumb
  fixed at the center, so there is always room to rewind. Gaps (0.25rem) only at EPG program
  boundaries; no guide data = no gaps. Layers: unplayable (before the buffer/archive, after the live edge)
  white 6% · rewindable white 18% · watched (oldest → thumb) accent · ahead to the live edge white 32% ·
  2 px `--dl-live` tick at the live edge. Hovered segment grows ×1.75; tooltip = clock + program title.
  Drag pans and seeks on release; click seeks. Left label playhead clock, right label `−m:ss` behind
  live. ←/→ ±10 s, Shift ±60 s, repeats gathered into one seek. Go live (live variant, `End`) whenever
  behind live. VOD/recordings keep the position bar: position (accent), buffered (white 32%), thumb + time
  tooltip. **Stream info** (I): 380 px panel on the right (overlay glass, hairline-strong, radius 12, `lg` shadow).
  Head "Stream info" (15/600), a subtle xs Copy button (copies diagnostics; "Copied" with a check for 1.5 s)
  and an xs close. Health line on a status tint: Playing smoothly (ok) · Dropping frames / Buffering (warn) ·
  Playback failed (live) · Paused / Stopped (neutral), with "n dropped · A/V +n ms" on the right while
  playing. Then a 2×2 grid of headline cards (white 4% on a hairline, radius 8: 12 px dim label, 22/650
  value with a 13 px dim unit, 12 px faint subtitle): Picture, Bitrate, Video, Audio. A Buffer card (last 30
  samples at 1 Hz, 36 px bars, `--dl-accent-bar`). Sections with 12 px caps faint titles and a 14 px icon,
  sans rows (13 px, dim key, 500 value, white-4% dividers): Video, RTX Video, Audio, Network, Source.
  RTX Video shows only while Super Resolution or RTX HDR is on: Super Resolution + Output rows only with
  Super Resolution, RTX HDR + Display rows only with RTX HDR. Footer: Geist Mono 11 faint "Session
  7f3a·c21e · up 00:14:32" (a local random tag, not a server id). Channel logo (tv size) left of the badge row and title; no separate zap pill.
  Number entry pill top-right (Geist Mono 36) with accent caret.

## 9. Multiview
In 1.0 (PLAN §1.5, §4.11, D17).
- Automatic layout: the grid follows the tiles on screen, in slot order, main player first. One tile fills
  the view, two sit side by side, more reflow into a balanced grid with a short last row centered
  (3 = 2+1, 5 = 3+2, 7 = 3+2+2, 9 = 3×3). No empty slots; removing a tile closes the gap. Counts with a
  second arrangement also offer "featured", one large tile plus the rest: 3–4 = side column, 5 = bottom
  strip, 6 and 8 = L border. Two tiles also offer "picture in picture": the first fills the view and the
  second floats bottom right over it (16:9, `max(15rem, 25%)` wide, 2×`xl` in from the right and 3×`xl` up from the bottom so it clears the
  bar, square corners, `lg`
  shadow); its native surface is raised above the main one, make main swaps them, and the main tile's
  program strip stops short of it. Max 4 tiles (9 if hardware allows). 4 px gaps on `--dl-multiview-canvas`.
  The canvas covers the whole view except the rects of tiles showing video (one SVG path with holes), so
  gaps, centered short rows and loading tiles never show the desktop through the transparent window.
- One tile audible: AUDIO badge (glass pill, volume icon, accent text) next to the label pill. "Follow focus" on.
- Active tile: **no ring, border or wash** in any state (rest, hover, keyboard focus, idle, TV). The tile
  marks itself with `data-active`, which the global focus ring does not match; only the audio badge shows it.
- Tile top row (10 px in): label pill (32 px, `--dl-glass`, bare logo 36×22, number, name), audio badge, and
  at the right an action group on `--dl-tile-btn` with a hairline-strong border (radius 10, 4 px padding) of
  xs (28 px) icon buttons: listen, make main, replace, watch full screen, remove (live text). All three show
  on hover or keyboard focus only. Double-click makes a tile main.
- Program strip at the bottom on `--dl-scrim`: title (13/600), "n min left" (12 dim), 2 px progress
  (`--dl-accent` on `--dl-progress-track`).
- Idle: after `controlsIdleMs` without input the cursor hides and the program strips fade (a hovered tile
  keeps its strip until then).
- Stream budget: the bar shows "3 of 4 streams" under the wall name; the drawer footer shows budget dots and
  "1 more available" / "Stream limit reached".
- Stream-limit tile: amber gauge icon, "Your server is at its stream limit", one sentence, Replace channel / Remove tile.
- Channel drawer: 380 px on the right over the wall (above the docked bar), `--dl-surface-1`, hairline left
  border, `lg` shadow, over a `--dl-art-hover` backdrop that closes it. Head: title (15/650) + 12 px dim
  subtitle, sm close. Search (36 px on surface-0, border) and pill tabs Favorites / Recent / All (28 px,
  radius 14; selected on `--dl-border`; none selected while searching). Rows 52 px: bare logo 44×26,
  number, name (14/500) and the program on now (12 dim).
  Add (bar "Add channels", N, or the empty slot): an 18 px checkbox per row (accent when checked,
  `--dl-check-locked` + "Main" for the main channel); checking adds to the first free slot, unchecking
  removes; on-screen rows on `--dl-accent-wash`; unchecked rows dim (45%) when the budget is used. Stays open
  across picks; Done, Esc, the close button or the backdrop close it.
  Replace (tile action / stream-limit tile): "Replace {channel}", "Tile N · pick a channel"; single pick,
  closes on pick; on-screen rows dimmed and disabled with "Main" / "Tile N".
- Tiles never show subtitles or captions (the tile profile sets `sid=no`); full screen to use them. Make main only swaps grid positions; no stream restarts.
- Control bar, three columns. Left: subtle sm "Player" (back to the player; "Channels" when nothing
  plays; Esc), a hairline divider, wall name (14/600: "Multiview", My sports or the center's name) over
  "n of N streams". Center: layout segmented with icon + label, Featured / Grid / PiP, always all three;
  ones the tile count lacks are disabled with a tooltip saying why. A wall starts in Featured when its tile
  count has it (3–6, 8) and in Grid otherwise, and falls back the same way when the picked layout stops
  existing for the count. L cycles in the same order. Right: filled sm "Add channels" (N, the
  view's primary), subtle sm "Follow focus" toggle (headphones; accent tint when on), page extras (save
  icon buttons, ticker and rail toggles), full screen.
  Windowed the bar is docked under the wall (64 px, `--dl-surface-0`, hairline top). In full screen (F11 or
  the bar button) the nav rail goes, the wall fills the window and the bar (128 px on `--dl-player-scrim`)
  hides until the pointer comes within 120 px of the bottom edge, hiding again 700 ms after it leaves; it
  stays while a drawer is open. Entering full screen shows a hint pill for 3 s: "Move the pointer to the
  bottom edge for controls · Esc exits full screen".
- Keys: 1–9 focus · A audio · Enter make main · F full screen · Del remove · N add channels · L cycle layout ·
  Esc closes the drawer, then leaves full screen, then exits.
- Entry: grid icon in the player control bar; "Add to multiview" in the channel context menu.

### 9.1 Command center (docs/COMMAND_CENTER.md)
- Multiview plus a right rail, `layout.commandRail` (320 px) on `--dl-surface-1` with a hairline left border.
  The grid and the control bar sit to its left; the channel drawer covers it while open. R or the bar button hides it.
- Rail head: title (md, 650) and a subtle xs "Rank" button. Sections On screen / Also live / Up next with
  12 px caps labels and a faint count.
- Row: bare logo 48×24, title (sm, 600; the program subtitle when there is one), meta line (xs, dim:
  team or series · session · time), live / likely live / replay badge, a 2 px progress line while on air.
  Row actions (sm icon buttons) appear on hover or keyboard focus over the badge. A pinned tile shows a 14 px
  pin. The wall's focused tile is marked with a 2 px accent bar at the row's left (not a ring).
- Empty sections show one dim sentence. Nothing followed: a sentence and a filled "Choose sports" button.
- The built-in sports center is titled **My sports**. A saved center's rail head is its name plus a
  dots menu (Rename, Delete in live text; delete asks in a modal, never a browser dialog). Sections
  On screen (listen, remove) and Not on screen (swap, add), then Headlines.
- **Headlines** (saved centers with news feeds): section head as the others plus a sm gear button
  (Manage feeds). Rows: headline sm/550, two lines at most; meta xs dim "Source · 4 min ago"; hover
  `--dl-row-focus`, focus ring; no link = disabled. Empty: one dim sentence and an xs default "Manage
  feeds" button with an RSS icon.
- **Ticker**: 36 px strip under the wall on `--dl-surface-1` with a hairline top border; a 12 px caps
  "Headlines" label on `--dl-accent-tint`; items sm with an xs/650 dim source, separated by hairlines,
  crawling right to left (paused on hover/focus; static under reduced motion). The control bar sits above
  it. Toolbar news button (subtle sm, pressed while shown) toggles it.
- **Feed manager**: Mantine modal (lg). Help sentence, then Feed address + filled "Add feed"; lists
  "In this command center" (refresh, detach) and "Your other feeds" (add, delete in danger) in hairline
  boxes; a failing feed shows its last error in `--dl-warn`; a key icon marks an address with a secret.
- Saving (multiview bar, right group): a subtle sm floppy icon button, "Save as command center" (opens the
  name dialog) on a wall that was never saved; on a saved one the floppy is "Save changes" (one click,
  enabled after a hand edit) next to a subtle sm "Save as new" icon button. The name dialog is a Mantine modal: Name field (80 characters), Cancel
  (subtle) and Save (filled).
- **Command center page** (`/command`, nav entry with `IconLayoutDashboard`; a regular page with the
  nav rail): 28/650 title and one dim line, then a grid of cards (`minmax(15rem, 1fr)`, md gap). Card
  (`CommandCenterCard`): surface-1, hairline-strong border, lg radius, min 9.5rem, hover surface-2,
  pressed surface-3, focus ring; a 2.75rem preview row (up to four bare 48×24 logos, or a 24 px glyph on
  a surface-3 square for built-ins), name (16/600), optional sm description (text-2), xs dim meta at
  the bottom (tile count, games live). Saved cards carry the dots menu top-right, outside the card
  button. My sports is always first. No saved centers: a "Saved" caps label and a dashed-border box
  with a title, one sentence on saving from multiview and an "Open multiview" button.

## 10. Copy
Sentence case; caps only in badges and 12 px labels. Errors: one sentence, cause if known, one action.
Waits > 300 ms say what they wait on ("Connecting to …"). Never show URLs with credentials, codes or
stack traces in the UI; those go to diagnostics. All copy through `t()`.

## 11. Uniformity rules (PR checklist)
| # | rule | enforced by |
|---|---|---|
| 1 | No raw colors in components: tokens or Mantine color keys only. Hex only in theme.ts. | stylelint `color-no-hex` (except theme.ts), ESLint `no-restricted-syntax` on `#` literals in style props |
| 2 | No raw spacing, radius or font sizes: Mantine scale keys or `theme.other` constants. | stylelint `declaration-property-unit-allowed-list` |
| 3 | One primary button per view. | review |
| 4 | Five button sizes only; tv comes from the density context. | `<DLButton>` size enum |
| 5 | Every interactive element has rest, hover, pressed, focus-visible, disabled (+ loading if async). | Storybook story per component showing the state row |
| 6 | Focus = shared ring tokens. No `outline: none` without the ring. | stylelint + review |
| 7 | Accent = focused / selected / progress only. | review |
| 8 | Red, green, amber = status only. Badge hues (`--dl-badge-*`) and genre hues (`--dl-genre-*`) are their own tokens, not status. | review |
| 9 | Hue tints at 6 / 10 / 14 / 18 % only (tokens). | token lint |
| 10 | Elevation = lighter surface; shadows only on floating layers. | review |
| 11 | Tabular numerals everywhere (body). | global.css |
| 12 | Tabler icons, stroke 1.75, sizes 14/16/20/24 (26 in 10-foot). | `<Icon>` wrapper size enum |
| 13 | Over video: `--dl-on-video` on scrim/glass; blur only when `allowBlur`. | review |
| 14 | Copy rules (§10). | review + i18n keys |
| 15 | Logo fallback deterministic. | unit test on hash |
| 16 | New pattern → add token/component + story first, then use it. | PR template checkbox |

## 12. First sync (Uplink scene)
After **Save** on Add source, the form gives way to a full-bleed scene while `add_source` runs the first
sync, then the screen hands off to Live TV. It is the app icon brought to life: a ground station on a
cratered, banded planet tracks a satellite across the night sky, and the orbit fills in as the progress bar.
- Implementation: `features/sources/FirstSync.tsx` (component), `uplinkScene.ts` (canvas 2D drawing),
  `syncProgress.ts` (folds `task://progress` into phase, counts and a monotonic 0–1 progress).
- Status strip at the bottom: title, phase line (`sync.*` keys) with a mono count, a 3 px Iris bar, one hint.
  The scene is a progress indicator, so its Iris use is within rule 7.
- Tokens, used by this scene only: `--dl-uplink-night` (icon background), `--dl-uplink-mount`,
  `--dl-uplink-crater` (darker Iris shades for the dish mount and craters), `--dl-sparkle-cyan`,
  `--dl-sparkle-blue` (the icon's sparkles). Stars follow the icon: four-point sparkles in cyan/blue, round
  dots in text/accent-hover/cyan/blue.
- Motion: the dish hunts while connecting, then tracks the satellite with an eased lag (no overshoot); the
  satellite eases toward the reported progress so stalls don't jump. Packets light the feed as they land.
  Reduced motion: a still scene; only the text and bar change.
- Timing: on screen at least 1.2 s, "Ready" holds 600 ms, then the 240 ms route fade. On failure the form
  returns with every field filled in and the error shown. On the first source the rail and status banner stay
  hidden (`ui.firstSync`).

## 13. Phone remote (docs/REMOTE.md)

Settings → Remote turns on a LAN server and shows how to pair: a QR code of the address, the address
with a copy button, and a 4-digit code with "New code". Under it, the firewall row (status, and an
"Allow through firewall" button that asks the OS for permission) and the list of paired phones
(name, "Connected now" or last used, Remove).

The phone page (`remote.html`) is its own small app on the same theme and tokens, built for one hand:

- **Pairing:** logo, address, the 4-digit code in boxes and a 3×4 keypad. Wrong codes say so; too many
  wrong tries lock that phone out for a minute.
- **Header:** computer name, "Connected · {view}" with a green dot (amber while reconnecting), and
  Disconnect. Below it, a segmented control (Player · Multiview · Command center) that follows what the
  computer shows; tapping a segment only changes what the phone shows.
- **Player:** program art card with a state pill, badges, title, episode and next line, the timeline
  (tap to seek when seekable), a five-slot transport (start over, −10, play/pause in Iris, +10, LIVE),
  CH and volume rockers around Guide and Channel number, rows for subtitles, audio and stream, and
  action tiles (Info, Multiview, Streams on live channels, Full screen). Controls appear only when they work on
  screen too.
- **Multiview / Command center:** a map of the wall in its real layout (tap to focus), the focused tile
  card (Listen, Make main, Replace, Full screen, Remove), layout segments, switches (audio follows focus,
  rail, headlines ticker), Add channels, Save, Exit. Command centers are chips; saved centers list their
  channels that aren't on screen.
- **Sheets** slide up from the bottom: audio, subtitles, streams, stream info (same model as the on-screen
  panel, with a "Show on screen" switch), channel number keypad, guide (Live / VOD / DVR), channel picker,
  and the name prompt for saving a center.

Nothing done from the phone wakes the on-screen controls: a phone pause doesn't show the player bar,
zaps and channel numbers skip the on-screen zap list and number entry, and a player opened from the
phone starts with its controls hidden. Touch targets are at least 44 px; transport 52–68 px.
