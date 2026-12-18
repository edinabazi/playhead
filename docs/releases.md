# Release Setup

## Playhead 1.0 (native, `gpui-rewrite`)

1.0 builds come from `.github/workflows/gpui-release.yml`. **Never push a `v1.*` tag yourself.**
0.4's updater (with beta updates on) takes the newest tag in the repository's release feed as soon
as it exists and asks it for `beta-mac.yml`; a tag pushed before its release is published makes
beta updates fail silently for every 0.4 user until it is. The workflow therefore creates no tag:
the draft release names its tag and commit, and GitHub creates the tag when you publish the draft.

### Cutting a release

1. **Get it working locally first.** Build and try the change on your own machine before using CI
   (a local release build takes under a minute; CI takes 20+):

   ```bash
   cd native && cargo build --release -p playhead-app
   cd .. && bash scripts/packaging/package-mac.sh --arch arm64 \
     --binary native/target/release/Playhead --version <version> --out release/local --sign
   ```

   `--sign` uses the Developer ID certificate in the login keychain, so the build keeps keychain
   access (the SoundCloud login, for one). The result is `release/local/Playhead-mac-arm64.dmg`.
2. **Bump the version** in `native/app/Cargo.toml` (`1.0.0-beta.N`), let `Cargo.lock` follow, and
   add a `## <version>` section at the top of `CHANGELOG.md`. That section becomes the release notes.
   Run `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` in
   `native/`, then commit and push to `gpui-rewrite`.
3. **Start the release build:**

   ```bash
   gh workflow run gpui-release.yml --ref gpui-rewrite -f publish_release=true
   ```

   The version defaults to `native/app/Cargo.toml`. It builds macOS (arm64 + x64, signed and
   notarized), Windows and Linux (x86_64 + aarch64), then creates a **draft** prerelease with every
   file and the update manifests (`beta-mac.yml`, `beta.yml`, `beta-linux.yml` for betas).
4. **Review the draft** on GitHub (notes, files), then **publish** it. Publishing creates the tag;
   from that moment 0.4.1 users with beta updates on and earlier 1.0 betas are offered the update.
   Homebrew skips prereleases, and `releases/latest` keeps pointing at the newest stable release.

### Other runs

- **Test build without a release:** leave `publish_release` off; the files are on the run page
  under Artifacts. Give it a version between releases (e.g. `-f version=1.0.0-beta.2.1`) so the
  updater still offers the next real one.
- **Some platforms only:** `-f platforms=mac` (or `windows`, `linux`, comma-separated). With
  `publish_release`, only those platforms' files on the draft are replaced.
- **Rebuilding a published release** moves its existing tag to the commit that was built.

### Runners

The macOS and Windows jobs run on Avrea (`avrea-macos-latest-8-vcpu` and
`avrea-windows-2025-8-vcpu`, billed per minute; the Avrea GitHub app must stay installed on the
repository). Set the repository variables `MAC_RUNNER` to `macos-latest` or `WIN_RUNNER` to
`windows-latest` to build on GitHub's free runners instead. Everything else runs on GitHub's
runners, free for this public repository. Caches are kept per branch, so the first run on a new
ref is slow.

## Playhead 0.4 (Electron, `main`)

Playhead builds GitHub Releases from `main` when `package.json` contains a version that does not
already have a matching Git tag.

### Version Flow

1. Update `package.json` and `package-lock.json` to the next version, add a matching `## <version>`
   entry to `CHANGELOG.md`, and update the in-app notes in `update-messages.tsx`.
2. Merge or push that change to `main`.
3. GitHub Actions runs lint, tests, typecheck, and macOS, Windows, and Linux builds.
4. The workflow creates a draft GitHub Release tagged `v<version>`, using that version's changelog
   entry as its release notes. Rebuilding an existing tag keeps its published notes.
5. Review the draft release notes and assets, then publish it.

Published releases are required for in-app updates. Installed apps check the GitHub release feed,
download newer versions in the background, and show an **Update** button when the update is ready to
install.

