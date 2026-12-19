# Playhead

- `main` contains the native Rust + GPUI app in `native/`. The Electron 0.4 line is archived on `legacy/electron-0.4`.
- Follow [`docs/releases.md`](docs/releases.md) for releases. Never push a `v1.*` tag. Start a release with
  `gh workflow run gpui-release.yml --ref main -f publish_release=true`.
  GitHub creates the tag when the draft release is published.
- Try changes with a local build before running CI (`docs/releases.md` → Cutting a release, step 1).
- After edits, show a compact change summary in chat with each file you changed and its +added/−removed line counts. Skip line-by-line diffs unless requested.

## Playback CPU and redraws (#104)

For changes to playback UI, animations, overlays, timers or store subscriptions:

- Trace what wakes the app and what repaints during steady playback. A small animated
  control can invalidate a cached parent and redraw the whole window. Compare the
  values a view displays before calling `cx.notify()`. Avoid per-frame store notifications.
- On macOS, reuse Core Animation for continuous motion (see
  [native_layers.rs](native/app/src/window/native_layers.rs)). Keep static content cached.
  Adding markers, loops, comments or queue indicators must not start a full-window redraw timer.
- Check every fallback. Distinguish temporary occlusion from rendering failure.
  Check overlapping tooltips as well as global overlays. Stop unnecessary timers when
  hidden, paused, idle or in error, and verify animation resumes when visible again.
  Preserve working GPUI fallbacks on platforms without native layers.
- Before claiming a performance fix, measure a local release build with an isolated
  library ([development guide](docs/development.md)). Compare the same track, window
  size and playback settings with the feature off and on. Let loading and animations
  settle, then sample process CPU and wakeups for at least 30 seconds per case where
  available. Compare against the previous build when reporting an improvement.
- Exercise relevant combinations, especially markers plus queue or meters, and open
  and dismiss a tooltip or dialog. Check paused and resumed playback. Report the
  measurements, sample duration and untested cases. Passing tests alone cannot verify CPU use.
