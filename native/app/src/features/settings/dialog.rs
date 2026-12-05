//! The Settings dialog: the categories on `frame` at the left with one travelling pill, the
//! active pane on `ground` at the right. Edits go to a draft that each pane saves with its one
//! filled Save.

use gpui_kit::component::input::InputState;
use gpui_kit::{
    deferred, div, prelude::*, px, AnyElement, App, Context, DismissEvent, Entity, EventEmitter,
    FocusHandle, Focusable, FontWeight, IntoElement, KeyDownEvent, MouseButton, ParentElement,
    Render, SharedString, Styled, Window,
};
use playhead_model::actions::Change;
use playhead_model::settings::{AdvancedAction, AppSettings, SettingsCategory, SettingsDraft};
use playhead_model::shell::ShellKey;
use playhead_model::source;

use super::{advanced, library, panes, shortcuts};
use crate::features::dialogs::Accept;
use crate::stores::{AnalysisQueue, IntegrationsStore, LibraryStore};
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::icon::{icon, Icon};
use crate::widgets::modal::CloseHandler;
use crate::widgets::pill::SelectionPill;
use crate::widgets::{dialog_motion, motion, surface, IconButton};

const WIDTH: f32 = 880.0;
const HEIGHT: f32 = 680.0;
const SIDEBAR_WIDTH: f32 = 220.0;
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
    pub add_network_source: CloseHandler,
    pub sync_network_source: Accept<String>,
    pub remove_network_source: Accept<String>,
    pub find_duplicates: CloseHandler,
    pub find_missing_files: CloseHandler,
    pub check_lossless: CloseHandler,
    pub advanced: Accept<AdvancedAction>,
}

