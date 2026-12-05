//! Window-wide keys (`use-player-keyboard-shortcuts.ts`) as GPUI actions bound in the app's key
//! context, so text fields (context `Input`) keep their own keys.

use gpui_kit::{actions, App, Context, KeyBinding, Window};

use playhead_model::phrase::{JUMP_BARS, LONG_JUMP_BARS};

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
        HotCue1,
        HotCue2,
        HotCue3,
        HotCue4,
        HotCue5,
        HotCue6,
        HotCue7,
        HotCue8,
        ClearHotCue1,
        ClearHotCue2,
        ClearHotCue3,
        ClearHotCue4,
        ClearHotCue5,
        ClearHotCue6,
        ClearHotCue7,
        ClearHotCue8,
        JumpBarsBack,
        JumpBarsForward,
        JumpBarsBackLong,
        JumpBarsForwardLong,
        ToggleBarLoop,
        HalveLoop,
        DoubleLoop,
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
        KeyBinding::new("1", HotCue1, when),
        KeyBinding::new("2", HotCue2, when),
        KeyBinding::new("3", HotCue3, when),
        KeyBinding::new("4", HotCue4, when),
        KeyBinding::new("5", HotCue5, when),
        KeyBinding::new("6", HotCue6, when),
        KeyBinding::new("7", HotCue7, when),
        KeyBinding::new("8", HotCue8, when),
        KeyBinding::new("alt-1", ClearHotCue1, when),
        KeyBinding::new("alt-2", ClearHotCue2, when),
        KeyBinding::new("alt-3", ClearHotCue3, when),
        KeyBinding::new("alt-4", ClearHotCue4, when),
        KeyBinding::new("alt-5", ClearHotCue5, when),
        KeyBinding::new("alt-6", ClearHotCue6, when),
        KeyBinding::new("alt-7", ClearHotCue7, when),
        KeyBinding::new("alt-8", ClearHotCue8, when),
        KeyBinding::new("[", JumpBarsBack, when),
        KeyBinding::new("]", JumpBarsForward, when),
        KeyBinding::new("alt-[", JumpBarsBackLong, when),
        KeyBinding::new("alt-]", JumpBarsForwardLong, when),
        KeyBinding::new("o", ToggleBarLoop, when),
        KeyBinding::new("-", HalveLoop, when),
        KeyBinding::new("=", DoubleLoop, when),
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
        views.tracks.update(cx, |tracks, cx| {
            tracks.move_selection(delta, playing.as_deref(), cx)
        });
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

    fn hot_cue(&mut self, slot: u8, cx: &mut Context<Self>) {
        if let Ok(views) = &self.views {
            views
                .playback
                .update(cx, |playback, cx| playback.trigger_hot_cue(slot, cx));
        }
    }

    fn clear_hot_cue(&mut self, slot: u8, cx: &mut Context<Self>) {
        if let Ok(views) = &self.views {
            views
                .playback
                .update(cx, |playback, cx| playback.clear_hot_cue(slot, cx));
        }
    }

    fn with_playback(
        &mut self,
        cx: &mut Context<Self>,
        change: impl FnOnce(
            &mut crate::stores::PlaybackStore,
            &mut Context<crate::stores::PlaybackStore>,
        ),
    ) {
        if let Ok(views) = &self.views {
            views.playback.update(cx, change);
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
            .on_action(cx.listener(|this, _: &HotCue1, _, cx| this.hot_cue(1, cx)))
            .on_action(cx.listener(|this, _: &HotCue2, _, cx| this.hot_cue(2, cx)))
            .on_action(cx.listener(|this, _: &HotCue3, _, cx| this.hot_cue(3, cx)))
            .on_action(cx.listener(|this, _: &HotCue4, _, cx| this.hot_cue(4, cx)))
            .on_action(cx.listener(|this, _: &HotCue5, _, cx| this.hot_cue(5, cx)))
            .on_action(cx.listener(|this, _: &HotCue6, _, cx| this.hot_cue(6, cx)))
            .on_action(cx.listener(|this, _: &HotCue7, _, cx| this.hot_cue(7, cx)))
            .on_action(cx.listener(|this, _: &HotCue8, _, cx| this.hot_cue(8, cx)))
            .on_action(cx.listener(|this, _: &ClearHotCue1, _, cx| this.clear_hot_cue(1, cx)))
            .on_action(cx.listener(|this, _: &ClearHotCue2, _, cx| this.clear_hot_cue(2, cx)))
            .on_action(cx.listener(|this, _: &ClearHotCue3, _, cx| this.clear_hot_cue(3, cx)))
            .on_action(cx.listener(|this, _: &ClearHotCue4, _, cx| this.clear_hot_cue(4, cx)))
            .on_action(cx.listener(|this, _: &ClearHotCue5, _, cx| this.clear_hot_cue(5, cx)))
            .on_action(cx.listener(|this, _: &ClearHotCue6, _, cx| this.clear_hot_cue(6, cx)))
            .on_action(cx.listener(|this, _: &ClearHotCue7, _, cx| this.clear_hot_cue(7, cx)))
            .on_action(cx.listener(|this, _: &ClearHotCue8, _, cx| this.clear_hot_cue(8, cx)))
            .on_action(cx.listener(|this, _: &JumpBarsBack, _, cx| {
                this.with_playback(cx, |playback, cx| playback.jump_bars(-JUMP_BARS, cx))
            }))
            .on_action(cx.listener(|this, _: &JumpBarsForward, _, cx| {
                this.with_playback(cx, |playback, cx| playback.jump_bars(JUMP_BARS, cx))
            }))
            .on_action(cx.listener(|this, _: &JumpBarsBackLong, _, cx| {
                this.with_playback(cx, |playback, cx| playback.jump_bars(-LONG_JUMP_BARS, cx))
            }))
            .on_action(cx.listener(|this, _: &JumpBarsForwardLong, _, cx| {
                this.with_playback(cx, |playback, cx| playback.jump_bars(LONG_JUMP_BARS, cx))
            }))
            .on_action(cx.listener(|this, _: &ToggleBarLoop, _, cx| {
                this.with_playback(cx, |playback, cx| playback.toggle_bar_loop(cx))
            }))
            .on_action(cx.listener(|this, _: &HalveLoop, _, cx| {
                this.with_playback(cx, |playback, cx| playback.resize_loop(0.5, cx))
            }))
            .on_action(cx.listener(|this, _: &DoubleLoop, _, cx| {
                this.with_playback(cx, |playback, cx| playback.resize_loop(2.0, cx))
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
