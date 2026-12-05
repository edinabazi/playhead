//! Window-wide keys (`use-player-keyboard-shortcuts.ts`) as GPUI actions bound in the app's key
//! context, so text fields (context `Input`) keep their own keys.

use gpui_kit::{actions, App, Context, KeyBinding, Window};

use super::PlayheadApp;
use crate::primary_key;

actions!(
    playhead,
    [
        TogglePlayback,
        SeekBack,
        SeekForward,
        SeekBackLong,
        SeekForwardLong,
        VolumeUp,
        VolumeDown,
        VolumeUpLong,
        VolumeDownLong,
        PreviousRow,
        NextRow,
        PreviousRowFast,
        NextRowFast,
        PlaySelected,
        ToggleSelectedFavorite,
        AddMarker,
        RevealPlaying,
        ToggleQueue,
        OpenSearch,
        OpenSettings,
        CloseLyrics,
    ]
);

pub const CONTEXT: &str = "PlayheadApp";

pub fn bind(cx: &mut App) {
    let when = Some("PlayheadApp && !Dialog && !Input");
    cx.bind_keys([
        KeyBinding::new("space", TogglePlayback, when),
        KeyBinding::new("left", SeekBack, when),
        KeyBinding::new("right", SeekForward, when),
        KeyBinding::new("shift-left", SeekBackLong, when),
        KeyBinding::new("shift-right", SeekForwardLong, when),
        KeyBinding::new(primary_key!("up"), VolumeUp, when),
        KeyBinding::new(primary_key!("down"), VolumeDown, when),
        KeyBinding::new(primary_key!("shift-up"), VolumeUpLong, when),
        KeyBinding::new(primary_key!("shift-down"), VolumeDownLong, when),
        KeyBinding::new("up", PreviousRow, when),
        KeyBinding::new("down", NextRow, when),
        KeyBinding::new("shift-up", PreviousRowFast, when),
        KeyBinding::new("shift-down", NextRowFast, when),
        KeyBinding::new("enter", PlaySelected, when),
        KeyBinding::new("l", ToggleSelectedFavorite, when),
        KeyBinding::new("m", AddMarker, when),
        KeyBinding::new(primary_key!("j"), RevealPlaying, when),
        KeyBinding::new(primary_key!("l"), ToggleQueue, when),
        KeyBinding::new(primary_key!("k"), OpenSearch, Some(CONTEXT)),
        KeyBinding::new(primary_key!("f"), OpenSearch, Some(CONTEXT)),
        KeyBinding::new(primary_key!(","), OpenSettings, Some(CONTEXT)),
        KeyBinding::new("escape", CloseLyrics, when),
    ]);
}

impl PlayheadApp {
    fn seek(&mut self, steps: f64, cx: &mut Context<Self>) {
        let Ok(views) = &self.views else { return };
        let step = views
            .library
            .read(cx)
            .shell()
            .settings
            .playback
            .seek_step_seconds;
        views
            .playback
            .update(cx, |playback, cx| playback.seek_by(step * steps, cx));
    }

    fn volume(&mut self, steps: f64, cx: &mut Context<Self>) {
        let Ok(views) = &self.views else { return };
        let step = views
            .library
            .read(cx)
            .shell()
            .settings
            .playback
            .volume_step_percent
            / 100.0;
        views.playback.update(cx, |playback, cx| {
            playback.change_volume_by(step * steps, cx)
        });
    }

    fn move_selection(&mut self, delta: isize, cx: &mut Context<Self>) {
        let Ok(views) = &self.views else { return };
        if views.lyrics.read(cx).is_open() {
            views
                .lyrics_panel
                .update(cx, |panel, cx| panel.step_line(delta, cx));
            return;
        }
        let playing = views
            .playback
            .read(cx)
            .track()
            .map(|track| track.id.clone());
        views
            .tracks
            .update(cx, |tracks, cx| tracks.move_selection(delta, playing.as_deref(), cx));
    }

    fn play_selected(&mut self, cx: &mut Context<Self>) {
        let Ok(views) = &self.views else { return };
        let (list, selected) = views
            .tracks
            .update(cx, |tracks, cx| tracks.ids_and_selection(cx));
        if let Some(id) = selected {
            views
                .playback
                .update(cx, |playback, cx| playback.play_from_list(&id, list, cx));
        }
    }