### Assets

- macOS Apple Silicon: `Playhead-mac-arm64.dmg` and `Playhead-mac-arm64.zip`
- macOS Intel: `Playhead-mac-x64.dmg` and `Playhead-mac-x64.zip`
- Windows Intel/AMD: `Playhead-win-x64.exe` and `Playhead-win-x64.zip`
- Linux Intel/AMD: `Playhead-linux-x86_64.AppImage`, `Playhead-linux-amd64.deb`, and
  `Playhead-linux-x64.tar.gz`

macOS release builds are signed and notarized when the required Apple Developer secrets are present
in GitHub Actions.
Windows and Linux builds are currently unsigned.

The updater is disabled in development and only runs from packaged apps. To test the full flow, build
and install an older packaged version, publish a newer GitHub Release, then launch the older app and
wait for the **Update** button.

### GitHub Configuration

- `GITHUB_TOKEN`: provided automatically by GitHub Actions.
- `MACOS_CERTIFICATE`: base64-encoded `.p12` export of the Developer ID Application certificate.
- `MACOS_CERTIFICATE_PASSWORD`: password used when exporting the `.p12` certificate.
- `APPLE_ID`: Apple Developer account email used for notarization.
- `APPLE_APP_SPECIFIC_PASSWORD`: app-specific password for the Apple ID.
- `APPLE_TEAM_ID`: Apple Developer Team ID.
- `POSTHOG_PROJECT_API_KEY`: optional. This is baked into the main-process bundle during CI builds.
  If it is missing, release builds still work and in-app telemetry cannot send events.
- `POSTHOG_HOST`: optional repository variable. Defaults to `https://eu.i.posthog.com`.
- `HOMEBREW_TAP_DEPLOY_KEY`: private half of a write deploy key on `edinabazi/homebrew-tap`. Publishing a
  release runs `.github/workflows/homebrew.yml`, which points `Casks/playhead.rb` at the new version.
- `PLAYHEAD_INTEGRATIONS_BROKER_URL`: repository variable for the secure Last.fm/SoundCloud broker.
  Production builds must use this URL instead of bundling provider secrets.

Do not inject Last.fm or SoundCloud provider secrets into release builds. `LASTFM_SHARED_SECRET` and
`SOUNDCLOUD_CLIENT_SECRET` live on the integrations broker only; see
[`docs/integrations-broker.md`](integrations-broker.md).

### macOS Signing Secrets

Export the signing certificate from Keychain Access:

1. Open Keychain Access.
2. Select `login` -> `My Certificates`.
3. Expand `Developer ID Application: HEJ NONA DOOEL (8B6VFDJHA2)` and confirm it contains a private
   key.
4. Right-click the certificate row and choose `Export`.
5. Save it as `developer-id-application.p12`.
6. Set a strong export password. Use that same value for `MACOS_CERTIFICATE_PASSWORD`.

Encode the `.p12` for GitHub:

```bash
base64 -i developer-id-application.p12 | pbcopy
```

Add the copied value as the `MACOS_CERTIFICATE` repository secret.

The workflow also signs, notarizes, and staples generated `.dmg` files after packaging. This lets
Gatekeeper verify both the app bundle and the downloadable disk image.

Stable download URLs:

```text
https://github.com/edinabazi/playhead/releases/latest/download/Playhead-mac-arm64.dmg
https://github.com/edinabazi/playhead/releases/latest/download/Playhead-mac-x64.dmg
https://github.com/edinabazi/playhead/releases/latest/download/Playhead-win-x64.exe
https://github.com/edinabazi/playhead/releases/latest/download/Playhead-linux-x86_64.AppImage
https://github.com/edinabazi/playhead/releases/latest/download/Playhead-linux-amd64.deb
```

### Local Builds

```bash
npm run dist
npm run dist:mac
npm run dist:win
npm run dist:linux
```

Run the command on macOS for the most reliable local package.
