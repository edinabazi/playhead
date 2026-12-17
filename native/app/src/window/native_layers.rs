//! Native macOS Core Animation (`CALayer`) compositor for the waveform, now-playing bars
//! and row hover tint. Cached rows keep their hitboxes until the list changes.
//!
//! Why: GPUI redraws the entire window into a full-size `CAMetalLayer` on every frame. Moving a
//! 2 px cursor or 4 tiny bars in GPUI at 60/120 Hz burns ~15–35% CPU, and scrubbing floods the
//! main thread with full-window Metal frames (#83). By driving the steady linear playhead sweep
//! (`CABasicAnimation`) and looping bars (`CAKeyframeAnimation`) in Core Animation sublayers on
//! macOS, macOS WindowServer composites them at native 60/120 Hz ProMotion with ~0% app CPU —
//! focused or unfocused — while GPUI only redraws at 1 Hz when the elapsed second rolls over.
//!
//! Correctness invariants:
//! - **Frame ownership**: `begin_frame(allow_native)` bumps `frame_gen`; elements that paint via
//!   Core Animation claim their slot for `frame_gen`; `end_frame()` (a trailing paint hook in the
//!   same `Window::draw` pass) hides any unclaimed layer immediately so switching to Mini-Player,
//!   Lyrics, Browser, Onboarding, or scrolling off-screen never leaves a stale layer behind.
//! - **Overlay yield**: whenever any GPUI overlay could sit above the waveform or bars (dialogs,
//!   menus, toasts, signal-path popover, floating Sound dock, active drag, onboarding),
//!   `allow_native` is `false` and GPUI paints them into Metal behind the overlay.
//!   Tooltips yield only the layers they overlap, based on this window’s prepaint bounds.
//! - **Atomic live resize**: GPUI sets `presents_with_transaction = true` during live resize, so
//!   updating `CALayer` frames inside `CATransaction` (`disableActions = true`) during GPUI paint
//!   commits atomically with the Metal frame.
//! - **Cross-platform**: Windows and Linux compile a zero-cost stub (`SUPPORTED = false`) and keep
//!   their GPUI rendering path cleanly intact.

use std::collections::HashMap;
use std::sync::Arc;

use gpui_kit::{App, AppContext, BorrowAppContext, Bounds, Entity, Global, Hsla, Pixels, Window, WindowId};
use playhead_model::marker_range::MarkerRange;
use playhead_model::waveform::Waveform;

/// Parameters describing a waveform strip (main player or pocket/mini-player scrubber) to be
/// composited in Core Animation.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub struct WaveformLayerSpec<'a> {
    pub bounds: Bounds<Pixels>,
    pub scale: f32,
    pub track_id: Option<&'a str>,
    pub waveform: &'a Arc<Waveform>,
    pub duration: f64,
    pub position: f64,
    pub advancing: f64,
    pub playing: bool,
    pub scrubbing: bool,
    pub marker_range: Option<MarkerRange>,
    pub ink: Hsla,
    pub unplayed: Hsla,
    pub brand: Hsla,
    pub bar_width: f32,
    pub bar_gap: f32,
    pub bar_radius: f32,
    pub cursor_width: f32,
    pub corner_radius: f32,
}

#[derive(Default)]
struct NativeLayerRegistry {
    hosts: HashMap<WindowId, Entity<NativeLayerHost>>,
}

impl Global for NativeLayerRegistry {}

/// Returns the single per-window [`NativeLayerHost`] entity shared across all views in `window`.
pub fn host(window: &mut Window, cx: &mut App) -> Entity<NativeLayerHost> {
    let window_id = window.window_handle().window_id();
    if let Some(existing) = cx
        .try_global::<NativeLayerRegistry>()
        .and_then(|reg| reg.hosts.get(&window_id).cloned())
    {
        return existing;
    }
    let live: Vec<WindowId> = cx.windows().into_iter().map(|h| h.window_id()).collect();
    let entity = cx.new(|_| NativeLayerHost::new());
    if !cx.has_global::<NativeLayerRegistry>() {
        cx.set_global(NativeLayerRegistry::default());
    }
    cx.update_global::<NativeLayerRegistry, _>(|reg, _| {
        reg.hosts.retain(|id, _| live.contains(id));
        reg.hosts.insert(window_id, entity.clone());
    });
    entity
}

#[cfg(target_os = "macos")]
pub use mac::{row_hover, NativeLayerHost, SUPPORTED};

#[cfg(not(target_os = "macos"))]
pub fn row_hover(row: gpui_kit::Stateful<gpui_kit::Div>) -> gpui_kit::Stateful<gpui_kit::Div> {
    use gpui_kit::{InteractiveElement, Styled};
    row.hover(|style| style.bg(crate::theme::hover_tint()))
}
#[cfg(not(target_os = "macos"))]
pub use stub::{NativeLayerHost, SUPPORTED};

#[cfg(not(target_os = "macos"))]
mod stub {
    use super::*;

    pub const SUPPORTED: bool = false;

    pub struct NativeLayerHost;

    impl NativeLayerHost {
        pub(super) fn new() -> Self {
            Self
        }

        pub fn begin_frame(&mut self, _allow_native: bool) {}

        pub fn end_frame(&mut self) {}

        pub fn allowed(&self) -> bool {
            false
        }

        pub fn sync_waveform(&mut self, _spec: WaveformLayerSpec<'_>, _window: &Window) -> bool {
            false
        }

        pub fn scrub_waveform(&mut self, _fraction: f64) -> bool {
            false
        }

