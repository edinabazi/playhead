//! Playlist files: importing one through the open dialog and exporting one through the save
//! dialog (`importPlaylist` and `exportPlaylist` in `App.tsx`, `library-ipc.ts`).

use std::path::PathBuf;

use gpui_kit::{Context, PathPromptOptions, Window};
use playhead_core::library::TrackQuery;
use playhead_model::actions::Tone;
use playhead_model::paths::documents_dir;
use playhead_model::playlist_format::PlaylistFormat;
use playhead_model::playlist_io::{build_export, export_file_name, import_playlists, parse_import};

use super::PlayheadApp;

impl PlayheadApp {
    fn playlist_toast(&self, text: String, tone: Tone, cx: &mut Context<Self>) {
        let Ok(views) = &self.views else { return };
        views
            .toasts
            .update(cx, |toasts, cx| toasts.message(text, tone, cx));
    }

    pub(super) fn import_playlist(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let read_path = path.clone();
            let bytes = cx
                .background_executor()
                .spawn(async move { std::fs::read(read_path) })
                .await;
            let _ = this.update(cx, |this, cx| this.finish_import(path, bytes, cx));
        })
        .detach();
    }

    fn finish_import(
        &mut self,
        path: PathBuf,
        bytes: std::io::Result<Vec<u8>>,
        cx: &mut Context<Self>,
    ) {
        let Ok(views) = &self.views else { return };
        let parsed = match bytes {
            Ok(bytes) => parse_import(&path, &bytes).map_err(|error| error.to_string()),
            Err(error) => Err(format!("Failed to import playlist: {error}")),
        };
        let parsed = match parsed {
            Ok(parsed) => parsed,
            Err(message) => return self.playlist_toast(message, Tone::Error, cx),
        };
        let all = TrackQuery {
            source_type: "library-tracks".into(),
            limit: Some(100_000),
            skip_count: Some(true),
            ..TrackQuery::default()
        };
        let tracks = match views.library.read(cx).store().query_tracks(&all) {
            Ok(page) => page.tracks,
            Err(error) => {
                let text = format!("Failed to import playlist: {error}");
                return self.playlist_toast(text, Tone::Error, cx);
            }
        };
        views.library.update(cx, |library, cx| {
            library.update(cx, |shell| import_playlists(shell, &parsed, &tracks).0)
        });
    }

    pub(super) fn export_playlist(
        &mut self,
        playlist_id: String,
        format: PlaylistFormat,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Ok(views) = &self.views else { return };
        let library = views.library.read(cx);
        let Some(playlist) = library
            .shell()
            .playlists
            .iter()
            .find(|playlist| playlist.id == playlist_id)
            .cloned()
        else {
            return self.playlist_toast("Playlist not found.".into(), Tone::Error, cx);
        };
        let stored = library
            .store()
            .tracks_by_ids(&playlist.track_ids)
            .unwrap_or_default();
        // Keep the playlist's order; the store returns tracks in its own.
        let tracks: Vec<_> = playlist
            .track_ids
            .iter()
            .filter_map(|id| stored.iter().find(|track| &track.id == id))
            .collect();
        let markers = &library.shell().track_markers;
        let built = match build_export(&playlist, &tracks, format, markers) {
            Ok(built) => built,
            Err(error) => return self.playlist_toast(error.to_string(), Tone::Error, cx),
        };
        let name = export_file_name(&playlist.name, format);
        // rekordbox and Traktor exports start where Settings › DJ says, when that folder exists.
        let dj_folder = matches!(format, PlaylistFormat::Rekordbox | PlaylistFormat::Traktor)
            .then(|| library.shell().settings.dj.export_folder.clone())
            .flatten()
            .map(std::path::PathBuf::from)
            .filter(|folder| folder.is_dir());
        let start = dj_folder.unwrap_or_else(documents_dir);
        let target = cx.prompt_for_new_path(&start, Some(&name));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(target))) = target.await else {
                return;
            };
            let content = built.content.clone();
            let written = cx
                .background_executor()
                .spawn(async move { std::fs::write(target, content) })
                .await;
            let _ = this.update(cx, |this, cx| match written {
                Ok(()) => {
                    let skipped = if built.skipped > 0 {
                        format!(" {} unavailable skipped.", built.skipped)
                    } else {
                        String::new()
                    };
                    let text =
                        format!("{} exported as {}.{skipped}", playlist.name, format.label());
                    this.playlist_toast(text, Tone::Success, cx);
                }
                Err(error) => {
                    let text = format!("Failed to export playlist: {error}");
                    this.playlist_toast(text, Tone::Error, cx);
                }
            });
        })
        .detach();
    }
}