    fn favorite_selected(&mut self, cx: &mut Context<Self>) {
        let Ok(views) = &self.views else { return };
        let (_, selected) = views
            .tracks
            .update(cx, |tracks, cx| tracks.ids_and_selection(cx));
        if let Some(id) = selected {
            views.library.update(cx, |library, cx| {
                library.update(cx, |shell| {
                    playhead_model::actions::toggle_favorite(shell, &id)
                })
            });
        }
    }

    fn reveal_playing(&mut self, cx: &mut Context<Self>) {
        let Ok(views) = &self.views else { return };
        let id = views
            .playback
            .read(cx)
            .track()
            .map(|track| track.id.clone());
        if let Some(id) = id {
            views
                .tracks
                .update(cx, |tracks, cx| tracks.reveal(&id, true, cx));
        }
    }

    /// Hooks every action up on the root element.
    pub(super) fn on_shortcuts(
        &self,
        root: gpui_kit::Stateful<gpui_kit::Div>,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Stateful<gpui_kit::Div> {
        use gpui_kit::InteractiveElement;
        root.key_context(CONTEXT)
            .on_action(cx.listener(|this, _: &TogglePlayback, _, cx| {
                if let Ok(views) = &this.views {
                    views
                        .playback
                        .update(cx, |playback, cx| playback.toggle(cx));
                }
            }))
            .on_action(cx.listener(|this, _: &SeekBack, _, cx| this.seek(-1.0, cx)))
            .on_action(cx.listener(|this, _: &SeekForward, _, cx| this.seek(1.0, cx)))
            .on_action(cx.listener(|this, _: &SeekBackLong, _, cx| this.seek(-2.0, cx)))
            .on_action(cx.listener(|this, _: &SeekForwardLong, _, cx| this.seek(2.0, cx)))
            .on_action(cx.listener(|this, _: &VolumeUp, _, cx| this.volume(1.0, cx)))
            .on_action(cx.listener(|this, _: &VolumeDown, _, cx| this.volume(-1.0, cx)))
            .on_action(cx.listener(|this, _: &VolumeUpLong, _, cx| this.volume(2.0, cx)))
            .on_action(cx.listener(|this, _: &VolumeDownLong, _, cx| this.volume(-2.0, cx)))
            .on_action(cx.listener(|this, _: &PreviousRow, _, cx| this.move_selection(-1, cx)))
            .on_action(cx.listener(|this, _: &NextRow, _, cx| this.move_selection(1, cx)))
            .on_action(cx.listener(|this, _: &PreviousRowFast, _, cx| this.move_selection(-10, cx)))
            .on_action(cx.listener(|this, _: &NextRowFast, _, cx| this.move_selection(10, cx)))
            .on_action(cx.listener(|this, _: &PlaySelected, _, cx| this.play_selected(cx)))
            .on_action(
                cx.listener(|this, _: &ToggleSelectedFavorite, _, cx| this.favorite_selected(cx)),
            )
            .on_action(cx.listener(|this, _: &AddMarker, _, cx| {
                if let Ok(views) = &this.views {
                    views
                        .playback
                        .update(cx, |playback, cx| playback.add_marker(cx));
                }
            }))
            .on_action(cx.listener(|this, _: &RevealPlaying, _, cx| this.reveal_playing(cx)))
            .on_action(cx.listener(|this, _: &ToggleQueue, _, cx| {
                if let Ok(views) = &this.views {
                    views
                        .playback
                        .update(cx, |playback, cx| playback.toggle_queue_panel(cx));
                }
            }))
            // Search and Settings arrive with M4.
            .on_action(cx.listener(|this, _: &OpenSearch, window, cx| this.open_search(window, cx)))
            .on_action(
                cx.listener(|this, _: &OpenSettings, window, cx| this.open_settings(window, cx)),
            )
            .on_action(cx.listener(|this, _: &CloseLyrics, _, cx| {
                if !this.dialogs.is_empty() {
                    return;
                }
                if let Ok(views) = &this.views {
                    if views.lyrics.read(cx).is_open() {
                        views.lyrics.update(cx, |lyrics, cx| lyrics.toggle(cx));
                    }
                }
            }))
    }
}

pub fn focus_root(window: &mut Window, handle: &gpui_kit::FocusHandle, cx: &mut App) {
    window.focus(handle, cx);
}
