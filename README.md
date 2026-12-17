<p align="center">
  <img src="./docs/assets/hero.png" alt="Playhead Hero" />
</p>

<h1 align="center">Playhead</h1>

<p align="center">
  A minimal, design-driven, local-first music player for people who still keep their own music files.
</p>

<p align="center">
  <strong>Waveforms.</strong> <strong>Metadata.</strong> <strong>Folders.</strong> <strong>No accounts.</strong> <strong>No ads.</strong>
</p>

<p align="center">
  <strong>Downloads</strong>:
  <a href="https://github.com/edinabazi/playhead/releases/latest/download/Playhead-mac-arm64.dmg">macOS Apple Silicon</a>
  ·
  <a href="https://github.com/edinabazi/playhead/releases/latest/download/Playhead-mac-x64.dmg">macOS Intel</a>
  ·
  <a href="https://github.com/edinabazi/playhead/releases/latest/download/Playhead-win-x64.exe">Windows</a>
  ·
  <a href="https://github.com/edinabazi/playhead/releases/latest/download/Playhead-linux-x86_64.AppImage">Linux AppImage</a>
  ·
  <a href="https://github.com/edinabazi/playhead/releases/latest/download/Playhead-linux-amd64.deb">Linux .deb</a>
  ·
  <a href="https://github.com/edinabazi/playhead/releases/latest/download/Playhead-linux-x64.tar.gz">Linux tar.gz</a>
</p>

<p align="center">
  <strong>Homebrew</strong>: <code>brew install --cask edinabazi/tap/playhead</code>
</p>

---

## Why Playhead exists

Most music apps are either streaming-first, overly complex, ugly, cloud-tied, or built around workflows that do not fit people with real local music collections.

Playhead is for music enthusiasts, DJs, producers, collectors, and anyone who wants a clean desktop player for their own files.

Add your folders. Browse your library. See the waveform. Play tracks quickly. Edit metadata when something is wrong. Keep everything local.

No account. No subscription. No cloud library. No ads. No bloated onboarding. Just your music.

Playhead was designed and built by a designer, developer, and DJ hobbyist who always wanted a simple, modern, waveform-based local music player that felt good to use.

## Screenshots

<p align="center">
  <img src="./docs/assets/screenshot_1.png" alt="Playhead library view" />
</p>

<p align="center">
  <img src="./docs/assets/screenshot_2.png" alt="Playhead search modal" />
</p>

<p align="center">
  <img src="./docs/assets/screenshot_3.png" alt="Playhead library settings" />
</p>

<p align="center">
  <img src="./docs/assets/screenshot_4.png" alt="Playhead shortcuts view" />
</p>

## Features

### Native Rust audio & library engine

Playhead’s core playback, DSP chain, SQLite library storage, folder scanning, folder watching, tag reading/writing, and audio analysis run natively in Rust (`playhead-core`). Your files stay on disk, your library state is indexed locally in SQLite, and large collections stay fast without bloated memory use.

Supported local formats include:

- MP3
- FLAC
- WAV
- AIFF / AIF
- M4A / AAC
- OGG
- OPUS

### Two ways to browse your music

Playhead supports two display modes, depending on how you like to organize your collection.

- **Library mode** combines your imported folders into one clean music library. Browse by tracks, artists, albums, playlists, smart playlists, tags, and loved tracks.
- **Folder mode** keeps your imported folders visible as the main structure (with optional nested subfolder trees). Useful for DJs, producers, download folders, exports, set prep, samples, references, and real-world music libraries.

### Waveform player, loops & markers

Playhead generates and caches waveforms natively for local files, giving you an instant visual overview of each track.

- **Loop regions:** Shift+drag across the waveform to loop a section; drag either edge to adjust.
- **Markers:** press `M` to drop a marker at the playhead. Click to jump, double-click to rename.
- **Playback speed & pitch:** adjust speed from 0.5× to 2× with an option to preserve original pitch.
- **Sleep timer:** stop playback after 15–90 minutes or at the end of the current track.
- **Queue control:** **Play Next**, **Play Later**, reorderable queue sidebar, shuffle, and repeat.

### Sound controls & audio analysis

