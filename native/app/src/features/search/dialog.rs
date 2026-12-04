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
use playhead_model::settings::LibraryMode;

use super::result_row;
use crate::features::dialogs::Accept;
use crate::stores::LibraryStore;
use crate::theme;
use crate::widgets::icon::{icon, Icon};
use crate::widgets::modal::{self, CloseHandler, Frame};

const WIDTH: f32 = 620.0;

/// What the person picked.
#[derive(Clone, Debug)]
pub enum SearchPick {
    /// `scoped` when it was found in the open source, which then plays in place.
    Track {
        track: Box<LibraryTrack>,
        scoped: bool,
    },
    Artist(String),
    Album(String),
}

pub struct SearchDialog {
    library: Entity<LibraryStore>,
    input: Entity<InputState>,
    focus: FocusHandle,
    modes: Vec<SearchMode>,
    mode: SearchMode,
    scope_title: Option<String>,
    results: Vec<SearchResult>,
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
        scope_title: Option<String>,
        on_pick: Accept<SearchPick>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Search tracks"));
        let events = cx.subscribe_in(&input, window, |this, _, event, window, cx| match event {
            InputEvent::PressEnter { .. } => this.pick(this.active, window, cx),
            InputEvent::Change => this.refresh(cx),
            _ => {}
        });
        input.update(cx, |input, cx| input.focus(window, cx));
        let mut modes = vec![SearchMode::All];
        if scope_title.is_some() {
            modes.push(SearchMode::Scope);
        }
        let mut dialog = Self {
            library,
            input,
            focus: cx.focus_handle(),
            modes,
            mode: SearchMode::All,
            scope_title,
            results: Vec::new(),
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
            _ => "Search tracks".into(),
        };
        self.input.update(cx, |input, cx| {
            input.set_placeholder(placeholder, window, cx)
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
            "tab" if self.modes.len() > 1 => {
                self.cycle_mode(if shift { -1 } else { 1 }, window, cx)
            }
            "down" => self.move_active(1, cx),
            "up" => self.move_active(-1, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    fn chip(&self, cx: &mut Context<Self>) -> AnyElement {
        let chip = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.0))
            .rounded_full()
            .border_1()
            .px(px(8.0))
            .py(px(4.0));
        let mono = |text: &'static str| {
            div()
                .font_family(theme::mono_family())
                .font_weight(gpui_kit::FontWeight::MEDIUM)
                .text_size(px(10.0))
                .text_color(theme::text_secondary())
                .child(text)
        };
        if self.modes.len() < 2 {
            return chip
                .border_color(theme::white(0.1))
                .child(mono("Cmd K"))
                .into_any_element();
        }
        let label = match (&self.mode, &self.scope_title) {
            (SearchMode::Scope, Some(title)) => title.clone(),
            _ => "All tracks".into(),
        };
        let scoped = self.mode != SearchMode::All;
        chip.id("search-mode")
            .max_w(px(220.0))
            .text_size(px(11.0))
            .font_weight(FontWeight::MEDIUM)
            .map(|chip| {
                if scoped {
                    chip.border_color(theme::primary_alpha(0.4))
                        .bg(theme::primary_alpha(0.15))
                        .text_color(theme::foreground())
                } else {
                    chip.border_color(theme::white(0.1))
                        .text_color(theme::text_secondary())
                        .hover(|style| style.text_color(theme::foreground()))
                }
            })
            .on_click(cx.listener(|this, _, window, cx| this.cycle_mode(1, window, cx)))
            .child(div().min_w_0().truncate().child(label))
            .child(mono("Tab"))
            .into_any_element()
    }

    fn results(&self, cx: &mut Context<Self>) -> AnyElement {
        if self.results.is_empty() {
            return div()
                .h(px(128.0))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(13.0))
                .text_color(theme::text_secondary())
                .child("No tracks found.")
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
                    .flex()
                    .items_center()
                    .gap(px(12.0))
                    .rounded(px(18.0))
                    .px(px(12.0))
                    .py(px(8.0))
                    .map(|row| {
                        if index == self.active {
                            row.bg(theme::surface_active())
                        } else {
                            row.hover(|style| style.bg(theme::surface_hover()))
                        }
                    })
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
            .max_h(px(420.0))
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .p(px(4.0))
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
            .gap(px(12.0))
            .h(px(48.0))
            .px(px(12.0))
            .border_b_1()
            .border_color(theme::white(0.1))
            .child(icon(Icon::Search, 18.0, theme::text_secondary()))
            .child(
                Input::new(&self.input)
                    .appearance(false)
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .px_0()
                    .text_size(px(15.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme::foreground()),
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
            scrim: 0.45,
            background: theme::search_background(),
            padding: 8.0,
        };
        modal::modal(frame, panel, close, cx.entity_id(), cx)
    }
}
