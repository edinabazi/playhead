# Playhead 1.0: GPUI rewrite plan

The goal is a native Rust app that looks and behaves as close to the Electron 0.4 app as
possible, built on `playhead-core`, which already ships in 0.4. The Electron app stays as it is
and keeps shipping until the GPUI app is ready. Nothing in this plan pushes, merges or releases.

## Ground rules for unattended work

- Work happens on the `gpui-rewrite` branch. Commit at the end of each milestone (approved by
  Ed on 4 Dec 2026), never push, and never touch `main`, tags or release workflows.
- Never write to the real `~/Library/Application Support/Playhead` or real music files. Both apps
  run against a scratch clone of that folder (`cp -c`, approved by Ed), passed as
  `PLAYHEAD_USER_DATA_DIR`. Tag edits and other file writes go to scratch copies of the music.
- The Electron app must still build and pass its tests after every milestone. Logic moved out
  of TypeScript into Rust stays wired into Electron, or the TypeScript copy stays as it is.
- Before every commit: `cargo clippy --workspace --all-targets -- -D warnings`,
  `cargo test --workspace`, and for any milestone that touched TypeScript, `npm test` and
  `npm run lint`.
- Every milestone ends with a side-by-side check: same scratch data, same window size,
  screenshots of both apps, and the differences fixed or noted in the parity list at the
  bottom of this file.
- Run the debug build first; open the window, drive it, take a screenshot, then quit. Never leave
  app instances running.

## Native over hacks

Close to Electron means the layout, controls, wording and behaviour. It does not mean copying the
places where Electron fought the OS. Where matching Electron would take a workaround (masking,
private APIs, faking system chrome), use what each OS does natively instead and note the change
in the parity list.

- **Window corners are native on every OS.** macOS uses its system window radius, Windows 11 its
  DWM rounded corners, Linux whatever the compositor draws. No custom 12, 26 or 49 px radius, no
  masked blur views. The corner radius setting is removed from the GPUI settings; its stored value
  stays in `library.sqlite` untouched, so Electron still reads it.
- **Background blur uses GPUI's built-in window backgrounds:** `Blurred` on macOS, Mica or Acrylic
  on Windows 11, and blur only where the Linux compositor provides it. The transparency setting
  maps onto how much the app's own background lets that blur show through.
- **Window controls are native too:** macOS traffic lights, Windows caption buttons from GPUI's
  Windows platform code, and client-side decorations on Linux as GPUI provides them.

## Code structure

The Electron renderer grew into a 5,000-line `App.tsx` holding every piece of state and
behaviour. The GPUI app must not repeat that. These rules are hard limits, not aims.

### Crates

| Crate | Path | Holds | Depends on GPUI |
|---|---|---|---|
| `playhead-core` | `native/core` | Engine: decoding, playback, DSP, analysis, tags, scanning, SQLite, caches. Already shipping. | No |
| `playhead-model` | `native/model` (new) | App logic: typed library records, library actions, queue, playback controller, session restore, settings, scan and analysis queues, playlist import and export, integration clients. | No |
| `playhead-app` | `native/app` (new) | GPUI views, theme, widgets, window and OS glue. | Yes |
| `playhead-node` | `native/node` | The Electron bridge. Gains bindings to `playhead-model` only where Electron reuses the logic. | No |

Anything that can be tested without a window goes in `playhead-model` and has unit tests there.
Views read state and dispatch actions; they hold no business logic.

### `playhead-app` layout

```
native/app/src/
  main.rs            app start, assets, fonts, first window (short)
  app.rs             root view: sidebar | main column layout only
  actions.rs         every command as a GPUI action (menus, shortcuts and buttons share them)
  keymap.rs          default key bindings, same keys as Electron
  theme/             colour, spacing and type tokens taken from index.css; fonts; icons
  window/            native frame and controls, window background, drag regions, size and position
  stores/            GPUI entities wrapping playhead-model: library, playback, queue, settings, scan
  widgets/           shared pieces: icon button, slider, menu, context menu, dialog, tooltip, toast, switch, artwork
  features/
    sidebar/         sources, folder tree, playlists, tags, smart playlists, group order, drops
    tracks/          virtual track list, columns, header, row, row menu, selection, drag
    browser/         artists and albums grids, detail header
    player/          artwork and title, transport, waveform, markers, loop, comments, speed, sleep timer, volume
    queue/  lyrics/  levels/  sound/  search/  metadata/  playlists/  duplicates/  updates/
    settings/        one file per pane
  platform/          app menu, tray, media keys and Now Playing, deep links
```

### Rules

- A file stays under 400 lines; 600 is the hard cap, and passing it means splitting the file.
- One view per file. A view's `render` builds elements and wires actions; anything else goes to a
  store or `playhead-model`.
- State lives in a few GPUI entities (library, playback, queue, settings, UI), not in one root
  struct. Views subscribe to the entities they show.
- Typed records everywhere: no JSON strings or `serde_json::Value` past the store boundary.
- No `unwrap` or `expect` in app code outside start-up; errors use `thiserror` types and reach the
  UI as a toast or an inline message, the way Electron shows them.
- Colours, sizes, radii and durations come from `theme/`, never literals in views.
- Comments explain why, in the same plain style as `playhead-core`.
- Properties that animate at the same time go through `motion::together`, never GPUI's
  `with_animations`, which plays its animations one after another.

## Starting point

- `gpui-kit` 0.12.0 from crates.io: GPUI as `gpui-pre` 0.3.15 (a snapshot of Zed's GPUI with
  macOS, Windows, Linux Wayland and X11), 60+ components (virtual list and table, inputs, menus,
  dialogs, sliders, switches, tooltips), and the Lucide icon set, which is what the Electron UI uses.
- A test window built in 37 seconds and opened with `WindowBackgroundAppearance::Blurred` and no
  title bar on macOS arm64.
- `gpui-pre` includes springs (`spring.rs`) and element animations, which cover what Framer Motion
  does today.
