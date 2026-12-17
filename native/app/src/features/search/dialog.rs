//! The search dialog: a field, a Tab chip that switches between the open source and all tracks,
//! and up to 24 results to arrow through.

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::{
    div, prelude::*, px, AnyElement, Context, DismissEvent, Entity, EventEmitter, FocusHandle,
    Focusable, FontWeight, IntoElement, KeyDownEvent, ParentElement, Render, ScrollHandle, Styled,
    Subscription, Task, Window,
};
use playhead_model::records::LibraryTrack;
use playhead_model::search::{self, SearchMode, SearchRequest, SearchResult};
use playhead_model::settings::{LibraryMode, PRIMARY_MODIFIER};

use super::result_row;
use crate::features::dialogs::Accept;
use crate::stores::{IntegrationsStore, LibraryStore};
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::icon::{icon, Icon};
use crate::widgets::modal::{self, CloseHandler, Frame};

const WIDTH: f32 = 620.0;
const HEADER_HEIGHT: f32 = 56.0;
const SEARCH_ICON: f32 = 18.0;
const CHIP_HEIGHT: f32 = 26.0;
const CHIP_MAX_WIDTH: f32 = 220.0;
const RESULTS_HEIGHT: f32 = 420.0;
const EMPTY_HEIGHT: f32 = 128.0;

/// What the person picked.
#[derive(Clone, Debug)]
pub enum SearchPick {
    /// `scoped` when it was found in the open source, which then plays in place.
    Track {
        track: Box<LibraryTrack>,
        scoped: bool,
    },
    /// A track picked from remote SoundCloud search, along with all returned results for the queue.
    SoundCloudTrack {
        track: Box<LibraryTrack>,
        results: Vec<LibraryTrack>,
    },
    Artist(String),
    Album(String),
}

pub struct SearchDialog {
    library: Entity<LibraryStore>,
    integrations: Entity<IntegrationsStore>,
    input: Entity<InputState>,
    focus: FocusHandle,
    modes: Vec<SearchMode>,
    mode: SearchMode,
    scope_title: Option<String>,
    results: Vec<SearchResult>,
    loading: bool,
    active: usize,
    scroll: ScrollHandle,
    on_pick: Accept<SearchPick>,
    /// The search in flight; a newer one replaces it, so only the latest results land.
    pending: Option<Task<()>>,
    _input_events: Subscription,
}

impl EventEmitter<DismissEvent> for SearchDialog {}

impl Focusable for SearchDialog {
    fn focus_handle(&self, _: &gpui_kit::App) -> FocusHandle {
        self.focus.clone()
    }
}