        pub fn sync_bars(
            &mut self,
            _slot: Bounds<Pixels>,
            _clip: Bounds<Pixels>,
            _brand: Hsla,
            _window: &Window,
        ) -> bool {
            false
        }
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use std::ptr;

    use gpui_kit::{
        canvas, DispatchPhase, Div, Hitbox, HitboxBehavior, HitboxId, MouseExitEvent,
        MouseMoveEvent, ParentElement, Stateful, Styled,
    };
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2_app_kit::NSView;
    use objc2_core_foundation::{CFData, CGFloat, CGPoint, CGRect, CFRetained, CGSize};
    use objc2_core_graphics::{
        kCGColorSpaceSRGB, CGBitmapInfo, CGColor, CGColorRenderingIntent, CGColorSpace,
        CGDataProvider, CGImage, CGImageAlphaInfo, CGImageByteOrderInfo,
    };
    use objc2_foundation::{NSArray, NSNumber, NSString};
    use objc2_quartz_core::{
        kCAFillModeForwards, kCAMediaTimingFunctionEaseInEaseOut, kCAMediaTimingFunctionLinear,
        CABasicAnimation, CACurrentMediaTime, CAKeyframeAnimation, CALayer, CAMediaTiming,
        CAMediaTimingFunction, CATransaction,
    };
    use playhead_model::bars::{CYCLE_SECONDS, DELAYS, KEYFRAMES};
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    use super::*;
    use crate::theme;

    pub const SUPPORTED: bool = true;

    /// Matches `widgets::now_playing` track-list bar geometry.
    const TRACK_BAR_HEIGHTS: [f32; 4] = [5.0, 10.0, 7.0, 13.0];
    const TRACK_BAR_WIDTH: f32 = 2.0;
    const TRACK_BAR_GAP: f32 = 1.5;
    const TRACK_BAR_RADIUS: f32 = 1.0;

    /// Matches `features::player::waveform::SKIPPED_BAR_ALPHA`.
    const SKIPPED_BAR_ALPHA: f32 = 0.35;

    /// Drift tolerance (in logical px) before re-anchoring a running linear playhead animation.
    const DRIFT_TOLERANCE_PX: f64 = 1.5;

    #[derive(Clone, PartialEq)]
    struct WaveformImageKey {
        track_id: Option<String>,
        waveform_ptr: usize,
        waveform_len: usize,
        width_bits: u32,
        height_bits: u32,
        scale_bits: u32,
        duration_bits: u64,
        marker_range: Option<MarkerRange>,
        ink: [u8; 4],
        unplayed: [u8; 4],
        bar_width_bits: u32,
        bar_gap_bits: u32,
        bar_radius_bits: u32,
    }

    #[derive(Clone, Copy)]
    struct PlayheadAnim {
        width: f64,
        height: f64,
        duration: f64,
        rate: f64,
        start_media: f64,
        start_x: f64,
    }

    impl PlayheadAnim {
        fn predicted_x(&self, now_media: f64) -> f64 {
            let dt = (now_media - self.start_media).max(0.0);
            let px_per_sec = (self.width / self.duration) * self.rate;
            (self.start_x + dt * px_per_sec).clamp(0.0, self.width)
        }
    }

    struct WaveformLayers {
        root: Retained<CALayer>,
        unplayed: Retained<CALayer>,
        played_clip: Retained<CALayer>,
        played: Retained<CALayer>,
        cursor: Retained<CALayer>,
        image_key: Option<WaveformImageKey>,
        brand_bgra: Option<[u8; 4]>,
        width: f64,
        height: f64,
        cursor_width: f64,
        visible: bool,
        anim: Option<PlayheadAnim>,
    }

    impl Drop for WaveformLayers {
        fn drop(&mut self) {
            self.root.removeFromSuperlayer();
        }
    }

    struct BarsLayers {
        clip: Retained<CALayer>,
        slot: Retained<CALayer>,
        bars: [Retained<CALayer>; 4],
        brand_bgra: Option<[u8; 4]>,
        visible: bool,
        animating: bool,
    }

    impl Drop for BarsLayers {
        fn drop(&mut self) {
            self.clip.removeFromSuperlayer();
        }
    }

    // Hovering a GPUI div invalidates its entire containing view. Keep the hit test in
    // GPUI (including clipping and occlusion), but move one translucent layer instead.
    pub fn row_hover(row: Stateful<Div>) -> Stateful<Div> {
        row.child(
            canvas(
                |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
                |_, hitbox, window, cx| {
                    let host = host(window, cx);
                    let show = move |window: &Window, cx: &mut App| {
                        if hitbox.is_hovered(window) && !cx.has_active_drag() {
                            host.update(cx, |h, _| h.show_hover(&hitbox, window));
                        }
                    };
                    show(window, cx);
                    window.on_mouse_event(move |_: &MouseMoveEvent, phase, window, cx| {
                        if phase == DispatchPhase::Capture {
                            show(window, cx);
                        }
                    });
                },
            )
            .absolute()
            .inset_0(),
        )
    }

    struct RowHover {
        layer: Retained<CALayer>,
        target: Option<(HitboxId, Bounds<Pixels>)>,
    }

    impl Drop for RowHover {
        fn drop(&mut self) {
            self.layer.removeFromSuperlayer();
        }
    }

    pub struct NativeLayerHost {
        hover: Option<RowHover>,
        allow_hover: bool,
        frame_gen: u64,
        allow_native: bool,
        tooltip: Option<Bounds<Pixels>>,
        waveform: Option<WaveformLayers>,
        waveform_claimed_gen: u64,
        bars: Option<BarsLayers>,
        bars_claimed_gen: u64,
    }