- The official `gpui` crate on crates.io is still 0.2.2 from October 2025; Zed has said a new
  release is coming. Moving from `gpui-pre` to it later should be a version change, not a rewrite.

## Milestones

Each milestone lists what is done when it is done. Order matters: later ones build on earlier
ones. Estimates are rough for one unattended night.

### M0. Scaffold (about 1 hour)

- Branch `gpui-rewrite`; add `native/model` and `native/app` to the workspace.
- Window: native corners and controls, blurred background, the Electron default size of 980
  wide and its minimum size, saved size and position, macOS traffic lights inset like
  `hiddenInset`. No custom corner radius (see "Native over hacks").
- Theme tokens from `index.css`; Inter and Geist Mono (system UI font on macOS, like Electron);
  Lucide icons.
- The app opens the same data folder Electron uses, or `PLAYHEAD_USER_DATA_DIR`.
- Done: an empty shell that looks like the Electron window frame, and `cargo run -p playhead-app`
  works.

### M1. Model layer (about 2 hours)

- Typed records for tracks, folders, playlists, tags, smart playlists and settings, read from the
  same `library.sqlite`. They must match the JSON Electron stores exactly; tests read real
  rows written by Electron.
- Library actions ported from `store.ts`, `library-ipc.ts`, `use-library-actions.ts` and
  `library-model.ts`: favourites, playlists, tags, smart playlists, folders, track analysis
  writes, session settings.
- Queue ported from `queue-model.ts` and `use-playback-queue.ts`; playback controller over
  `NativePlayer` with track positions, repeat, shuffle, skip unavailable, session restore.
- Scan and watch coordination from `scan-service.ts`; batch analysis queue.
- Done: every action and the queue have unit tests, and Electron still passes its tests.

### M2. Sidebar and track list (about 2 hours)

- Sidebar: library sources and counts, folder tree with expand state, playlists, tags, smart
  playlists, group reordering, context menus, update and settings buttons, empty state, scan status.
- Track list: virtual list over paged SQLite queries, column widths, column menu, sort header,
  click, shift-click and cmd-click selection, row menu, playing indicator bars, artwork, heart,
  dragging rows onto sidebar items.
- Artists and albums grids with detail header.
- Done: browsing, sorting and selecting a scratch library looks and behaves like Electron.

### M3. Player (about 2 to 3 hours)

- Now playing artwork and text, transport, volume, favourite, playback errors and retry.
- Waveform drawn from cached peaks: progress, hover time, seek, markers, loop region, empty state.
- Speed and preserve pitch, sleep timer, lyrics toggle, level meters, sound panel with the 10-band
  EQ, preamp, boost and presets.
- Keyboard shortcuts from `use-player-keyboard-shortcuts.ts`.
- Done: local playback of every format works from the GPUI app with the same controls.

### M4. Panels and dialogs (about 2 hours)

- Queue sidebar with drag reordering; lyrics panel with synced lyrics and the lyrics menu.
- Search dialog (cmd-K, scoped search with Tab), settings with all six panes, metadata editor,
  smart playlist editor, create and rename dialogs, delete and remove confirmations, duplicates,
  update message, toasts.
- Done: every dialog in the Electron app exists, with matching fields and wording.

### M5. OS integration (about 1 to 2 hours)

- App menu (same items as `menu.ts`), tray for background playback, close-to-tray behaviour.
- Media keys and Now Playing: `souvlaki` (macOS Now Playing, Windows media controls, Linux MPRIS).
- Dropping folders onto the window, playlist import and export (port `playlist-export.ts`),
  `playhead://` deep links.
- Done: media keys, the menu and the tray work on macOS.

### M6. Integrations (likely after tonight)

- Last.fm scrobbling and Discord presence, both small.
- SoundCloud: sign-in, likes and playlists, comments, and HLS streaming in Rust so SoundCloud tracks
  play through the native engine. The biggest single item left; `soundcloud.ts` alone is 1,900 lines.
- Telemetry, matching what 0.4 sends and when.
- Updater: the 0.4 to 1.0 bridge and the Rust updater, as planned earlier. Not before the app is
  close to release.

### M7. Parity pass

- Screen by screen comparison against Electron at the same window size and data, fixing
  spacing, type, colours, hover states and animation timing.
- 100k-track scratch library: scroll, sort and search must stay smooth.

## What one night realistically covers

M0 to M3 are likely, M4 partly. M5 and M6 are follow-up nights. Windows and Linux will compile
only on those machines or in CI, so tonight's checks are macOS-only; the code avoids
macOS-only APIs outside `window/` and `platform/`, behind `cfg`.

## Risks

- **Windows and Linux rendering.** Fonts, scaling, frameless resizing and Wayland window dragging
  all need testing on real machines or VMs before 1.0.
- **`gpui-pre` is a snapshot.** Its API can change between releases; pin the exact version.
- **Text inputs and menus.** The Kit components may not match the Electron look closely; restyle
  them through `widgets/` rather than in each view.

## Progress

- **M0 done (4 Dec 2026).** `native/model` and `native/app` in the workspace; native frame with
  blur, traffic lights at Electron's inset, saved frame shared through `window-state.json`; theme
  tokens from `index.css`; system UI font on macOS, Inter and Geist Mono bundled (converted from
  the `@fontsource` WOFF files already in `node_modules`, OFL licences alongside); Lucide icons
  bundled under `native/app/assets/icons` with the stroke thinned to 1.7 to match the renderer.
- **M1 done (4 Dec 2026).** `playhead-model` holds typed records and settings that keep unknown
  keys and write numbers like `JSON.stringify`; the scratch library (268 tracks, every state key)
  round-trips byte-for-byte in value. Ported: queue and smart shuffle, previous/next/on-end rules,
  remembered positions, playlist/tag/favourite/marker/smart-playlist actions with Electron's toast
  wording, equalizer presets, volume boost and loudness gain, folder scan and merge (fresh scans
  of the scratch folders match the Electron-stored tracks), analysis results, and a `Player` over
  the core engine. Set `PLAYHEAD_TEST_DATA_DIR` to a data-folder copy to run the real-data tests.
  Watching folders and the analysis queue are wired in the app (M2/M3), since they need threads.

