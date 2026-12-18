# Developing Playhead

The desktop app builds with Cargo. Node.js is only needed for the optional integrations broker
and for generating release manifests.

## Prerequisites

Install stable Rust through [rustup](https://rustup.rs/) and the Clippy component
(`rustup component add clippy`). Use the checked-in `native/Cargo.lock`.

- **macOS** — Install the Xcode command line tools with `xcode-select --install`.
- **Windows** — Install Visual Studio Build Tools with Desktop development with C++, the Windows SDK and the MSVC Rust toolchain.
- **Linux** — Install a C/C++ toolchain and development libraries for audio, graphics and input. On Ubuntu 22.04, use the packages below.

```sh
sudo apt-get update
sudo apt-get install -y build-essential clang cmake pkg-config libssl-dev \
  libasound2-dev libx11-dev libxcb1-dev libxkbcommon-dev libxkbcommon-x11-dev \
  libwayland-dev libvulkan-dev libfontconfig1-dev
```

## Run with an isolated library

Quit any running instance first. From the repository root, give the app its own data directory.

```sh
export PLAYHEAD_USER_DATA_DIR="$(mktemp -d)"
cargo run --locked --manifest-path native/Cargo.toml -p playhead-app
```

On Windows, set the variable in PowerShell before running Cargo.

```powershell
$env:PLAYHEAD_USER_DATA_DIR = Join-Path ([System.IO.Path]::GetTempPath()) ([guid]::NewGuid().ToString())
New-Item -ItemType Directory -Path $env:PLAYHEAD_USER_DATA_DIR
cargo run --locked --manifest-path native/Cargo.toml -p playhead-app
```

The data directory contains the SQLite database, preferences and caches. It does **not** copy
the audio files. Use copies of tracks when testing metadata edits, cue imports or moving files
to the Trash. Unset the variable or open a fresh shell to return to the default library.

## Check a change

Run these commands from `native/`.

```sh
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
cargo build --locked --release -p playhead-app
```

For a full regression run, set `PLAYHEAD_TEST_DATA_DIR` to a **copy** of a 0.4 data folder
containing `library.sqlite`. The referenced music folders must still be readable. This enables
the database round-trip and rescan checks in `model/tests/electron_rows.rs`. The other tests use
fixtures or temporary directories. The following command also runs the ignored audio benchmarks.

```sh
cargo test --locked --workspace --no-fail-fast -- --include-ignored
```

For UI changes, launch the app against scratch data. Check the affected controls, keyboard paths
and saved state after relaunch. For packaging, follow the [release guide](releases.md).

## Code layout

| Crate | Responsibility |
| --- | --- |
| [playhead-core](../native/core/src) | Decoding, playback, DSP, analysis, scanning, tag I/O, the SQLite database and the updater |
| [playhead-model](../native/model/src) | Typed records, library and queue actions, settings, import/export and migration |
| [playhead-app](../native/app/src) | GPUI views, stores, theme, widgets and OS integration |

Keep window-independent logic and its tests in the model or core. Views render state and dispatch
actions. Stores coordinate background work and notify the views that need to redraw. Use the
shared theme for colors, type, spacing and motion. Respect Reduce Motion and native window chrome.

Compatibility tests still exercise the on-disk formats used by 0.4. Historical references to
TypeScript components in the Rust comments refer to the
[archived desktop source](https://github.com/edinabazi/playhead/tree/legacy/electron-0.4/src).

The [broker](../workers/integrations-broker) runs independently of the desktop app.
Keep credentials out of the app bundle. See [broker setup](integrations-broker.md) and the
[telemetry event list](tracking.md).
