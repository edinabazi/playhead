# Releasing Playhead

Build native releases from `main` with [Native Release (GPUI)](../.github/workflows/gpui-release.yml).
Pushing a commit to `main` does not publish a version. The Electron line is archived on
[`legacy/electron-0.4`](https://github.com/edinabazi/playhead/tree/legacy/electron-0.4).

**Never push a `v1.*` tag.** The 0.4 updater can look for manifests as soon as a tag appears.
GitHub creates the tag when you publish the draft with all the files in place.

## Cutting a release

1. **Build and try it locally before running CI.** Follow [Development](development.md) to run
   Playhead against scratch data. From the repository root on Apple silicon, build a signed package
   with the Developer ID certificate in your login keychain. Signing preserves keychain access.

   ```sh
   cargo build --locked --release --manifest-path native/Cargo.toml -p playhead-app
   version=$(sed -n 's/^version = "\(.*\)"/\1/p' native/app/Cargo.toml | head -1)
   bash scripts/packaging/package-mac.sh --arch arm64 \
     --binary native/target/release/Playhead --version "$version" --out release/local --sign
   ```

   Test `release/local/Playhead-mac-arm64.dmg`. Use `--arch x64` on Intel Macs. Local signing
   and Apple notarization are separate steps. The release workflow performs both when configured.

2. **Prepare the version.** Update `native/app/Cargo.toml` and add a matching `## <version>`
   section to the top of [CHANGELOG.md](../CHANGELOG.md). The workflow uses that section for
   GitHub. The in-app What's New dialog reads `###` headings, bullets and blockquotes.
   Use a new version for every release, including betas.

   ```sh
   cd native
   cargo check --workspace
   cargo clippy --locked --workspace --all-targets -- -D warnings
   cargo test --locked --workspace
   cd ..
   ```

   Review `native/Cargo.lock`, rebuild the updated version locally, and get the tested commit
   onto `main` before starting the release workflow.

3. **Create a draft.** Run the workflow on the intended commit of `main`.

   ```sh
   gh workflow run gpui-release.yml --ref main -f publish_release=true
   ```

   Check that the run targets the expected commit. The workflow tests on Linux, builds both
   Mac architectures, Windows x64 and both Linux architectures, then uploads the packages and
   update manifests. The Windows job tests an in-place upgrade from 0.4.1.

4. **Review and publish.** Open the [draft on GitHub](https://github.com/edinabazi/playhead/releases).
   Check the version, target commit, notes, prerelease flag and all files. Verify the manifest
   checksums and macOS signatures and notarization. Publish only when everything is ready.
   Check the public release, tag and updater feeds afterward. For stable versions also check
   [Homebrew](../.github/workflows/homebrew.yml), which updates the cask on publication.

## Packages and update manifests

| Platform | Packages | Stable manifest |
| --- | --- | --- |
| macOS arm64 and x64 | Signed and notarized ZIP and DMG for each architecture | `latest-mac.yml` |
| Windows x64 | NSIS installer and portable ZIP | `latest.yml` |
| Linux x86_64 and aarch64 | AppImage (with a `.zsync` for AppImageUpdate), Debian package and tarball for each architecture | `latest-linux.yml` |

A full stable draft has 12 packages, two `.zsync` files, three manifests, `SHA256SUMS` and
`SHA256SUMS.minisig`. A prerelease such as `1.1.0-beta.1`
also includes channel copies (`beta-mac.yml`, `beta.yml`, `beta-linux.yml`). Keep the filenames,
the Windows installer identity and the Linux x86_64 entries first in the Linux manifest for
0.4 updater compatibility. The [manifest generator](../scripts/packaging/generate-manifest.mjs)
uses only Node.js built-ins.

`SHA256SUMS` lists every other file on the release except its own signature. Mandara checks the Linux tarballs against it
before installing Playhead, so keep its name and format. To check downloaded files, run this in
their folder.

```sh
sha256sum --check --ignore-missing SHA256SUMS
```

`SHA256SUMS.minisig` is that list's [minisign](https://jedisct1.github.io/minisign/) signature. It
shows the list came from Playhead's release workflow and names the version it belongs to. Check it
with [Playhead's public key](../scripts/packaging/minisign.pub).

```sh
minisign -V -p minisign.pub -m SHA256SUMS -x SHA256SUMS.minisig
```

## Test builds

```sh
gh workflow run gpui-release.yml --ref main -f publish_release=false
```

This leaves the files under the run's Artifacts. Add `-f platforms=mac`, `windows`, `linux`
or a comma-separated list for a subset. Use a new version for release drafts. Running with
publishing enabled for an existing release can move its tag and overwrite packages.

## GitHub configuration

- GitHub supplies `GITHUB_TOKEN`. The workflow needs write access to repository contents to create drafts.
- Set `MACOS_CERTIFICATE` to the base64-encoded Developer ID Application certificate and private key
  exported as a password-protected `.p12` from Keychain Access. Store its password in
  `MACOS_CERTIFICATE_PASSWORD`.
- Set `APPLE_ID`, `APPLE_APP_SPECIFIC_PASSWORD` and `APPLE_TEAM_ID` for Apple notarization and stapling.
- Set `MINISIGN_SECRET_KEY` to the contents of the minisign secret key file and `MINISIGN_PASSWORD`
  to its password. Publishing stops without them, or if they don't match
  `scripts/packaging/minisign.pub`. Create the key with `minisign -G -E`: without `-E`, minisign 2
  makes a newer kind that 0.12 and earlier can't check. Keep a backup, because a new key has to
  reach everyone who checks the signature.
- Set `HOMEBREW_TAP_DEPLOY_KEY` to the private half of a write deploy key for `edinabazi/homebrew-tap`.
- Set the `PLAYHEAD_INTEGRATIONS_BROKER_URL` variable for the [integrations broker](integrations-broker.md).
  Last.fm and SoundCloud provider secrets stay on the Worker.
- The optional `POSTHOG_PROJECT_API_KEY` secret and `POSTHOG_HOST` variable configure
  [usage events](tracking.md). Builds without a key skip event delivery.

The macOS and Windows jobs default to paid Avrea runners. To use GitHub-hosted runners instead,
set the repository variables `MAC_RUNNER` to `macos-latest` and `WIN_RUNNER` to `windows-latest`.
Linux jobs run on GitHub-hosted runners.
