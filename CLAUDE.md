# Playhead

- `gpui-rewrite` is Playhead 1.0, a native Rust + GPUI app in `native/`; `main` is the Electron 0.4 line.
- Releases: follow [`docs/releases.md`](docs/releases.md). Never push a `v1.*` tag: releases start with
  `gh workflow run gpui-release.yml --ref gpui-rewrite -f publish_release=true`, and the tag is created
  when the draft release is published.
- Try changes with a local build before running CI (`docs/releases.md` → Cutting a release, step 1).
