//! The Settings dialog: the categories and a search field on `frame` at the left, the active
//! pane (or the search results) on `ground` at the right. Every change saves as it is made.

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    canvas, deferred, div, prelude::*, px, AnyElement, App, Context, DismissEvent, Entity,
    EventEmitter, FocusHandle, Focusable, IntoElement, KeyDownEvent, MouseButton, ParentElement,
    Render, SharedString, Styled, Window,
};
use playhead_model::actions::Change;
use playhead_model::scan::ScanOptions;
use playhead_model::settings::{AdvancedAction, AppSettings, SettingsCategory};
use playhead_model::shell::ShellKey;
use playhead_model::source;

use super::panes::CareTool;
use super::{panes, rows, search};
use crate::features::dialogs::Accept;
use crate::platform::login_item::{self, LoginItem};
use crate::stores::{
    AnalysisQueue, HealthStore, IntegrationsStore, LibraryStore, PlaybackStore, UpdaterStore,
};
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::icon::Icon;
use crate::widgets::modal::CloseHandler;
use crate::widgets::pill::SelectionPill;
use crate::widgets::{dialog_motion, motion, surface, IconButton};

const WIDTH: f32 = 880.0;
const HEIGHT: f32 = 680.0;
/// A new pane rises this far as it fades in, this late.
const SWAP_RISE: f32 = 12.0;
const SWAP_DELAY: f64 = 0.1;

/// What the dialog asks the rest of the app to do.
#[derive(Clone)]
pub struct SettingsHooks {
    /// Shows the shell at a transparency while the slider moves; `None` ends the preview.
    pub preview_transparency: Accept<Option<f64>>,
    pub add_folder: CloseHandler,
    pub rescan: CloseHandler,
    pub remove_folder: Accept<String>,
    pub connect_listenbrainz: CloseHandler,
    pub add_network_source: CloseHandler,
    pub sync_network_source: Accept<String>,
    pub remove_network_source: Accept<String>,
    pub advanced: Accept<AdvancedAction>,
    /// Opens a Library health window (duplicates, missing files, the lossless check).
    pub care: Accept<CareTool>,
    /// Imports saved hot cues from a djay Pro `MediaLibrary.db` (or prompts if `None`).
    pub import_djay: Accept<Option<std::path::PathBuf>>,
}

/// The stores the panes read and change.
pub struct SettingsStores {
    pub library: Entity<LibraryStore>,
    pub integrations: Entity<IntegrationsStore>,
    pub updater: Entity<UpdaterStore>,
    pub playback: Entity<PlaybackStore>,
    pub health: Entity<HealthStore>,
    pub analysis: Entity<AnalysisQueue>,
}

pub struct SettingsDialog {
    pub(super) library: Entity<LibraryStore>,
    pub(super) integrations: Entity<IntegrationsStore>,
    pub(super) updater: Entity<UpdaterStore>,
    /// For Sound's output devices.
    pub(super) playback: Entity<PlaybackStore>,
    /// Library health's counts, and the analysis it can start.
    pub(super) health: Entity<HealthStore>,
    pub(super) analysis: Entity<AnalysisQueue>,
    pub(super) soundcloud_callback_input: Entity<InputState>,
    pub(super) marker_start_input: Entity<InputState>,
    pub(super) marker_end_input: Entity<InputState>,
    pub(super) query: Entity<InputState>,
    pub(super) category: SettingsCategory,
    pub(super) hooks: SettingsHooks,
    /// The transparency while its slider is held: previewed, saved when it is let go.
    pub(super) dragging_transparency: Option<f64>,
    pub(super) pill: SelectionPill,
    last_switch: Option<f64>,
    pub(super) instant_switch: bool,
    /// Triggers one-shot Core Animation fade-in on macOS when switching categories calmly.
    pane_fade_pending: Option<bool>,
    /// Cached djay Pro database detection so rendering the DJ pane never touches the filesystem.
    pub(super) djay_db_path: Option<std::path::PathBuf>,
    /// What a scan reads when the dialog opened (formats, ignored folders, folder artwork);
    /// closing with anything else reads every folder again.
    opened_scan: ScanOptions,
    /// The output devices and the chosen one when last drawn; playback redraws the dialog
    /// only when these change, not on every tick.
    outputs_seen: (usize, Option<String>),
    /// Whether Playhead opens at login, as macOS last answered. Asking is a call to a system
    /// service, too slow for every frame, so it's asked off the main thread when the dialog
    /// opens and after each change.
    pub(super) login_item: LoginItem,
    focus: FocusHandle,
}