    impl NativeLayerHost {
        pub(super) fn new() -> Self {
            Self {
                hover: None,
                allow_hover: true,
                frame_gen: 0,
                allow_native: true,
                tooltip: None,
                waveform: None,
                waveform_claimed_gen: 0,
                bars: None,
                bars_claimed_gen: 0,
            }
        }

        pub fn allow_row_hover(&mut self) {
            self.allow_hover = true;
        }

        fn allows_hover(&self, bounds: Bounds<Pixels>) -> bool {
            self.allow_hover && !self.tooltip.is_some_and(|tip| tip.intersects(&bounds))
        }

        fn show_hover(&mut self, hitbox: &Hitbox, window: &Window) {
            let bounds = hitbox.bounds.intersect(&hitbox.content_mask.bounds);
            let target = (hitbox.id, bounds);
            if bounds.is_empty()
                || !self.allows_hover(bounds)
                || self.hover.as_ref().is_some_and(|h| h.target == Some(target))
            {
                return;
            }
            let Some(parent) = gpui_backing_layer(window) else {
                return;
            };
            with_no_actions(|| {
                let hover = self.hover.get_or_insert_with(|| {
                    let layer = CALayer::new();
                    layer.setCornerRadius(CGFloat::from(theme::RADIUS_SM));
                    parent.addSublayer(&layer);
                    RowHover {
                        layer,
                        target: None,
                    }
                });
                hover.layer.setFrame(gpui_bounds_to_ca_rect(bounds, &parent));
                hover.layer.setBackgroundColor(Some(&hsla_to_cgcolor(theme::hover_tint())));
                hover.layer.setHidden(false);
                hover.target = Some(target);
            });
        }

        fn hide_hover(&mut self) {
            if let Some(hover) = self.hover.as_mut() {
                if hover.target.take().is_some() {
                    with_no_actions(|| hover.layer.setHidden(true));
                }
            }
        }

        // Cached rows keep their hitboxes between frames. Check the live hit test even
        // when the list didn't paint, e.g. when a dialog covers it or the pointer exits.
        pub fn finish_hover(host: &Entity<Self>, window: &mut Window, cx: &mut App) {
            let check = {
                let host = host.clone();
                move |window: &Window, cx: &mut App| {
                    let layers = host.read(cx);
                    let Some((id, bounds)) = layers.hover.as_ref().and_then(|h| h.target) else {
                        return;
                    };
                    if !id.is_hovered(window) || !layers.allows_hover(bounds) || cx.has_active_drag() {
                        host.update(cx, |h, _| h.hide_hover());
                    }
                }
            };
            check(window, cx);
            window.on_mouse_event(move |_: &MouseMoveEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture {
                    check(window, cx);
                }
            });
            let host = host.clone();
            window.on_mouse_event(move |_: &MouseExitEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture {
                    host.update(cx, |h, _| h.hide_hover());
                }
            });
        }

        pub fn begin_frame(&mut self, allow_native: bool) {
            self.frame_gen = self.frame_gen.wrapping_add(1);
            if self.frame_gen == 0 {
                self.frame_gen = 1;
            }
            self.tooltip = None;
            self.allow_native = allow_native;
            self.allow_hover = allow_native;
            if !self.allowed() {
                self.hide_all();
            }
        }

        pub fn allowed(&self) -> bool {
            self.allow_native
        }

        pub fn set_tooltip_bounds(&mut self, bounds: Bounds<Pixels>) {
            self.tooltip = Some(bounds);
        }

        fn allows_layer(&self, bounds: Bounds<Pixels>) -> bool {
            self.allowed() && !self.tooltip.is_some_and(|tip| tip.intersects(&bounds))
        }

        fn hide_all(&mut self) {
            let hide_wf = self.waveform.as_ref().is_some_and(|w| w.visible);
            let hide_bars = self.bars.as_ref().is_some_and(|b| b.visible);
            if !hide_wf && !hide_bars {
                return;
            }
            with_no_actions(|| {
                if hide_wf {
                    if let Some(wf) = self.waveform.as_mut() {
                        wf.hide();
                    }
                }
                if hide_bars {
                    if let Some(bars) = self.bars.as_mut() {
                        bars.hide();
                    }
                }
            });
        }

        pub fn end_frame(&mut self) {
            let allowed = self.allowed();
            let hide_wf = self
                .waveform
                .as_ref()
                .is_some_and(|w| w.visible && (!allowed || self.waveform_claimed_gen != self.frame_gen));
            let hide_bars = self
                .bars
                .as_ref()
                .is_some_and(|b| b.visible && (!allowed || self.bars_claimed_gen != self.frame_gen));
            if !hide_wf && !hide_bars {
                return;
            }
            with_no_actions(|| {
                if hide_wf {
                    if let Some(wf) = self.waveform.as_mut() {
                        wf.hide();
                    }
                }
                if hide_bars {
                    if let Some(bars) = self.bars.as_mut() {
                        bars.hide();
                    }
                }
            });
        }