- **10-band equalizer** with preamp and presets for quiet listening, bass, and vocals.
- **Volume normalization** using ReplayGain tags when present, with native loudness analysis fallback.
- **Volume boost** up to 200% with real-time peak limiting (-1 dBFS ceiling).
- **Stereo level meters** with peak hold.
- **BPM & musical key detection** with Camelot notation (e.g. `8A · Am`).

### Metadata columns, sorting & scoped search

Use the **Choose columns** icon at the right of the track list header (or right-click any heading) to show Artist, Album, Album artist, Genre, Disc, Year, Composer, BPM, Key, Bitrate, or Time. Click any column heading to sort or reverse it; choices and sort order persist across launches. **Reset sort** restores source order and re-enables manual reordering.

Open command search (`Cmd/Ctrl+K` or search icon) to jump across your entire library with FTS5 instant search, or press `Tab` to narrow search to the current folder/playlist or search SoundCloud.

### Playlists, smart playlists, tags & duplicate finder

- **Playlists** with manual reordering and DJ playlist import/export.
- **Smart playlists** driven by rules (genre, artist, BPM, year, length, tags, loved, and more) that stay up to date automatically.
- **Tags** for lightweight cross-cutting organization.
- **Duplicate finder** in **Settings → Library** to spot duplicate tracks across your library.

### Built for large libraries (100,000+ tracks)

- Paged SQLite queries with indexed sorting and FTS5 trigram search keep startup, sorting, and filtering near-instant even at 100,000+ tracks.
- Virtualized track, artist, and album views with in-memory artwork caching keep scrolling smooth.
- Background folder imports and rescans run with bounded disk I/O, progress reporting, and cancellation. Unchanged files reuse cached metadata, and native folder watchers pick up added, edited, or deleted files automatically.

### Network and external drives

If direct playback fails, Playhead prepares a temporary local copy before reporting an error. Copies are reused while unchanged, capped to two tracks (512 MB, with room for a single larger file), and cleaned up on quit. If a drive is still unreachable, the waveform shows the error with a **Retry** button and preserves your seek/pause state on recovery.

### Lyrics

Open **Lyrics** beside the player controls to view embedded lyrics or a matching `.lrc` sidecar file (e.g. `Song.lrc` beside `Song.flac`). Timed lyrics highlight and follow playback, click any line to seek, and drop or pick custom `.lrc` files per track with live reload on edit. Lyrics stay 100% local.

### Metadata editing

View and edit track tags without leaving the app — Title, Artist, Album, Album artist, Genre, Year, Track number, Disk number, Composer, BPM, Comment, and Artwork — written directly through Playhead’s native Rust tag engine.

### Appearance

- Native **macOS behind-window backdrop blur** that follows your custom window corner radius and transitions smoothly from translucent glass to solid dark.
- Adjustable **app transparency**, **window corner radius** (Small / Medium / Large), and **Reduce Motion**.

### Optional integrations

All integrations are off by default and completely optional:

- **SoundCloud:** browse likes and playlists, drag tracks into playlists, create/rename/delete playlists, search SoundCloud with `Tab`, view & post waveform comments, sync likes, and optionally continue playing similar tracks.
- **Last.fm:** scrobble completed plays and optionally sync Loved tracks.
- **ListenBrainz** (native 1.0) supports scrobbling and Now Playing independently. In **Settings → Accounts**, connect with your [user token](https://listenbrainz.org/settings/). For a compatible self-hosted server, enter its HTTPS API URL under **Advanced**. Playhead keeps the token in the system credential store. Offline listens retry automatically with their original timestamps. Turning off scrobbling pauses retries, and disconnecting clears the local queue.
- **Discord Rich Presence:** display the currently playing track as your Discord status.

## Privacy

Playhead is local-first by design.

It does not require a Playhead account, does not upload your library to the cloud, and does not serve ads. Optional integrations (SoundCloud, Last.fm, ListenBrainz, Discord) only communicate with their respective services when you explicitly connect or enable them.

Optional, minimal telemetry can be disabled anytime in **Settings** (and self-built releases run without a telemetry key by default).

## Platforms & Releases

Playhead ships prebuilt packages for all three desktop platforms via GitHub Releases, with in-app auto-updates:

- **macOS:** Signed and Apple-notarized `.dmg` and `.zip` builds for Apple Silicon (`arm64`) and Intel (`x64`), plus Homebrew (`brew install --cask edinabazi/tap/playhead`).
- **Windows:** `.exe` installer and `.zip` (`x64`).
- **Linux:** `.AppImage`, `.deb`, and `.tar.gz` (`x64`).

## Development

### Prerequisites

- Node.js 22+ and npm
- Rust toolchain (`rustup` / `cargo`)
- On Linux: ALSA development headers (`sudo apt-get install libasound2-dev`)

### Setup & run

Install dependencies and build the native Rust addon:

```bash
npm ci
npm run native:build
```

Start the app in development:

```bash
npm run dev
```

The renderer hot-reloads. Changes to the main process or preload script rebuild and restart the app. After editing Rust code in `native/`, re-run `npm run native:build`.

To show the playing track as Discord status in development, create an application in the [Discord Developer Portal](https://discord.com/developers/applications) and set `DISCORD_CLIENT_ID` in `.env` (upload an art asset named `playhead` for local files).

### Checks & tests

```bash
npm run typecheck
npm run lint
npm run native:test
npm test
npm run build
```

### Packaging

```bash
npm run dist:mac
npm run dist:win
npm run dist:linux
```

## Tech stack

- **Desktop shell & UI:** Electron, electron-vite, React 19, TypeScript, Tailwind CSS, Framer Motion, Wavesurfer.js
- **Native Rust core (`native/`):** `napi-rs`, `symphonia` (+ `symphonia-opus`), `cpal`, `rubato`, `signalsmith-stretch`, `rusqlite` (SQLite + FTS5), `lofty`, `notify`, `image`
- **Tooling:** Vitest, Cargo test & Clippy, ESLint, Prettier, electron-builder

## Architecture

```txt
native/core
  Pure Rust core: audio decoding & playback, DSP chain (EQ, boost, limiter,
  resampling, pitch-preserving time-stretch), BPM/key/loudness/waveform analysis,
  SQLite + FTS5 library store, folder scanning & watching, tag reading/writing,
  embedded lyrics, and artwork/waveform/BPM caches.

native/node
  Node-API (napi-rs) bindings exposing playhead-core and native macOS window
  backdrop blur to Electron as playhead.node.

src/main
  Electron main process, IPC handlers, custom media/artwork protocols,
  window management, integrations (SoundCloud, Last.fm, Discord), and updater.

src/preload
  Context bridge API exposed to the renderer as window.playhead.

src/shared
  Shared types and models used across main, preload, and renderer.

src/renderer/src
  React renderer and feature UI.
```

Main renderer feature areas:

```txt
features/audio        Hybrid native/web audio engine, EQ, normalization, analysis
features/levels       Stereo level meter panel
features/library      Paged SQLite library hooks, sources, artists, albums, duplicates
features/lyrics       Synced & untimed local lyrics panel
features/metadata     Metadata inspector, tag editor, and artwork replacement
features/player       Player shell, transport, queue, loops, markers, sleep timer
features/playlists    Playlists, smart playlists, import/export
features/search       Scoped command search (library, current view, SoundCloud)
features/settings     Library, playback, appearance, integrations, shortcuts, advanced
features/sidebar      Folder tree and playlist navigation
features/soundcloud   SoundCloud likes, playlists, comments, and actions
features/tracks       Virtualized track list, columns, menus, artwork, favorites
features/waveform     Waveform rendering, loop region, and marker overlays
components/ui         Local UI primitives
```

## Contributing

Playhead is meant to stay focused, polished, and simple.

Good contributions are usually:

- Small and easy to review
- Consistent with the existing UI direction
- Local-first by default
- Useful for real music collections
- Clear about tradeoffs

Before opening a pull request, please run:

```bash
npm run typecheck
npm run lint
npm run native:test
npm test
npm run build
```

If you have any feature requests or bugs to report, please feel free to open an issue.

## License

Playhead is open source under the [MIT License](./LICENSE).