- **M2 done (4 Dec 2026).** Sidebar: header buttons, Library (library mode) or Folders (folder
  mode, with the subfolder tree and saved expansion), Playlists with Loved and smart playlists,
  Tags, empty states, collapsible groups in the saved order, hover actions with tooltips, and the
  right-click menus with Electron's labels. Track list: virtual rows paged 200 at a time from
  SQLite, the header with sort, restore-order and the visible-columns menu (also on right-click),
  click/⌘-click/⇧-click selection saved to the session, double-click to play (handed to the
  app), favourite toggle, the row menu (queue, add to playlist/tag, create, remove, view
  artist/album, Show in Finder, metadata). Library mode's Artists and Albums lists and the
  artist/album detail card. Create playlist/tag from the sidebar work; actions that need a dialog
  or the player are emitted and logged until M3/M4.
- **M3 done (4 Dec 2026).** Player above the track list: cover, title, artist and tag pills; the
  Sound, Levels, Lyrics and heart buttons; the waveform from the shared `PHWF1` cache (decoded and
  cached in the background when missing) with progress, click/drag seek, markers, the empty
  state, and Shift-drag loops with movable edges and a clear button; elapsed/total times;
  playback errors with Electron's titles and Retry. Transport: format line, shuffle,
  previous/next, play/pause, repeat with the "1" badge, the sleep timer menu, the LIM badge
  (limiter activity from the engine) and the volume scrubber with mute. LED level meters with the
  model's ballistics. Sound panel: equalizer switch, presets, quiet-listening strength, the
  response curve, preamp and 10 band sliders (preview while dragging, saved on release), volume
  boost, speed and keep pitch. Keyboard: Space, ←/→ (⇧ doubles), ⌘↑/⌘↓, ↑/↓ (plays the
  neighbouring row, as Electron's paged lists do), Enter, L, M, ⌘J, ⌘L; ⌘K/⌘F/⌘, are bound and
  wait for M4. Double-clicking a row builds the queue from the list as Electron does; the playing
  row shows the bars and is selected.
- **M4 done (4 Dec 2026).** Queue panel (now playing, up next with drag reorder and remove,
  clear). Search (⌘K/⌘F): ranked tracks, artists and albums, the Tab scope chip, Enter to play or
  reveal. Settings (⌘,) with all six panes: Library (mode, folders, formats, rescan and subfolder
  switches), Playback, Appearance (transparency previews live while dragging, corners, reduce
  motion), Shortcuts, a minimal Integrations pane, and Advanced with its confirmations; Save and
  Reset per pane, and Escape or a click outside close only when nothing is unsaved. Name dialogs
  for create/rename, delete confirmations, "Remove n tracks?" for multi-row playlist removals,
  the duplicates finder, the smart playlist editor with a live match count, the metadata editor
  (tags read from the file, only edited fields written, MP3/FLAC/WAV), and the toast stack with
  Electron's message and track toasts. Dialogs stack, and focus returns to the one below.

- **M5 done (4 Dec 2026).** macOS menu bar with `menu.ts`'s items (About, Check for Updates,
  Services, Hide/Hide Others/Show All, Quit; File › Close Window; Edit; View with the system's
  full-screen item; Window; Help) and its shortcuts; the standard About panel named "Playhead"
  with the version, and the Playhead icon on the Dock. Closing the window hides the app so
  playback keeps going, and clicking the Dock icon brings it back (Electron's tray is Windows and
  Linux only). Now Playing and media keys through `souvlaki`: title, artist, album, cover,
  duration and position, and play/pause/next/previous/seek from the system. Add Folder (sidebar
  and Settings) opens the folder picker; folders dropped on the window are added; scans run on a
  background thread, one at a time, with "Scanning..." in the Folders group and Electron's
  folder toast. Rescan on launch (the setting, or folders scanned by an older metadata version),
  Settings › Advanced › Rebuild index, and saving new file formats all rescan. Playlist import
  (M3U/M3U8, Playhead JSON, rekordbox XML, Traktor NML, Serato crates) and export (M3U,
  Playhead JSON, rekordbox XML, Traktor NML) are ported to `playhead-model::playlist_io` with
  Electron's matching rules and toast wording; a rekordbox export of a 42-track playlist
  re-imported into the same 42 tracks. `playhead://` links reach the app and are logged.

- **M6 not started.** SoundCloud, Last.fm, Discord, telemetry and the updater need accounts,
  network access and release keys; left for a session with those to hand.