        pub fn sync_waveform(&mut self, spec: WaveformLayerSpec<'_>, window: &Window) -> bool {
            if !self.allows_layer(spec.bounds) {
                if self.waveform.as_ref().is_some_and(|w| w.visible) {
                    with_no_actions(|| {
                        if let Some(wf) = self.waveform.as_mut() {
                            wf.hide();
                        }
                    });
                }
                return false;
            }
            let width = f32::from(spec.bounds.size.width);
            let height = f32::from(spec.bounds.size.height);
            if width <= 0.0 || height <= 0.0 {
                return false;
            }
            let Some(parent_layer) = gpui_backing_layer(window) else {
                return false;
            };
            let wf = self
                .waveform
                .get_or_insert_with(|| WaveformLayers::attach(&parent_layer));

            let ink_bgra = hsla_to_bgra(spec.ink);
            let unplayed_bgra = hsla_to_bgra(spec.unplayed);
            let brand_bgra = hsla_to_bgra(spec.brand);
            let image_key = WaveformImageKey {
                track_id: spec.track_id.map(str::to_string),
                waveform_ptr: Arc::as_ptr(spec.waveform) as usize,
                waveform_len: spec.waveform.peaks.len(),
                width_bits: width.to_bits(),
                height_bits: height.to_bits(),
                scale_bits: spec.scale.to_bits(),
                duration_bits: spec.duration.to_bits(),
                marker_range: spec.marker_range,
                ink: ink_bgra,
                unplayed: unplayed_bgra,
                bar_width_bits: spec.bar_width.to_bits(),
                bar_gap_bits: spec.bar_gap.to_bits(),
                bar_radius_bits: spec.bar_radius.to_bits(),
            };

            let needs_images = wf.image_key.as_ref() != Some(&image_key);
            let new_images = if needs_images {
                let Some(imgs) = rasterize_waveform_cgimages(
                    spec.waveform,
                    (width, height, spec.scale),
                    spec.duration,
                    spec.marker_range,
                    (ink_bgra, unplayed_bgra),
                    (spec.bar_width, spec.bar_gap, spec.bar_radius),
                ) else {
                    return false;
                };
                Some(imgs)
            } else {
                None
            };

            let root_rect = gpui_bounds_to_ca_rect(spec.bounds, &parent_layer);
            let width_f64 = f64::from(width);
            let height_f64 = f64::from(height);
            let cursor_w = f64::from(spec.cursor_width);
            let size_changed =
                (wf.width - width_f64).abs() > 1e-3 || (wf.height - height_f64).abs() > 1e-3;

            with_no_actions(|| {
                wf.root.setFrame(root_rect);
                wf.root.setCornerRadius(CGFloat::from(spec.corner_radius));
                wf.root.setHidden(false);
                wf.visible = true;

                let local_rect = CGRect::new(
                    CGPoint::new(0.0, 0.0),
                    CGSize::new(width_f64, height_f64),
                );
                if size_changed || new_images.is_some() {
                    wf.unplayed.setFrame(local_rect);
                    wf.played.setFrame(local_rect);
                    wf.width = width_f64;
                    wf.height = height_f64;
                    wf.cursor_width = cursor_w;
                    wf.anim = None;
                }
                if let Some((played_img, unplayed_img)) = new_images {
                    let scale = CGFloat::from(spec.scale);
                    wf.played.setContentsScale(scale);
                    wf.unplayed.setContentsScale(scale);
                    unsafe {
                        let played_obj: &AnyObject =
                            &*(CFRetained::as_ptr(&played_img).as_ptr().cast::<AnyObject>());
                        let unplayed_obj: &AnyObject =
                            &*(CFRetained::as_ptr(&unplayed_img).as_ptr().cast::<AnyObject>());
                        wf.played.setContents(Some(played_obj));
                        wf.unplayed.setContents(Some(unplayed_obj));
                    }
                    wf.image_key = Some(image_key);
                }
                if wf.brand_bgra != Some(brand_bgra) {
                    let color = hsla_to_cgcolor(spec.brand);
                    wf.cursor.setBackgroundColor(Some(&color));
                    wf.cursor.setCornerRadius(CGFloat::from(spec.bar_radius));
                    wf.brand_bgra = Some(brand_bgra);
                }

                let progress = if spec.duration > 0.0 {
                    (spec.position / spec.duration).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let live_x = progress * width_f64;
                let max_cursor = (width_f64 - cursor_w).max(0.0);

                if spec.playing && !spec.scrubbing && spec.duration > 0.0 && spec.advancing > 0.0 {
                    let now_media = CACurrentMediaTime();
                    let keep_existing = wf.anim.is_some_and(|a| {
                        (a.width - width_f64).abs() < 1e-3
                            && (a.height - height_f64).abs() < 1e-3
                            && (a.duration - spec.duration).abs() < 1e-3
                            && (a.rate - spec.advancing).abs() < 1e-4
                            && (a.predicted_x(now_media) - live_x).abs() < DRIFT_TOLERANCE_PX
                    });
                    if !keep_existing {
                        wf.start_linear_sweep(
                            live_x,
                            width_f64,
                            height_f64,
                            cursor_w,
                            max_cursor,
                            spec.duration,
                            spec.advancing,
                            now_media,
                        );
                    }
                } else {
                    wf.set_static_x(live_x, height_f64, cursor_w, max_cursor);
                }
            });

            self.waveform_claimed_gen = self.frame_gen;
            true
        }

        /// Updates the waveform playhead & played clip directly in Core Animation during a mouse
        /// drag, bypassing full-window GPUI redraws for 120 Hz zero-spike scrubbing (#83).
        pub fn scrub_waveform(&mut self, fraction: f64) -> bool {
            if !self.allowed() {
                return false;
            }
            let Some(wf) = self.waveform.as_mut().filter(|w| w.visible && w.width > 0.0) else {
                return false;
            };
            let x = fraction.clamp(0.0, 1.0) * wf.width;
            let max_cursor = (wf.width - wf.cursor_width).max(0.0);
            let h = wf.height;
            let cw = wf.cursor_width;
            with_no_actions(|| {
                wf.set_static_x(x, h, cw, max_cursor);
            });
            true
        }

        pub fn sync_bars(
            &mut self,
            slot: Bounds<Pixels>,
            clip: Bounds<Pixels>,
            brand: Hsla,
            window: &Window,
        ) -> bool {
            let visible_rect = slot.intersect(&clip);
            if !self.allows_layer(visible_rect) {
                if self.bars.as_ref().is_some_and(|b| b.visible) {
                    with_no_actions(|| {
                        if let Some(bars) = self.bars.as_mut() {
                            bars.hide();
                        }
                    });
                }
                return false;
            }
            if visible_rect.is_empty() {
                return false;
            }
            let Some(parent_layer) = gpui_backing_layer(window) else {
                return false;
            };
            let bars = self
                .bars
                .get_or_insert_with(|| BarsLayers::attach(&parent_layer));

            let clip_ca = gpui_bounds_to_ca_rect(clip, &parent_layer);
            let slot_ca = gpui_bounds_to_ca_rect(slot, &parent_layer);
            // Express `slot_ca` in `clip_layer`'s local coordinate system (both share the same
            // parent orientation).
            let rel_slot = CGRect::new(
                CGPoint::new(
                    slot_ca.origin.x - clip_ca.origin.x,
                    slot_ca.origin.y - clip_ca.origin.y,
                ),
                slot_ca.size,
            );
            let brand_bgra = hsla_to_bgra(brand);

            with_no_actions(|| {
                bars.clip.setFrame(clip_ca);
                bars.slot.setFrame(rel_slot);
                bars.clip.setHidden(false);
                bars.visible = true;

                if bars.brand_bgra != Some(brand_bgra) {
                    let color = hsla_to_cgcolor(brand);
                    for layer in &bars.bars {
                        layer.setBackgroundColor(Some(&color));
                    }
                    bars.brand_bgra = Some(brand_bgra);
                }
                if !bars.animating {
                    bars.start_animations(slot_ca.size.width, slot_ca.size.height);
                }
            });

            self.bars_claimed_gen = self.frame_gen;
            true
        }
    }

