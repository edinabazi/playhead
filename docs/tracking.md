# Tracking Plan

Playhead telemetry is opt-out for official builds and can be turned off in Privacy settings. It only
sends anonymous product events when:

1. Settings -> General -> Share anonymous usage is enabled.
2. `POSTHOG_PROJECT_API_KEY` is configured (baked in at build time in CI, or set via env).

The app runs normally without any PostHog environment variables. Missing telemetry configuration
only disables event delivery.

The app must not send file paths, track names, artist names, album names, artwork, search queries,
server URLs, usernames, audio device names, library contents, or any other metadata that can
identify a user or their local collection.

## Bundled copies

Copies that come with something else, such as the Mandara desktop, are opt-in. Whatever starts
Playhead sets `PLAYHEAD_BUNDLED=1`. On the first launch with it, sharing is turned off and saved
before anything is sent, so it stays off when Playhead is later started without the variable.
Settings already saved by an earlier Playhead on that computer are left as they are.

Importing a library backup never turns sharing on.

## Events

Every event automatically includes `app_version` and `platform` (`darwin`, `win32`, `linux`).

### Lifecycle & Setup

| Event                   | Trigger                             | Properties |
| ----------------------- | ----------------------------------- | ---------- |
| `app_installed`         | First app launch                    | `first_version` |
| `app_opened`            | App starts (~1.5 s after launch)    | `library_mode`, `theme`, `track_count_bucket`, `folder_count`, `has_playlists`, `has_smart_playlists`, `has_tags`, `has_network_sources`, `lastfm_connected`, `soundcloud_connected`, `discord_enabled`, `equalizer_enabled`, `normalize_volume`, `exclusive_mode`, `crossfeed_enabled`, `crossfade_enabled`, `menu_bar_icon`, `keep_playing_on_close`, `lyrics_enabled`, `level_meters_enabled` |
| `onboarding_completed`  | User finishes or skips onboarding   | none |
| `telemetry_enabled`     | User re-enables telemetry           | none |
| `settings_opened`       | User opens Settings                 | none |
| `update_checked`        | User checks for updates             | `available` |

### Playback & Audio Features

| Event                   | Trigger                                  | Properties |
| ----------------------- | ---------------------------------------- | ---------- |
| `track_loaded`          | Track loads into the player              | `autoplay`, `has_duration`, `source` (`local`/`soundcloud`/`network`), `audio_format` |
| `mini_player_toggled`   | User enters or exits mini player         | `open` |
| `sound_panel_toggled`   | User opens or closes the Sound card      | `open` |
| `signal_path_opened`    | User inspects the audio signal path      | none |
| `lyrics_toggled`        | User opens the Lyrics panel              | `open` |
| `queue_panel_toggled`   | User opens or closes the Queue sidebar   | `open` |
| `sleep_timer_set`       | User sets or clears the sleep timer      | `kind` (`minutes`/`end_of_track`/`off`) |
| `cast_started`          | User starts AirPlay or DLNA casting      | `kind` (`airplay`/`dlna`) |
| `output_device_changed` | User changes hardware output device      | `custom_device` (bool; never device name) |
| `playback_loop_set`     | User draws an A/B loop on the waveform   | none |
| `marker_added`          | User adds a waveform marker or hot cue   | `kind` (`marker`/`hot_cue`) |
| `harmonic_match_cycled` | User cycles DJ harmonic/BPM match mode   | `mode` (`off`/`highlight`/`filter`) |

### Discovery, Library & Organization

| Event                    | Trigger                               | Properties |
| ------------------------ | ------------------------------------- | ---------- |
| `folder_added`           | User adds a local music folder        | `track_count` |
| `network_source_added`   | User adds a network music source      | `kind` (`subsonic`/`jellyfin`/`webdav`/`smb`/`direct_url`) |
| `search_opened`          | User opens ⌘K search                  | none |
| `search_picked`          | User picks a search result            | `mode` (`all`/`scope`/`soundcloud`), `kind` (`track`/`artist`/`album`) |
| `track_favorited`        | Track is loved                        | none |
| `track_unfavorited`      | Track is unloved                      | none |
| `playlist_created`       | Local playlist is created             | `from_track`, `track_count` |
| `smart_playlist_created` | Smart playlist is created             | `rule_count` |
| `tag_created`            | Tag is created                        | none |
| `playlist_imported`      | Playlist file is imported             | `format`, `playlists`, `tracks`, `unmatched_tracks` |
| `playlist_exported`      | Playlist file is exported             | `format`, `tracks`, `skipped_tracks` |
| `metadata_saved`         | Metadata editor saves tags            | `track_count` |
| `health_tool_opened`     | Library health / audio tool opened    | `tool` (`duplicates`/`lossless_check`/`missing_files`/`spectrogram`) |
| `backup_exported`        | Library backup JSON exported          | none |
| `backup_imported`        | Library backup JSON imported          | none |

### Integrations

| Event                         | Trigger                             | Properties |
| ----------------------------- | ----------------------------------- | ---------- |
| `integration_connected`       | User connects Last.fm or SoundCloud | `provider` (`lastfm`/`soundcloud`) |
| `integration_disconnected`    | User disconnects an integration     | `provider` (`lastfm`/`soundcloud`) |
| `soundcloud_station_started`  | Related-tracks station starts       | `auto` (bool) |
| `soundcloud_comment_posted`   | User posts a waveform comment       | none |
| `soundcloud_playlist_created` | User creates a SoundCloud playlist  | `track_count` |

## Recommended Dashboard Metrics

- **Retention & active users**: unique `distinct_id` with `app_opened` (DAU/WAU/MAU, 1/7/30-day retention).
- **Feature adoption (passive)**: break down `app_opened` by `library_mode`, `theme`, `track_count_bucket`, `equalizer_enabled`, `exclusive_mode`, `crossfeed_enabled`, `lastfm_connected`, `soundcloud_connected`, `has_network_sources`.
- **Feature engagement (active)**: weekly active users triggering `sound_panel_toggled`, `mini_player_toggled`, `lyrics_toggled`, `cast_started`, `harmonic_match_cycled`, `health_tool_opened`, `search_picked`, `marker_added`, `playback_loop_set`.
- **Audio format & source mix**: break down `track_loaded` by `source` and `audio_format`.

## PostHog Setup

Use Product Analytics for app usage events. Add `POSTHOG_PROJECT_API_KEY` as a GitHub Actions
secret, and optionally set `POSTHOG_HOST` as a repository variable. The EU cloud default is
`https://eu.i.posthog.com`.
