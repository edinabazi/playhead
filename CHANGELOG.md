# Changelog

## 1.0.7

### Player

- The waveform can now take its color from the cover of whatever is playing. Choose **Match the cover** under **Settings → Appearance → Waveform color**. It works in the full player, Mini Player and macOS menu bar player. ([#136](https://github.com/edinabazi/playhead/issues/136), thanks @wex288)
- The waveform draws itself in again when you press **Next** at an easy pace. Only rapid skipping leaves the animation out. ([#135](https://github.com/edinabazi/playhead/issues/135), thanks @wex288)

### Library

- Find your newest music with the optional **Date created** column. Turn it on from the track list's column menu, then click it to sort. To fill it in for music you already have, choose **Rebuild library index** in **Settings → Data**. ([#133](https://github.com/edinabazi/playhead/pull/133), thanks @taqyon)
- On macOS and Windows, editing a track's tags or cover no longer resets the file's creation date.
- On macOS, the selected folder, playlist or tag no longer flashes when Search closes. ([#134](https://github.com/edinabazi/playhead/issues/134), thanks @wex288)

### Windows

- Choosing **Mini Player** from the tray icon opens it directly, without showing the main window first. ([#137](https://github.com/edinabazi/playhead/issues/137), thanks @wex288)

### Linux

- Playhead can wear your desktop's own colors. On a desktop that shares them, such as [Mandara](https://mandara.sh), they appear next to the other themes in **Settings → Appearance** and follow the desktop live. ([#132](https://github.com/edinabazi/playhead/pull/132), thanks @theHamdiz)
- Desktop media controls now show the right playback position while a song plays. ([#131](https://github.com/edinabazi/playhead/pull/131), thanks @theHamdiz)

### Privacy and downloads

- Copies of Playhead that come with a desktop share no usage data unless you turn it on, and importing a library backup never turns it on. ([#130](https://github.com/edinabazi/playhead/issues/130), thanks @theHamdiz)
- Each release now includes a signed `SHA256SUMS` file, so you can check that a download is genuine. ([#130](https://github.com/edinabazi/playhead/issues/130), thanks @theHamdiz)

## 1.0.6

### Playback

- Fixed a crash when playing or queuing tracks from folders with Cyrillic or other Unicode characters in their names. ([#127](https://github.com/edinabazi/playhead/issues/127), thanks @taqyon)
- The Mini Player now draws the playhead between pixels on Windows and Linux, just like the full player. ([#128](https://github.com/edinabazi/playhead/issues/128), thanks @wex288)
- On macOS, the playhead and waveform now reappear together as Search or Settings fades away. ([#129](https://github.com/edinabazi/playhead/issues/129), thanks @wex288)

### Player settings

- Turn on **Keep bitrate and BPM visible** in **Settings → DJ** to see both values whenever available, including on lossless tracks. ([#125](https://github.com/edinabazi/playhead/issues/125), thanks @taylor325)
- Choose a **Waveform color** in **Settings → Appearance** for the played part of the waveform in the full player, Mini Player and macOS menu bar player. ([#126](https://github.com/edinabazi/playhead/issues/126), thanks @taylor325)

### Controls

- On Windows, the ring around **Play** now fades in as soon as you hover over the button. ([#124](https://github.com/edinabazi/playhead/issues/124), thanks @wex288)
- On macOS, **Play** responds to hover without an animation. Skipping quickly through tracks also skips repeated cover and waveform animations. ([#119](https://github.com/edinabazi/playhead/issues/119), thanks @wex288)

## 1.0.5

### Performance

- Hovering over player buttons and showing tooltips uses far less CPU. ([#119](https://github.com/edinabazi/playhead/issues/119), thanks @wex288)
- The **Play** button now grows smoothly when you hover over it. ([#124](https://github.com/edinabazi/playhead/issues/124), thanks @wex288)
- Leaving the setup screens open no longer keeps the CPU busy.
- Artist and album pages do less work while you browse them.

### Playback

- The animated bars beside the playing track keep moving when a menu or dialog is open, and the waveform and playhead dim evenly behind dialogs. ([#118](https://github.com/edinabazi/playhead/issues/118), thanks @wex288)
- The playhead glides between pixels on Windows and Linux instead of jumping from one to the next. ([#120](https://github.com/edinabazi/playhead/issues/120), thanks @wex288)

### Windows

- **Mini Player**, **Play** and the skip buttons now work from the tray icon. ([#121](https://github.com/edinabazi/playhead/issues/121), thanks @wex288)
- The taskbar and tray icons now match the size of other Windows icons. ([#122](https://github.com/edinabazi/playhead/issues/122), thanks @wex288)

### Linux

- AppImages now include update information and come with a `.zsync` file, so AppImage managers can find and download new versions. ([#123](https://github.com/edinabazi/playhead/issues/123), thanks @xmha97)

## 1.0.4

### Mini player

- The mini waveform now shows markers, hot cues, loops and skipped sections. Click a cue flag to jump to it.
- Playhead remembers whether you last used the mini player or the full window. Expanding the mini player restores your previous window size.

### Playback on macOS

- The playhead keeps moving smoothly when a tooltip, menu or dialog covers part of the waveform. ([#117](https://github.com/edinabazi/playhead/issues/117), thanks @wex288)
- With **Reduce Motion** on, the playhead now starts moving at full height as soon as playback begins. ([#115](https://github.com/edinabazi/playhead/issues/115), thanks @wex288)

### Interface

- The selected folder or playlist stays highlighted in the sidebar when you open menus and dialogs. ([#116](https://github.com/edinabazi/playhead/issues/116), thanks @wex288)
- Pressing **⌘F** or **Ctrl+F** repeatedly no longer opens multiple copies of Search. ([#114](https://github.com/edinabazi/playhead/issues/114), thanks @wex288)

## 1.0.3

### Interface

- Hovering over the **Like** button in the player now shows the same circular highlight as the other player controls. ([#110](https://github.com/edinabazi/playhead/issues/110), thanks @wex288)
- Opening **Signal Path** keeps the selected folder or playlist highlighted in the sidebar and leaves the waveform animating smoothly. ([#113](https://github.com/edinabazi/playhead/issues/113), thanks @wex288)
- Added padding around the hover highlight on clickable sidebar section headers. ([#108](https://github.com/edinabazi/playhead/issues/108), thanks @wex288)

### Onboarding

- Volume normalisation now stays off by default when choosing **I just want to listen** during setup.

## 1.0.2

### Playback on macOS

- Playhead uses less CPU when playing tracks with waveform markers, loops or SoundCloud comments. ([#104](https://github.com/edinabazi/playhead/issues/104), thanks @wex288)
- Opening the queue or level meters no longer makes Playhead redraw the entire window for each animation frame.

### Library and track list

- Drag the new scrollbars in the sidebar and track list to jump through long lists. Track numbers now have enough room to stay clear of the cover art. ([#107](https://github.com/edinabazi/playhead/issues/107), thanks @mySilentScream)
- The selected folder or playlist stays highlighted while you resize track list columns. ([#105](https://github.com/edinabazi/playhead/issues/105), thanks @wex288)

### Updates

- Fixed a download error that could prevent Playhead from installing an update from GitHub.

## 1.0.1

### Playback and waveforms

- If the volume is above 100%, turning off **Volume boost** now resets it to 100%. Lower levels and mute stay as you set them.
- The waveform animates again when the next track starts during gapless playback. ([#98](https://github.com/edinabazi/playhead/issues/98), thanks @wex288)
- Marker flags stay fully visible at both ends of the waveform, and nearby flags no longer cover marker tooltips. ([#101](https://github.com/edinabazi/playhead/issues/101), [#102](https://github.com/edinabazi/playhead/issues/102), thanks @wex288)

### Metadata and interface

- Hover over a read-only value in **Metadata** and click the copy icon to copy the full text. ([#103](https://github.com/edinabazi/playhead/issues/103), thanks @mySilentScream)
- Settings rows stay in place while Playhead checks **Open at login**. ([#99](https://github.com/edinabazi/playhead/issues/99), thanks @wex288)
- Hovering over a sortable track column now shows a hand cursor without highlighting the header. ([#100](https://github.com/edinabazi/playhead/issues/100), thanks @wex288)

## 1.0.0

Playhead 1.0 is the first stable release of our native music player for macOS, Windows and Linux. We rebuilt the app in Rust and GPUI, replacing Electron with a GPU-rendered interface.

### Upgrading from 0.4

- Your library, playlists, favorites, cue points, tags, saved BPM analysis and settings carry over. Playhead opens existing SQLite libraries in place, without making a separate backup. If you still use an older JSON library, Playhead keeps the original files and saves a backup before importing.
- You may need to reconnect SoundCloud and Last.fm in Settings. If you’ve been running a 1.0 beta, you can update directly to stable. Your **Receive beta updates** preference stays as you set it.

### 🎧 Playback and sound

- **Gapless playback** keeps continuous albums and live sets flowing between local tracks. Playhead prepares the next waveform in advance. You can also turn on crossfade for a gradual transition.
- **Parametric EQ** lets you drag bands on a live curve, import AutoEQ headphone profiles and save a different curve for each output. You’ll find it in the player’s Sound panel alongside crossfeed and tempo controls.
- **Signal Path** shows each step from the source file to your audio device. Click the format in the player to check whether playback is bit-perfect.
- Use exclusive output and automatic sample rate switching on macOS and Windows, including **WASAPI Exclusive** on Windows. Play DSD files or send DSD over PCM (DoP) to a compatible DAC.
- Browse individual tracks in albums with **CUE sheets**, load local tracks into memory before playback, or have Playhead pause when you unplug your headphones.

### 📡 Streaming and casting

- Connect **Jellyfin, Subsonic or Navidrome**, browse WebDAV and SMB shares, or open a direct stream URL.
- Send music to DLNA and UPnP speakers, or use **AirPlay 2** on macOS for multi-room playback.
- Share what’s playing and scrobble to **ListenBrainz**, including your own server. Playhead retries offline listens when you reconnect.

### 🎛️ DJ tools

- Set and trigger **eight hot cues** from the keyboard. Exchange cues with rekordbox through XML, or import them from djay Pro with their original slots, labels and colors.
- Find the next track by **compatible key and BPM**, including half-time and double-time matches. Jump by bars, loop a section, or change the loop length as you listen.
- Play between named start and end markers. Enter multiple names separated by commas and Playhead uses the first matching cue in track order.
- Right-click a track to remove its cue points or clear them across the library in **Settings › Data**. Both actions ask for confirmation.

### 📚 Library and discovery

- **Library health** helps you compare duplicates, locate missing files and flag potentially lossy sources in your lossless collection. Right-click a track to inspect its spectrogram.
- **Smart Playlists** support nested rule groups, exact word matches and disc numbers. For example, you can find house or techno tracks from 2025 between 120 and 128 BPM.
- Revisit tracks in **Recently Played**, analyze tracks for missing waveforms and BPM in the background, and drag tracks onto playlists, tags or the queue.

### 🖥️ Around the desktop

- Choose a light or dark theme, follow your system appearance, and search Settings. Resize columns, hide **Like** or **More options**, and adjust the tooltip delay.
- Keep the **mini player** on top, seek through a waveform from the macOS menu bar, or control playback from the Windows system tray.
- Open audio files directly from your file manager or drop them onto Playhead to listen without adding them to your library.
- Playhead uses less CPU during playback, when hovering over tracks and when switching between Settings panels. Waveform seeking and menu transitions are smoother on macOS.
- Linux builds are available for **x86_64 and ARM64** as AppImage, `.deb` and `.tar.gz` packages.

Thanks to everyone who tested the 1.0 betas and reported issues.

## 1.0.0-beta.13

This is the final release candidate for Playhead 1.0. Please [report any upgrade issues](https://github.com/edinabazi/playhead/issues/new?template=beta-bug.yml) and include your previous version and operating system.

### Fixes

- Playhead now imports older Electron libraries automatically on first launch, including playlists, favorites, markers and saved BPM analysis. It keeps the original files and saves a backup before importing. Existing SQLite libraries take priority.
- Windows updates now reuse the installed copy of Playhead without asking you to choose a folder. The installer only cleans up known Electron files in a verified Playhead installation.

If you used SoundCloud or Last.fm in the Electron app, you may need to reconnect your account in Settings.

## 1.0.0-beta.12

> **Beta note:** Playhead 1.0 is a full native rewrite. If anything looks or behaves off, please [report it on GitHub](https://github.com/edinabazi/playhead/issues/new?template=beta-bug.yml) (or use **Settings › General › Report a bug** in the app). Your library and settings stay compatible with 0.4.

### Fixes

- Fixed a waveform flash when hovering over playback controls or clicking Pause on macOS. Tooltips now leave the waveform on Core Animation unless they overlap it ([#84](https://github.com/edinabazi/playhead/issues/84), thanks @wex288)

## 1.0.0-beta.11

> **Beta note:** Playhead 1.0 is a full native rewrite. If anything looks or behaves off, please [report it on GitHub](https://github.com/edinabazi/playhead/issues/new?template=beta-bug.yml) (or use **Settings › General › Report a bug** in the app). Your library and settings stay compatible with 0.4.

### Fixes

- Fixed a brief playhead freeze and occasional waveform flicker after clicking to seek on macOS. Playback still uses Core Animation for low CPU usage ([#84](https://github.com/edinabazi/playhead/issues/84), thanks @wex288)

## 1.0.0-beta.10

> **Beta note:** Playhead 1.0 is a full native rewrite. If anything looks or behaves off, please [report it on GitHub](https://github.com/edinabazi/playhead/issues/new?template=beta-bug.yml) (or use **Settings › General › Report a bug** in the app). Your library and settings stay compatible with 0.4.

### Fixes

- Cut playback CPU usage down to ~1% (and ~0.6% minimized) while delivering silky-smooth native 60/120 Hz waveform playhead and track-list bar motion — moved macOS playback visuals onto Core Animation layers, eliminated playhead scrubbing CPU spikes, switched playback polling to event-driven updates, and removed idle spinning from the audio engine thread ([#83](https://github.com/edinabazi/playhead/issues/83), thanks @wex288)

## 1.0.0-beta.9

> **Beta note:** Playhead 1.0 is a full native rewrite. If anything looks or behaves off, please [report it on GitHub](https://github.com/edinabazi/playhead/issues/new?template=beta-bug.yml) (or use **Settings › General › Report a bug** in the app). Your library and settings stay compatible with 0.4.

### Fixes

- Cut visible-window playback CPU usage by ~3× while keeping playhead motion smooth — cached static waveform bars into Retina GPU sprites (3 primitives per frame instead of 300–500), cached spring settle durations so idle buttons stop running physics loops every frame, moved the track list's animated now-playing bars onto a sibling overlay so the track list stays cached during playback, and stepped playhead redraw cadence (15/20/30 Hz) based on physical pixel speed ([#82](https://github.com/edinabazi/playhead/issues/82), thanks @wex288)

## 1.0.0-beta.8

> **Beta note:** Playhead 1.0 is a full native rewrite. If anything looks or behaves off, please [report it on GitHub](https://github.com/edinabazi/playhead/issues/new?template=beta-bug.yml) (or use **Settings › General › Report a bug** in the app). Your library and settings stay compatible with 0.4.

### Fixes

- Restored smooth, steady 30 fps playhead movement on the waveform both while focused and unfocused — decoupled the waveform playhead onto its own isolated view timer reading live extrapolated playback position while keeping `#80`'s low CPU usage and dropping to ~1% CPU when the window is covered or minimized ([#81](https://github.com/edinabazi/playhead/issues/81), thanks @wex288)

## 1.0.0-beta.7

> **Beta note:** Playhead 1.0 is a full native rewrite. If anything looks or behaves off, please [report it on GitHub](https://github.com/edinabazi/playhead/issues/new?template=beta-bug.yml) (or use **Settings › General › Report a bug** in the app). Your library and settings stay compatible with 0.4.

### New

- **Windows audiophile output:** WASAPI Exclusive mode, automatic per-track sample-rate switching, DSD over PCM (DoP), and Bluetooth/USB DAC transport detection in **Settings › Sound**
- **Audio file associations & direct file opening** on Windows, macOS, and Linux — set Playhead as a default music player, double-click or "Open with" audio files from File Explorer/Finder/file managers (including opening multiple files into a running window), or drop audio files directly onto Playhead without modifying your library ([#78](https://github.com/edinabazi/playhead/issues/78), thanks @Merena7)

### Fixes

- Major playback CPU usage reduction while the window or menu bar popover is open — paced playhead redraws to visual movement, cached static Sidebar/TrackList/Browser panes, stopped hidden Level Meters from running a background timer, and honored Reduce Motion for now-playing bars ([#80](https://github.com/edinabazi/playhead/issues/80), thanks @wex288)
- Tightened the Signal Path trigger button in the transport bar to wrap only the visible format info text instead of stretching across the empty gap to Shuffle ([#79](https://github.com/edinabazi/playhead/issues/79), thanks @wex288)
- Rounded the left corners of the Settings sidebar to match the dialog border

## 1.0.0-beta.6

> **Beta note:** Playhead 1.0 is a full native rewrite. If anything looks or behaves off, please [report it on GitHub](https://github.com/edinabazi/playhead/issues/new?template=beta-bug.yml) (or use **Settings › General › Report a bug** in the app). Your library and settings stay compatible with 0.4.

### New

- Nested **rule groups** (`Add group`) in Smart Playlists, so you can combine `Match any` groups (such as multiple genres) with `Match all` filters like Disc number, BPM, or Year ([#77](https://github.com/edinabazi/playhead/issues/77), thanks @wex288)

### Fixes

- Switched window hairline borders to translucent white/black so borders blend naturally over bright or colorful wallpapers on translucent macOS windows ([#75](https://github.com/edinabazi/playhead/issues/75), thanks @wex288)

## 1.0.0-beta.5

> **Beta note:** Playhead 1.0 is a full native rewrite. If anything looks or behaves off, please [report it on GitHub](https://github.com/edinabazi/playhead/issues/new?template=beta-bug.yml) (or use **Settings › General › Report a bug** in the app). Your library and settings stay compatible with 0.4.

### Fixes

- Menu bar icon and system Now Playing state no longer flash to paused while skipping to the next or previous track ([#73](https://github.com/edinabazi/playhead/issues/73), thanks @wex288)
- Raised the minimum macOS window transparency to 75% (linear opacity) so muted text stays legible over bright wallpapers ([#74](https://github.com/edinabazi/playhead/issues/74), thanks @wex288)
- Made Windows and Linux windows cleanly opaque and hid the macOS-only Transparency slider in Settings
- On Windows, the Sound panel now starts below the native window controls and uses a collapse chevron instead of stacking a second close button beneath the window's close button

## 1.0.0-beta.4

> **Beta note:** Playhead 1.0 is a full native rewrite. If anything looks or behaves off, please [report it on GitHub](https://github.com/edinabazi/playhead/issues/new?template=beta-bug.yml) (or use **Settings › General › Report a bug** in the app). Your library and settings stay compatible with 0.4.

### New

- Import saved hot cues (with labels and colors) read-only from djay Pro's `MediaLibrary.db` via **Settings › DJ › Imports** or **Import playlist** ([#59](https://github.com/edinabazi/playhead/issues/59), thanks @wex288)

### Fixes

- Restoring a minimized or hidden window no longer replays the waveform appear sweep or track swap animation for a song that started while the app was hidden ([#70](https://github.com/edinabazi/playhead/issues/70), thanks @wex288)
- Selecting an intermediate subfolder (e.g. `Music > Year > Month`) now lists all tracks in its nested subfolders, matching the root folder and sidebar track counts ([#71](https://github.com/edinabazi/playhead/issues/71), thanks @wex288)
- Creating a playlist or tag from a track's right-click menu now keeps you on your current folder or list instead of switching away ([#72](https://github.com/edinabazi/playhead/issues/72), thanks @wex288)
- **Reduce Motion** is now completely instant across the app, skipping sidebar pill glides, Settings pane fades, track change fades, Cmd+K and modal open/close animations, menus, panels, toasts, and tooltips

## 1.0.0-beta.3

> **Beta note:** Playhead 1.0 is a full native rewrite. If anything looks or behaves off, please [report it on GitHub](https://github.com/edinabazi/playhead/issues/new?template=beta-bug.yml) (or use **Settings › General › Report a bug** in the app). Your library and settings stay compatible with 0.4.

### New

- Play between named start and end markers in Settings › Playback ([#56](https://github.com/edinabazi/playhead/issues/56), thanks @wex288)
- Added Disc metadata field to Smart Playlists ([#57](https://github.com/edinabazi/playhead/issues/57), thanks @wex288)
- Added exact word match operators ("contains exact" and "doesn't contain exact") to Smart Playlists ([#58](https://github.com/edinabazi/playhead/issues/58), thanks @wex288)
- SoundCloud preview-only tracks now play their 30-second preview with a label
- Added this post-update "What's new" changelog modal (also available under Help › What's New)

### Fixes

- Play button no longer stays shrunken after clicking ([#52](https://github.com/edinabazi/playhead/issues/52), thanks @wex288)
- Removed the layout jump at the end of the Levels panel hiding animation ([#53](https://github.com/edinabazi/playhead/issues/53), thanks @wex288)
- "Jump to currently playing song" now jumps to the exact subfolder it started from ([#54](https://github.com/edinabazi/playhead/issues/54), thanks @wex288)
- External ID3 tag and artwork edits now refresh automatically inside Playhead ([#55](https://github.com/edinabazi/playhead/issues/55), thanks @wex288)
- Clicking the menu bar icon no longer brings a closed main window to the front ([#60](https://github.com/edinabazi/playhead/issues/60), thanks @wex288)
- Fixed the menu bar panel footer occasionally rendering transparent ([#61](https://github.com/edinabazi/playhead/issues/61), thanks @wex288)
- Editing a Smart Playlist's criteria now refreshes its track list immediately on save ([#62](https://github.com/edinabazi/playhead/issues/62), thanks @wex288)
- Clicking an already-applied tag or playlist in a track's right-click menu now removes the track from it ([#63](https://github.com/edinabazi/playhead/issues/63), thanks @wex288)
- "Add to Playlist → Create Playlist" and "Add Tag → Create Tag" now open the creation modal ([#64](https://github.com/edinabazi/playhead/issues/64), [#67](https://github.com/edinabazi/playhead/issues/67), thanks @wex288)
- "Repeat All" now wraps back to the first track instead of replaying the last track ([#65](https://github.com/edinabazi/playhead/issues/65), thanks @wex288)
- Volume sliders now keep dragging smoothly when the cursor leaves their bounds ([#66](https://github.com/edinabazi/playhead/issues/66), thanks @wex288)
- Dragging the waveform playhead now previews the position and only seeks playback on release ([#68](https://github.com/edinabazi/playhead/issues/68), thanks @wex288)
- "Open Playhead" in the menu bar panel now reliably brings the main window to the front ([#69](https://github.com/edinabazi/playhead/issues/69), thanks @wex288)

## 1.0.0-beta.2

> **Beta note:** Playhead 1.0 is a full native rewrite. If anything looks or behaves off, please [report it on GitHub](https://github.com/edinabazi/playhead/issues/new?template=beta-bug.yml) (or use **Settings › General › Report a bug** in the app). Your library and settings stay compatible with 0.4.

### SoundCloud, the whole track

- **Full tracks, start to finish:** SoundCloud tracks play their full length again instead of stopping at 0:29. They start in about two seconds, and a track you've played before starts instantly.
- **Show in List finds SoundCloud tracks:** Show in List, ⌘J/Ctrl+J and clicking the cover jump to a SoundCloud track in the list you played it from, waiting for that list to load if it has to.
- **The SoundCloud badge is back:** SoundCloud tracks wear the orange SoundCloud badge on the player's cover, as they did in 0.4.

### Fixes

- **Quieter in the background:** Playhead no longer sends an anonymous usage event on almost every playback update when Last.fm isn't connected. (Usage data stays anonymous and can be turned off in Settings.)
- **Easier to diagnose a blank window:** Starting Playhead with `RUST_LOG=info` now logs which graphics adapters it found and why one failed, and a launch that only brings an already-open window forward says so.

## 1.0.0-beta.1

> **Beta note:** Playhead 1.0 is a full native Rust + GPUI rewrite (no Electron). macOS (`arm64` + `x64`) is tested; **Windows and Linux builds have not been thoroughly tested yet** — if anything looks or behaves off, please [report it on GitHub](https://github.com/edinabazi/playhead/issues/new?template=beta-bug.yml) (or use **Settings › General › Report a bug** in the app). Every report helps get 1.0 stable sooner. Your existing library and settings remain compatible with 0.4.

### A whole new Playhead

- **Native from top to bottom:** Electron is gone. Playhead 1.0 is written in Rust and drawn on the GPU, so it opens instantly, stays light on memory even at 100,000 tracks, and downloads at around 15 MB instead of 150.
- **Your library comes with you:** Tracks, playlists, tags, markers, settings and your last session carry over from 0.4 untouched, and a short welcome shows what's new for you.
- **A fresh look, light or dark:** A calmer, monochrome design with a floating sidebar card, and a new light theme alongside dark. Auto follows your system.
- **Updates itself:** A native self-updater installs new versions in place, with an opt-in beta channel.
- **Settings you can search:** Reorganized panes, new ones for Library health and DJ, a search field that finds any option, and changes that save as you make them.
- **Only the tools you want:** Turn the lyrics, equalizer, level meters or the whole Sound panel off, and the player makes room.

### Listen anywhere

- **Your network music, in your library:** Play from Jellyfin, Subsonic and Navidrome, WebDAV and SMB shares, or a direct stream URL. Tracks on slow network or external drives get a local copy behind the scenes, so playback doesn't stutter.
- **Cast to your speakers:** Send music to AirPlay 2 speakers, Apple TVs and HomePods, multi-room included (macOS), or to DLNA and UPnP speakers on your network.
- **Mini player and menu bar player:** A compact 400×288 mini player that can stay on top, and on macOS a menu bar player with the cover, a waveform to seek, the transport, volume and what's up next.
- **Gapless, sample-accurate playback:** Albums flow without gaps (encoder delay and padding are trimmed for AAC, Opus, MP3 and Vorbis), seeks land exactly where you click, and crossfade is there when you want it.
- **CUE sheets:** Single-file albums split into their tracks, including EAC's multi-file layout and older text encodings.
- **DSD:** DSD64 to DSD512 plays through a high-quality conversion filter, or goes out untouched as DoP to a DAC that supports it (macOS).
- **Recently Played:** A history of what you've played, counted once a track has had 30 seconds (or half of a short one), with settings for when a play counts and a way to clear it.
- **Pause when headphones unplug:** Playback stops when your output disconnects instead of switching to the speakers.
- **Jump to what's playing:** Click the cover, use Show in List or press ⌘J/Ctrl+J to bring the playing track into view, even from another folder.
- **Double-click your way:** Choose whether double-clicking a track plays from there, plays it next or adds it to the queue.

### Sound

- **Parametric equalizer:** Shape the sound on a live curve: drag bands, scroll to set Q, double-click to add or reset, and fine-tune each band's frequency, gain and Q. Import AutoEQ headphone profiles, save presets, and keep a separate curve for each output device. A clip warning offers a one-click fix.
- **Bit-perfect output:** Exclusive access, automatic sample-rate switching and the DAC's deepest format get your files to the DAC untouched (macOS). Click the format line to see the Signal Path: every stage from file to hardware, and whether it's bit-perfect.
- **Crossfeed:** Natural speaker-like imaging on headphones, based on libbs2b.
- **Cleaner processing:** A look-ahead limiter that never clips, band changes that glide instead of clicking, ReplayGain that uses track peaks, high-quality resampling at every ratio, and a choice of output device.
- **Memory play:** Load local tracks into memory before they play, for listeners who want the disk out of the way.

### For DJs

- **Hot cues 1–8:** Set and trigger numbered hot cues from the keyboard. They travel to and from rekordbox in XML, with names and colours.
- **Harmonic and BPM matching:** Highlight or filter the track list to the tracks that mix with the one playing: compatible keys on the Camelot wheel, and tempos within range, half and double time included.
- **Beat jump and bar loops:** Jump 8 or 16 bars with [ and ], loop 4 bars with O, and halve or double the loop with - and =.
- **A DJ pane in Settings:** Key notation (Camelot, Open Key, musical or both), loop and jump sizes, a BPM range that corrects half- and double-time readings, a default folder for rekordbox and Traktor exports, and switches for the DJ keys.
- **Tempo that shows its work:** The Sound panel shows the tempo change alongside the resulting BPM and key.

### Library care

- **Library health:** A Settings pane that counts duplicates, missing files and suspect lossless files in the background and opens the fix for each.
- **Duplicates, sorted:** One card per song with the best copy marked first, and Keep Best moves the others to the Trash or Recycle Bin so they don't come back on the next scan.
- **Find missing files:** Missing tracks are grouped by folder, each with Locate, and tracks on a drive that isn't plugged in are kept safe instead of removed.
- **Spot fake lossless:** A lossless check finds FLAC, WAV, AIFF and ALAC files made from lossy sources or upsampled, and duplicates never pick one as the best copy.
- **Spectrogram:** Right-click any track to see its full spectrogram, with the lossless verdict marked on it.
- **Analysis in the background:** BPM and loudness are measured as tracks load, keys show in the list, and one click analyzes everything that's missing.
- **Cleaner scans:** Skip folders by name, use cover.jpg or folder.jpg when a file has no artwork, and leave out hidden files, macOS `._*` files and `__MACOSX` folders (any already in the library are removed on launch).
- **Drag and drop everywhere:** Drag tracks onto playlists and tags or into the queue, reorder playlists and sidebar groups, resize columns by their edges, and drag the sidebar wider.

### Everything from 0.4, rebuilt

- **SoundCloud, all of it:** Waveforms, timed comments and the comment composer, search in ⌘K/Ctrl+K, like sync, related-track stations, playlist editing and reordering, and the choice of collections to show.
- **The rest you rely on:** Last.fm scrobbling and love sync, Discord presence, synced lyrics with live reload, waveform markers, smart playlists, folder watching, library backups, the sleep timer, level meters and playlist import and export in every format 0.4 supported.

### Windows & Linux

- **Playback from the tray:** Play, pause, skip and open the mini player straight from the Windows tray icon, without bringing the window back.
- **A window that fits in:** Windows 11-style minimise, maximise and close buttons on a full-height window, and a proper title bar on GNOME Wayland, where the desktop draws none.
- **One Playhead, always in front:** Launching it again or opening a `playhead://` link brings the running window forward instead of starting a second copy.
- **SoundCloud sign-in from AppImage and tar.gz:** Linux builds register `playhead://` links on first launch, so signing in lands back in the app.
- **Mini player on top, open at login, Recycle Bin:** The mini player floats above other windows on Windows, Playhead can start with Windows or your Linux desktop, and Move to Trash uses the Recycle Bin.
- **Linux on ARM:** New `aarch64` AppImage, `.deb` and `.tar.gz` builds for ARM laptops, Raspberry Pi-class boards and Linux VMs on Apple silicon Macs. The AppImage keeps itself up to date like the Intel one.
- **Its own taskbar identity:** Pinned shortcuts, the taskbar icon and media controls all group under Playhead on Windows.

## 0.4.1

### New

- **Opt-in beta channel for Playhead 1.0:** Enable **Receive beta updates** in **Settings → Advanced** to opt into Playhead 1.0 beta builds (the new native Rust rewrite). macOS is tested; Windows and Linux beta builds haven't been tested yet.

### Fixed

- **Skip hidden & AppleDouble metadata files:** macOS `._*` AppleDouble files, hidden dotfiles/folders, and `__MACOSX` folders are now skipped during library scans and folder watching.
- **Search modal playback:** Pressing Enter on a search result now plays it reliably without stopping playback. Thanks @wex288! ([#51](https://github.com/edinabazi/playhead/issues/51))

## 0.4.0

### New

- **Rebuilt audio & library engine:** Playhead’s core playback, library storage, folder scanning, tag editing, and audio analysis have been rebuilt from the ground up in Rust for native speed and reliability — including Opus support and seamless, automatic migration of your existing library on launch.
- **True window backdrop blur on macOS:** Playhead now uses real macOS behind-window blur that follows your window corner radius and transitions smoothly from translucent glass to solid opaque.

### Improved

- **Much faster startup and large-library browsing:** Opening Playhead, switching playlists, sorting columns, and searching large libraries (even 100,000+ tracks) now happen near-instantly using a fraction of the memory.
- **Smoother scrolling and artwork loading:** Eliminated layout jank and redundant row re-renders in long track lists, and cached album artwork in memory so covers appear immediately.
- **Lower idle CPU and battery use:** Playhead now rests cleanly with minimal background activity while paused.
- **Better Linux audio and packaging:** Improved PipeWire/ALSA behavior and broader distro compatibility for `.deb` and `.AppImage` builds.

## 0.3.0

### New

- **Loop a section:** Shift+drag across the waveform to loop it; drag the edges to adjust.
- **Markers:** press M to drop a marker at the playhead. Click to jump, double-click to rename.
- **Smart playlists:** rule-based playlists (genre, artist, BPM, year, length, tags, loved and more) that update as your library changes.
- **Key detection:** turn on the Key column to detect each track’s musical key, shown in Camelot notation (e.g. 8A · Am).
- **Play Next and Play Later** in the track menu.
- **Sleep timer:** stop playback after 15–90 minutes or at the end of the track.
- **Playback speed** from 0.5× to 2×, with an option to keep the original pitch.
- **Duplicate finder** in Settings → Library lists tracks you have more than once.
- **Window corner radius** setting in Appearance. Thanks @wex288! ([#17](https://github.com/edinabazi/playhead/issues/17))
- **Search the current folder or playlist:** press Tab in search to switch scope. Thanks @wex288! ([#22](https://github.com/edinabazi/playhead/issues/22))
- **SoundCloud playlists:** drag tracks onto your SoundCloud playlists (hold Option to move), remove and reorder tracks, and create, rename or delete playlists. Thanks @portrgent! ([#29](https://github.com/edinabazi/playhead/issues/29))
- **SoundCloud search:** press Tab in search to find tracks on SoundCloud.
- **SoundCloud comments** appear along the waveform, pop up as they play, and you can post your own.
- **Optional SoundCloud extras** in Settings → Integrations: sync hearts with SoundCloud likes, and keep playing similar tracks when the queue ends.

### Improved

- Volume normalization uses ReplayGain tags when files have them. Your library rescans once after updating to read them.
- The equalizer moved to the top-right controls, and their tooltips now appear below.
- Clicking anywhere outside the equalizer or column picker closes it. Thanks @wex288! ([#24](https://github.com/edinabazi/playhead/issues/24))
- Column resize handles show a resize cursor. Thanks @wex288! ([#23](https://github.com/edinabazi/playhead/issues/23))
- Removed the redundant “Track no.” column option. Thanks @wex288! ([#26](https://github.com/edinabazi/playhead/issues/26))
- Tooltips near the window edge are no longer cut off. Thanks @wex288! ([#27](https://github.com/edinabazi/playhead/issues/27))
- A little more space between the track list header and the first track.

### Fixed

- High CPU and GPU use while idle before anything was played. Thanks @wex288! ([#21](https://github.com/edinabazi/playhead/issues/21))
- “Remember playback position” now resumes tracks where you left off. Thanks @wex288! ([#25](https://github.com/edinabazi/playhead/issues/25))
- AIFF files now play instead of being skipped. Thanks @portrgent! ([#28](https://github.com/edinabazi/playhead/issues/28))
- SoundCloud and Last.fm could sign you out when many requests ran at once.
- A SoundCloud sign-in that never completed could get stuck; it can now be cancelled and expires on its own.

## 0.2.7

- Fixed “Install update and restart” hiding the window instead of restarting Playhead.
- Remember window size and position after quitting. Thanks @wex288! ([#15](https://github.com/edinabazi/playhead/issues/15))
- Click the playing cover or press Cmd/Ctrl+J to reveal and select the current song. Thanks @wex288! ([#16](https://github.com/edinabazi/playhead/issues/16))
- Keep keyboard selection visible as you navigate tracks. Thanks @wex288! ([#18](https://github.com/edinabazi/playhead/issues/18))
- Fixed automatic playback skipping the next song. Thanks @wex288! ([#19](https://github.com/edinabazi/playhead/issues/19))
- Remove deleted files during folder watching, rebuilds, and launch rescans. Thanks @wex288! ([#20](https://github.com/edinabazi/playhead/issues/20))

## 0.2.6

- Customizable, resizable track columns with metadata sorting. Thanks @stripedgoat! ([#14](https://github.com/edinabazi/playhead/issues/14))
- Embedded and `.lrc` lyrics with synced highlighting and click-to-seek. Thanks @reviewlord! ([#9](https://github.com/edinabazi/playhead/issues/9))
- More reliable network-drive playback with automatic recovery and **Retry**. Thanks @steamfan! ([#7](https://github.com/edinabazi/playhead/issues/7))
- Removed library scan limits; added progress, cancellation, and faster browsing and folder watching. Thanks @andreschoppe! ([#8](https://github.com/edinabazi/playhead/issues/8))

## 0.2.5

### New

- Browse nested folders in a collapsible sidebar tree. Turn on **Show subfolders** in Library settings; it is off by default.
- Shape your sound with a 10-band equalizer, preamp, and presets for quiet listening, bass, and vocals.
- Enable volume boost for up to 200% volume, with output peak protection.
- Show stereo level meters with peak hold from the player’s **Levels** button.

### Improved

- Smoother playback with less rendering work and lower CPU use.
- Smoother folder expansion, better keyboard navigation, and faster handling of large folder trees.
- More reliable EQ preset saving and restoration, with clearer keyboard focus and control tooltips.
- Accurate meter peak capture without changing the sound; meter processing stops when closed, hidden, or paused.
- Playback animations now respond immediately to changes in Reduce Motion.

Thanks to @simplaerai-sv for the contributions in #10, #11, #12, and #13.