    impl WaveformLayers {
        fn attach(parent: &CALayer) -> Self {
            let root = CALayer::new();
            let unplayed = CALayer::new();
            let played_clip = CALayer::new();
            let played = CALayer::new();
            let cursor = CALayer::new();

            with_no_actions(|| {
                root.setMasksToBounds(true);
                root.setHidden(true);

                played_clip.setMasksToBounds(true);
                played_clip.setAnchorPoint(CGPoint::new(0.0, 0.0));
                played_clip.setPosition(CGPoint::new(0.0, 0.0));
                played_clip.addSublayer(&played);

                cursor.setAnchorPoint(CGPoint::new(0.0, 0.0));

                root.addSublayer(&unplayed);
                root.addSublayer(&played_clip);
                root.addSublayer(&cursor);
                parent.addSublayer(&root);
            });

            Self {
                root,
                unplayed,
                played_clip,
                played,
                cursor,
                image_key: None,
                brand_bgra: None,
                width: 0.0,
                height: 0.0,
                cursor_width: 2.0,
                visible: false,
                anim: None,
            }
        }

        fn hide(&mut self) {
            self.root.setHidden(true);
            let key = NSString::from_str("playhead");
            self.played_clip.removeAnimationForKey(&key);
            self.cursor.removeAnimationForKey(&key);
            self.visible = false;
            self.anim = None;
        }

        fn set_static_x(&mut self, x: f64, height: f64, cursor_w: f64, max_cursor: f64) {
            let key = NSString::from_str("playhead");
            self.played_clip.removeAnimationForKey(&key);
            self.cursor.removeAnimationForKey(&key);
            self.anim = None;

            let split_x = x.clamp(0.0, self.width);
            let cursor_x = x.clamp(0.0, max_cursor);
            self.played_clip.setBounds(CGRect::new(
                CGPoint::new(0.0, 0.0),
                CGSize::new(split_x, height),
            ));
            self.cursor.setBounds(CGRect::new(
                CGPoint::new(0.0, 0.0),
                CGSize::new(cursor_w, height),
            ));
            self.cursor.setPosition(CGPoint::new(cursor_x, 0.0));
        }