impl SearchDialog {
    /// `scope_title` names the open source when Tab can search just it.
    pub fn new(
        library: Entity<LibraryStore>,
        integrations: Entity<IntegrationsStore>,
        scope_title: Option<String>,
        on_pick: Accept<SearchPick>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Search tracks"));
        let events = cx.subscribe_in(&input, window, |this, _, event, _window, cx| {
            if matches!(event, InputEvent::Change) {
                this.refresh(cx);
            }
        });
        input.update(cx, |input, cx| input.focus(window, cx));
        let mut modes = vec![SearchMode::All];
        if scope_title.is_some() {
            modes.push(SearchMode::Scope);
        }
        let sc_available = library.read(cx).shell().settings.soundcloud.enabled
            && integrations.read(cx).soundcloud().connected;
        if sc_available {
            modes.push(SearchMode::Soundcloud);
        }
        let mut dialog = Self {
            library,
            integrations,
            input,
            focus: cx.focus_handle(),
            modes,
            mode: SearchMode::All,
            scope_title,
            results: Vec::new(),
            loading: false,
            active: 0,
            scroll: ScrollHandle::new(),
            on_pick,
            pending: None,
            _input_events: events,
        };
        dialog.refresh(cx);
        dialog
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        let text = self.input.read(cx).value().to_string();
        if self.mode == SearchMode::Soundcloud {
            let trimmed = text.trim().to_string();
            if trimmed.is_empty() {
                self.pending = None;
                self.loading = false;
                self.results.clear();
                self.active = 0;
                cx.notify();
                return;
            }
            self.loading = true;
            cx.notify();
            let integrations = self.integrations.clone();
            self.pending = Some(cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(220))
                    .await;
                let task = integrations
                    .read_with(cx, |int, cx| int.search_soundcloud_tracks(trimmed, cx));
                let found = task.await;
                let _ = this.update(cx, |this, cx| {
                    this.loading = false;
                    this.results = match found {
                        Ok(tracks) => tracks
                            .into_iter()
                            .map(|track| SearchResult::Track(Box::new(track)))
                            .collect(),
                        Err(error) => {
                            log::warn!("SoundCloud search failed: {error}");
                            Vec::new()
                        }
                    };
                    this.active = 0;
                    this.scroll.scroll_to_item(0);
                    cx.notify();
                });
            }));
            return;
        }
        self.loading = false;
        let library = self.library.read(cx);
        let request = SearchRequest::new(library.shell(), self.mode, &text);
        let db = library.search_db().clone();
        self.pending = Some(cx.spawn(async move |this, cx| {
            let found = cx
                .background_executor()
                .spawn(async move { db.search(&request) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.results = found.unwrap_or_else(|error| {
                    log::warn!("search failed: {error}");
                    Vec::new()
                });
                this.active = 0;
                this.scroll.scroll_to_item(0);
                cx.notify();
            });
        }));
    }

    fn cycle_mode(&mut self, step: isize, window: &mut Window, cx: &mut Context<Self>) {
        self.mode = search::cycle(&self.modes, self.mode, step);
        let placeholder = match (&self.mode, &self.scope_title) {
            (SearchMode::Scope, Some(title)) => format!("Search in {title}"),
            (SearchMode::Soundcloud, _) => "Search SoundCloud".into(),
            _ => "Search tracks".into(),
        };
        self.input.update(cx, |input, cx| {
            input.set_placeholder(placeholder, window, cx);
            input.focus(window, cx);
        });
        self.refresh(cx);
    }

    fn move_active(&mut self, step: isize, cx: &mut Context<Self>) {
        if self.results.is_empty() {
            return;
        }
        let last = self.results.len() as isize - 1;
        self.active = (self.active as isize + step).clamp(0, last) as usize;
        self.scroll.scroll_to_item(self.active);
        cx.notify();
    }

    fn pick(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(result) = self.results.get(index).or(self.results.first()) else {
            return;
        };
        let pick = match result {
            SearchResult::Track(track) if self.mode == SearchMode::Soundcloud => {
                let results = self
                    .results
                    .iter()
                    .filter_map(|r| match r {
                        SearchResult::Track(t) => Some((**t).clone()),
                        _ => None,
                    })
                    .collect();
                SearchPick::SoundCloudTrack {
                    track: track.clone(),
                    results,
                }
            }
            SearchResult::Track(track) => SearchPick::Track {
                track: track.clone(),
                scoped: self.mode == SearchMode::Scope,
            },
            SearchResult::Artist(artist) => SearchPick::Artist(artist.id.clone()),
            SearchResult::Album(album) => SearchPick::Album(album.id.clone()),
        };
        cx.emit(DismissEvent);
        (self.on_pick)(pick, window, cx);
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let shift = event.keystroke.modifiers.shift;
        match event.keystroke.key.as_str() {
            "escape" => cx.emit(DismissEvent),
            "enter" => self.pick(self.active, window, cx),
            "tab" if self.modes.len() > 1 => {
                self.cycle_mode(if shift { -1 } else { 1 }, window, cx)
            }
            "down" => self.move_active(1, cx),
            "up" => self.move_active(-1, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    /// The scope on the right of the field: a ringed chip that Tab cycles, filled while it
    /// narrows the search, with the key that moves it.
    fn chip(&self, cx: &mut Context<Self>) -> AnyElement {
        let chip = div()
            .h(px(CHIP_HEIGHT))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(theme::SPACE_3))
            .rounded(px(theme::RADIUS_FULL))
            .border_1()
            .px(px(theme::SPACE_4))
            .text_style(TextStyle::Caption)
            .font_weight(FontWeight::MEDIUM)
            .line_height(px(theme::LINE_CONTROL));
        let key = div().text_color(theme::faint());
        if self.modes.len() < 2 {
            return chip
                .border_color(theme::hairline())
                .text_color(theme::muted())
                .child(key.child(format!("{PRIMARY_MODIFIER} K")))
                .into_any_element();
        }
        let label = match (&self.mode, &self.scope_title) {
            (SearchMode::Scope, Some(title)) => title.clone(),
            (SearchMode::Soundcloud, _) => "SoundCloud".into(),
            _ => "All tracks".into(),
        };
        let scoped = self.mode != SearchMode::All;
        chip.id("search-mode")
            .max_w(px(CHIP_MAX_WIDTH))
            .map(|chip| {
                if scoped {
                    chip.border_color(theme::wash())
                        .bg(theme::wash())
                        .text_color(theme::ink())
                } else {
                    chip.border_color(theme::hairline())
                        .text_color(theme::muted())
                        .hover(|style| {
                            style
                                .border_color(theme::line_strong())
                                .text_color(theme::ink())
                        })
                }
            })
            .on_click(cx.listener(|this, _, window, cx| this.cycle_mode(1, window, cx)))
            .child(div().min_w_0().truncate().child(label))
            .child(key.child("Tab"))
            .into_any_element()
    }

    fn results(&self, cx: &mut Context<Self>) -> AnyElement {
        if self.results.is_empty() {
            let empty_text = if self.loading {
                "Searching SoundCloud…"
            } else if self.mode == SearchMode::Soundcloud
                && self.input.read(cx).value().trim().is_empty()
            {
                "Type to search SoundCloud"
            } else {
                "No tracks found"
            };
            return div()
                .h(px(EMPTY_HEIGHT))
                .flex()
                .items_center()
                .justify_center()
                .text_style(TextStyle::Footnote)
                .text_color(theme::muted())
                .child(empty_text)
                .into_any_element();
        }
        let library = self.library.read(cx).shell();
        let folder_mode = library.settings.library.mode == LibraryMode::Folder;
        let folder_names: Vec<Option<String>> = self
            .results
            .iter()
            .map(|result| match result {
                SearchResult::Track(track) if folder_mode => Some(
                    library
                        .folders
                        .iter()
                        .find(|folder| folder.id == track.folder_id)
                        .map_or_else(|| "Folder".to_string(), |folder| folder.name.clone()),
                ),
                _ => None,
            })
            .collect();
        let rows: Vec<AnyElement> = self
            .results
            .iter()
            .zip(folder_names)
            .enumerate()
            .map(|(index, (result, folder))| {
                div()
                    .id(("search-result", index))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .gap(px(theme::ART_TEXT_GAP))
                    .rounded(px(theme::RADIUS_MD))
                    .px(px(theme::SPACE_4))
                    .py(px(theme::SPACE_3))
                    // The keyboard and the pointer move one highlight, so hover sets it rather
                    // than drawing a second one.
                    .when(index == self.active, |row| row.bg(theme::wash()))
                    .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                        if *hovered && this.active != index {
                            this.active = index;
                            cx.notify();
                        }
                    }))
                    .on_click(cx.listener(move |this, _, window, cx| this.pick(index, window, cx)))
                    .children(result_row::content(result, folder))
                    .into_any_element()
            })
            .collect();
        div()
            .id("search-results")
            .max_h(px(RESULTS_HEIGHT))
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .p(px(theme::SPACE_3))
            .children(rows)
            .into_any_element()
    }
}

impl Render for SearchDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity().downgrade();
        let close: CloseHandler = std::rc::Rc::new(move |_, cx| {
            this.update(cx, |_, cx| cx.emit(DismissEvent)).ok();
        });
        let header = div()
            .flex()
            .items_center()
            .gap(px(theme::SPACE_5))
            .h(px(HEADER_HEIGHT))
            .pl(px(theme::SPACE_7))
            .pr(px(theme::SPACE_5))
            .border_b_1()
            .border_color(theme::hairline())
            .child(icon(Icon::Search, SEARCH_ICON, theme::muted()))
            .child(
                Input::new(&self.input)
                    .appearance(false)
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .px_0()
                    .text_style(TextStyle::Callout)
                    .text_color(theme::ink()),
            )
            .child(self.chip(cx));
        let panel = div()
            .track_focus(&self.focus)
            .key_context("Dialog")
            .capture_key_down(cx.listener(Self::on_key))
            .child(header)
            .child(self.results(cx));
        let frame = Frame {
            width: WIDTH,
            top: Some(f32::from(window.viewport_size().height) * 0.12),
            padding: 0.0,
        };
        modal::modal(frame, panel, close, cx.entity_id(), cx)
    }
}