impl EventEmitter<DismissEvent> for SettingsDialog {}

impl Focusable for SettingsDialog {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl SettingsDialog {
    pub fn new(
        stores: SettingsStores,
        hooks: SettingsHooks,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let SettingsStores {
            library,
            integrations,
            updater,
            playback,
            health,
            analysis,
        } = stores;
        cx.observe(&library, |_, _, cx| cx.notify()).detach();
        cx.observe(&integrations, |_, _, cx| cx.notify()).detach();
        cx.observe(&updater, |_, _, cx| cx.notify()).detach();
        cx.observe(&health, |_, _, cx| cx.notify()).detach();
        cx.observe(&analysis, |_, _, cx| cx.notify()).detach();
        cx.observe(&playback, |this: &mut Self, playback, cx| {
            let playback = playback.read(cx);
            let seen = (
                playback.output_devices().len(),
                playback.selected_output_device().map(str::to_string),
            );
            if seen != this.outputs_seen {
                this.outputs_seen = seen;
                cx.notify();
            }
        })
        .detach();
        playback.update(cx, |playback, cx| playback.refresh_output_devices(cx));
        Self::ask_login_item(None, cx);
        let soundcloud_callback_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Paste playhead://soundcloud/callback?code=…")
        });
        let saved_markers = library
            .read(cx)
            .shell()
            .settings
            .playback
            .marker_playback
            .clone();
        let marker_start_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("e.g. Breakdown, Verse")
                .default_value(saved_markers.start_marker)
        });
        let marker_end_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("e.g. Outro, Fade")
                .default_value(saved_markers.end_marker)
        });
        cx.subscribe_in(&marker_start_input, window, |this, input, event, _, cx| {
            if let InputEvent::Change = event {
                let value = input.read(cx).value().to_string();
                this.set(cx, |s| s.playback.marker_playback.start_marker = value);
            }
        })
        .detach();
        cx.subscribe_in(&marker_end_input, window, |this, input, event, _, cx| {
            if let InputEvent::Change = event {
                let value = input.read(cx).value().to_string();
                this.set(cx, |s| s.playback.marker_playback.end_marker = value);
            }
        })
        .detach();
        let query = cx.new(|cx| InputState::new(window, cx).placeholder("Search settings"));
        cx.subscribe_in(&query, window, |_, _, event, _, cx| {
            if let InputEvent::Change = event {
                cx.notify();
            }
        })
        .detach();
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let opened_scan = ScanOptions::from_settings(&library.read(cx).shell().settings.library);
        Self {
            library,
            integrations,
            updater,
            playback,
            health,
            analysis,
            soundcloud_callback_input,
            marker_start_input,
            marker_end_input,
            query,
            category: SettingsCategory::General,
            hooks,
            dragging_transparency: None,
            pill: SelectionPill::default(),
            last_switch: None,
            instant_switch: false,
            pane_fade_pending: None,
            djay_db_path: playhead_core::djay::default_database_path(),
            opened_scan,
            outputs_seen: (0, None),
            login_item: LoginItem::Unavailable,
            focus,
        }
    }

    /// Turns opening at login on or off (`Some`), or only asks (`None`), off the main thread,
    /// then redraws with the system's answer.
    pub(super) fn ask_login_item(change: Option<bool>, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let status = cx
                .background_executor()
                .spawn(async move {
                    if let Some(on) = change {
                        if !login_item::set(on) {
                            log::warn!("the system refused to change whether Playhead opens at login");
                        }
                    }
                    login_item::status()
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.login_item = status;
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn saved<'a>(&self, cx: &'a App) -> &'a AppSettings {
        &self.library.read(cx).shell().settings
    }

    /// Saves one change straight away.
    pub(super) fn set(&mut self, cx: &mut Context<Self>, edit: impl FnOnce(&mut AppSettings)) {
        self.library.update(cx, |library, cx| {
            library.update(cx, |shell| {
                edit(&mut shell.settings);
                source::normalize_for_mode(shell);
                Change::keys(&[ShellKey::Settings, ShellKey::SelectedSource])
            });
        });
        cx.notify();
    }

    pub(super) fn previewing(&self) -> bool {
        self.dragging_transparency.is_some()
    }

    /// The search words, lower case; empty when the field is.
    pub(super) fn query_words(&self, cx: &App) -> Vec<String> {
        self.query
            .read(cx)
            .value()
            .split_whitespace()
            .map(str::to_lowercase)
            .collect()
    }

    pub(super) fn select_category(
        &mut self,
        category: SettingsCategory,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let searching = !self.query.read(cx).value().is_empty();
        if !searching && self.category == category {
            return;
        }
        // When a click interrupts a transition, settle immediately instead of
        // restarting both the pane fade and the moving selection pill.
        let now = motion::now();
        self.instant_switch = self
            .last_switch
            .is_some_and(|at| now - at < SWAP_DELAY + theme::curves::smooth().length(0.0));
        self.last_switch = Some(now);
        self.pane_fade_pending = Some(!self.instant_switch && !motion::reduced(cx));
        self.category = category;
        window.focus(&self.focus, cx);
        if searching {
            self.clear_query(window, cx);
        } else {
            cx.notify();
        }
    }

    pub(super) fn clear_query(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.query
            .update(cx, |query, cx| query.set_value("", window, cx));
        cx.notify();
    }

    pub(super) fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.previewing() {
            self.commit_transparency(window, cx);
        }
        // A change to what a scan reads reads every folder again, as Electron's library save
        // does for file formats.
        let rescan = ScanOptions::from_settings(&self.saved(cx).library) != self.opened_scan;
        let hook = self.hooks.rescan.clone();
        cx.emit(DismissEvent);
        if rescan {
            hook(window, cx);
        }
    }

    pub fn focus_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.query.update(cx, |query, cx| query.focus(window, cx));
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        let modifiers = &event.keystroke.modifiers;
        if key == "escape" {
            cx.stop_propagation();
            if self.query_words(cx).is_empty() {
                self.close(window, cx);
            } else {
                self.clear_query(window, cx);
            }
        } else if key == "f" && (modifiers.platform || modifiers.control) {
            cx.stop_propagation();
            self.query.update(cx, |query, cx| query.focus(window, cx));
        }
    }

    fn header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let searching = !self.query_words(cx).is_empty();
        let (title, description): (SharedString, SharedString) = if searching {
            ("Search".into(), "Settings from every pane.".into())
        } else {
            (
                self.category.label().into(),
                self.category.description().into(),
            )
        };
        div()
            .flex()
            .flex_none()
            .items_start()
            .gap(px(theme::SPACE_6))
            .pt(px(theme::SPACE_7))
            .pb(px(theme::SPACE_2))
            .pl(px(theme::SPACE_8))
            .pr(px(theme::SPACE_7))
            .when(self.previewing(), |header| header.opacity(0.0))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_style(TextStyle::Title)
                            .text_color(theme::ink())
                            .child(title),
                    )
                    .child(
                        div()
                            .mt(px(theme::SPACE_2))
                            .text_style(TextStyle::Footnote)
                            .text_color(theme::muted())
                            .child(description),
                    ),
            )
            .child(
                IconButton::new("settings-close", Icon::X)
                    .title("Close")
                    .on_click(cx.listener(|this, _, window, cx| this.close(window, cx))),
            )
    }

    /// The active pane or the search results, rising into place when either changes
    /// (`smooth`, 100 ms late).
    fn pane(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let words = self.query_words(cx);
        let (key, content) = if words.is_empty() {
            let sections = panes::sections(self, self.category, window, cx);
            (
                format!("settings-pane-{}", self.category.label()),
                rows::body("settings-pane", rows::render(sections, self.previewing())),
            )
        } else {
            (
                "settings-search".to_string(),
                search::results(self, &words, window, cx),
            )
        };
        let pane = div()
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(content);
        if crate::window::native_layers::SUPPORTED {
            let fade_animate = self.pane_fade_pending.take();
            let previewing = self.previewing();
            return pane
                .when_some(fade_animate, |pane, animate| {
                    let animate = animate && !previewing && words.is_empty();
                    pane.child(
                        canvas(
                            |bounds, _, _| bounds,
                            move |_, bounds, window, cx| {
                                crate::window::native_layers::host(window, cx).update(
                                    cx,
                                    |host, _| host.trigger_settings_fade(bounds, animate, window),
                                );
                            },
                        )
                        .absolute()
                        .inset_0(),
                    )
                })
                .into_any_element();
        }
        if motion::reduced(cx) || (words.is_empty() && self.instant_switch) {
            return pane.into_any_element();
        }
        let tracks = vec![
            motion::Track::fade(theme::curves::smooth()).delayed(SWAP_DELAY),
            motion::Track::movement(theme::curves::smooth()).delayed(SWAP_DELAY),
        ];
        motion::together(pane, SharedString::from(key), tracks, cx, |pane, index, p| {
            match index {
                0 => pane.opacity(p),
                _ => pane.top(px(SWAP_RISE * (1.0 - p))),
            }
        })
        .into_any_element()
    }
}