        #[allow(clippy::too_many_arguments)]
        fn start_linear_sweep(
            &mut self,
            start_x: f64,
            width: f64,
            height: f64,
            cursor_w: f64,
            max_cursor: f64,
            duration: f64,
            rate: f64,
            now_media: f64,
        ) {
            let key = NSString::from_str("playhead");
            let remaining_frac = ((width - start_x) / width).clamp(0.0, 1.0);
            let remaining_wall = remaining_frac * (duration / rate);
            if remaining_wall <= 1e-3 {
                self.set_static_x(width, height, cursor_w, max_cursor);
                return;
            }

            let linear = CAMediaTimingFunction::functionWithName(unsafe {
                kCAMediaTimingFunctionLinear
            });
            let fill_forwards = unsafe { kCAFillModeForwards };

            // 1. Played-bars clip sweeps from `start_x` to `width` linearly.
            self.played_clip.setBounds(CGRect::new(
                CGPoint::new(0.0, 0.0),
                CGSize::new(width, height),
            ));
            let clip_anim = CABasicAnimation::animationWithKeyPath(Some(&NSString::from_str(
                "bounds.size.width",
            )));
            let from_w = NSNumber::new_f64(start_x);
            let to_w = NSNumber::new_f64(width);
            unsafe {
                clip_anim.setFromValue(Some(&from_w));
                clip_anim.setToValue(Some(&to_w));
            }
            clip_anim.setDuration(remaining_wall);
            clip_anim.setTimingFunction(Some(&linear));
            clip_anim.setFillMode(fill_forwards);
            clip_anim.setRemovedOnCompletion(false);
            self.played_clip.addAnimation_forKey(&clip_anim, Some(&key));

            // 2. Cursor sweeps at the exact same pixel velocity and parks at `max_cursor`.
            self.cursor.setBounds(CGRect::new(
                CGPoint::new(0.0, 0.0),
                CGSize::new(cursor_w, height),
            ));
            let start_cursor = start_x.clamp(0.0, max_cursor);
            if start_cursor < max_cursor {
                let cursor_wall = ((max_cursor - start_cursor) / width) * (duration / rate);
                self.cursor.setPosition(CGPoint::new(max_cursor, 0.0));
                let cur_anim = CABasicAnimation::animationWithKeyPath(Some(&NSString::from_str(
                    "position.x",
                )));
                let from_x = NSNumber::new_f64(start_cursor);
                let to_x = NSNumber::new_f64(max_cursor);
                unsafe {
                    cur_anim.setFromValue(Some(&from_x));
                    cur_anim.setToValue(Some(&to_x));
                }
                cur_anim.setDuration(cursor_wall.max(1e-3));
                cur_anim.setTimingFunction(Some(&linear));
                cur_anim.setFillMode(fill_forwards);
                cur_anim.setRemovedOnCompletion(false);
                self.cursor.addAnimation_forKey(&cur_anim, Some(&key));
            } else {
                self.cursor.removeAnimationForKey(&key);
                self.cursor.setPosition(CGPoint::new(max_cursor, 0.0));
            }

            self.anim = Some(PlayheadAnim {
                width,
                height,
                duration,
                rate,
                start_media: now_media,
                start_x,
            });
        }
    }

    impl BarsLayers {
        fn attach(parent: &CALayer) -> Self {
            let clip = CALayer::new();
            let slot = CALayer::new();
            let bars = std::array::from_fn(|_| CALayer::new());

            with_no_actions(|| {
                clip.setMasksToBounds(true);
                clip.setHidden(true);
                for bar in &bars {
                    bar.setAnchorPoint(CGPoint::new(0.5, 0.5));
                    bar.setCornerRadius(CGFloat::from(TRACK_BAR_RADIUS));
                    slot.addSublayer(bar);
                }
                clip.addSublayer(&slot);
                parent.addSublayer(&clip);
            });

            Self {
                clip,
                slot,
                bars,
                brand_bgra: None,
                visible: false,
                animating: false,
            }
        }

        fn hide(&mut self) {
            self.clip.setHidden(true);
            let h_key = NSString::from_str("bar_height");
            let o_key = NSString::from_str("bar_opacity");
            for bar in &self.bars {
                bar.removeAnimationForKey(&h_key);
                bar.removeAnimationForKey(&o_key);
            }
            self.visible = false;
            self.animating = false;
        }

        fn start_animations(&mut self, slot_w: f64, slot_h: f64) {
            let total_w = f64::from(TRACK_BAR_WIDTH * 4.0 + TRACK_BAR_GAP * 3.0);
            let start_x = (slot_w - total_w) * 0.5;
            let mid_y = slot_h * 0.5;

            let now_motion = crate::widgets::motion::now();
            let now_ca = CACurrentMediaTime();
            let key_times: Vec<Retained<NSNumber>> = KEYFRAMES
                .iter()
                .map(|(at, _, _)| NSNumber::new_f64(*at))
                .collect();
            let key_times_arr = NSArray::from_retained_slice(&key_times);
            let ease = CAMediaTimingFunction::functionWithName(unsafe {
                kCAMediaTimingFunctionEaseInEaseOut
            });
            let timing_fns: Vec<Retained<CAMediaTimingFunction>> =
                (0..KEYFRAMES.len().saturating_sub(1))
                    .map(|_| ease.clone())
                    .collect();
            let timing_arr = NSArray::from_retained_slice(&timing_fns);

            let opacity_vals: Vec<Retained<AnyObject>> = KEYFRAMES
                .iter()
                .map(|(_, _, opacity)| {
                    Retained::into_super(Retained::into_super(Retained::into_super(
                        NSNumber::new_f32(*opacity),
                    )))
                })
                .collect();
            let opacity_arr = NSArray::from_retained_slice(&opacity_vals);

            let h_path = NSString::from_str("bounds.size.height");
            let o_path = NSString::from_str("opacity");
            let h_key = NSString::from_str("bar_height");
            let o_key = NSString::from_str("bar_opacity");

            for (index, ((bar, base_h), delay)) in self
                .bars
                .iter()
                .zip(TRACK_BAR_HEIGHTS)
                .zip(DELAYS)
                .enumerate()
            {
                let cx = start_x
                    + index as f64 * f64::from(TRACK_BAR_WIDTH + TRACK_BAR_GAP)
                    + f64::from(TRACK_BAR_WIDTH) * 0.5;
                bar.setBounds(CGRect::new(
                    CGPoint::new(0.0, 0.0),
                    CGSize::new(f64::from(TRACK_BAR_WIDTH), f64::from(base_h)),
                ));
                bar.setPosition(CGPoint::new(cx, mid_y));

                // Phase-lock to `motion::now()` so play/pause crossfade handover never jumps.
                let elapsed = (now_motion - delay).max(0.0) % CYCLE_SECONDS;
                let begin_time = now_ca - elapsed;

                let height_vals: Vec<Retained<AnyObject>> = KEYFRAMES
                    .iter()
                    .map(|(_, scale, _)| {
                        Retained::into_super(Retained::into_super(Retained::into_super(
                            NSNumber::new_f32(base_h * *scale),
                        )))
                    })
                    .collect();
                let height_arr = NSArray::from_retained_slice(&height_vals);

                let h_anim = CAKeyframeAnimation::animationWithKeyPath(Some(&h_path));
                unsafe { h_anim.setValues(Some(&height_arr)) };
                h_anim.setKeyTimes(Some(&key_times_arr));
                h_anim.setTimingFunctions(Some(&timing_arr));
                h_anim.setDuration(CYCLE_SECONDS);
                h_anim.setRepeatCount(f32::INFINITY);
                h_anim.setBeginTime(begin_time);
                h_anim.setRemovedOnCompletion(false);
                bar.addAnimation_forKey(&h_anim, Some(&h_key));

                let o_anim = CAKeyframeAnimation::animationWithKeyPath(Some(&o_path));
                unsafe { o_anim.setValues(Some(&opacity_arr)) };
                o_anim.setKeyTimes(Some(&key_times_arr));
                o_anim.setTimingFunctions(Some(&timing_arr));
                o_anim.setDuration(CYCLE_SECONDS);
                o_anim.setRepeatCount(f32::INFINITY);
                o_anim.setBeginTime(begin_time);
                o_anim.setRemovedOnCompletion(false);
                bar.addAnimation_forKey(&o_anim, Some(&o_key));
            }
            self.animating = true;
        }
    }