- **M7 in progress (4 Dec 2026).** A 100k-track scratch library (the 268 scratch tracks plus
  99,732 synthetic rows in one folder, made by a script outside the repo) runs in the release
  build: the window appears in about 1.1 s (0.85 s with 268 tracks); scrolling past row 13,000
  is smooth with memory flat; sorting by Title redraws within 0.4 s; search returns ranked
  results while typing. Fixed on the way: search now runs on its own SQLite connection on a
  background thread, newest query wins (a one-letter search cost about 150 ms of the UI thread);
  queue ids no longer call the OS random source per item (100k items took 90 ms, now 7 ms);
  the smart shuffle takes candidates from the end of the list (it was quadratic); shuffle keys
  come from the artist/album columns instead of parsing every track's JSON (310 ms to 58 ms);
  session-only saves (queue, positions) are coalesced 400 ms apart and flushed on quit, since a
  100k queue makes each save megabytes. Double-click to play in the 100k folder now blocks
  about 125 ms (250 ms with shuffle), most of it the first id query. The screen by screen visual
  pass was done per milestone; what remains is in the parity list.
  Also done in M7: the session file `library-runtime.json` is shared with Electron (the volume
  stays in `native-runtime.json`); library backup export and import write and read Electron's
  pretty-printed JSON byte for byte; folder watching runs on the core `LibraryWatcher` when
  Settings › Library › Watch folders is on, and rescans a changed folder once any running scan
  ends (a file copied into a watched scratch folder appeared within about 4 s, and deleting it
  emptied the folder again).
  Background analysis follows `App.tsx`: loading a track reads or decodes the waveform and, in
  the same decode, a BPM the track still needs (saved with `bpmSource: "analysis"` and the shared
  `.bpm.json` cache) and its loudness when Normalize volume is on; with the Key column shown,
  keys are detected one track at a time for the first 200 rows and saved together; Settings ›
  Library › Analyze missing audio data runs two tracks at a time with Electron's progress card and
  toasts. In a scratch copy with 20 waveforms and 19 BPM files removed, the batch rebuilt them all
  in about 20 s (debug build), and the Key column filled in as "4A · Fm" and so on.
  The Lyrics panel (`lyrics::` in the model, `LyricsStore` and `features/lyrics`) replaces the
  list like Electron's: a chosen file (remembered in the shared `lyrics-files.json`), else a
  matching `.lrc` beside the track, else embedded tags; LRC parsing, offsets and repeated stamps
  follow `shared/lyrics.ts`. Synced lines light up as they play, keep the playing line at 38 %
  of the height, seek on click, and stop following when scrolled by hand until Follow playback
  is pressed. The options menu, Retry, dropping one `.lrc` on the panel and live reload (the core
  `FileWatcher`, 250 ms) all work; editing a scratch `.lrc` on disk updated the panel within 2 s.
  Track rows drag onto sidebar playlists and tags (`features/tracks/drag.rs`): the selection
  moves when the row is part of it, otherwise the row alone, with a small title pill under the
  pointer and the target row tinted; the drop runs the same `add_to_collection` as the row menu.
  In the scratch library, one row and then a two-row selection added 1 and 2 tracks with the
  "Added to playlist" toast.
  Memory at 100k tracks (`malloc_history -highWaterMark`): each SQLite connection filled the
  core's 32 MB page cache (the folder-tree query at launch reads the whole table, and search
  opens a second connection), so the native app now opens both with 8 MB through a small
  additive `LibraryDb::set_cache_size_kib` in the core. Footprint after launch went from 357 MB
  to 305 MB and live heap from 86 MB to 57 MB; after a search it stays at 292 MB, where the
  second connection used to add 32 MB. Sorting the 99,850-track folder still redraws within
  0.4 s and search still answers while typing.
  The list's ids are now read on a background thread after each reload (on the search
  connection), so double-clicking a row in the 99,850-track folder no longer reads them on the
  UI thread; a list that fits in its first page takes them from that page.
  Columns resize by dragging the line at a header cell's right edge (`features/tracks/resize.rs`)
  and reset on double-click, clamped like `clampTrackColumnWidth`; resizing another column first
  fixes the title at its current width, as Electron does. In the scratch library, narrowing the
  title, resetting it and widening Key saved `{"key": 154, "title": 362}` to the session.
  Sidebar groups reorder by dragging their headers (`model::sidebar`, `features/sidebar/group.rs`):
  the order follows the pointer while dragging, the dragged group is dimmed with a grip pill,
  and the order is saved when the drag ends; the headers no longer move the window. Dragging
  Tags above Folders and back to the bottom saved both orders to the session.
  Rows of an unsorted playlist reorder by dragging (`model::actions::reorder_in_playlist`,
  `features/tracks/reorder.rs`), with Electron's 2 px line on the half the pointer is over; the
  open playlist or tag now reloads whenever it gains, loses or reorders tracks. Track rows also
  drop into the queue panel: before or after the row under the pointer, or at the end below the
  rows, with "Track added to queue."; drops on the playing item go nowhere, as in Electron. In
  the scratch library, moving "Shada Shada" below row 4 saved positions 0–3 in that order, and
  dropping it on the upper half of a queue row inserted it there. An empty toast stack no
  longer adds a 16 px gap beside the main column.
  Markers on the waveform match `WaveformMarkers.tsx` (`features/player/markers.rs`,
  `marker_bubble.rs`): a faint line and a flag that seeks when clicked, and on hover a bubble to
  rename (Enter or leaving the field saves, Escape cancels), pick one of the eight colours or
  delete. The bubble waits 250 ms before hiding so the pointer can reach it. Renaming a marker to
  "Drop", making it blue and deleting it each saved to the scratch library's `trackMarkers`.
  The playing bars move as in Electron (`model::bars`, `widgets/now_playing.rs`): the same
  keyframes, per-bar delays and 2.18 s cycle, ticked ten times a second only while the window
  is active, resting otherwise; the track list ticks only while a track plays, the queue only
  while its panel is open. Dialogs and the Sound panel animate in with Framer Motion's springs,
  sampled into GPUI easings (`widgets/motion.rs`).
  Windows gets Electron's tray (`platform/tray.rs`, through `tray-icon`): the Playhead icon
  with "Open Playhead" and "Quit Playhead", and a left click brings the window back. Closing the
  window there hides it into the tray through its Win32 handle (`platform/win32.rs`), since
  GPUI's `hide` does nothing on Windows, and the same handle now goes to `souvlaki` so SMTC
  media controls can start. None of this is compiled into the macOS build: it was type-checked
  with clippy for `x86_64-pc-windows-msvc` in a scratch crate against the real `tray-icon`,
  `windows` and `raw-window-handle` APIs (GPUI stubbed), and has not been run on Windows.
  Menus are Playhead's own (`widgets/menu/`), ported from `dropdown.tsx` and `menu-item.tsx`:
  the 96 % black panel with its white/12 border, 12 px radius and shadow, separators and
  labels, one highlight shared by the items that moves between them on `springs.fast` and fades
  in over 80 ms and out over 60 ms (`model::motion::Highlight`), the nearest item lit while the
  pointer is in the gaps (`model::proximity`), bold labels and drawn-in checks for checked
  items, submenus beside their item on the side Electron picks (`model::menu_position`), and
  arrows, Home, End, Enter and Escape. The row, column, sleep, lyrics and sidebar menus and the
  smart playlist dialog's selects use it, each with its renderer motion; no gpui-component menu
  or button is left. Each was compared with Electron on the same scratch library, driven there
  over the DevTools protocol (`shots/cmp-*.png` in the session scratchpad). The comparison caught
  Geist Mono never being used (the bundled file's family is "Geist Mono Medium", so counts and
  times fell back to the system font), sidebar rows missing `SidebarDisclosure`'s 4 px gap and top
  padding, and the track list sitting 10 px higher than Electron's, whose main column keeps an
  empty menu host (and its gap) while a track is loaded.
  Recording both apps frame by frame (a CDP screencast for Electron, `screencapture -v` for
  GPUI) showed every panel that slides and fades arriving fully opaque and then fading in from
  nothing a third of a second later: GPUI's `with_animations` plays its animations one after
  another, not side by side. `motion::together` now drives each property on its own track from
  one clock, as Framer runs one transition per property, and every slide-and-fade uses it
  (dialogs, the Sound panel, tooltips, queue sections and rows, the playing bars).

