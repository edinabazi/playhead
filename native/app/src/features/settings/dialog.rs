//! The Settings dialog (`SettingsDialog.tsx`): the category list on the left, the active pane on
//! the right. Edits go to a draft that each pane saves with its own Save button.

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
use crate::stores::{AnalysisQueue, LibraryStore};
use crate::theme;
use crate::widgets::icon::{icon, Icon};
use crate::widgets::modal::CloseHandler;
use crate::widgets::{dialog_motion, IconButton};

const WIDTH: f32 = 820.0;
const SIDEBAR_WIDTH: f32 = 210.0;

/// What the dialog asks the rest of the app to do.
#[derive(Clone)]
pub struct SettingsHooks {
    /// Shows the shell at a transparency while the slider moves; `None` ends the preview.
    pub preview_transparency: Accept<Option<f64>>,
    pub add_folder: CloseHandler,
    pub rescan: CloseHandler,
    pub remove_folder: Accept<String>,
    pub find_duplicates: CloseHandler,
    pub advanced: Accept<AdvancedAction>,
}

pub struct SettingsDialog {
    pub(super) library: Entity<LibraryStore>,
    pub(super) analysis: Entity<AnalysisQueue>,
    pub(super) draft: SettingsDraft,
    pub(super) category: SettingsCategory,
    pub(super) hooks: SettingsHooks,
    pub(super) previewing: bool,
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
        hooks: SettingsHooks,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&library, |_, _, cx| cx.notify()).detach();
        cx.observe(&analysis, |_, _, cx| cx.notify()).detach();
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let draft = SettingsDraft::new(&library.read(cx).shell().settings);
        Self {
            library,
            analysis,
            draft,
            category: SettingsCategory::Library,
            hooks,
            previewing: false,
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

    fn nav(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let items = SettingsCategory::ALL.map(|category| {
            let active = category == self.category;
            div()
                .id(SharedString::from(category.label()))
                .h(px(40.0))
                .px(px(12.0))
                .flex()
                .items_center()
                .gap(px(8.0))
                .rounded(px(16.0))
                .text_size(px(13.0))
                .font_weight(FontWeight::MEDIUM)
                .when(active, |item| {
                    item.bg(theme::white(0.1)).text_color(theme::foreground())
                })
                .when(!active, |item| {
                    item.text_color(theme::text_secondary())
                        .hover(|s| s.bg(theme::white(0.065)).text_color(theme::foreground()))
                })
                .child(icon(
                    category_icon(category),
                    16.0,
                    if active {
                        theme::foreground()
                    } else {
                        theme::text_secondary()
                    },
                ))
                .child(category.label())
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.category = category;
                    cx.notify();
                }))
        });
        div()
            .w(px(SIDEBAR_WIDTH))
            .flex_none()
            .flex()
            .flex_col()
            .bg(theme::white(0.035))
            .p(px(12.0))
            .when(self.previewing, |aside| aside.opacity(0.0))
            .child(
                div()
                    .pt(px(12.0))
                    .px(px(14.0))
                    .text_size(px(theme::TEXT_LG))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Playhead Settings"),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .pt(px(28.0))
                    .children(items),
            )
            .child(
                div()
                    .mt_auto()
                    .px(px(14.0))
                    .pb(px(4.0))
                    .text_size(px(11.0))
                    .line_height(px(16.0))
                    .text_color(theme::text_secondary().opacity(0.65))
                    .child(format!("Playhead {}", env!("CARGO_PKG_VERSION")))
                    .child("Designed and built by Edin."),
            )
    }

    fn header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .h(px(72.0))
            .flex_none()
            .flex()
            .items_center()
            .justify_between()
            .px(px(20.0))
            .when(self.previewing, |header| header.opacity(0.0))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_size(px(15.0))
                            .line_height(px(20.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(self.category.label()),
                    )
                    .child(
                        div()
                            .mt(px(2.0))
                            .text_size(px(12.0))
                            .line_height(px(16.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme::text_secondary())
                            .child(self.category.description()),
                    ),
            )
            .child(
                IconButton::new("settings-close", Icon::X)
                    .tooltip("Close")
                    .on_click(cx.listener(|this, _, window, cx| this.close(window, cx))),
            )
    }

    fn pane(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        match self.category {
            SettingsCategory::Library => library::pane(self, cx),
            SettingsCategory::Playback => panes::playback(self, cx),
            SettingsCategory::Appearance => panes::appearance(self, window, cx),
            SettingsCategory::Shortcuts => shortcuts::pane(self, cx),
            SettingsCategory::Integrations => panes::integrations(self, cx),
            SettingsCategory::Advanced => advanced::pane(self, cx),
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
        let height = f32::from(window.viewport_size().height) * 0.8;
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
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .flex()
            .w_full()
            .max_w(px(WIDTH))
            .h(px(height))
            .overflow_hidden()
            .rounded(px(32.0))
            .when(!previewing, |panel| {
                panel
                    .border_1()
                    .border_color(theme::white(0.1))
                    .bg(theme::dialog_background())
                    .shadow_2xl()
            })
            .child(self.nav(cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(self.header(cx))
                    .child(
                        div()
                            .relative()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_h_0()
                            .px(px(20.0))
                            .child(self.pane(window, cx)),
                    ),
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
            .px(px(20.0))
            .when(!previewing, |backdrop| backdrop.bg(theme::black(0.4)))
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