    fn with_no_actions(f: impl FnOnce()) {
        CATransaction::begin();
        CATransaction::setDisableActions(true);
        f();
        CATransaction::commit();
    }

    /// Returns the `CAMetalLayer` backing GPUI's live `NSView` for `window`.
    fn gpui_backing_layer(window: &Window) -> Option<Retained<CALayer>> {
        let handle = HasWindowHandle::window_handle(window).ok()?;
        let RawWindowHandle::AppKit(appkit) = handle.as_raw() else {
            return None;
        };
        // SAFETY: GPUI hands out its live content `NSView`; called on the main thread.
        let view: &NSView = unsafe { appkit.ns_view.cast::<NSView>().as_ref() };
        view.layer()
    }

    fn gpui_bounds_to_ca_rect(bounds: Bounds<Pixels>, parent: &CALayer) -> CGRect {
        let x = f64::from(f32::from(bounds.origin.x));
        let y = f64::from(f32::from(bounds.origin.y));
        let w = f64::from(f32::from(bounds.size.width));
        let h = f64::from(f32::from(bounds.size.height));
        let ca_y = if parent.isGeometryFlipped() {
            y
        } else {
            parent.bounds().size.height - y - h
        };
        CGRect::new(CGPoint::new(x, ca_y), CGSize::new(w, h))
    }

    fn hsla_to_bgra(color: Hsla) -> [u8; 4] {
        let rgb = color.to_rgb();
        let to_u8 = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        [to_u8(rgb.b), to_u8(rgb.g), to_u8(rgb.r), to_u8(rgb.a)]
    }

    fn hsla_to_cgcolor(color: Hsla) -> CFRetained<CGColor> {
        let rgb = color.to_rgb();
        CGColor::new_srgb(
            f64::from(rgb.r.clamp(0.0, 1.0)),
            f64::from(rgb.g.clamp(0.0, 1.0)),
            f64::from(rgb.b.clamp(0.0, 1.0)),
            f64::from(rgb.a.clamp(0.0, 1.0)),
        )
    }