impl Render for SettingsDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // A held slider let go outside the window saves when the next frame finds no drag.
        if self.previewing() && !cx.has_active_drag() {
            cx.defer_in(window, |this, window, cx| {
                this.commit_transparency(window, cx)
            });
        }
        let height = (f32::from(window.viewport_size().height) * 0.85).min(HEIGHT);
        let previewing = self.previewing();
        let panel =
            div()
                .id("settings-panel")
                .track_focus(&self.focus)
                .key_context("Dialog")
                .capture_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                    this.on_key(event, window, cx)
                }))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| {
                        window.prevent_default();
                        cx.stop_propagation();
                        window.focus(&this.focus, cx);
                    }),
                )
                .flex()
                .w_full()
                .max_w(px(WIDTH))
                .h(px(height))
                .overflow_hidden()
                .rounded(px(theme::RADIUS_LG))
                .when(!previewing, |panel| {
                    panel
                        .border_1()
                        .border_color(theme::hairline())
                        .bg(theme::ground())
                        .shadow(surface::overlay_shadow())
                })
                .child(super::nav::nav(self, window, cx))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .child(self.header(cx))
                        .child(self.pane(window, cx)),
                );
        let (dialog, exiting) = (
            cx.entity_id(),
            dialog_motion::is_exiting(cx.entity_id(), cx),
        );
        let backdrop = div()
            .id("settings-backdrop")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .px(px(theme::SPACE_7))
            .when(!previewing, |backdrop| backdrop.bg(theme::scrim()))
            .occlude()
            .when(!exiting, |backdrop| {
                backdrop.on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| this.close(window, cx)),
                )
            })
            .child(dialog_motion::panel_motion(panel, dialog, exiting, cx));
        deferred(dialog_motion::overlay_motion(backdrop, dialog, exiting, cx)).with_priority(2)
    }
}
