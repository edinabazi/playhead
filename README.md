<p align="center">
  <img src="./docs/assets/hero.png" alt="Playhead" />
</p>

<h1 align="center">Playhead</h1>

<p align="center">
  A local-first music player for macOS, Windows and Linux.<br />
  Browse your folders, see the waveform and cue up your next track.
</p>

<p align="center">
  <a href="https://github.com/edinabazi/playhead/releases/latest">Download Playhead</a>
  · <a href="./CHANGELOG.md">What’s new</a>
  · <a href="./docs/development.md">Build from source</a>
</p>

<picture>
  <source media="(prefers-color-scheme: light)" srcset="./docs/assets/playhead-light.png" />
  <img src="./docs/assets/playhead-dark.png" alt="Playhead showing the After Hours playlist with four hot cues on the waveform and columns for BPM, key and duration" />
</picture>

## Install

| Platform | Download |
| --- | --- |
| macOS · Apple silicon | [DMG](https://github.com/edinabazi/playhead/releases/latest/download/Playhead-mac-arm64.dmg) · [ZIP](https://github.com/edinabazi/playhead/releases/latest/download/Playhead-mac-arm64.zip) |
| macOS · Intel | [DMG](https://github.com/edinabazi/playhead/releases/latest/download/Playhead-mac-x64.dmg) · [ZIP](https://github.com/edinabazi/playhead/releases/latest/download/Playhead-mac-x64.zip) |
| Windows · x64 | [Installer](https://github.com/edinabazi/playhead/releases/latest/download/Playhead-win-x64.exe) · [ZIP](https://github.com/edinabazi/playhead/releases/latest/download/Playhead-win-x64.zip) |
| Linux · x86_64 | [AppImage](https://github.com/edinabazi/playhead/releases/latest/download/Playhead-linux-x86_64.AppImage) · [Debian](https://github.com/edinabazi/playhead/releases/latest/download/Playhead-linux-amd64.deb) · [tar.gz](https://github.com/edinabazi/playhead/releases/latest/download/Playhead-linux-x64.tar.gz) |
| Linux · ARM64 | [AppImage](https://github.com/edinabazi/playhead/releases/latest/download/Playhead-linux-aarch64.AppImage) · [Debian](https://github.com/edinabazi/playhead/releases/latest/download/Playhead-linux-arm64.deb) · [tar.gz](https://github.com/edinabazi/playhead/releases/latest/download/Playhead-linux-arm64.tar.gz) |

Each release has a signed list of checksums, so you can [check a download](docs/releases.md#packages-and-update-manifests).

On macOS you can also install Playhead with Homebrew.

```sh
brew install --cask edinabazi/tap/playhead
```

**Upgrading from 0.4?** Playhead opens your existing SQLite library in place. If you still use a
JSON library, Playhead keeps the original files and saves a backup before importing. Your playlists,
favorites, cue points and settings carry over. You may need to reconnect SoundCloud and Last.fm
under **Settings → Accounts**.

## Play your own collection

Add a music folder to get started. **Folder mode** keeps the directory tree you already use.
**Library mode** brings your folders together so you can browse by artist, album, playlist or tag.
Your files stay where you put them. You can also drop files into the player for a quick listen
without adding them to your library.

- **Find a track.** Press `⌘K` on Mac or `Ctrl+K` on Windows and Linux. Use `Tab` to narrow the search to the current view or switch to SoundCloud.
- **Listen to an album.** Play local tracks gaplessly, split a recording into tracks with a CUE sheet, or enable crossfade. Playhead supports MP3, FLAC, WAV, AIFF, AAC, ALAC, Vorbis, Opus and DSD.
- **Follow the music.** Seek on the waveform, loop a section or click a line of synced lyrics. Keep the mini player on top or control playback from the macOS menu bar or Windows tray.
- **Shape the sound.** Import AutoEQ headphone profiles or build a parametric EQ curve for each output. Click the audio format to inspect the signal path. Compatible devices on macOS and Windows support exclusive output and automatic sample rate switching.

## Prepare a set

Drop a marker with `M`, assign hot cues to keys `1`–`8`, or set playback to start and end at
named markers. Find tracks with a compatible key and BPM, jump by bars and loop a section to
check a transition. Import hot cues from djay Pro or exchange cues with rekordbox via XML.

Build a Smart Playlist with nested rules. For example, match house or techno, then limit the
selection to 120–128 BPM. Drag tracks into a playlist to set the running order yourself.

## Look after your library

Edit tags and artwork, choose which columns to display and use **Settings → Library health** to
compare duplicates, relink missing tracks or check lossless files. Right-click a track to see its
spectrogram. **Settings → Data** lets you export a library backup. Back up the music files separately.

<p align="center">
  <a href="./docs/assets/playhead-equalizer.png"><img src="./docs/assets/playhead-equalizer.png" width="56%" alt="The Sound panel with a custom five-band EQ curve beside tracks highlighted by key and BPM" /></a>
  <a href="./docs/assets/playhead-spectrogram.png"><img src="./docs/assets/playhead-spectrogram.png" width="41.3%" alt="Spectrogram of Movement by Sun People showing frequencies up to 22 kHz" /></a>
</p>

## Connect other services

Playhead works offline with your own files. You can also connect to Navidrome, Subsonic, Jellyfin,
WebDAV or SMB, or open a direct stream URL. Cast to DLNA and UPnP speakers or use AirPlay 2 on macOS.

Under **Settings → Accounts**, you can browse SoundCloud, scrobble to Last.fm or ListenBrainz,
and share playback through Discord. ListenBrainz supports [user tokens](https://listenbrainz.org/settings/),
custom servers, separate Now Playing and scrobbling controls, and automatic retries for offline listens.

## Privacy

Playhead stores your library locally in SQLite. You can listen without a Playhead account,
subscription or ads. Official builds collect anonymous usage events by default. Turn them off in
**Settings → General → Share anonymous usage** or review the [event list](docs/tracking.md).
Copies that come with a desktop, such as Mandara, share nothing unless you turn it on there.

## Development

Playhead is a native Rust desktop app built with GPUI. With Rust and the
[platform prerequisites](docs/development.md#prerequisites) installed, run the app from the repository root.

```sh
cargo run --locked --manifest-path native/Cargo.toml -p playhead-app
```

This uses your normal Playhead data folder. For an isolated library, tests and a guide to the
three crates, see [Development](docs/development.md). The optional
[integrations broker](docs/integrations-broker.md) is a separate Cloudflare Worker.

[Report an issue](https://github.com/edinabazi/playhead/issues/new/choose) with the Playhead version,
operating system and steps to reproduce. For packaging and updates, see [Releases](docs/releases.md).

The Electron 0.4 source is preserved on [legacy/electron-0.4](https://github.com/edinabazi/playhead/tree/legacy/electron-0.4).

## License

[MIT](LICENSE)
