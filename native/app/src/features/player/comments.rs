//! SoundCloud timed comments on the waveform (`WaveformComments.tsx`): one bucketed avatar or
//! tick per slot along the bottom edge, clicking seeks to that moment, and hovering (or passing
//! the playhead when popups are enabled) reveals a glass comment bubble.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::{
    canvas, deferred, div, img, prelude::*, px, relative, Bounds, Context, Entity, FontWeight,
    IntoElement, MouseButton, ObjectFit, ParentElement, Pixels, Render, SharedString, Styled,
    Subscription, Window,
};
use playhead_core::soundcloud::SoundCloudComment;
use playhead_model::format;
use playhead_model::soundcloud::{bucket_comments, find_active_comment};

use crate::stores::{IntegrationsStore, LibraryStore, PlaybackStore};
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::surface;

const SLOT_WIDTH: f32 = 18.0;
const MIN_AVATAR_WIDTH: f32 = 360.0;
const AVATAR_SIZE: f32 = 16.0;
const TICK_WIDTH: f32 = 3.0;
const TICK_HEIGHT: f32 = 8.0;
const BUBBLE_MAX_WIDTH: f32 = 260.0;
const POPUP_HOLD_SECS: f64 = 3.0;

pub struct CommentLayer {
    library: Entity<LibraryStore>,
    playback: Entity<PlaybackStore>,
    integrations: Entity<IntegrationsStore>,
    hovered: Option<(SoundCloudComment, f32)>,
    bounds: Rc<Cell<Bounds<Pixels>>>,
    last_state: (Option<String>, Option<usize>),
    _subs: [Subscription; 2],
}

impl CommentLayer {
    pub fn new(
        library: Entity<LibraryStore>,
        playback: Entity<PlaybackStore>,
        integrations: Entity<IntegrationsStore>,
        cx: &mut Context<Self>,
    ) -> Self {
        let subs = [
            cx.observe(&playback, |this, playback, cx| {
                let sc_settings = this.library.read(cx).shell().settings.soundcloud.clone();
                let next = if !sc_settings.comments_enabled {
                    (None, None)
                } else {
                    let pb = playback.read(cx);
                    match pb.track().filter(|t| t.is_soundcloud()) {
                        Some(track) => {
                            let active = sc_settings
                                .comment_popups_enabled
                                .then(|| {
                                    let comments = this
                                        .integrations
                                        .read(cx)
                                        .soundcloud_comments_for(&track.id);
                                    find_active_comment(
                                        comments,
                                        pb.status().position,
                                        POPUP_HOLD_SECS,
                                    )
                                })
                                .flatten();
                            (Some(track.id.clone()), active)
                        }
                        None => (None, None),
                    }
                };
                if next != this.last_state {
                    this.last_state = next;
                    cx.notify();
                }
            }),
            cx.observe(&integrations, |_, _, cx| cx.notify()),
        ];
        Self {
            library,
            playback,
            integrations,
            hovered: None,
            bounds: Rc::default(),
            last_state: (None, None),
            _subs: subs,
        }
    }
}

impl Render for CommentLayer {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let sc_settings = self.library.read(cx).shell().settings.soundcloud.clone();
        if !sc_settings.comments_enabled {
            return div().into_any_element();
        }
        let (track_id, position, duration) = {
            let pb = self.playback.read(cx);
            let Some(track) = pb.track().filter(|t| t.is_soundcloud()) else {
                return div().into_any_element();
            };
            let status = pb.status();
            let dur = if status.duration > 0.0 {
                status.duration
            } else {
                track.duration
            };
            (track.id.clone(), status.position, dur)
        };
        if duration <= 0.0 {
            return div().into_any_element();
        }
        let comments = self
            .integrations
            .read(cx)
            .soundcloud_comments_for(&track_id)
            .to_vec();
        if comments.is_empty() {
            return div().into_any_element();
        }

        let width = f32::from(self.bounds.get().size.width);
        let slot_count = if width > 0.0 {
            (width / SLOT_WIDTH).floor() as usize
        } else {
            24
        };
        let show_avatars = width == 0.0 || width >= MIN_AVATAR_WIDTH;
        let slots = bucket_comments(&comments, duration, slot_count.max(1));

        let active_comment = sc_settings
            .comment_popups_enabled
            .then(|| find_active_comment(&comments, position, POPUP_HOLD_SECS))
            .flatten()
            .and_then(|idx| comments.get(idx))
            .cloned();

        let bubble = self.hovered.clone().or_else(|| {
            active_comment.as_ref().map(|c| {
                let frac = (c.time / duration).clamp(0.0, 1.0) as f32;
                (c.clone(), frac)
            })
        });

