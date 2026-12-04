//! The Playback, Appearance and Integrations panes (`PlaybackSettingsPane.tsx`,
//! `AppearanceSettingsPane.tsx`, `IntegrationsSettingsPane.tsx`).

use gpui_kit::{
    div, prelude::*, px, AnyElement, AppContext, Context, DragMoveEvent, FontWeight, IntoElement,
    ParentElement, Pixels, Render, Styled, Window,
};
use playhead_model::actions::Change;
use playhead_model::settings::{
    footer_status, SEEK_STEPS, TRANSPARENCY_RANGE, VOLUME_STEPS, WINDOW_CORNERS,
};
use playhead_model::shell::ShellKey;

use super::controls::{card, footer, option_card, pane_body, switch_card, title_block};
use super::dialog::SettingsDialog;
use crate::theme;

pub fn playback(this: &SettingsDialog, cx: &mut Context<SettingsDialog>) -> AnyElement {
    let playback = &this.draft.playback;
    let changed = this.draft.playback_changed(this.saved(cx));
    let entity = cx.entity();
    let set = move |edit: fn(&mut playhead_model::settings::PlaybackSettings, f64)| {
        let entity = entity.clone();
        move |value: f64, _: &mut Window, cx: &mut gpui_kit::App| {
            entity.update(cx, |this, cx| {
                this.edit(cx, |draft| edit(&mut draft.playback, value))
            });
        }
    };
    let toggle = |field: fn(&mut playhead_model::settings::PlaybackSettings) -> &mut bool| {
        let entity = cx.entity();
        move |checked: &bool, _: &mut Window, cx: &mut gpui_kit::App| {
            let checked = *checked;
            entity.update(cx, |this, cx| {
                this.edit(cx, |draft| *field(&mut draft.playback) = checked)
            });
        }
    };
    let cards = vec![
        option_card(
            "seek-step",
            "Seek step",
            "Choose how far left and right arrows jump.",
            &SEEK_STEPS,
            playback.seek_step_seconds,
            set(|playback, value| playback.seek_step_seconds = value),
        )
        .into_any_element(),
        option_card(
            "volume-step",
            "Volume step",
            "Choose how much up and down arrows change volume.",
            &VOLUME_STEPS,
            playback.volume_step_percent,
            set(|playback, value| playback.volume_step_percent = value),
        )
        .into_any_element(),
        switch_card(
            "normalize-volume",
            "Normalize volume",
            "Keep perceived loudness more consistent when switching between tracks.",
            playback.normalize_volume,
            toggle(|playback| &mut playback.normalize_volume),
        )
        .into_any_element(),
        switch_card(
            "remember-positions",
            "Remember playback position",
            "Resume tracks where you left off.",
            playback.remember_track_positions,
            toggle(|playback| &mut playback.remember_track_positions),
        )
        .into_any_element(),
        switch_card(
            "restore-session",
            "Restore last session",
            "Reopen the last track paused at its saved position.",
            playback.restore_last_session,
            toggle(|playback| &mut playback.restore_last_session),
        )
        .into_any_element(),
        switch_card(
            "skip-unavailable",
            "Skip unavailable tracks",
            "Try the next track when a file cannot be loaded.",
            playback.skip_unavailable_tracks,
            toggle(|playback| &mut playback.skip_unavailable_tracks),
        )
        .into_any_element(),
    ];
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .child(pane_body("playback-pane", cards, true))
        .child(footer(
            footer_status("Playback", changed),
            changed,
            Box::new(cx.listener(|this, _, _, cx| {
                let saved = this.saved(cx).clone();
                this.edit(cx, |draft| draft.reset_playback(&saved));
            })),
            Box::new(cx.listener(|this, _, window, cx| {
                this.save(|draft, settings| draft.apply_playback(settings), window, cx)
            })),
        ))
        .into_any_element()
}

/// What the transparency slider drags; it draws nothing.
#[derive(Clone)]
struct TransparencyDrag;

impl Render for TransparencyDrag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

fn transparency_at(x: Pixels, left: Pixels, width: Pixels) -> f64 {
    let (min, max) = TRANSPARENCY_RANGE;
    let fraction = (f32::from(x - left) / f32::from(width).max(1.0)).clamp(0.0, 1.0) as f64;
    (min + fraction * (max - min)).round()
}

impl SettingsDialog {
    fn set_transparency(&mut self, value: f64, window: &mut Window, cx: &mut Context<Self>) {
        self.previewing = true;
        self.draft.appearance.app_transparency = value;
        (self.hooks.preview_transparency)(Some(value), window, cx);
        cx.notify();
    }
}