## Design system pass

Ed moved the GPUI app off Electron parity and onto the Playhead design system
(https://claude.ai/artifact/X6553ZRLGMEd1McnZuXkSF): Quo's Mac tokens at Roomy, monochrome
with the brand yellow unused in 1.0, the player on top of the page, settings without boxes, the system font on the Mac and Inter elsewhere. The parity list below stops
applying to looks; behaviour still follows Electron.

Each step ends with clippy, the workspace tests, a debug-build screenshot against scratch data,
and a commit.

- **DS0. Tokens.** `theme/` holds the design system's colours (dark and light, switched at run
  time), type styles (with Inter's tracking off the Mac), spacing, radii and motion curves.
  Settings gain Theme (Auto, Light, Dark).
- **DS1. Window and sidebar.** The window is `ground` and the page sits on it unboxed. The
  sidebar floats in a card inset 8 px from the window's edges, as in macOS's Liquid Glass: a
  `hover_tint` fill over the page (a shade lighter in dark, a shade greyer in light, at any
  transparency) with a hairline edge and a 10 px radius, concentric with the window's corner.
  The logo and its three buttons sit in it under the traffic lights. (It began the other way
  round: the sidebar unboxed on `frame`, the page a `ground` card.) Sidebar rows are 32 px (shorter than the design system's
  40, by request) with one travelling pill. Selection and hover on see-through surfaces are
  `wash_tint` and `hover_tint`, ink at a low alpha, never the opaque `wash`.
- **DS2. Track list.** Rows, header, the playing row, selection and the page heading. No page repeats
  what the sidebar says: only artists' and albums' pages, which have no sidebar row, open
  with a heading. 56 px rows 2 px apart with a
  body title (medium for the playing track), a footnote artist and caption columns; a 32 px
  caption head over a hairline; selection and hover in the tints; the empty state unboxed.
- **DS3. Player on top.** Track info, waveform (ink and line-strong), transport, volume, markers.
  A 56 px cover, a callout title over a footnote artist, caption times and info, a pill
  volume in the tints. The top row holds Sound, Levels, Lyrics, the sleep timer and the heart;
  Settings › Appearance offers Lyrics (off by default), the equalizer and the level meters
  (`PlayerTools`).
- **DS4. Floating player.** Dropped. The design floats the player on blurred glass over the
  list, and GPUI cannot blur what lies behind an element in the window (only a whole window's
  backdrop); without the blur it was not worth a second layout. The Layout setting went with it;
  a settings file that names one keeps it as an unknown key.
- **DS5. Settings.** Every pane as sections of rows on a `card` with hairline dividers, under
  a muted footnote heading; one filled Save. Floating rows proved hard to scan, so the cards
  went in after review. An 880 × 680 dialog: a `frame` nav with a travelling pill, a Title
  header, and panes that rise in 12 px late as they swap. Rows are a body title over a short
  caption fragment (360 px at most) with the control on the right, 48 px at least; the title
  is the only bright text. New shared widgets: `Segmented`
  (a thumb that glides between equal segments), `Chip` and `keycap`, `glide` (one keyed
  `Animated` per value), the pill moved to `widgets/`, and a 32 × 18 `Switch` whose knob
  glides on `settle`. `Button` took the design system's look everywhere: fully round, ink
  Primary, hairline Secondary, muted Ghost, Danger as a red word. Appearance gained a Theme
  control (Auto, Light, Dark); dragging Transparency hides all but the slider. Shortcuts
  come from the model in Playing, Tracks and Waveform, with "or" between alternatives.
  Panes that save at once (Shortcuts, Integrations) have no footer.
- **DS6. Menus, tooltips and toasts.** All three stay in-window and share one surface: `glass` at 96 % (near-opaque, so text reads over anything), a hairline ring and the overlay shadow. There is no native blur, because GPUI's native popups only exist on macOS and Wayland, and Windows and X11 would look different. Menus are a 14 px panel with 32 px rows nested inside it, a `wash` highlight that travels between rows, hairline separators and Caption section labels. Tooltips are a smaller version of the same surface, and toasts are cards on it.
- **DS7. Dialogs and panels.** Done: one `surface` module with three surfaces, all with the same
  14 px radius, hairline ring and overlay shadow:
  - `popover`: `glass` at 96 %, used by menus and toasts.
  - `panel`: solid `card`, used by the Sound panel. At 4 % glass its controls showed what sat
    under them.
  - `sheet`: solid `ground`, used by dialogs, over a `scrim`.

  Dialogs share a title block (Callout title, Footnote description) and a 32 px body inset. Text
  inputs are one `Field` (36 px, or 32 px compact), and selects are 32 px ringed controls.

  The views it covers:
  - Search: a Callout input, a ringed scope chip and `wash` rows.
  - Metadata: split into form, sections and the discard sheet.
  - Smart playlists: the rules moved to their own file.
  - Duplicates: groups shown as cards.
  - Queue and lyrics: on the type scale and the line colours.
  - Sound: Chip presets, Segmented strength and speed.

  The Sound panel setting now hides the panel and bypasses EQ, boost and speed. The library
  browser was left as DS5 made it.
- **DS8. Light theme and sweep.** Done. Every view now reads from `palette` alone. The Electron
  colour names in `theme/colors.rs` are gone; the file keeps only the window's frame and page
  card at the transparency setting. In light mode:
  - Play is an ink circle with an `on_ink` glyph, and its hover glow is ink.
  - The equalizer thumb, the loop band and its clear button, the drop line and the playing bars
    are ink.
  - The marker bubble and the drag pill sit on glass with the floating shadow, which now uses
    `shadow_floating`.
  - The playback error is a card.

  Kit's own theme (inputs, the caret, placeholders, selection, scrollbars) is built from the
  palette at run time and re-installed when the appearance switches. It replaces the fixed dark
  JSON, so fields read in both themes.

  The library browser took the track list's row: 56 px, the tints, Body over Footnote, a
  Caption count.

  Lucide is bundled at a 1.5 stroke (`theme::ICON_STROKE`). Menu items still go to 2 while lit.

  Size and opacity literals in views became named constants. A tooltip's width is now measured
  at the Caption size it draws in. Menu shortcuts moved from `faint` (never text) to `muted`.

  The theme module's dead-code allowances are gone, along with the tokens nothing used: the
  brand yellow, the Display type style, the rise and sweep curves, and the old type scale.

## Motion inventory

Every Framer Motion use in the renderer (framer-motion 12.43), to be ported with the same
`initial` / `animate` / `exit` and transition. `[x]` ported, `[~]` ported as closely as GPUI
allows (the gap is in the Parity list), `[ ]` not yet, `n/a` not used by the app.

Rules that hold everywhere in 12.43:

- A bare `{ duration }` tweens with easeOut (0, 0, 0.58, 1); `"easeIn"` is (0.42, 0, 1, 1).
- A per-property transition replaces the root one; only `delay` falls back. An `exit`'s own
  `transition` replaces the element's for that exit.
- No transition at all: x/y spring 500/25/1, scale spring 550/30/1, anything else 0.3 s
  (0.25, 0.1, 0.35, 1); layout moves 0.45 s (0.4, 0, 0.1, 1).
- `springs.fast` = 0.08 s bounce 0 (k 13321.24, c 230.84), `springs.moderate` = 0.16 s
  bounce 0.15 (k 2949.61, c 92.33), mass 1; duration springs drop velocity on retarget.
- The app's Reduce motion makes size, position and transforms instant; opacity, blur, colour,
  shadows, path drawing and margins still animate.
- GPUI has no scale, rotate, blur or clip-path on elements. SVGs take scale and rotate
  (`Transformation`), so icon scales port; element scales and blurs are left out.

Dialogs (`dialog-motion.tsx`, `App.tsx` presences)

- [x] 1 overlay: opacity 0 → 1 → 0, 0.16 s (0.22, 1, 0.36, 1).
- [~] 2 panel: from {opacity 0, y 18, scale 0.975, blur 10} to {1, 0, 1, 0}, exit {0, y 10,
  scale 0.985, blur 8}; y/scale spring 520/38/0.78, opacity 0.14 s, blur 0.2 s. Enters only.
- [x] 3 nested confirms (Settings Advanced, Metadata discard): same enter, no exit of their own.
- [x] 4 every dialog keyed in its own presence; several can enter and exit at once.

Menus (`dropdown.tsx`, `menu-item.tsx`, menus)

- n/a 5 checked pill (springs.moderate, opacity 0.08 s, exit 0.12 s): no menu passes
  `checkedIndex`.
- [x] 6 hover pill: rect on springs.fast, opacity in 0.08 s, out 0.06 s; a new hover session
  fades in a fresh pill.
- [x] 7 check: path draws 0 → 1 in 0.08 s easeOut, undraws in 0.04 s easeIn, drawn at once
  when the menu opens checked.
- [x] 26 lyrics menu: {opacity 0, y −4} → {1, 0}, 0.12 s; exit opacity only.
- [~] 46 sleep menu: {opacity 0, y −6, scale 0.98} → {1, 0, 1}, exit {0, −4, 0.98}, spring
  520/36/0.6 (no scale).
- [x] 54 column menu: {opacity 0, y ∓4} → {1, 0}, y springs.moderate, opacity 0.12 s; exit
  {0, y −2} in 0.1 s.

Tooltip and slider (`tooltip.tsx`, `slider.tsx`)

- [~] 8 tooltip: after 200 ms, {opacity 0, scale 0.96, y ±3} → {1, 1, 0}, exit {0, 0.98, ±2},
  spring 520/36/0.72 for all.
- [x] 9 transparency thumb: springs.moderate on press, release and value change; set directly
  while dragging. The fill follows it (13).
- [x] 10 transparency value bubble: while hovered or pressed, {opacity 0, y 4} → {1, 0} on
  springs.fast, exit in 0.1 s.
- n/a 11 hover value bubble, 12 track, 15 step dots, 16 thumb dot, 19 scrubber root,
  22 pips: static or unused.
- [x] 14 hover preview segment: opacity 0.15 s.
- [x] 17 volume fill and handle: springs.fast on press and value change, direct while dragging.
- [x] 18 volume hover bubble: after 100 ms, {opacity 0, y 4} → {1, 0} on springs.fast, exit
  0.1 s.
- [x] 20 volume hover preview: opacity 0.15 s.
- [x] 21 volume icon and value colour: muted → foreground on springs.fast while hovered.

Player (`Player.tsx`, `IconButton.tsx`, `media-icons.tsx`, panels)

- [~] 23 Sound panel: {opacity 0, y −6, scale 0.98} → {1, 0, 1}, exit {0, −4, 0.98}, spring
  520/36/0.6. Enters only.
- [x] 24 levels strip: height 0 ↔ auto, opacity, margin-bottom −10 ↔ 0, spring 420/40/0.7; no
  animation on first paint.
- n/a 28 comment composer, 47 comment bubble: SoundCloud (M6).
- [~] 29 icon button body: hover {y −0.5, scale 1.01}, tap {scale 0.99}, spring 520/30/0.62.
- [~] 30 icon button halo: rest/active/hover/tap opacity, scale, gradient and glow on the same
  spring.
- [x] 31 icon button icon: hover scale 1.05, tap 0.95 (previous/next 0.86 with x ∓3,
  shuffle/repeat 0.84), previous/next hover x ∓1 → ∓2; spring 680/24/0.5.
- [~] 32 artwork swap: crossfade, {opacity 0, scale 0.92, y 6, blur 8} in, {0, 0.96, −4, 8} out;
  scale/y spring 520/36/0.72, opacity 0.16 s, blur 0.22 s; none on first paint.
- [~] 33 title block swap (wait mode): {opacity 0, y 7, blur 7} in, {0, −5, 7} out; y spring
  500/36/0.68, opacity 0.15 s, blur 0.2 s.
- [x] 34 title row: {opacity 0, y 5} → {1, 0}, 0.16 s after 0.03 s.
- [x] 35 artist line: same, after 0.07 s.
- [x] 36 waveform reveal: wipes in from the left in 0.55 s (0.22, 1, 0.36, 1); opacity 0.08 s
  in, 0.18 s out.
- [x] 37 play button: hover {scale 1.07, y −2, shadow}, tap {scale 0.9, y 0}, spring
  620/28/0.58.
- [x] 38 play button sheen: opacity 0.14 ↔ 0.32 with playing, 0.16 s. It is white on the white
  button, so nothing shows; there is nothing to draw.
- [x] 39 play icon: scale 0.96 while playing, 1.09 on hover; spring 680/24/0.5.
- [x] 40 play/pause morph: two 4-point paths, 0.18 s (0.22, 1, 0.36, 1).
- [x] 48 waveform placeholder: opacity 0.16 s in and out (wait mode).
- [x] A1 playing bars (`model::bars`).
- [x] A2 waveform loading pulse: scaleY/opacity keyframes over 1.72 s (0.45, 0, 0.25, 1),
  reversed, staggered per bar.

Lyrics, queue, library

- n/a 25 empty library: {opacity 0, y 8} → {1, 0}, 0.18 s easeOut, on mount. The onboarding
  screen is not built yet.
- [x] 27 lyrics panel: opacity 0 → 1 in 0.18 s, again on every track change.
- [~] 41 queue empty: {opacity 0, y 8, blur 6} → {1, 0, 0}; y spring 520/38/0.76, opacity
  0.16 s, blur 0.18 s.
- [x] 42 queue content: opacity 0.3 s; sections start at +0.03 s and +0.075 s.
- [~] 43 queue sections: {opacity 0, y 10, blur 8} → {1, 0, 0}; y spring 520/38/0.76, opacity
  0.16 s, blur 0.18 s.
- [~] 44 "No upcoming tracks": {opacity 0, y 8, scale 0.985, blur 7} → {1, 0, 1, 0}; spring
  560/38/0.68, opacity 0.14 s, blur 0.18 s.
- [~] 45 queue rows: enter as 44; moves animate 0.45 s (0.4, 0, 0.1, 1); removal instant.

Sidebar and track list

- [x] 49 group disclosure: height 0 ↔ auto, 0.18 s (0.22, 1, 0.36, 1); rows stay until closed.
- [x] 50 heart burst ring: {opacity 0.58, scale 0.45} → {0, 2.05}, 0.58 s (0.18, 0.9, 0.26, 1),
  only when a track becomes loved.
- [x] 51 heart pop: scale [1, 0.88, 1.2, 0.98, 1.04, 1] over 0.62 s when loved, [1, 0.9, 1]
  over 0.24 s when not; same ease per segment.
- [x] 52 heart sparks: six dots fly out to fixed offsets, opacity [0, 0.95, 0], scale
  [0.45, 1.08, 0.2], 0.6 s, same ease.
- [x] 53 rows fade: opacity 0 → 1 in 0.14 s on mount and on every sort change.
- [~] 55 index/bars swap: crossfade, {opacity 0, x −3, blur 3} in, {0, x 3, 3} out; x spring
  520/36/0.72, opacity 0.14 s, blur 0.16 s.
- [x] 56 track number in the active row: opacity 0.14 s in and out.

## Parity list

Differences from Electron that are known and not yet fixed go here, one line each, with the
screen and what differs.

- Window: macOS draws its native shadow and border; Electron had `hasShadow: false` and its own
  1 px border. Native by design.
- Window: panels use a fixed 16 px radius instead of following the custom window radius.
- Window: the shell is the flat tint Electron uses in native-backdrop mode; the sheen, grain and
  noise layers of the non-native mode are not drawn.
- Scan: files are ordered by lower-cased path, not `Intl.Collator`; accented names may sort
  slightly differently inside a folder.
- Volume: Electron keeps the volume in renderer storage; the GPUI app keeps its own in
  `native-runtime.json`, so the two apps do not share the last volume.
- Icons: GPUI tints SVGs as a mask, so stroke width is fixed per file (1.7) instead of the
  per-use 1.6 to 1.9 the renderer passes.
- Sidebar: a dragged group goes before or after the group under the pointer depending on which
  half it is over; Electron always inserts before, so a group dragged down could not reach the
  last place.
- Sidebar: the SoundCloud group waits for M6.
- Track list: rows drag onto sidebar playlists and tags (the selection when the row is part of it), and the drop target has a tint but no inset ring. Rows reorder inside a playlist only; Electron also reorders folder views by dragging, which the native folder list does not.
- Track list: when resized columns are wider than the list, Electron scrolls the list sideways;
  the native list shrinks the resized columns toward their minimum widths instead. Resizing has
  no keyboard control (Electron's arrow keys, Home and Escape on the handle).
- Track list: no loading skeleton rows; pages load synchronously from SQLite.
- Track list: the index/bars swap crossfades and slides on Electron's spring, without the 3 px
  blur.
- Track list: on Linux the row menu says "Show in File Manager" where Electron says "Show in
  Finder".
- Menus: Playhead's own menu (`widgets/menu/`) replaces every gpui-component menu and select.
  Placement uses the menu's real height where Electron estimates 224 (rows), 176 (sidebar),
  56 (lyrics) or 136 (sleep) px, so a menu near the bottom can flip above a few pixels sooner
  or later than Electron's. Submenus are kept 8 px inside the window instead of overflowing it.
  Long labels truncate instead of wrapping. With nothing highlighted, the arrow keys start
  from the first or last item.
- Menus: the sleep menu rises and fades on Electron's spring but without its 0.98 scale.
- Menus: the smart playlist dialog's selects open a Playhead menu, not the native popup
  Electron's `<select>` shows.
- Tooltips: the dark pill is anchored to its trigger and slides and fades in on Electron's
  spring after 200 ms, but without the 0.96 scale, and it disappears at once instead of
  fading out (GPUI drops a tooltip as soon as the pointer leaves). GPUI also drops it on any
  press, so after a click it comes back when the pointer next moves, where Electron's stays
  up (its label still updates live, as Electron's does). Controls Electron gives only
  a `title` (transport buttons, dialog close buttons, folder remove, the loop region) keep a
  plain tooltip at the pointer instead of the native one.
- Player: right-clicking the track title in the player does not open the row menu yet.
- Fonts: the bundled Inter Medium and SemiBold files name their families "Inter Medium" and
  "Inter SemiBold", so on Windows and Linux the "Inter" family may only find Regular; not
  checked on those systems.
- Artwork: Electron's dev build showed broken images for cached covers in the reference
  screenshot; the GPUI app shows the covers.
- Player: loudness measured for Normalize volume is kept for the session only; Electron keeps it
  in renderer storage (2,000 tracks), which the GPUI app cannot read. Tagged ReplayGain is used
  first in both.
- Player: the marker rename field is gpui-component's input at its smallest (20 px), held
  inside the bubble by a negative margin; Electron's field is a few pixels shorter.
- Player: the Sound panel has no backdrop blur (GPUI has none for elements), so the list shows
  faintly through its 96 % background; it opens and closes on Electron's spring without the
  0.98 scale.
- Player: the level meter glow is a soft halo quad, not a canvas shadow blur.
- Player: the cover and title swap on Electron's springs and fades without their blur; the
  cover is redrawn at its scaled size around its centre.
- Player: the icon buttons' halo is a blurred disc clipped to the circle, standing in for the
  radial gradient; the body's 1 % scale is left out (its −0.5 px lift is kept). The play button
  is redrawn at its scaled size around its centre, and its play/pause icon is two polygons.
- Player: SoundCloud comments on the waveform and the comment composer wait for M6.
- Queue: the content, sections and rows rise and fade in on Electron's springs without their
  blur or the rows' 0.985 scale; rows that change place jump rather than slide (Framer's
  `layout` move).
- Lyrics: the lines use a fixed 26 px instead of `clamp(20px, 2.7vw, 30px)`, scroll to the
  playing line without the smooth animation, and arrow keys and Escape do not drive the panel yet.
- Updates: the update message dialog waits for the updater (M6).
- Backups: import does not turn embedded artwork data into files, as Electron's
  `materializeStoredArtwork` does; backups Electron itself writes never embed artwork.
- Settings: the Integrations pane only shows status cards and switches (M6).
- Settings: the transparency slider is drag-only (no click to set).
- Metadata: Comment is a single-line field; Save was only exercised in tests, never against the
  real music folder the scratch library points at.
- Dialogs: no backdrop blur, so the glass panels use a higher alpha (98 %) than Electron's.
- Dialogs: they open with Electron's scrim fade and the panel's spring rise and fade, without
  the slight scale and blur (GPUI elements have neither), and close with Electron's exit (the
  panel sinks 10 px and fades while the scrim fades).
- Menu: the binary is named `Playhead` (the crate stays `playhead-app`), because macOS names an
  unbundled app after its binary in the menu bar, the app switcher, the Dock and Now Playing.
  The About panel is given the icon, since unbundled AppKit has none and shows a folder. An
  Info.plist linked into the binary would fix the menu bar only, and with a bundle identifier
  in it GPUI asks for the notification centre and AppKit aborts. Electron's Reload, Developer
  Tools and zoom items are left out.
- Menu: Check for Updates shows a "not in this build yet" toast until the updater (M6).
- Windows: the tray, hide-on-close and SMTC are written but untested; they need a run on
  Windows (build, close the window, click the tray icon, use both menu items, press a media key).
- Linux: no tray, and closing the window quits. GPUI's Linux `hide` and `activate_window` only
  log "not implemented", so a tray could not bring the window back; this waits on GPUI.
- Windows/Linux: a second launch opens a second app instead of revealing the hidden window
  (Electron holds a single-instance lock).
- Media keys: Now Playing was exercised only through playback without errors; the system's Now
  Playing widget and the media keys were not checked on screen.
- Deep links: `playhead://` is registered only by a bundled app; links are logged and ignored
  until the SoundCloud sign-in (M6) needs them.
- Drop: dropping folders on the window was not exercised on screen, and there is no drag-over
  highlight.
- Open/save panels: no file-type filters (GPUI's panels take none); unsupported files report
  "Unsupported playlist file format." on import.
- Import: like Electron, importing a playlist whose name exists creates a second one with the
  same name.
- Performance: at 100k tracks the footprint is about 57 MB above a 268-track library (305 MB vs
  248 MB, release, just after launch). Most of it is the folders' track ids in the session
  (about 10 MB), the 8 MB SQLite page cache and malloc pages kept after startup.