pub struct SettingsDialog {
    pub(super) library: Entity<LibraryStore>,
    pub(super) analysis: Entity<AnalysisQueue>,
    pub(super) integrations: Entity<IntegrationsStore>,
    pub(super) soundcloud_callback_input: Entity<InputState>,
    pub(super) draft: SettingsDraft,
    pub(super) category: SettingsCategory,
    pub(super) hooks: SettingsHooks,
    pub(super) previewing: bool,
    pill: SelectionPill,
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
        library: Entity<LibraryStore>,
        analysis: Entity<AnalysisQueue>,
        integrations: Entity<IntegrationsStore>,
        hooks: SettingsHooks,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&library, |_, _, cx| cx.notify()).detach();
        cx.observe(&analysis, |_, _, cx| cx.notify()).detach();
        cx.observe(&integrations, |_, _, cx| cx.notify()).detach();
        let soundcloud_callback_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Paste playhead://soundcloud/callback?code=…")
        });
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let draft = SettingsDraft::new(&library.read(cx).shell().settings);
        Self {
            library,
            analysis,
            integrations,
            soundcloud_callback_input,
            draft,
            category: SettingsCategory::Library,
            hooks,
            previewing: false,
            pill: SelectionPill::default(),
            focus,
        }
    }

    pub(super) fn saved<'a>(&self, cx: &'a App) -> &'a AppSettings {
        &self.library.read(cx).shell().settings
    }

    fn has_unsaved_changes(&self, cx: &App) -> bool {
        self.draft.any_changed(self.saved(cx))
    }

    pub(super) fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.previewing {
            (self.hooks.preview_transparency)(None, window, cx);
        }
        cx.emit(DismissEvent);
    }

    /// Saves part of the draft, then closes like Electron does.
    pub(super) fn save(
        &mut self,
        apply: impl FnOnce(&SettingsDraft, &mut AppSettings),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let draft = self.draft.clone();
        let formats = self.saved(cx).library.enabled_audio_extensions.clone();
        self.library.update(cx, |library, cx| {
            library.update(cx, |shell| {
                apply(&draft, &mut shell.settings);
                source::normalize_for_mode(shell);
                Change::keys(&[ShellKey::Settings, ShellKey::SelectedSource])
            });
        });
        // A change of file formats reads every folder again, as Electron's library save does.
        let rescan = self.saved(cx).library.enabled_audio_extensions != formats;
        let hook = self.hooks.rescan.clone();
        self.close(window, cx);
        if rescan {
            hook(window, cx);
        }
    }

    pub(super) fn edit(&mut self, cx: &mut Context<Self>, edit: impl FnOnce(&mut SettingsDraft)) {
        edit(&mut self.draft);
        cx.notify();
    }

    fn nav(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let probe = self.pill.probe();
        let items = SettingsCategory::ALL.map(|category| {
            let active = category == self.category;
            let ink = if active { theme::ink() } else { theme::muted() };
            div()
                .id(SharedString::from(category.label()))
                .relative()
                .h(px(theme::ROW_SIDEBAR))
                .px(px(theme::SPACE_4))
                .flex()
                .items_center()
                .gap(px(theme::SPACE_5))
                .rounded(px(theme::RADIUS_SM))
                .text_style(if active {
                    TextStyle::BodyMedium
                } else {
                    TextStyle::Body
                })
                .text_color(theme::ink())
                .when(active, |item| {
                    item.child(probe.row(category.label().into()))
                })
                .when(!active, |item| item.hover(|s| s.bg(theme::hover_tint())))
                .child(icon(category_icon(category), 16.0, ink))
                .child(category.label())
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.category = category;
                    cx.notify();
                }))
        });
        let pill = self.pill.render(motion::now(), window);
        div()
            .w(px(SIDEBAR_WIDTH))
            .flex_none()
            .flex()
            .flex_col()
            .bg(theme::frame())
            .pt(px(theme::SPACE_6))
            .px(px(theme::SPACE_3))
            .pb(px(theme::SPACE_5))
            .when(self.previewing, |aside| aside.opacity(0.0))
            .child(
                div()
                    .px(px(theme::SPACE_4))
                    .pb(px(theme::SPACE_5))
                    .text_style(TextStyle::Body)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme::ink())
                    .child("Settings"),
            )
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .gap(px(theme::SPACE_1))
                    .child(probe.container())
                    .children(pill)
                    .children(items),
            )
            .child(
                div()
                    .mt_auto()
                    .px(px(theme::SPACE_4))
                    .text_style(TextStyle::Caption)
                    .text_color(theme::muted())
                    .child(format!("Playhead {}", env!("CARGO_PKG_VERSION")))
                    .child("Designed and built by Edin."),
            )
    }

    fn header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_none()
            .items_start()
            .gap(px(theme::SPACE_6))
            .pt(px(theme::SPACE_7))
            .pb(px(theme::SPACE_2))
            .pl(px(theme::SPACE_8))
            .pr(px(theme::SPACE_7))
            .when(self.previewing, |header| header.opacity(0.0))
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
                            .child(self.category.label()),
                    )
                    .child(
                        div()
                            .mt(px(theme::SPACE_2))
                            .text_style(TextStyle::Footnote)
                            .text_color(theme::muted())
                            .child(self.category.description()),
                    ),
            )
            .child(
                IconButton::new("settings-close", Icon::X)
                    .title("Close")
                    .on_click(cx.listener(|this, _, window, cx| this.close(window, cx))),
            )
    }

    /// The active pane, rising into place when the category changes (`smooth`, 100 ms late).
    fn pane(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let pane = self.pane_content(window, cx);
        let tracks = vec![
            motion::Track::fade(theme::curves::smooth()).delayed(SWAP_DELAY),
            motion::Track::movement(theme::curves::smooth()).delayed(SWAP_DELAY),
        ];
        motion::together(
            div()
                .relative()
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .child(pane),
            SharedString::from(format!("settings-pane-{}", self.category.label())),
            tracks,
            cx,
            |pane, index, p| match index {
                0 => pane.opacity(p),
                _ => pane.top(px(SWAP_RISE * (1.0 - p))),
            },
        )
        .into_any_element()
    }

    fn pane_content(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        match self.category {
            SettingsCategory::Library => library::pane_view(self, cx),
            SettingsCategory::Playback => panes::playback(self, cx),
            SettingsCategory::Appearance => panes::appearance(self, window, cx),
            SettingsCategory::Shortcuts => shortcuts::pane(self, cx),
            SettingsCategory::Integrations => panes::integrations(self, cx),
            SettingsCategory::Advanced => advanced::pane_view(self, cx),
        }
    }
}

fn category_icon(category: SettingsCategory) -> Icon {
    match category {
        SettingsCategory::Library => Icon::FolderOpen,
        SettingsCategory::Playback => Icon::Play,
        SettingsCategory::Appearance => Icon::Palette,
        SettingsCategory::Shortcuts => Icon::Keyboard,
        SettingsCategory::Integrations => Icon::RadioTower,
        SettingsCategory::Advanced => Icon::Settings,
    }
}

impl Render for SettingsDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let height = (f32::from(window.viewport_size().height) * 0.85).min(HEIGHT);
        let previewing = self.previewing;
        let panel = div()
            .id("settings-panel")
            .track_focus(&self.focus)
            .key_context("Dialog")
            .capture_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    if !this.has_unsaved_changes(cx) {
                        this.close(window, cx);
                    }
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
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
            .child(self.nav(window, cx))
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
                    cx.listener(|this, _, window, cx| {
                        if !this.has_unsaved_changes(cx) {
                            this.close(window, cx);
                        }
                    }),
                )
            })
            .child(dialog_motion::panel_motion(panel, dialog, exiting, cx));
        deferred(dialog_motion::overlay_motion(backdrop, dialog, exiting)).with_priority(2)
    }
}