        let active_id = active_comment.as_ref().map(|c| c.id.as_str());
        let integrations = self.integrations.read(cx);

        let markers = slots.into_iter().enumerate().map(|(idx, slot)| {
            let avatar_path = slot
                .comment
                .avatar_url
                .as_deref()
                .and_then(|u| integrations.soundcloud_comment_avatar(u));
            let is_active = active_id == Some(slot.comment.id.as_str());
            let seek_time = slot.comment.time;
            let playback = self.playback.clone();
            let hover_comment = slot.comment.clone();
            let hover_pos = slot.position;
            let visual = if show_avatars {
                let badge = div()
                    .relative()
                    .size(px(AVATAR_SIZE))
                    .rounded_full()
                    .overflow_hidden()
                    .border_1()
                    .border_color(if is_active {
                        theme::brand()
                    } else {
                        theme::alpha(theme::ground(), 0.7)
                    })
                    .bg(theme::wash());
                let badge = if let Some(path) = avatar_path {
                    badge.child(img(path).size_full().object_fit(ObjectFit::Cover))
                } else {
                    badge.bg(theme::alpha(theme::ink(), 0.35))
                };
                badge
                    .child(crate::window::native_layers::waveform_cutout([
                        AVATAR_SIZE * 0.5; 4
                    ]))
                    .into_any_element()
            } else {
                div()
                    .relative()
                    .w(px(TICK_WIDTH))
                    .h(px(TICK_HEIGHT))
                    .rounded_full()
                    .bg(if is_active {
                        theme::brand()
                    } else {
                        theme::alpha(theme::ink(), 0.5)
                    })
                    .child(crate::window::native_layers::waveform_cutout([
                        TICK_WIDTH * 0.5; 4
                    ]))
                    .into_any_element()
            };

            let hit_w = if show_avatars { AVATAR_SIZE } else { 8.0 };
            div()
                .id(SharedString::from(format!("sc-cmt-{idx}-{}", slot.comment.id)))
                .absolute()
                .bottom(px(3.0))
                .left(relative(slot.position))
                .ml(px(-hit_w * 0.5))
                .w(px(hit_w))
                .h(px(if show_avatars { AVATAR_SIZE } else { TICK_HEIGHT }))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    playback.update(cx, |pb, cx| pb.seek_to(seek_time, cx));
                })
                .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                    if *hovered {
                        this.hovered = Some((hover_comment.clone(), hover_pos));
                        cx.notify();
                    } else if this
                        .hovered
                        .as_ref()
                        .is_some_and(|(c, _)| c.id == hover_comment.id)
                    {
                        this.hovered = None;
                        cx.notify();
                    }
                }))
                .child(visual)
        });

        let bubble_el = bubble.map(|(comment, frac)| {
            let align_right = frac > 0.65;
            let anchor = if align_right {
                div()
                    .absolute()
                    .bottom(px(AVATAR_SIZE + 8.0))
                    .right(relative((1.0 - frac).max(0.0)))
            } else {
                div()
                    .absolute()
                    .bottom(px(AVATAR_SIZE + 8.0))
                    .left(relative(frac))
            };
            deferred(
                anchor.child(
                    surface::popover(div())
                        .relative()
                        .max_w(px(BUBBLE_MAX_WIDTH))
                        .px(px(theme::SPACE_3))
                        .py(px(theme::SPACE_2))
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(crate::window::native_layers::waveform_cutout([
                            theme::RADIUS_MD; 4
                        ]))
                        .child(
                            div()
                                .flex()
                                .items_baseline()
                                .gap(px(theme::SPACE_2))
                                .child(
                                    div()
                                        .min_w_0()
                                        .truncate()
                                        .text_style(TextStyle::Caption)
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme::ink())
                                        .child(comment.username),
                                )
                                .child(
                                    div()
                                        .flex_none()
                                        .text_style(TextStyle::Caption)
                                        .text_color(theme::muted())
                                        .child(format::duration(comment.time)),
                                ),
                        )
                        .child(
                            div()
                                .text_style(TextStyle::Caption)
                                .text_color(theme::muted())
                                .child(comment.body),
                        ),
                ),
            )
            .with_priority(2)
        });

        let bounds_cell = self.bounds.clone();
        div()
            .absolute()
            .inset_0()
            .child(
                canvas(move |bounds, _, _| bounds_cell.set(bounds), |_, _, _, _| {})
                    .absolute()
                    .size_full(),
            )
            .children(markers)
            .children(bubble_el)
            .into_any_element()
    }
}