    fn make_bgra_premul_cgimage(w_px: u32, h_px: u32, bytes: &[u8]) -> Option<CFRetained<CGImage>> {
        let cf_data = CFData::from_bytes(bytes);
        let provider = CGDataProvider::with_cf_data(Some(&cf_data))?;
        let space = CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB }))
            .or_else(CGColorSpace::new_device_rgb)?;
        let bitmap_info = CGBitmapInfo(
            CGImageAlphaInfo::PremultipliedFirst.0 | CGImageByteOrderInfo::Order32Little.0,
        );
        unsafe {
            CGImage::new(
                w_px as usize,
                h_px as usize,
                8,
                32,
                (w_px as usize) * 4,
                Some(&space),
                bitmap_info,
                Some(&provider),
                ptr::null(),
                false,
                CGColorRenderingIntent::RenderingIntentDefault,
            )
        }
    }

    /// Rasterizes the static played and unplayed waveform bars into premultiplied BGRA `CGImage`s
    /// matching GPUI's exact bar SDF geometry and anti-aliasing.
    fn rasterize_waveform_cgimages(
        waveform: &Waveform,
        size_px: (f32, f32, f32),
        duration: f64,
        marker_range: Option<MarkerRange>,
        colors: ([u8; 4], [u8; 4]),
        bar_geom: (f32, f32, f32),
    ) -> Option<(CFRetained<CGImage>, CFRetained<CGImage>)> {
        let (width, height, scale) = size_px;
        let (ink, unplayed) = colors;
        let (bar_width, bar_gap, bar_radius) = bar_geom;
        let bar_stride = bar_width + bar_gap;
        let w_px = (width * scale).round().max(1.0) as u32;
        let h_px = (height * scale).round().max(1.0) as u32;
        if w_px > 8192 || h_px > 1024 {
            return None;
        }
        let byte_len = (w_px as usize).checked_mul(h_px as usize)?.checked_mul(4)?;
        let mut played_buf = vec![0u8; byte_len];
        let mut unplayed_buf = vec![0u8; byte_len];

        let bar_count = ((width + bar_gap) / bar_stride).floor().max(1.0) as usize;
        let columns = waveform.columns_cached(bar_count);
        let mid_y = height * 0.5;
        let max_half = (height * 0.5 - 1.0).max(1.0);
        let radius = bar_radius * scale;

        for (index, &peak) in columns.iter().enumerate() {
            let offset = index as f32 * bar_stride;
            let center_x = offset + bar_width * 0.5;
            let fraction = (center_x / width).clamp(0.0, 1.0);
            let dimmed = marker_range
                .filter(|_| duration > 0.0)
                .is_some_and(|range| range.is_skipped(f64::from(fraction) * duration));
            let bar_alpha = if dimmed { SKIPPED_BAR_ALPHA } else { 1.0 };
            let half = (peak * max_half).max(1.0);

            let px_x0 = offset * scale;
            let px_x1 = (offset + bar_width) * scale;
            let px_y0 = (mid_y - half) * scale;
            let px_y1 = (mid_y + half) * scale;

            let cx = (px_x0 + px_x1) * 0.5;
            let cy = (px_y0 + px_y1) * 0.5;
            let hx = ((px_x1 - px_x0) * 0.5 - radius).max(0.0);
            let hy = ((px_y1 - px_y0) * 0.5 - radius).max(0.0);

            let x_start = (px_x0.floor() as i32).clamp(0, w_px as i32) as u32;
            let x_end = (px_x1.ceil() as i32).clamp(0, w_px as i32) as u32;
            let y_start = (px_y0.floor() as i32).clamp(0, h_px as i32) as u32;
            let y_end = (px_y1.ceil() as i32).clamp(0, h_px as i32) as u32;

            let ink_a = f32::from(ink[3]) * bar_alpha;
            let unplayed_a = f32::from(unplayed[3]) * bar_alpha;

            for py in y_start..y_end {
                let dy = (py as f32 + 0.5 - cy).abs() - hy;
                let row_offset = (py as usize * w_px as usize) * 4;
                for px in x_start..x_end {
                    let dx = (px as f32 + 0.5 - cx).abs() - hx;
                    let dist = (dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0)) - radius;
                    let cov = (0.5 - dist).clamp(0.0, 1.0);
                    if cov <= 0.0 {
                        continue;
                    }
                    let i = row_offset + px as usize * 4;

                    let pa = (ink_a * cov).round();
                    let pf = pa / 255.0;
                    played_buf[i] = (f32::from(ink[0]) * pf).round() as u8;
                    played_buf[i + 1] = (f32::from(ink[1]) * pf).round() as u8;
                    played_buf[i + 2] = (f32::from(ink[2]) * pf).round() as u8;
                    played_buf[i + 3] = pa as u8;

                    let ua = (unplayed_a * cov).round();
                    let uf = ua / 255.0;
                    unplayed_buf[i] = (f32::from(unplayed[0]) * uf).round() as u8;
                    unplayed_buf[i + 1] = (f32::from(unplayed[1]) * uf).round() as u8;
                    unplayed_buf[i + 2] = (f32::from(unplayed[2]) * uf).round() as u8;
                    unplayed_buf[i + 3] = ua as u8;
                }
            }
        }

        let played = make_bgra_premul_cgimage(w_px, h_px, &played_buf)?;
        let unplayed = make_bgra_premul_cgimage(w_px, h_px, &unplayed_buf)?;
        Some((played, unplayed))
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use gpui_kit::{point, px, size};

        #[test]
        fn settings_can_highlight_rows_without_uncovering_playback_layers() {
            let mut host = NativeLayerHost::new();
            let row = Bounds::new(point(px(10.), px(40.)), size(px(200.), px(40.)));
            host.begin_frame(false);
            assert!(!host.allows_hover(row));
            host.allow_row_hover();
            assert!(host.allows_hover(row));
            assert!(!host.allows_layer(row));
            host.set_tooltip_bounds(row);
            assert!(!host.allows_hover(row));
            host.begin_frame(false);
            assert!(!host.allows_hover(row));
            host.begin_frame(true);
            assert!(host.allows_hover(row));
        }

        #[test]
        fn tooltip_only_displaces_overlapping_layers_in_its_window_and_frame() {
            let mut host = NativeLayerHost::new();
            let waveform = Bounds::new(point(px(0.), px(50.)), size(px(500.), px(60.)));
            let bars = Bounds::new(point(px(10.), px(200.)), size(px(16.), px(16.)));
            host.begin_frame(true);
            host.set_tooltip_bounds(Bounds::new(point(px(215.), px(180.)), size(px(70.), px(40.))));
            assert!(host.allows_layer(waveform));
            assert!(host.allows_layer(bars));

            host.begin_frame(true);
            host.set_tooltip_bounds(bars);
            assert!(host.allows_layer(waveform));
            assert!(!host.allows_layer(bars));
            assert!(NativeLayerHost::new().allows_layer(bars));

            host.begin_frame(true);
            assert!(host.allows_layer(bars));
            host.set_tooltip_bounds(waveform);
            assert!(!host.allows_layer(waveform));
            assert!(host.allows_layer(bars));

            host.begin_frame(false);
            assert!(!host.allows_layer(waveform));
            assert!(!host.allows_layer(bars));
        }
    }
}