fn transparency_slider(this: &SettingsDialog, cx: &mut Context<SettingsDialog>) -> AnyElement {
    let (min, max) = TRANSPARENCY_RANGE;
    let value = this.draft.appearance.app_transparency;
    let fraction = ((value - min) / (max - min)).clamp(0.0, 1.0) as f32;
    div()
        .id("transparency-slider")
        .relative()
        .mt(px(16.0))
        .h(px(36.0))
        .flex()
        .items_center()
        .cursor_ew_resize()
        .on_drag(TransparencyDrag, |_, _, _, cx| cx.new(|_| TransparencyDrag))
        .on_drag_move(cx.listener(
            |this, event: &DragMoveEvent<TransparencyDrag>, window, cx| {
                let value = transparency_at(
                    event.event.position.x,
                    event.bounds.left(),
                    event.bounds.size.width,
                );
                this.set_transparency(value, window, cx);
            },
        ))
        .child(
            div()
                .relative()
                .w_full()
                .h(px(18.0))
                .rounded_full()
                .border_1()
                .border_color(theme::white(0.14))
                .bg(theme::black(0.35))
                .child(
                    div()
                        .absolute()
                        .top(px(-2.0))
                        .left(gpui_kit::relative(fraction))
                        .ml(px(-16.0 * fraction))
                        .size(px(16.0))
                        .rounded_full()
                        .bg(gpui_kit::white())
                        .shadow_md(),
                ),
        )
        .when(this.previewing, |slider| {
            slider.child(
                div()
                    .absolute()
                    .top(px(-22.0))
                    .left(gpui_kit::relative(fraction))
                    .ml(px(-18.0))
                    .text_size(px(12.0))
                    .font_weight(FontWeight::MEDIUM)
                    .child(format!("{value}%")),
            )
        })
        .into_any_element()
}

pub fn appearance(
    this: &mut SettingsDialog,
    window: &mut Window,
    cx: &mut Context<SettingsDialog>,
) -> AnyElement {
    if this.previewing && !cx.has_active_drag() {
        this.previewing = false;
        (this.hooks.preview_transparency)(Some(this.draft.appearance.app_transparency), window, cx);
    }
    let previewing = this.previewing;
    let changed = this.draft.appearance_changed(this.saved(cx));
    let entity = cx.entity();
    let hide = |element: gpui_kit::Div| element.when(previewing, |e| e.opacity(0.0));
    let cards = vec![
        card()
            .when(previewing, |c| {
                c.bg(gpui_kit::transparent_black())
                    .border_color(gpui_kit::transparent_black())
            })
            .child(hide(title_block(
                "App transparency",
                "Adjust how much of the desktop shows through Playhead.",
            )))
            .child(transparency_slider(this, cx))
            .into_any_element(),
        hide(div().child(switch_card(
            "reduce-motion",
            "Reduce motion",
            "Simplify animation and transition effects.",
            this.draft.appearance.reduce_motion,
            {
                let entity = entity.clone();
                move |checked: &bool, _, cx| {
                    let checked = *checked;
                    entity.update(cx, |this, cx| {
                        this.edit(cx, |draft| draft.appearance.reduce_motion = checked)
                    });
                }
            },
        )))
        .into_any_element(),
        hide(div().child(option_card(
            "window-corners",
            "Window corners",
            "Choose how rounded the window corners are.",
            &WINDOW_CORNERS,
            this.draft.appearance.window_corner_radius,
            move |value, _, cx| {
                entity.update(cx, |this, cx| {
                    this.edit(cx, |draft| draft.appearance.window_corner_radius = value)
                });
            },
        )))
        .into_any_element(),
    ];
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .child(pane_body("appearance-pane", cards, true))
        .when(!previewing, |pane| {
            pane.child(footer(
                footer_status("Appearance", changed),
                changed,
                Box::new(cx.listener(|this, _, window, cx| {
                    let saved = this.saved(cx).clone();
                    this.edit(cx, |draft| draft.reset_appearance(&saved));
                    (this.hooks.preview_transparency)(None, window, cx);
                })),
                Box::new(cx.listener(|this, _, window, cx| {
                    (this.hooks.preview_transparency)(None, window, cx);
                    this.save(
                        |draft, settings| draft.apply_appearance(settings),
                        window,
                        cx,
                    )
                })),
            ))
        })
        .into_any_element()
}

/// Connection status and the switches that already exist in settings. Signing in to Last.fm
/// and SoundCloud arrives with the integrations milestone; these switches save at once, as in
/// Electron.
pub fn integrations(this: &SettingsDialog, cx: &mut Context<SettingsDialog>) -> AnyElement {
    let settings = this.saved(cx).clone();
    let library = this.library.clone();
    let save = move |edit: fn(&mut playhead_model::settings::AppSettings, bool)| {
        let library = library.clone();
        move |checked: &bool, _: &mut Window, cx: &mut gpui_kit::App| {
            let checked = *checked;
            library.update(cx, |library, cx| {
                library.update(cx, |shell| {
                    edit(&mut shell.settings, checked);
                    Change::keys(&[ShellKey::Settings])
                })
            });
        }
    };
    let service =
        |title: &'static str, status: &'static str| card().child(title_block(title, status));
    let cards = vec![
        service(
            "Last.fm",
            "Not connected. Connect your account to start syncing.",
        )
        .into_any_element(),
        switch_card(
            "lastfm-scrobble",
            "Scrobble plays",
            "Add completed plays to your listening history.",
            settings.lastfm.scrobbling_enabled,
            save(|settings, on| settings.lastfm.scrobbling_enabled = on),
        )
        .into_any_element(),
        switch_card(
            "discord",
            "Show in Discord",
            "Display the track you're playing as your Discord status while Discord is open.",
            settings.discord.enabled,
            save(|settings, on| settings.discord.enabled = on),
        )
        .into_any_element(),
        service(
            "SoundCloud",
            "Not connected. Stream your SoundCloud collections in Playhead.",
        )
        .into_any_element(),
        switch_card(
            "soundcloud-enabled",
            "Show SoundCloud in sidebar",
            "Enable browsing and playback from SoundCloud.",
            settings.soundcloud.enabled,
            save(|settings, on| settings.soundcloud.enabled = on),
        )
        .into_any_element(),
    ];
    pane_body("integrations-pane", cards, false)
}
