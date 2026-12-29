//! Native macOS Core Animation (`CALayer`) compositor for the waveform, now-playing bars
//! and row hover tint. Cached rows keep their hitboxes until the list changes.
//! The main player keeps the last complete waveform in Metal. Core Animation draws
//! just the cursor and bars crossed between frames, so hiding it never clears the strip.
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
//! - **Overlay yield**: whenever any global GPUI overlay could sit above the waveform or bars
//!   (dialogs, menus, toasts, floating Sound dock, active drag, onboarding),
//!   `allow_native` is `false` and GPUI paints them into Metal behind the overlay.
//!   The main waveform can keep moving through a mask when overlay bounds are known, and the
//!   sidebar's selection stays put the same way.
//!   Localized overlays (tooltips and the signal-path popover) yield only the layers and hover
//!   pills they overlap, based on this window’s prepaint bounds.
//! - **Atomic live resize**: GPUI sets `presents_with_transaction = true` during live resize, so
//!   updating `CALayer` frames inside `CATransaction` (`disableActions = true`) during GPUI paint
//!   commits atomically with the Metal frame.
//! - **Cross-platform**: Windows and Linux compile a zero-cost stub (`SUPPORTED = false`) and keep
//!   their GPUI rendering path cleanly intact.

use std::collections::HashMap;
use std::sync::Arc;

#[cfg(not(target_os = "macos"))]
use gpui_kit::Styled;
use gpui_kit::{App, AppContext, BorrowAppContext, Bounds, Entity, Global, Hsla, Pixels, Window, WindowId};
use playhead_model::levels::Channel as LevelChannel;
use playhead_model::marker_range::MarkerRange;
use playhead_model::playback_loop::PlaybackLoop;
use playhead_model::waveform::Waveform;

/// Screen-space rounded rectangle punched out of the native Core Animation waveform layer so
/// GPUI overlays (marker lines, cue flags, hover bubbles, loop borders/clear button, SoundCloud
/// avatars/popups) stay painted above the 120 Hz Core Animation playhead (#104).
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub struct WaveformCutout {
    pub bounds: Bounds<Pixels>,
    /// Corner radii in logical pixels: `[top_left, top_right, bottom_right, bottom_left]`.
    pub corner_radii: [f32; 4],
    /// Fraction of the native image covered by this overlay, from clear to opaque.
    pub opacity: f32,
}

/// Parameters describing a waveform strip (main player or pocket/mini-player scrubber) to be
/// composited in Core Animation.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub struct WaveformLayerSpec<'a> {
    pub bounds: Bounds<Pixels>,
    /// Played width already drawn into Metal. The pocket player has no backing sprites.
    pub backing_split: Option<f32>,
    pub scale: f32,
    pub track_id: Option<&'a str>,
    pub waveform: &'a Arc<Waveform>,
    pub duration: f64,
    pub position: f64,
    pub advancing: f64,
    pub playing: bool,
    pub scrubbing: bool,
    pub marker_range: Option<MarkerRange>,
    pub loop_section: Option<PlaybackLoop>,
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

/// Logical owner of a group of hover hitboxes. Cached views preserve their scope's entries
/// across frames without repainting; repainted views clear and repopulate only their own scope.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(usize)]
pub enum HoverScope {
    Sidebar = 0,
    TrackList = 1,
    Browser = 2,
    Settings = 3,
}

impl HoverScope {
    #[cfg(target_os = "macos")]
    const COUNT: usize = 4;

    #[inline]
    pub const fn bit(self) -> u8 {
        1 << (self as usize)
    }
}

/// Logical owner of a native Core Animation travelling selection pill.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(usize)]
pub enum PillSlot {
    Sidebar = 0,
    Settings = 1,
}

#[cfg(target_os = "macos")]
impl PillSlot {
    const COUNT: usize = 2;
}

/// Logical owner of native Core Animation now-playing equalizer bars.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(usize)]
pub enum BarsSlot {
    TrackList = 0,
    Queue = 1,
}

#[cfg(target_os = "macos")]
impl BarsSlot {
    const COUNT: usize = 2;

    const fn heights(self) -> [f32; 4] {
        match self {
            Self::TrackList => [5.0, 10.0, 7.0, 13.0],
            Self::Queue => [6.0, 12.0, 8.0, 15.0],
        }
    }
}

#[cfg(target_os = "macos")]
pub use mac::{
    dialog_cutout, begin_hover_scope, control_hover, control_hover_line, overlay_occluder, row_hover, scrim,
    waveform_cutout, NativeLayerHost, SUPPORTED,
};

#[cfg(not(target_os = "macos"))]
pub fn begin_hover_scope(_scope: HoverScope) -> gpui_kit::AnyElement {
    use gpui_kit::IntoElement;
    gpui_kit::div().into_any_element()
}

#[cfg(not(target_os = "macos"))]
pub fn overlay_occluder(_shadow_blur_half: f32, _shadow_offset_y: f32) -> gpui_kit::AnyElement {
    use gpui_kit::IntoElement;
    gpui_kit::div().into_any_element()
}

#[cfg(not(target_os = "macos"))]
pub fn waveform_cutout(_corner_radii: [f32; 4]) -> gpui_kit::AnyElement {
    use gpui_kit::IntoElement;
    gpui_kit::div().into_any_element()
}

#[cfg(not(target_os = "macos"))]
pub fn row_hover<E>(row: E, _scope: HoverScope) -> E
where
    E: gpui_kit::InteractiveElement + gpui_kit::Styled,
{
    row.hover(|style| style.bg(crate::theme::hover_tint()))
}

#[cfg(not(target_os = "macos"))]
pub fn control_hover<E>(control: E, _scope: HoverScope, _radius: f32) -> E
where
    E: gpui_kit::InteractiveElement + gpui_kit::Styled,
{
    control.hover(|style| style.bg(crate::theme::hover_tint()))
}

#[cfg(not(target_os = "macos"))]
pub fn control_hover_line<E>(control: E, _scope: HoverScope, _w: f32, _h: f32) -> E {
    control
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

        pub fn set_mounted_scopes(&mut self, _scopes: u8) {}

        pub fn allow_settings_native(&mut self) {}

        pub fn end_frame(&mut self) {}

        pub fn waveform_allowed(&self) -> bool {
            false
        }

        pub fn allowed(&self) -> bool {
            false
        }

        pub fn overlay_blocked(&self, _bounds: Bounds<Pixels>) -> bool {
            false
        }

        pub fn sync_pill(
            &mut self,
            _slot: PillSlot,
            _key: &str,
            _bounds: Bounds<Pixels>,
            _clip: Bounds<Pixels>,
            _animate: bool,
            _window: &Window,
        ) -> bool {
            false
        }

        pub fn clear_pill(&mut self, _slot: PillSlot) {}

        pub fn trigger_settings_fade(
            &mut self,
            _bounds: Bounds<Pixels>,
            _animate: bool,
            _window: &Window,
        ) {
        }

        pub fn sync_waveform(&mut self, _spec: WaveformLayerSpec<'_>, _window: &Window) -> bool {
            false
        }

        pub fn scrub_waveform(&mut self, _fraction: f64) -> bool {
            false
        }

        pub fn sync_bars(
            &mut self,
            _which: BarsSlot,
            _slot: Bounds<Pixels>,
            _clip: Bounds<Pixels>,
            _brand: Hsla,
            _window: &Window,
        ) -> bool {
            false
        }

        pub fn sync_levels(
            &mut self,
            _bounds: Bounds<Pixels>,
            _channels: [LevelChannel; 2],
            _window: &Window,
        ) -> bool {
            false
        }

        pub fn update_levels(&mut self, _channels: [LevelChannel; 2]) -> bool {
            false
        }
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use std::ptr;

    use gpui_kit::{
        canvas, point, px, size, AnyElement, DispatchPhase, Hitbox, HitboxBehavior, HitboxId,
        IntoElement, MouseExitEvent, MouseMoveEvent, ParentElement, Styled,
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

    /// Matches `widgets::now_playing` bar width, gap, and corner radius.
    const TRACK_BAR_WIDTH: f32 = 2.0;
    const TRACK_BAR_GAP: f32 = 1.5;
    const TRACK_BAR_RADIUS: f32 = 1.0;

    /// Matches `features::player::waveform::SKIPPED_BAR_ALPHA` and `loop_region::BAND_ALPHA`.
    const SKIPPED_BAR_ALPHA: f32 = 0.35;
    const LOOP_BAND_ALPHA: f32 = 0.15;

    /// Matches `features::player::levels` LED geometry and alpha constants.
    const LEVEL_UNLIT_ALPHA: f32 = 0.12;
    const LEVEL_SEGMENT_RADIUS: f32 = 1.5;
    const LEVEL_HALO: f32 = 1.5;
    const LEVEL_HALO_RADIUS: f32 = 3.0;
    const LEVEL_HALO_ALPHA: f32 = 0.28;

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
        loop_section: Option<PlaybackLoop>,
        ink: [u8; 4],
        unplayed: [u8; 4],
        brand: [u8; 4],
        bar_width_bits: u32,
        bar_gap_bits: u32,
        bar_radius_bits: u32,
    }

    impl WaveformImageKey {
        /// Whether only the colours differ.
        fn same_shape(&self, other: &Self) -> bool {
            let (ink, unplayed, brand) = (other.ink, other.unplayed, other.brand);
            let recoloured = Self {
                ink,
                unplayed,
                brand,
                ..self.clone()
            };
            recoloured == *other
        }
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    struct LocalCutout {
        x0: i32,
        y0: i32,
        x1: i32,
        y1: i32,
        radii: [u16; 4],
        opacity: u8,
    }

    #[derive(Clone, PartialEq, Eq)]
    struct WaveformMaskKey {
        w_px: u32,
        h_px: u32,
        flip_y: bool,
        cutouts: Vec<LocalCutout>,
    }

    #[derive(Clone, Copy)]
    struct PlayheadAnim {
        width: f64,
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
        backing_split: Option<f64>,
        cursor: Retained<CALayer>,
        mask_layer: Option<Retained<CALayer>>,
        mask_key: Option<WaveformMaskKey>,
        image_key: Option<WaveformImageKey>,
        brand_bgra: Option<[u8; 4]>,
        width: f64,
        height: f64,
        cursor_width: f64,
        visible: bool,
        anim: Option<PlayheadAnim>,
        /// Where the last frame put the layers. `None` once anything else has moved them.
        placed: Option<WaveformPlacement>,
    }

    /// What a frame sets on layers whose bars, mask and colours are unchanged. A frame that would
    /// set the same again skips its transaction: Core Animation may wait on the window server even
    /// for an empty one, which held up every frame of the play button's icon.
    #[derive(Clone, Copy, PartialEq)]
    struct WaveformPlacement {
        frame: CGRect,
        corner_radius: f32,
        split: Option<f64>,
        /// The playhead's x while it stands still; `None` while it sweeps.
        still_x: Option<f64>,
    }

    impl Drop for WaveformLayers {
        fn drop(&mut self) {
            unsafe { self.root.setMask(None) };
            self.root.removeFromSuperlayer();
        }
    }

    struct BarsLayers {
        clip: Retained<CALayer>,
        slot: Retained<CALayer>,
        bars: [Retained<CALayer>; 4],
        heights: [f32; 4],
        brand_bgra: Option<[u8; 4]>,
        mask: Option<Retained<CALayer>>,
        mask_key: Option<WaveformMaskKey>,
        visible: bool,
        animating: bool,
    }

    struct LevelSegmentPair {
        halo: Retained<CALayer>,
        bar: Retained<CALayer>,
        on: bool,
    }

    struct LevelsLayers {
        root: Retained<CALayer>,
        width_bits: u32,
        height_bits: u32,
        is_flipped: bool,
        segment_count: usize,
        segments: Vec<LevelSegmentPair>,
        visible: bool,
    }

    impl Drop for LevelsLayers {
        fn drop(&mut self) {
            self.root.removeFromSuperlayer();
        }
    }

    /// Registers a floating overlay's prepainted bounds (expanded by its drop shadow) so only
    /// native layers and hover pills underneath it yield to Metal, keeping unrelated native
    /// layers (like the sidebar selection pill and waveform) active (#113).
    pub fn overlay_occluder(shadow_blur_half: f32, shadow_offset_y: f32) -> AnyElement {
        canvas(
            move |bounds, window, cx| {
                if bounds.is_empty() {
                    return;
                }
                let top_pad = (shadow_blur_half - shadow_offset_y).max(0.0);
                let bottom_pad = (shadow_blur_half + shadow_offset_y).max(0.0);
                let rect = Bounds::new(
                    point(
                        bounds.origin.x - px(shadow_blur_half),
                        bounds.origin.y - px(top_pad),
                    ),
                    size(
                        bounds.size.width + px(shadow_blur_half * 2.0),
                        bounds.size.height + px(top_pad + bottom_pad),
                    ),
                );
                host(window, cx).update(cx, |h, _| h.add_occluder_bounds(rect));
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0()
        .into_any_element()
    }

    /// Registers an overlay element's prepainted bounds (clipped to its content mask) as a cutout
    /// in the native macOS waveform layer so markers, bubbles, loop controls, and SoundCloud
    /// avatars stay rendered cleanly above the 120 Hz Core Animation playhead (#104).
    pub fn waveform_cutout(corner_radii: [f32; 4]) -> AnyElement {
        cutout(corner_radii, 1.0)
    }

    pub fn dialog_cutout(opacity: f32) -> AnyElement {
        cutout([0.0; 4], opacity)
    }

    fn cutout(corner_radii: [f32; 4], opacity: f32) -> AnyElement {
        canvas(
            move |bounds, window, cx| {
                let clipped = bounds.intersect(&window.content_mask().bounds);
                if clipped.is_empty() {
                    return;
                }
                host(window, cx).update(cx, |h, _| {
                    h.add_waveform_cutout(WaveformCutout {
                        bounds: clipped,
                        corner_radii,
                        opacity,
                    });
                });
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0()
        .into_any_element()
    }

    /// Placed in a dialog's scrim: dims the playback layers, which draw above GPUI's window, as
    /// much as the scrim dims the window. `alpha` is the scrim's strength in this frame.
    pub fn scrim(alpha: f32) -> AnyElement {
        canvas(
            move |_, window, cx| host(window, cx).update(cx, |h, _| h.add_scrim(alpha)),
            |_, _, _, _| {},
        )
        .absolute()
        .size_0()
        .into_any_element()
    }

    impl Drop for BarsLayers {
        fn drop(&mut self) {
            self.clip.removeFromSuperlayer();
        }
    }

    /// Placed at the start of a view that registers native hover targets so repainting that view
    /// replaces its stale hitboxes while cached frames leave the previous hitboxes intact.
    pub fn begin_hover_scope(scope: HoverScope) -> AnyElement {
        canvas(
            |_, _, _| {},
            move |_, _, window, cx| {
                host(window, cx).update(cx, |h, _| h.clear_hover_scope(scope));
            },
        )
        .absolute()
        .size_0()
        .into_any_element()
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum HoverKind {
        Row,
        Control,
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum HoverColor {
        Tint,
        LineStrong,
    }

    impl HoverColor {
        fn resolve(self) -> Hsla {
            match self {
                Self::Tint => theme::hover_tint(),
                Self::LineStrong => theme::line_strong(),
            }
        }
    }

    #[derive(Clone, Copy)]
    struct HoverEntry {
        id: HitboxId,
        /// Visual rect drawn by the CALayer (may be a centered line inside the hitbox).
        visual_bounds: Bounds<Pixels>,
        radius: f32,
        color: HoverColor,
    }

    #[derive(Clone, Copy, PartialEq)]
    struct ActiveHoverTarget {
        id: HitboxId,
        bounds: Bounds<Pixels>,
        radius_bits: u32,
        color: HoverColor,
    }

    fn attach_hover<E>(
        el: E,
        scope: HoverScope,
        kind: HoverKind,
        radius: f32,
        color: HoverColor,
        centered_size: Option<(f32, f32)>,
    ) -> E
    where
        E: ParentElement,
    {
        el.child(
            canvas(
                |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
                move |_, hitbox: Hitbox, window, cx| {
                    let clipped = hitbox.bounds.intersect(&hitbox.content_mask.bounds);
                    if clipped.is_empty() {
                        return;
                    }
                    let visual_bounds = match centered_size {
                        Some((w, h)) => {
                            let cx_pt = f32::from(hitbox.bounds.origin.x)
                                + (f32::from(hitbox.bounds.size.width) - w) * 0.5;
                            let cy_pt = f32::from(hitbox.bounds.origin.y)
                                + (f32::from(hitbox.bounds.size.height) - h) * 0.5;
                            Bounds::new(point(px(cx_pt), px(cy_pt)), size(px(w), px(h)))
                                .intersect(&hitbox.content_mask.bounds)
                        }
                        None => clipped,
                    };
                    if visual_bounds.is_empty() {
                        return;
                    }
                    host(window, cx).update(cx, |h, _| {
                        h.push_hover(
                            scope,
                            kind,
                            HoverEntry {
                                id: hitbox.id,
                                visual_bounds,
                                radius,
                                color,
                            },
                        );
                    });
                },
            )
            .absolute()
            .inset_0(),
        )
    }

    /// Hovering a GPUI div invalidates its entire containing view. Keep the hit test in
    /// GPUI (including clipping and occlusion), and drive one shared `CALayer` from a single
    /// window-level mouse listener instead of per-row listeners.
    pub fn row_hover<E: ParentElement>(row: E, scope: HoverScope) -> E {
        attach_hover(
            row,
            scope,
            HoverKind::Row,
            theme::RADIUS_SM,
            HoverColor::Tint,
            None,
        )
    }

    /// Zero-redraw native hover pill for inline controls (row hearts, menu triggers, disclosure
    /// chevrons, header buttons) inside cached lists/sidebars.
    pub fn control_hover<E: ParentElement>(control: E, scope: HoverScope, radius: f32) -> E {
        attach_hover(
            control,
            scope,
            HoverKind::Control,
            radius,
            HoverColor::Tint,
            None,
        )
    }

    /// Zero-redraw native hover indicator line (e.g. column resize handle).
    pub fn control_hover_line<E: ParentElement>(
        control: E,
        scope: HoverScope,
        line_width: f32,
        line_height: f32,
    ) -> E {
        attach_hover(
            control,
            scope,
            HoverKind::Control,
            line_width * 0.5,
            HoverColor::LineStrong,
            Some((line_width, line_height)),
        )
    }

    struct HoverLayer {
        layer: Retained<CALayer>,
        target: Option<ActiveHoverTarget>,
        color_bgra: Option<[u8; 4]>,
        cached_cgcolor: Option<CFRetained<CGColor>>,
        radius_bits: u32,
        visible: bool,
    }

    impl HoverLayer {
        fn attach(parent: &CALayer) -> Self {
            let layer = CALayer::new();
            layer.setHidden(true);
            parent.addSublayer(&layer);
            Self {
                layer,
                target: None,
                color_bgra: None,
                cached_cgcolor: None,
                radius_bits: f32::NAN.to_bits(),
                visible: false,
            }
        }

        fn apply_with_geom(
            &mut self,
            target: Option<ActiveHoverTarget>,
            parent_height: f64,
            is_flipped: bool,
        ) {
            match target {
                Some(t) => {
                    let hsla = t.color.resolve();
                    let bgra = hsla_to_bgra(hsla);
                    if self.color_bgra != Some(bgra) {
                        let cg = hsla_to_cgcolor(hsla);
                        self.layer.setBackgroundColor(Some(&cg));
                        self.cached_cgcolor = Some(cg);
                        self.color_bgra = Some(bgra);
                    }
                    if self.radius_bits != t.radius_bits {
                        let radius = f32::from_bits(t.radius_bits);
                        let max_r = (f32::from(t.bounds.size.width)
                            .min(f32::from(t.bounds.size.height))
                            * 0.5)
                            .max(0.0);
                        self.layer.setCornerRadius(CGFloat::from(radius.min(max_r)));
                        self.radius_bits = t.radius_bits;
                    }
                    self.layer.setFrame(gpui_bounds_to_ca_rect_geom(
                        t.bounds,
                        parent_height,
                        is_flipped,
                    ));
                    if !self.visible {
                        self.layer.setHidden(false);
                        self.visible = true;
                    }
                    self.target = Some(t);
                }
                None => {
                    self.hide();
                }
            }
        }

        fn hide(&mut self) {
            self.target = None;
            if self.visible {
                self.layer.setHidden(true);
                self.visible = false;
            }
        }
    }

    impl Drop for HoverLayer {
        fn drop(&mut self) {
            self.layer.removeFromSuperlayer();
        }
    }

    #[derive(Default)]
    struct HoverBucket {
        rows: Vec<HoverEntry>,
        controls: Vec<HoverEntry>,
    }

    struct PillLayer {
        clip: Retained<CALayer>,
        pill: Retained<CALayer>,
        key: Option<String>,
        last_rect: Option<CGRect>,
        last_clip: Option<CGRect>,
        color_bgra: Option<[u8; 4]>,
        cached_cgcolor: Option<CFRetained<CGColor>>,
        mask: Option<Retained<CALayer>>,
        mask_key: Option<WaveformMaskKey>,
        row_bounds: Option<Bounds<Pixels>>,
        row_clip: Bounds<Pixels>,
        visible: bool,
    }

    impl PillLayer {
        fn attach(parent: &CALayer) -> Self {
            let clip = CALayer::new();
            let pill = CALayer::new();
            clip.setMasksToBounds(true);
            clip.setHidden(true);
            pill.setCornerRadius(CGFloat::from(theme::RADIUS_SM));
            clip.addSublayer(&pill);
            parent.addSublayer(&clip);
            Self {
                clip,
                pill,
                key: None,
                last_rect: None,
                last_clip: None,
                color_bgra: None,
                cached_cgcolor: None,
                mask: None,
                mask_key: None,
                row_bounds: None,
                row_clip: Bounds::default(),
                visible: false,
            }
        }

        fn set_color(&mut self, color: Hsla) {
            let bgra = hsla_to_bgra(color);
            if self.color_bgra != Some(bgra) {
                let cg = hsla_to_cgcolor(color);
                self.pill.setBackgroundColor(Some(&cg));
                self.cached_cgcolor = Some(cg);
                self.color_bgra = Some(bgra);
            }
        }

        /// Cuts the overlays in `key` out of the pill.
        fn set_mask(&mut self, key: Option<WaveformMaskKey>) {
            if self.mask_key != key {
                mask_layer(&self.pill, &mut self.mask, key.as_ref());
                self.mask_key = key;
            }
        }

        fn hide(&mut self) {
            if self.visible {
                self.clip.setHidden(true);
                self.visible = false;
            }
        }

        fn clear(&mut self) {
            self.row_bounds = None;
            self.key = None;
            self.last_rect = None;
            self.last_clip = None;
            self.hide();
        }
    }

    impl Drop for PillLayer {
        fn drop(&mut self) {
            self.clip.removeFromSuperlayer();
        }
    }

    struct SettingsFadeLayer {
        layer: Retained<CALayer>,
        color_bgra: Option<[u8; 4]>,
        cached_cgcolor: Option<CFRetained<CGColor>>,
    }

    impl SettingsFadeLayer {
        fn attach(parent: &CALayer) -> Self {
            let layer = CALayer::new();
            layer.setOpacity(0.0);
            layer.setHidden(true);
            parent.addSublayer(&layer);
            Self {
                layer,
                color_bgra: None,
                cached_cgcolor: None,
            }
        }
    }

    impl Drop for SettingsFadeLayer {
        fn drop(&mut self) {
            self.layer.removeFromSuperlayer();
        }
    }

    pub struct NativeLayerHost {
        row_hover: Option<HoverLayer>,
        control_hover: Option<HoverLayer>,
        hover_buckets: [HoverBucket; HoverScope::COUNT],
        mounted_scopes: u8,
        allow_hover: bool,
        allow_settings: bool,
        backing_layer: Option<(Retained<CALayer>, f64, bool)>,
        pills: [Option<PillLayer>; PillSlot::COUNT],
        settings_fade: Option<SettingsFadeLayer>,
        frame_gen: u64,
        allow_native: bool,
        /// Overlays are up, but the playback layers may run on with the overlays masked out.
        masked: bool,
        /// Likewise for the sidebar's selection, which has no playback to follow.
        masked_selection: bool,
        /// How much light the scrims over the playback layers let through.
        light: f32,
        occluders: Vec<Bounds<Pixels>>,
        waveform_cutouts: Vec<WaveformCutout>,
        waveform: Option<WaveformLayers>,
        waveform_claimed_gen: u64,
        bars: [Option<BarsLayers>; BarsSlot::COUNT],
        bars_claimed_gen: [u64; BarsSlot::COUNT],
        levels: Option<LevelsLayers>,
        levels_claimed_gen: u64,
    }

    impl NativeLayerHost {
        pub(super) fn new() -> Self {
            Self {
                row_hover: None,
                control_hover: None,
                hover_buckets: std::array::from_fn(|_| HoverBucket::default()),
                mounted_scopes: HoverScope::Sidebar.bit()
                    | HoverScope::TrackList.bit()
                    | HoverScope::Browser.bit(),
                allow_hover: true,
                allow_settings: false,
                backing_layer: None,
                pills: [None, None],
                settings_fade: None,
                frame_gen: 0,
                allow_native: true,
                masked: false,
                masked_selection: false,
                light: 1.0,
                occluders: Vec::new(),
                waveform_cutouts: Vec::new(),
                waveform: None,
                waveform_claimed_gen: 0,
                bars: [None, None],
                bars_claimed_gen: [0; BarsSlot::COUNT],
                levels: None,
                levels_claimed_gen: 0,
            }
        }

        pub fn set_mounted_scopes(&mut self, scopes: u8) {
            self.mounted_scopes = scopes;
        }

        pub fn allow_settings_native(&mut self) {
            self.allow_hover = true;
            self.allow_settings = true;
        }

        #[cfg(test)]
        pub fn allow_row_hover(&mut self) {
            self.allow_settings_native();
        }

        fn clear_hover_scope(&mut self, scope: HoverScope) {
            let bucket = &mut self.hover_buckets[scope as usize];
            bucket.rows.clear();
            bucket.controls.clear();
            // A cached sidebar keeps its selection. A repaint must claim it again, since
            // collapsing a group can remove the selected row without changing the source.
            if scope == HoverScope::Sidebar {
                if let Some(pill) = &mut self.pills[PillSlot::Sidebar as usize] {
                    pill.row_bounds = None;
                }
            }
        }

        fn push_hover(&mut self, scope: HoverScope, kind: HoverKind, entry: HoverEntry) {
            let bucket = &mut self.hover_buckets[scope as usize];
            match kind {
                HoverKind::Row => bucket.rows.push(entry),
                HoverKind::Control => bucket.controls.push(entry),
            }
        }

        fn is_occluded(&self, bounds: Bounds<Pixels>) -> bool {
            self.occluders.iter().any(|rect| rect.intersects(&bounds))
        }

        fn allows_hover(&self, bounds: Bounds<Pixels>) -> bool {
            self.allow_hover && !self.is_occluded(bounds)
        }

        pub fn allows_pill(&self, slot: PillSlot) -> bool {
            match slot {
                PillSlot::Sidebar => self.allow_native || self.masked_selection,
                PillSlot::Settings => self.allow_settings,
            }
        }

        fn active_scopes_in_z_order(&self) -> &'static [HoverScope] {
            if self.allow_settings {
                &[HoverScope::Settings]
            } else {
                &[HoverScope::TrackList, HoverScope::Browser, HoverScope::Sidebar]
            }
        }

        fn resolve_hover(
            &self,
            window: &Window,
            cx: &App,
        ) -> (Option<ActiveHoverTarget>, Option<ActiveHoverTarget>) {
            if !self.allow_hover || cx.has_active_drag() {
                return (None, None);
            }
            let scopes = self.active_scopes_in_z_order();
            // O(1) fast path: if the currently highlighted row is still hovered and allowed,
            // skip scanning all row hitboxes.
            let mut row_target = self
                .row_hover
                .as_ref()
                .and_then(|h| h.target)
                .filter(|t| t.id.is_hovered(window) && self.allows_hover(t.bounds));
            let mut control_target = self
                .control_hover
                .as_ref()
                .and_then(|h| h.target)
                .filter(|t| t.id.is_hovered(window) && self.allows_hover(t.bounds));
            if row_target.is_some() && control_target.is_some() {
                return (row_target, control_target);
            }

            for &scope in scopes {
                if (self.mounted_scopes & scope.bit()) == 0 {
                    continue;
                }
                let bucket = &self.hover_buckets[scope as usize];
                if row_target.is_none() {
                    for entry in bucket.rows.iter().rev() {
                        if entry.id.is_hovered(window) && self.allows_hover(entry.visual_bounds) {
                            row_target = Some(ActiveHoverTarget {
                                id: entry.id,
                                bounds: entry.visual_bounds,
                                radius_bits: entry.radius.to_bits(),
                                color: entry.color,
                            });
                            break;
                        }
                    }
                }
                if control_target.is_none() {
                    for entry in bucket.controls.iter().rev() {
                        if entry.id.is_hovered(window) && self.allows_hover(entry.visual_bounds) {
                            control_target = Some(ActiveHoverTarget {
                                id: entry.id,
                                bounds: entry.visual_bounds,
                                radius_bits: entry.radius.to_bits(),
                                color: entry.color,
                            });
                            break;
                        }
                    }
                }
                if row_target.is_some() && control_target.is_some() {
                    break;
                }
            }
            (row_target, control_target)
        }

        fn backing_layer_cached(&mut self, window: &Window) -> Option<(Retained<CALayer>, f64, bool)> {
            if let Some(cached) = self.backing_layer.as_ref() {
                return Some(cached.clone());
            }
            let layer = gpui_backing_layer(window)?;
            let height = layer.bounds().size.height;
            let flipped = layer.isGeometryFlipped();
            let entry = (layer, height, flipped);
            self.backing_layer = Some(entry.clone());
            Some(entry)
        }

        fn apply_hover_targets(
            &mut self,
            row_target: Option<ActiveHoverTarget>,
            control_target: Option<ActiveHoverTarget>,
            window: &Window,
        ) {
            let cur_row = self.row_hover.as_ref().and_then(|h| h.target);
            let cur_ctrl = self.control_hover.as_ref().and_then(|h| h.target);
            if cur_row == row_target && cur_ctrl == control_target {
                return;
            }
            let need_parent = row_target.is_some() || control_target.is_some();
            let parent = if need_parent {
                self.backing_layer_cached(window)
            } else {
                None
            };
            with_no_actions(|| {
                if cur_row != row_target {
                    match (row_target, parent.as_ref()) {
                        (Some(t), Some((p, h, flipped))) => {
                            let layer = self
                                .row_hover
                                .get_or_insert_with(|| HoverLayer::attach(p));
                            layer.apply_with_geom(Some(t), *h, *flipped);
                        }
                        _ => {
                            if let Some(layer) = self.row_hover.as_mut() {
                                layer.hide();
                            }
                        }
                    }
                }
                if cur_ctrl != control_target {
                    match (control_target, parent.as_ref()) {
                        (Some(t), Some((p, h, flipped))) => {
                            let layer = self
                                .control_hover
                                .get_or_insert_with(|| HoverLayer::attach(p));
                            layer.apply_with_geom(Some(t), *h, *flipped);
                        }
                        _ => {
                            if let Some(layer) = self.control_hover.as_mut() {
                                layer.hide();
                            }
                        }
                    }
                }
            });
        }

        fn hide_hover(&mut self) {
            let hide_row = self.row_hover.as_ref().is_some_and(|h| h.visible);
            let hide_ctrl = self.control_hover.as_ref().is_some_and(|h| h.visible);
            if !hide_row && !hide_ctrl {
                return;
            }
            with_no_actions(|| {
                if let Some(h) = self.row_hover.as_mut() {
                    h.hide();
                }
                if let Some(h) = self.control_hover.as_mut() {
                    h.hide();
                }
            });
        }

        /// Registers ONE window-level `MouseMoveEvent` and `MouseExitEvent` listener that resolves
        /// row + control hover in O(active_rows) with zero `Entity::update` or `CATransaction`
        /// calls when the hovered target hasn't changed.
        pub fn finish_hover(host: &Entity<Self>, window: &mut Window, cx: &mut App) {
            let sync = {
                let host = host.clone();
                move |window: &Window, cx: &mut App| {
                    let (changed, next_row, next_ctrl) = {
                        let layers = host.read(cx);
                        let (next_row, next_ctrl) = layers.resolve_hover(window, cx);
                        let cur_row = layers.row_hover.as_ref().and_then(|h| h.target);
                        let cur_ctrl = layers.control_hover.as_ref().and_then(|h| h.target);
                        (cur_row != next_row || cur_ctrl != next_ctrl, next_row, next_ctrl)
                    };
                    if changed {
                        host.update(cx, |h, _| {
                            h.apply_hover_targets(next_row, next_ctrl, window);
                        });
                    }
                }
            };
            sync(window, cx);
            window.on_mouse_event(move |_: &MouseMoveEvent, phase, window, cx| {
                if phase == DispatchPhase::Bubble {
                    sync(window, cx);
                }
            });
            let host = host.clone();
            window.on_mouse_event(move |_: &MouseExitEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture {
                    let any_visible = {
                        let layers = host.read(cx);
                        layers.row_hover.as_ref().is_some_and(|h| h.visible)
                            || layers.control_hover.as_ref().is_some_and(|h| h.visible)
                    };
                    if any_visible {
                        host.update(cx, |h, _| h.hide_hover());
                    }
                }
            });
        }

        /// Composites a travelling selection pill in Core Animation so selection glides at native
        /// 60/120 Hz ProMotion with zero GPUI animation frames.
        pub fn sync_pill(
            &mut self,
            slot: PillSlot,
            key: &str,
            bounds: Bounds<Pixels>,
            clip: Bounds<Pixels>,
            animate: bool,
            window: &Window,
        ) -> bool {
            let Some(parent) = gpui_backing_layer(window) else {
                self.clear_pill(slot);
                return false;
            };
            self.sync_pill_on_layer(slot, key, bounds, clip, animate, &parent)
        }

        fn sync_pill_on_layer(
            &mut self,
            slot: PillSlot,
            key: &str,
            bounds: Bounds<Pixels>,
            clip: Bounds<Pixels>,
            animate: bool,
            parent: &CALayer,
        ) -> bool {
            if bounds.is_empty() || clip.is_empty() {
                self.clear_pill(slot);
                return false;
            }
            // Selection can change under a toast. Keep the hidden layer up to date because
            // GPUI may reuse the sidebar without repainting it when the toast disappears.
            let allowed = self.allows_pill(slot) && !self.is_occluded(bounds);
            let clip_rect = gpui_bounds_to_ca_rect(clip, parent);
            let pill_in_parent = gpui_bounds_to_ca_rect(bounds, parent);
            let local_rect = CGRect::new(
                CGPoint::new(
                    pill_in_parent.origin.x - clip_rect.origin.x,
                    pill_in_parent.origin.y - clip_rect.origin.y,
                ),
                pill_in_parent.size,
            );
            // Settings draws its pill above its own scrim.
            let color = match slot {
                PillSlot::Sidebar => self.through_scrims(theme::wash_tint()),
                PillSlot::Settings => theme::wash_tint(),
            };
            with_no_actions(|| {
                let p = self.pills[slot as usize].get_or_insert_with(|| PillLayer::attach(parent));
                if !allowed {
                    p.hide();
                }
                p.set_color(color);
                if p.last_clip != Some(clip_rect) {
                    p.clip.setFrame(clip_rect);
                    p.last_clip = Some(clip_rect);
                }
                let key_changed = p.key.as_deref() != Some(key);
                let prev_rect = p.last_rect;
                let should_animate = animate && key_changed && prev_rect.is_some() && p.visible;

                if should_animate {
                    let prev = prev_rect.unwrap();
                    let timing =
                        CAMediaTimingFunction::functionWithControlPoints(0.22, 1.0, 0.36, 1.0);
                    let from_pos_y = prev.origin.y + prev.size.height * 0.5;
                    let to_pos_y = local_rect.origin.y + local_rect.size.height * 0.5;
                    p.pill.removeAllAnimations();
                    p.pill.setFrame(local_rect);
                    if (from_pos_y - to_pos_y).abs() > 0.5 {
                        let anim = CABasicAnimation::animationWithKeyPath(Some(
                            &NSString::from_str("position.y"),
                        ));
                        let from_val = NSNumber::new_f64(from_pos_y);
                        let to_val = NSNumber::new_f64(to_pos_y);
                        unsafe {
                            anim.setFromValue(Some(&from_val));
                            anim.setToValue(Some(&to_val));
                        }
                        anim.setDuration(0.18);
                        anim.setTimingFunction(Some(&timing));
                        p.pill
                            .addAnimation_forKey(&anim, Some(&NSString::from_str("pill_y")));
                    }
                    if (prev.size.height - local_rect.size.height).abs() > 0.5 {
                        let anim = CABasicAnimation::animationWithKeyPath(Some(
                            &NSString::from_str("bounds.size.height"),
                        ));
                        let from_val = NSNumber::new_f64(prev.size.height);
                        let to_val = NSNumber::new_f64(local_rect.size.height);
                        unsafe {
                            anim.setFromValue(Some(&from_val));
                            anim.setToValue(Some(&to_val));
                        }
                        anim.setDuration(0.18);
                        anim.setTimingFunction(Some(&timing));
                        p.pill
                            .addAnimation_forKey(&anim, Some(&NSString::from_str("pill_h")));
                    }
                } else if p.last_rect != Some(local_rect) {
                    p.pill.removeAllAnimations();
                    p.pill.setFrame(local_rect);
                }
                p.key = Some(key.to_string());
                p.last_rect = Some(local_rect);
                p.row_bounds = Some(bounds);
                p.row_clip = clip;
                if allowed && !p.visible {
                    p.clip.setHidden(false);
                    p.visible = true;
                }
            });
            allowed
        }

        fn sidebar_fallback(&self) -> Option<(Bounds<Pixels>, Bounds<Pixels>)> {
            let pill = self.pills[PillSlot::Sidebar as usize].as_ref()?;
            let row = pill.row_bounds?;
            (!self.allows_sidebar_pill(row)).then_some((row, pill.row_clip))
        }

        fn allows_sidebar_pill(&self, row: Bounds<Pixels>) -> bool {
            self.allows_pill(PillSlot::Sidebar) && !self.is_occluded(row)
        }

        /// Dims the selection under this frame's scrims and cuts this frame's overlays out of
        /// it. The cached sidebar may not paint its row again when an overlay opens or closes.
        fn cover_sidebar_pill(&mut self, scale: f32) {
            let color = self.through_scrims(theme::wash_tint());
            let Some(pill) = self.pills[PillSlot::Sidebar as usize].as_mut() else { return };
            let Some(row) = pill.row_bounds else { return };
            let Some(parent) = pill.clip.superlayer() else { return };
            let mask = mask_key(&self.waveform_cutouts, row, scale, &parent);
            if pill.color_bgra != Some(hsla_to_bgra(color)) || pill.mask_key != mask {
                with_no_actions(|| {
                    pill.set_color(color);
                    pill.set_mask(mask);
                });
            }
        }

        /// Settles the selection for this frame, once the overlays have registered. Where the
        /// layer has to yield, the selection is replayed in Metal under the overlay, clipped to
        /// the original scroll viewport.
        pub fn paint_sidebar_selection(&mut self, window: &mut Window) {
            let Some((row, clip)) = self.sidebar_fallback() else {
                self.cover_sidebar_pill(window.scale_factor());
                return;
            };
            let bounds = clip.intersect(&window.content_mask().bounds);
            window.with_content_mask(Some(gpui_kit::ContentMask { bounds }), |window| {
                window.paint_quad(
                    gpui_kit::fill(row, theme::wash_tint()).corner_radii(px(theme::RADIUS_SM)),
                );
            });
        }

        pub fn clear_pill(&mut self, slot: PillSlot) {
            if let Some(p) = self.pills[slot as usize].as_mut() {
                if p.visible || p.last_rect.is_some() {
                    with_no_actions(|| p.clear());
                }
            }
        }

        /// One-shot Core Animation fade-in over the Settings pane on calm category switches
        /// (0 extra GPUI frames, 0% app CPU).
        pub fn trigger_settings_fade(
            &mut self,
            bounds: Bounds<Pixels>,
            animate: bool,
            window: &Window,
        ) {
            if !animate || !self.allow_settings || bounds.is_empty() {
                if self.settings_fade.is_some() {
                    with_no_actions(|| self.settings_fade = None);
                }
                return;
            }
            let Some(parent) = gpui_backing_layer(window) else {
                return;
            };
            let rect = gpui_bounds_to_ca_rect(bounds, &parent);
            let hsla = theme::ground();
            let bgra = hsla_to_bgra(hsla);
            with_no_actions(|| {
                let fade = self
                    .settings_fade
                    .get_or_insert_with(|| SettingsFadeLayer::attach(&parent));
                if fade.color_bgra != Some(bgra) {
                    let cg = hsla_to_cgcolor(hsla);
                    fade.layer.setBackgroundColor(Some(&cg));
                    fade.cached_cgcolor = Some(cg);
                    fade.color_bgra = Some(bgra);
                }
                fade.layer.removeAllAnimations();
                fade.layer.setFrame(rect);
                fade.layer.setOpacity(0.0);
                fade.layer.setHidden(false);
                let anim = CABasicAnimation::animationWithKeyPath(Some(&NSString::from_str(
                    "opacity",
                )));
                let from_val = NSNumber::new_f64(0.55);
                let to_val = NSNumber::new_f64(0.0);
                let timing = CAMediaTimingFunction::functionWithControlPoints(0.22, 1.0, 0.36, 1.0);
                unsafe {
                    anim.setFromValue(Some(&from_val));
                    anim.setToValue(Some(&to_val));
                }
                anim.setDuration(0.13);
                anim.setTimingFunction(Some(&timing));
                anim.setRemovedOnCompletion(true);
                fade.layer
                    .addAnimation_forKey(&anim, Some(&NSString::from_str("pane_fade")));
            });
        }

        pub fn begin_frame(&mut self, allow_native: bool) {
            self.frame_gen = self.frame_gen.wrapping_add(1);
            if self.frame_gen == 0 {
                self.frame_gen = 1;
            }
            self.occluders.clear();
            self.waveform_cutouts.clear();
            self.backing_layer = None;
            self.allow_native = allow_native;
            self.masked = false;
            self.masked_selection = false;
            self.light = 1.0;
            self.allow_hover = allow_native;
            self.allow_settings = false;
            if !self.allowed() {
                self.hide_non_waveform_layers();
            }
        }

        /// Keeps the waveform and the now-playing bars running while overlays are up, with the
        /// overlays masked out of them (#118).
        pub fn allow_masked_playback(&mut self) {
            self.masked = true;
        }

        /// Keeps the sidebar's selection in its layer while overlays are up, masked and dimmed
        /// like the playback layers. Handing it to Metal and back would show it twice for the
        /// frame or two Metal lags behind, a flash as the overlay closes (#134).
        pub fn allow_masked_selection(&mut self) {
            self.masked_selection = true;
        }

        fn add_scrim(&mut self, alpha: f32) {
            self.light *= 1.0 - alpha.clamp(0.0, 1.0);
        }

        /// `color` as it looks through the scrims. Fading the layers instead would let the
        /// window's own drawing show through them, like the unplayed bars under the played ones.
        fn through_scrims(&self, color: Hsla) -> Hsla {
            if self.light >= 1.0 {
                return color;
            }
            let scrim = Hsla {
                a: color.a,
                ..theme::scrim()
            };
            crate::widgets::motion::mix(scrim, color, self.light)
        }

        pub fn waveform_allowed(&self) -> bool {
            self.allowed() || self.masked
        }

        pub fn allowed(&self) -> bool {
            self.allow_native
        }

        pub fn overlay_blocked(&self, bounds: Bounds<Pixels>) -> bool {
            !self.allows_layer(bounds)
        }

        pub fn add_waveform_cutout(&mut self, cutout: WaveformCutout) {
            self.waveform_cutouts.push(cutout);
        }

        pub fn add_occluder_bounds(&mut self, bounds: Bounds<Pixels>) {
            if !bounds.is_empty() {
                self.occluders.push(bounds);
                self.add_waveform_cutout(WaveformCutout {
                    bounds,
                    opacity: 1.0,
                    corner_radii: [0.0; 4],
                });
            }
        }

        pub fn set_tooltip_bounds(&mut self, bounds: Bounds<Pixels>) {
            self.add_occluder_bounds(bounds);
        }

        fn allows_layer(&self, bounds: Bounds<Pixels>) -> bool {
            self.allowed() && !self.is_occluded(bounds)
        }

        fn hide_non_waveform_layers(&mut self) {
            // The waveform, the bars and the sidebar's selection may still show this frame with an
            // overlay mask. Defer their visibility to end_frame so we don't restart a running animation.
            if let Some(levels) = self.levels.as_mut().filter(|l| l.visible) {
                with_no_actions(|| levels.hide());
            }
        }

        pub fn end_frame(&mut self) {
            let allowed = self.allowed();
            let playback = self.waveform_allowed();
            let hide_wf = self
                .waveform
                .as_ref()
                .is_some_and(|w| {
                    w.visible
                        && (!playback || self.waveform_claimed_gen != self.frame_gen)
                });
            let hide_bars = [
                self.bars[0]
                    .as_ref()
                    .is_some_and(|b| b.visible && (!playback || self.bars_claimed_gen[0] != self.frame_gen)),
                self.bars[1]
                    .as_ref()
                    .is_some_and(|b| b.visible && (!playback || self.bars_claimed_gen[1] != self.frame_gen)),
            ];
            let hide_levels = self
                .levels
                .as_ref()
                .is_some_and(|l| l.visible && (!allowed || self.levels_claimed_gen != self.frame_gen));
            let sidebar_mounted = self.masked_selection
                || (self.mounted_scopes & HoverScope::Sidebar.bit()) != 0;
            let sidebar_pill = self.pills[PillSlot::Sidebar as usize].as_ref();
            let sidebar_visible = sidebar_mounted
                && sidebar_pill
                    .and_then(|p| p.row_bounds)
                    .is_some_and(|bounds| self.allows_sidebar_pill(bounds));
            let show_sidebar_pill = sidebar_visible && sidebar_pill.is_some_and(|p| !p.visible);
            let hide_sidebar_pill = !sidebar_visible && sidebar_pill.is_some_and(|p| p.visible);
            let hide_settings_pill = self.pills[PillSlot::Settings as usize]
                .as_ref()
                .is_some_and(|p| p.visible && !self.allow_settings);
            let stop_settings_fade = !self.allow_settings && self.settings_fade.is_some();

            if !hide_wf
                && !hide_bars[0]
                && !hide_bars[1]
                && !hide_levels
                && !show_sidebar_pill
                && !hide_sidebar_pill
                && !hide_settings_pill
                && !stop_settings_fade
            {
                return;
            }
            with_no_actions(|| {
                if hide_wf {
                    if let Some(wf) = self.waveform.as_mut() {
                        wf.hide();
                    }
                }
                for (index, hide) in hide_bars.into_iter().enumerate() {
                    if hide {
                        if let Some(bars) = self.bars[index].as_mut() {
                            bars.hide();
                        }
                    }
                }
                if hide_levels {
                    if let Some(levels) = self.levels.as_mut() {
                        levels.hide();
                    }
                }
                if show_sidebar_pill {
                    if let Some(p) = self.pills[PillSlot::Sidebar as usize].as_mut() {
                        p.clip.setHidden(false);
                        p.visible = true;
                    }
                } else if hide_sidebar_pill {
                    if let Some(p) = self.pills[PillSlot::Sidebar as usize].as_mut() {
                        p.hide();
                    }
                }
                if hide_settings_pill {
                    if let Some(p) = self.pills[PillSlot::Settings as usize].as_mut() {
                        p.clear();
                    }
                }
                if stop_settings_fade {
                    // Drop detaches the layer once, keeping subsequent frames transaction-free.
                    self.settings_fade = None;
                }
            });
        }

        pub fn sync_waveform(&mut self, spec: WaveformLayerSpec<'_>, window: &Window) -> bool {
            let allowed = if spec.backing_split.is_some() {
                self.waveform_allowed()
            } else {
                self.allows_layer(spec.bounds)
            };
            if !allowed {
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
            let [ink, unplayed, brand] =
                [spec.ink, spec.unplayed, spec.brand].map(|color| self.through_scrims(color));
            let wf = self
                .waveform
                .get_or_insert_with(|| WaveformLayers::attach(&parent_layer));

            let ink_bgra = hsla_to_bgra(ink);
            let unplayed_bgra = hsla_to_bgra(unplayed);
            let brand_bgra = hsla_to_bgra(brand);
            let image_key = WaveformImageKey {
                track_id: spec.track_id.map(str::to_string),
                waveform_ptr: Arc::as_ptr(spec.waveform) as usize,
                waveform_len: spec.waveform.peaks.len(),
                width_bits: width.to_bits(),
                height_bits: height.to_bits(),
                scale_bits: spec.scale.to_bits(),
                duration_bits: spec.duration.to_bits(),
                marker_range: spec.marker_range,
                loop_section: spec.loop_section,
                ink: ink_bgra,
                unplayed: unplayed_bgra,
                brand: brand_bgra,
                bar_width_bits: spec.bar_width.to_bits(),
                bar_gap_bits: spec.bar_gap.to_bits(),
                bar_radius_bits: spec.bar_radius.to_bits(),
            };

            let needs_images = wf.image_key.as_ref() != Some(&image_key);
            // Dimming under a scrim recolours the same bars, and must not restart the sweep.
            let new_shape = !wf.image_key.as_ref().is_some_and(|old| old.same_shape(&image_key));
            let new_images = if needs_images {
                let Some(imgs) = rasterize_waveform_cgimages(
                    spec.waveform,
                    (width, height, spec.scale),
                    spec.duration,
                    spec.marker_range,
                    spec.loop_section,
                    (ink_bgra, unplayed_bgra, brand_bgra),
                    (spec.bar_width, spec.bar_gap, spec.bar_radius),
                ) else {
                    return false;
                };
                Some(imgs)
            } else {
                None
            };

            let next_mask_key =
                mask_key(&self.waveform_cutouts, spec.bounds, spec.scale, &parent_layer);
            let new_mask = if wf.mask_key != next_mask_key {
                match next_mask_key.as_ref() {
                    Some(key) => {
                        let Some(img) = rasterize_mask_cgimage(key) else {
                            return false;
                        };
                        Some(Some(img))
                    }
                    None => Some(None),
                }
            } else {
                None
            };

            let root_rect = gpui_bounds_to_ca_rect(spec.bounds, &parent_layer);
            let width_f64 = f64::from(width);
            let height_f64 = f64::from(height);
            let cursor_w = f64::from(spec.cursor_width);
            let size_changed =
                (wf.width - width_f64).abs() > 1e-3 || (wf.height - height_f64).abs() > 1e-3;
            let split = spec.backing_split.map(|x| f64::from(x).clamp(0.0, width_f64));
            let progress = if spec.duration > 0.0 {
                (spec.position / spec.duration).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let live_x = progress * width_f64;
            let sweeps =
                spec.playing && !spec.scrubbing && spec.duration > 0.0 && spec.advancing > 0.0;
            let now_media = CACurrentMediaTime();
            let keeps_sweep = sweeps
                && !size_changed
                && !new_shape
                && wf.anim.is_some_and(|a| {
                    (a.duration - spec.duration).abs() < 1e-3
                        && (a.rate - spec.advancing).abs() < 1e-4
                        && (a.predicted_x(now_media) - live_x).abs() < DRIFT_TOLERANCE_PX
                });
            let placement = WaveformPlacement {
                frame: root_rect,
                corner_radius: spec.corner_radius,
                split,
                still_x: (!sweeps).then_some(live_x),
            };
            if wf.placed == Some(placement)
                && (keeps_sweep || !sweeps)
                && !size_changed
                && new_images.is_none()
                && new_mask.is_none()
                && wf.brand_bgra == Some(brand_bgra)
            {
                self.waveform_claimed_gen = self.frame_gen;
                return true;
            }

            with_no_actions(|| {
                wf.root.setFrame(root_rect);
                wf.root.setCornerRadius(CGFloat::from(spec.corner_radius));
                wf.root.setHidden(false);
                wf.visible = true;

                if size_changed || new_shape {
                    wf.width = width_f64;
                    wf.height = height_f64;
                    wf.cursor_width = cursor_w;
                    wf.anim = None;
                }
                if size_changed || wf.backing_split != split {
                    wf.set_backing_split(split);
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
                if let Some(mask_update) = new_mask {
                    match mask_update {
                        Some(mask_img) => {
                            let mask = wf.mask_layer.get_or_insert_with(CALayer::new);
                            mask.setFrame(CGRect::new(
                                CGPoint::new(0.0, 0.0),
                                CGSize::new(width_f64, height_f64),
                            ));
                            mask.setContentsScale(CGFloat::from(spec.scale));
                            unsafe {
                                let mask_obj: &AnyObject =
                                    &*(CFRetained::as_ptr(&mask_img).as_ptr().cast::<AnyObject>());
                                mask.setContents(Some(mask_obj));
                                wf.root.setMask(Some(mask));
                            }
                        }
                        None => {
                            unsafe { wf.root.setMask(None) };
                            wf.mask_layer = None;
                        }
                    }
                    wf.mask_key = next_mask_key;
                } else if size_changed {
                    if let Some(mask) = wf.mask_layer.as_ref() {
                        mask.setFrame(CGRect::new(
                            CGPoint::new(0.0, 0.0),
                            CGSize::new(width_f64, height_f64),
                        ));
                    }
                }
                if wf.brand_bgra != Some(brand_bgra) {
                    let color = hsla_to_cgcolor(brand);
                    wf.cursor.setBackgroundColor(Some(&color));
                    wf.cursor.setCornerRadius(CGFloat::from(spec.bar_radius));
                    wf.brand_bgra = Some(brand_bgra);
                }

                let max_cursor = (width_f64 - cursor_w).max(0.0);

                if split.is_some() && !wf.unplayed.isHidden() {
                    // Metal caught up with the previous backwards scrub.
                    wf.unplayed.setHidden(true);
                }
                if sweeps {
                    if !keeps_sweep {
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
                wf.placed = Some(placement);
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
                wf.preview_backward_scrub(x);
                wf.set_static_x(x, h, cw, max_cursor);
            });
            true
        }

        pub fn sync_bars(
            &mut self,
            which: BarsSlot,
            slot: Bounds<Pixels>,
            clip: Bounds<Pixels>,
            brand: Hsla,
            window: &Window,
        ) -> bool {
            let idx = which as usize;
            let visible_rect = slot.intersect(&clip);
            let covered = self.waveform_cutouts.iter().any(|cutout| {
                cutout.opacity >= 1.0 && cutout.bounds.intersect(&visible_rect) == visible_rect
            });
            if !self.waveform_allowed() || covered || self.is_occluded(visible_rect) {
                if self.bars[idx].as_ref().is_some_and(|b| b.visible) {
                    with_no_actions(|| {
                        if let Some(bars) = self.bars[idx].as_mut() {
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
            let brand = self.through_scrims(brand);
            let scale = window.scale_factor();
            let mask_key = mask_key(&self.waveform_cutouts, slot, scale, &parent_layer);
            let bars = self.bars[idx]
                .get_or_insert_with(|| BarsLayers::attach(&parent_layer, which.heights()));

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
                bars.set_mask(mask_key);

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

            self.bars_claimed_gen[idx] = self.frame_gen;
            true
        }

        /// Composites the level meter LED segments in Core Animation so 30 Hz ballistics never
        /// trigger full-window GPUI/Metal redraws while the meters are open.
        pub fn sync_levels(
            &mut self,
            bounds: Bounds<Pixels>,
            channels: [LevelChannel; 2],
            window: &Window,
        ) -> bool {
            if !self.allows_layer(bounds) {
                if self.levels.as_ref().is_some_and(|l| l.visible) {
                    with_no_actions(|| {
                        if let Some(levels) = self.levels.as_mut() {
                            levels.hide();
                        }
                    });
                }
                return false;
            }
            let width = f32::from(bounds.size.width);
            let height = f32::from(bounds.size.height);
            if width <= 0.0 || height <= 0.0 {
                return false;
            }
            let Some(parent_layer) = gpui_backing_layer(window) else {
                return false;
            };
            let is_flipped = parent_layer.isGeometryFlipped();
            let root_rect = gpui_bounds_to_ca_rect(bounds, &parent_layer);
            let levels = self
                .levels
                .get_or_insert_with(|| LevelsLayers::attach(&parent_layer));
            levels.sync(root_rect, width, height, is_flipped, channels);
            self.levels_claimed_gen = self.frame_gen;
            true
        }

        /// Updates lit LED segments directly in Core Animation from the 30 Hz meter loop,
        /// skipping `CATransaction` completely when no segment changed state.
        pub fn update_levels(&mut self, channels: [LevelChannel; 2]) -> bool {
            if !self.allowed() {
                return false;
            }
            let Some(levels) = self.levels.as_mut().filter(|l| l.visible) else {
                return false;
            };
            levels.apply_channels(channels);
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
                backing_split: None,
                cursor,
                mask_layer: None,
                mask_key: None,
                image_key: None,
                brand_bgra: None,
                width: 0.0,
                height: 0.0,
                cursor_width: 2.0,
                visible: false,
                anim: None,
                placed: None,
            }
        }

        // Crop the image and its frame together. Painting a second full copy on top of
        // Metal would darken antialiased edges whenever the native layer reappears.
        fn set_bar_span(&self, layer: &CALayer, left: f64, right: f64) {
            if left >= right {
                layer.setHidden(true);
                return;
            }
            let width = right - left;
            layer.setContentsRect(CGRect::new(
                CGPoint::new(left / self.width, 0.0),
                CGSize::new(width / self.width, 1.0),
            ));
            layer.setFrame(CGRect::new(
                CGPoint::new(left, 0.0),
                CGSize::new(width, self.height),
            ));
            layer.setHidden(false);
        }

        fn set_backing_split(&mut self, split: Option<f64>) {
            self.backing_split = split;
            // The animated played_clip supplies the right edge of the moving span.
            self.set_bar_span(&self.played, split.unwrap_or(0.0), self.width);
            if split.is_some() {
                self.unplayed.setHidden(true);
            } else {
                self.set_bar_span(&self.unplayed, 0.0, self.width);
            }
        }

        fn preview_backward_scrub(&self, x: f64) {
            // Drag updates arrive between Metal frames. Undo only the played bars the
            // pointer has crossed since the last frame, leaving the rest untouched.
            if let Some(split) = self.backing_split {
                self.set_bar_span(&self.unplayed, x, split);
            }
        }

        fn hide(&mut self) {
            self.root.setHidden(true);
            let key = NSString::from_str("playhead");
            self.played_clip.removeAnimationForKey(&key);
            self.cursor.removeAnimationForKey(&key);
            self.visible = false;
            self.anim = None;
            self.placed = None;
        }

        fn set_static_x(&mut self, x: f64, height: f64, cursor_w: f64, max_cursor: f64) {
            let key = NSString::from_str("playhead");
            self.played_clip.removeAnimationForKey(&key);
            self.cursor.removeAnimationForKey(&key);
            self.anim = None;
            self.placed = None;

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
                duration,
                rate,
                start_media: now_media,
                start_x,
            });
        }
    }

    impl BarsLayers {
        fn attach(parent: &CALayer, heights: [f32; 4]) -> Self {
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
                heights,
                brand_bgra: None,
                mask: None,
                mask_key: None,
                visible: false,
                animating: false,
            }
        }

        /// Cuts the overlays in `key` out of the bars.
        fn set_mask(&mut self, key: Option<WaveformMaskKey>) {
            if self.mask_key == key {
                return;
            }
            mask_layer(&self.slot, &mut self.mask, key.as_ref());
            self.mask_key = key;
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
                .zip(self.heights)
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

    impl LevelsLayers {
        fn attach(parent: &CALayer) -> Self {
            let root = CALayer::new();
            with_no_actions(|| {
                root.setMasksToBounds(true);
                root.setHidden(true);
                parent.addSublayer(&root);
            });
            Self {
                root,
                width_bits: 0,
                height_bits: 0,
                is_flipped: false,
                segment_count: 0,
                segments: Vec::new(),
                visible: false,
            }
        }

        fn hide(&mut self) {
            self.root.setHidden(true);
            self.visible = false;
        }

        fn rebuild(&mut self, width: f32, height: f32, is_flipped: bool) {
            for pair in self.segments.drain(..) {
                pair.halo.removeFromSuperlayer();
                pair.bar.removeFromSuperlayer();
            }
            let layout = playhead_model::levels::layout(width);
            let count = layout.segment_count;
            let seg_h = playhead_model::levels::SEGMENT_HEIGHT;
            let local_y = |top: f32, h: f32| -> f64 {
                if is_flipped {
                    f64::from(top)
                } else {
                    f64::from(height - top - h)
                }
            };
            let mut segments = Vec::with_capacity(2 * count);
            for (row, &top) in layout.row_tops.iter().enumerate() {
                let _ = row;
                for index in 0..count {
                    let x = layout.segment_x(index);
                    let rgb_u32 = playhead_model::levels::segment_color(index, count);
                    let r = f64::from((rgb_u32 >> 16) & 0xff) / 255.0;
                    let g = f64::from((rgb_u32 >> 8) & 0xff) / 255.0;
                    let b = f64::from(rgb_u32 & 0xff) / 255.0;
                    let bar_color = CGColor::new_srgb(r, g, b, 1.0);
                    let halo_color = CGColor::new_srgb(r, g, b, f64::from(LEVEL_HALO_ALPHA));

                    let halo = CALayer::new();
                    halo.setFrame(CGRect::new(
                        CGPoint::new(
                            f64::from(x - LEVEL_HALO),
                            local_y(top - LEVEL_HALO, seg_h + 2.0 * LEVEL_HALO),
                        ),
                        CGSize::new(
                            f64::from(layout.segment_width + 2.0 * LEVEL_HALO),
                            f64::from(seg_h + 2.0 * LEVEL_HALO),
                        ),
                    ));
                    halo.setCornerRadius(CGFloat::from(LEVEL_HALO_RADIUS));
                    halo.setBackgroundColor(Some(&halo_color));
                    halo.setHidden(true);
                    self.root.addSublayer(&halo);

                    let bar = CALayer::new();
                    bar.setFrame(CGRect::new(
                        CGPoint::new(f64::from(x), local_y(top, seg_h)),
                        CGSize::new(f64::from(layout.segment_width), f64::from(seg_h)),
                    ));
                    bar.setCornerRadius(CGFloat::from(LEVEL_SEGMENT_RADIUS));
                    bar.setBackgroundColor(Some(&bar_color));
                    bar.setOpacity(LEVEL_UNLIT_ALPHA);
                    self.root.addSublayer(&bar);

                    segments.push(LevelSegmentPair {
                        halo,
                        bar,
                        on: false,
                    });
                }
            }
            self.width_bits = width.to_bits();
            self.height_bits = height.to_bits();
            self.is_flipped = is_flipped;
            self.segment_count = count;
            self.segments = segments;
        }

        fn sync(
            &mut self,
            root_rect: CGRect,
            width: f32,
            height: f32,
            is_flipped: bool,
            channels: [LevelChannel; 2],
        ) {
            let needs_rebuild = self.segments.is_empty()
                || self.width_bits != width.to_bits()
                || self.height_bits != height.to_bits()
                || self.is_flipped != is_flipped;
            with_no_actions(|| {
                self.root.setFrame(root_rect);
                if needs_rebuild {
                    self.rebuild(width, height, is_flipped);
                }
                self.apply_channels_inner(channels);
                if !self.visible {
                    self.root.setHidden(false);
                    self.visible = true;
                }
            });
        }

        fn apply_channels(&mut self, channels: [LevelChannel; 2]) -> usize {
            let count = self.segment_count;
            if count == 0 || self.segments.len() != 2 * count {
                return 0;
            }
            let lit = [
                channels[0].lit_segments(count),
                channels[1].lit_segments(count),
            ];
            let hold = [
                channels[0].hold_segment(count),
                channels[1].hold_segment(count),
            ];
            let mut any_changed = false;
            for row in 0..2 {
                let base = row * count;
                for index in 0..count {
                    let on = index < lit[row] || hold[row] == Some(index);
                    if self.segments[base + index].on != on {
                        any_changed = true;
                        break;
                    }
                }
                if any_changed {
                    break;
                }
            }
            if !any_changed {
                return 0;
            }
            let mut changed = 0;
            with_no_actions(|| {
                changed = self.apply_channels_inner(channels);
            });
            changed
        }

        fn apply_channels_inner(&mut self, channels: [LevelChannel; 2]) -> usize {
            let count = self.segment_count;
            if count == 0 || self.segments.len() != 2 * count {
                return 0;
            }
            let mut changed = 0;
            for (row, channel) in channels.iter().enumerate() {
                let lit = channel.lit_segments(count);
                let hold = channel.hold_segment(count);
                let base = row * count;
                for index in 0..count {
                    let on = index < lit || hold == Some(index);
                    let pair = &mut self.segments[base + index];
                    if pair.on != on {
                        pair.on = on;
                        pair.halo.setHidden(!on);
                        pair.bar.setOpacity(if on { 1.0 } else { LEVEL_UNLIT_ALPHA });
                        changed += 1;
                    }
                }
            }
            changed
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

    fn gpui_bounds_to_ca_rect_geom(
        bounds: Bounds<Pixels>,
        parent_height: f64,
        is_flipped: bool,
    ) -> CGRect {
        let x = f64::from(f32::from(bounds.origin.x));
        let y = f64::from(f32::from(bounds.origin.y));
        let w = f64::from(f32::from(bounds.size.width));
        let h = f64::from(f32::from(bounds.size.height));
        let ca_y = if is_flipped {
            y
        } else {
            parent_height - y - h
        };
        CGRect::new(CGPoint::new(x, ca_y), CGSize::new(w, h))
    }

    fn gpui_bounds_to_ca_rect(bounds: Bounds<Pixels>, parent: &CALayer) -> CGRect {
        gpui_bounds_to_ca_rect_geom(bounds, parent.bounds().size.height, parent.isGeometryFlipped())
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

    /// Porter-Duff source-over of a tinted overlay (`src` at `src_alpha`) onto a bar color `dst`.
    fn blend_over_bgra(dst: [u8; 4], src: [u8; 4], src_alpha: f32) -> [u8; 4] {
        let sa = (f32::from(src[3]) / 255.0) * src_alpha;
        let da = f32::from(dst[3]) / 255.0;
        let out_a = sa + da * (1.0 - sa);
        if out_a <= 1e-6 {
            return [0, 0, 0, 0];
        }
        let mix = |d: u8, s: u8| {
            let v = (f32::from(s) * sa + f32::from(d) * da * (1.0 - sa)) / out_a;
            v.round().clamp(0.0, 255.0) as u8
        };
        [
            mix(dst[0], src[0]),
            mix(dst[1], src[1]),
            mix(dst[2], src[2]),
            (out_a * 255.0).round().clamp(0.0, 255.0) as u8,
        ]
    }

    /// The mask that cuts the overlays out of a layer over `bounds`, or none if nothing is there.
    fn mask_key(
        cutouts: &[WaveformCutout],
        bounds: Bounds<Pixels>,
        scale: f32,
        parent: &CALayer,
    ) -> Option<WaveformMaskKey> {
        let w_px = (f32::from(bounds.size.width) * scale).round().max(1.0) as u32;
        let h_px = (f32::from(bounds.size.height) * scale).round().max(1.0) as u32;
        let cutouts = collect_local_cutouts(cutouts, bounds, scale, w_px, h_px);
        (!cutouts.is_empty()).then(|| WaveformMaskKey {
            w_px,
            h_px,
            flip_y: parent.isGeometryFlipped(),
            cutouts,
        })
    }

    /// Puts the mask `key` describes over the whole of `layer`, or takes its mask away.
    fn mask_layer(
        layer: &CALayer,
        mask: &mut Option<Retained<CALayer>>,
        key: Option<&WaveformMaskKey>,
    ) {
        match key.and_then(rasterize_mask_cgimage) {
            Some(image) => {
                let mask = mask.get_or_insert_with(CALayer::new);
                mask.setFrame(CGRect::new(CGPoint::new(0.0, 0.0), layer.bounds().size));
                unsafe {
                    let image: &AnyObject =
                        &*(CFRetained::as_ptr(&image).as_ptr().cast::<AnyObject>());
                    mask.setContents(Some(image));
                    layer.setMask(Some(mask));
                }
            }
            None => {
                unsafe { layer.setMask(None) };
                *mask = None;
            }
        }
    }

    fn collect_local_cutouts(
        cutouts: &[WaveformCutout],
        strip: Bounds<Pixels>,
        scale: f32,
        w_px: u32,
        h_px: u32,
    ) -> Vec<LocalCutout> {
        let sx = f32::from(strip.origin.x);
        let sy = f32::from(strip.origin.y);
        let max_x = w_px as i32;
        let max_y = h_px as i32;
        let mut out = Vec::with_capacity(cutouts.len());
        for cutout in cutouts {
            if cutout.opacity <= 0.0 {
                continue;
            }
            let clipped = cutout.bounds.intersect(&strip);
            if clipped.is_empty() {
                continue;
            }
            let x0 = ((f32::from(clipped.origin.x) - sx) * scale)
                .floor()
                .clamp(0.0, max_x as f32) as i32;
            let y0 = ((f32::from(clipped.origin.y) - sy) * scale)
                .floor()
                .clamp(0.0, max_y as f32) as i32;
            let x1 = ((f32::from(clipped.origin.x + clipped.size.width) - sx) * scale)
                .ceil()
                .clamp(0.0, max_x as f32) as i32;
            let y1 = ((f32::from(clipped.origin.y + clipped.size.height) - sy) * scale)
                .ceil()
                .clamp(0.0, max_y as f32) as i32;
            if x1 <= x0 || y1 <= y0 {
                continue;
            }
            let max_r = ((x1 - x0).min(y1 - y0) as f32 * 0.5).max(0.0);
            let radii = cutout.corner_radii.map(|r| {
                (r * scale).clamp(0.0, max_r).round().min(u16::MAX as f32) as u16
            });
            out.push(LocalCutout {
                x0,
                y0,
                x1,
                y1,
                radii,
                opacity: (cutout.opacity.clamp(0.0, 1.0) * 255.0).round() as u8,
            });
        }
        out
    }

    fn rasterize_mask_bytes(key: &WaveformMaskKey) -> Option<Vec<u8>> {
        if key.w_px == 0 || key.h_px == 0 || key.w_px > 8192 || key.h_px > 1024 {
            return None;
        }
        let byte_len = (key.w_px as usize)
            .checked_mul(key.h_px as usize)?
            .checked_mul(4)?;
        let mut buf = vec![255u8; byte_len];
        for cutout in &key.cutouts {
            let x0 = cutout.x0 as f32;
            let y0 = cutout.y0 as f32;
            let x1 = cutout.x1 as f32;
            let y1 = cutout.y1 as f32;
            let cx = (x0 + x1) * 0.5;
            let cy = (y0 + y1) * 0.5;
            let [r_tl, r_tr, r_br, r_bl] = cutout.radii.map(f32::from);

            let xs = cutout.x0.clamp(0, key.w_px as i32) as u32;
            let xe = cutout.x1.clamp(0, key.w_px as i32) as u32;
            let ys = cutout.y0.clamp(0, key.h_px as i32) as u32;
            let ye = cutout.y1.clamp(0, key.h_px as i32) as u32;

            for py in ys..ye {
                let fy = py as f32 + 0.5;
                let dst_y = if key.flip_y {
                    key.h_px - 1 - py
                } else {
                    py
                };
                let row_offset = (dst_y as usize * key.w_px as usize) * 4;
                for px in xs..xe {
                    let fx = px as f32 + 0.5;
                    let r = match (fx >= cx, fy >= cy) {
                        (false, false) => r_tl,
                        (true, false) => r_tr,
                        (true, true) => r_br,
                        (false, true) => r_bl,
                    };
                    let hx = ((x1 - x0) * 0.5 - r).max(0.0);
                    let hy = ((y1 - y0) * 0.5 - r).max(0.0);
                    let dx = (fx - cx).abs() - hx;
                    let dy = (fy - cy).abs() - hy;
                    let dist = (dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0)) - r;
                    let inside = (0.5 - dist).clamp(0.0, 1.0);
                    if inside <= 0.0 {
                        continue;
                    }
                    let keep = (255.0 - inside * f32::from(cutout.opacity)).round() as u8;
                    let i = row_offset + px as usize * 4;
                    let prev = buf[i + 3];
                    let next = ((u16::from(prev) * u16::from(keep)) / 255) as u8;
                    buf[i] = next;
                    buf[i + 1] = next;
                    buf[i + 2] = next;
                    buf[i + 3] = next;
                }
            }
        }
        Some(buf)
    }

    fn rasterize_mask_cgimage(key: &WaveformMaskKey) -> Option<CFRetained<CGImage>> {
        let buf = rasterize_mask_bytes(key)?;
        make_bgra_premul_cgimage(key.w_px, key.h_px, &buf)
    }

    /// Rasterizes the static played and unplayed waveform bars into premultiplied BGRA `CGImage`s
    /// matching GPUI's exact bar SDF geometry and anti-aliasing.
    fn rasterize_waveform_cgimages(
        waveform: &Waveform,
        size_px: (f32, f32, f32),
        duration: f64,
        marker_range: Option<MarkerRange>,
        loop_section: Option<PlaybackLoop>,
        colors: ([u8; 4], [u8; 4], [u8; 4]),
        bar_geom: (f32, f32, f32),
    ) -> Option<(CFRetained<CGImage>, CFRetained<CGImage>)> {
        let (width, height, scale) = size_px;
        let (ink, unplayed, brand) = colors;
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
            let time = f64::from(fraction) * duration;
            let dimmed = marker_range
                .filter(|_| duration > 0.0)
                .is_some_and(|range| range.is_skipped(time));
            let bar_alpha = if dimmed { SKIPPED_BAR_ALPHA } else { 1.0 };
            let in_loop = loop_section
                .filter(|_| duration > 0.0)
                .is_some_and(|section| time >= section.start && time <= section.end);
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

            let mut played_col = [ink[0], ink[1], ink[2], (f32::from(ink[3]) * bar_alpha).round() as u8];
            let mut unplayed_col = [
                unplayed[0],
                unplayed[1],
                unplayed[2],
                (f32::from(unplayed[3]) * bar_alpha).round() as u8,
            ];
            if in_loop {
                played_col = blend_over_bgra(played_col, brand, LOOP_BAND_ALPHA);
                unplayed_col = blend_over_bgra(unplayed_col, brand, LOOP_BAND_ALPHA);
            }
            let ink_a = f32::from(played_col[3]);
            let unplayed_a = f32::from(unplayed_col[3]);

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
                    played_buf[i] = (f32::from(played_col[0]) * pf).round() as u8;
                    played_buf[i + 1] = (f32::from(played_col[1]) * pf).round() as u8;
                    played_buf[i + 2] = (f32::from(played_col[2]) * pf).round() as u8;
                    played_buf[i + 3] = pa as u8;

                    let ua = (unplayed_a * cov).round();
                    let uf = ua / 255.0;
                    unplayed_buf[i] = (f32::from(unplayed_col[0]) * uf).round() as u8;
                    unplayed_buf[i + 1] = (f32::from(unplayed_col[1]) * uf).round() as u8;
                    unplayed_buf[i + 2] = (f32::from(unplayed_col[2]) * uf).round() as u8;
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
        fn masked_waveform_keeps_its_claim_only_while_painted() {
            let mut host = NativeLayerHost::new();
            let parent = CALayer::new();
            let mut waveform = WaveformLayers::attach(&parent);
            waveform.visible = true;
            waveform.root.setHidden(false);
            host.waveform = Some(waveform);

            host.begin_frame(false);
            host.allow_masked_playback();
            assert!(!host.allowed());
            assert!(host.waveform_allowed());
            host.waveform_claimed_gen = host.frame_gen;
            host.end_frame();
            assert!(!host.waveform.as_ref().unwrap().root.isHidden());

            host.begin_frame(false);
            assert!(!host.waveform_allowed());
            host.end_frame();
            assert!(host.waveform.as_ref().unwrap().root.isHidden());
        }

        #[test]
        fn bars_run_on_under_a_dialog_and_stop_when_nothing_claims_them() {
            let mut host = NativeLayerHost::new();
            let parent = CALayer::new();
            let slot = BarsSlot::TrackList as usize;
            let mut bars = BarsLayers::attach(&parent, BarsSlot::TrackList.heights());
            (bars.visible, bars.animating) = (true, true);
            host.bars[slot] = Some(bars);

            host.begin_frame(false);
            host.allow_masked_playback();
            host.bars_claimed_gen[slot] = host.frame_gen;
            host.end_frame();
            assert!(host.bars[slot].as_ref().unwrap().animating);

            host.begin_frame(false);
            host.end_frame();
            assert!(!host.bars[slot].as_ref().unwrap().visible);
        }

        #[test]
        fn scrims_darken_the_layers_without_making_them_see_through() {
            let mut host = NativeLayerHost::new();
            let ink = gpui_kit::white();
            assert_eq!(host.through_scrims(ink), ink);
            host.begin_frame(false);
            host.add_scrim(0.5);
            let dimmed = host.through_scrims(ink).to_rgb();
            let scrim = theme::scrim().to_rgb();
            assert_eq!(dimmed.a, 1.0);
            assert!((dimmed.r - (1.0 + scrim.r) / 2.0).abs() < 1e-3);
            // A second dialog over the first darkens them again.
            host.add_scrim(0.5);
            assert!(host.through_scrims(ink).to_rgb().r < dimmed.r);
            host.begin_frame(true);
            assert_eq!(host.through_scrims(ink), ink);
        }

        #[test]
        fn native_waveform_only_covers_progress_since_the_last_metal_frame() {
            let parent = CALayer::new();
            let mut wave = WaveformLayers::attach(&parent);
            wave.width = 400.0;
            wave.height = 60.0;
            wave.set_backing_split(Some(100.0));
            wave.set_static_x(130.0, 60.0, 2.0, 398.0);
            assert!(wave.unplayed.isHidden());
            assert_eq!(wave.played.frame().origin.x, 100.0);
            assert_eq!(wave.played.contentsRect().origin.x, 0.25);
            assert_eq!(wave.played.contentsRect().size.width, 0.75);
            assert_eq!(wave.played_clip.bounds().size.width, 130.0);

            // Scrubbing backwards only undoes the newly unplayed span.
            wave.preview_backward_scrub(40.0);
            assert!(!wave.unplayed.isHidden());
            assert_eq!(wave.unplayed.frame().origin.x, 40.0);
            assert_eq!(wave.unplayed.frame().size.width, 60.0);
            wave.preview_backward_scrub(125.0);
            assert!(wave.unplayed.isHidden());

            // A fully played track leaves no native bars. The pocket player still
            // needs both images when it takes over the same window.
            wave.set_backing_split(Some(400.0));
            assert!(wave.played.isHidden());
            wave.set_backing_split(None);
            for layer in [&wave.played, &wave.unplayed] {
                assert!(!layer.isHidden());
                assert_eq!(layer.frame().size.width, 400.0);
                assert_eq!(layer.contentsRect().size.width, 1.0);
            }
        }

        #[test]
        fn moving_the_waveform_between_frames_makes_the_next_frame_place_it_again() {
            let parent = CALayer::new();
            let mut wave = WaveformLayers::attach(&parent);
            (wave.width, wave.height) = (400.0, 60.0);
            let placed = Some(WaveformPlacement {
                frame: parent.frame(),
                corner_radius: 0.0,
                split: Some(100.0),
                still_x: Some(100.0),
            });
            wave.placed = placed;
            wave.set_static_x(130.0, 60.0, 2.0, 398.0);
            assert!(wave.placed.is_none());
            wave.placed = placed;
            wave.hide();
            assert!(wave.placed.is_none());
        }

        #[test]
        fn cached_sidebar_restores_the_selection_made_under_a_toast() {
            let mut host = NativeLayerHost::new();
            let parent = CALayer::new();
            let clip = Bounds::new(point(px(0.), px(0.)), size(px(200.), px(300.)));
            let first = Bounds::new(point(px(0.), px(10.)), size(px(200.), px(32.)));
            let loved = Bounds::new(point(px(0.), px(50.)), first.size);
            let slot = PillSlot::Sidebar;
            host.begin_frame(true);
            assert!(host.sync_pill_on_layer(slot, "first", first, clip, false, &parent));
            assert_eq!(host.sidebar_fallback(), None);
            host.end_frame();

            host.begin_frame(false);
            assert_eq!(host.sidebar_fallback(), Some((first, clip)));
            host.clear_hover_scope(HoverScope::Sidebar);
            assert!(!host.sync_pill_on_layer(slot, "loved", loved, clip, true, &parent));
            assert_eq!(host.sidebar_fallback(), Some((loved, clip)));
            host.end_frame();
            assert!(host.pills[slot as usize].as_ref().unwrap().clip.isHidden());

            // Dismissing the toast reuses the sidebar without another row paint.
            host.begin_frame(true);
            host.end_frame();
            let pill = host.pills[slot as usize].as_ref().unwrap();
            assert!(!pill.clip.isHidden());
            assert_eq!(pill.key.as_deref(), Some("loved"));
            assert_eq!(
                pill.pill.frame().origin.y,
                gpui_bounds_to_ca_rect(loved, &pill.clip).origin.y
            );

            // Collapsing the group repaints the sidebar without the selected row.
            host.begin_frame(true);
            host.clear_hover_scope(HoverScope::Sidebar);
            host.end_frame();
            assert!(host.pills[slot as usize].as_ref().unwrap().clip.isHidden());
        }

        /// Opening and closing Search used to hand the selection to Metal and back, which showed
        /// it twice for a moment (#134).
        #[test]
        fn the_selection_stays_in_its_layer_from_a_dialog_opening_to_it_closing() {
            let mut host = NativeLayerHost::new();
            let parent = CALayer::new();
            let clip = Bounds::new(point(px(0.), px(0.)), size(px(200.), px(300.)));
            let row = Bounds::new(point(px(0.), px(10.)), size(px(200.), px(32.)));
            let slot = PillSlot::Sidebar as usize;
            host.begin_frame(true);
            assert!(host.sync_pill_on_layer(PillSlot::Sidebar, "folder", row, clip, false, &parent));
            host.cover_sidebar_pill(2.0);
            host.end_frame();
            let plain = host.pills[slot].as_ref().unwrap().color_bgra;

            // The dialog dims the window and covers the right half of the row.
            host.begin_frame(false);
            host.set_mounted_scopes(0);
            host.allow_masked_selection();
            assert!(!host.pills[slot].as_ref().unwrap().clip.isHidden());
            host.add_scrim(0.5);
            host.add_waveform_cutout(WaveformCutout {
                bounds: Bounds::new(point(px(100.), px(0.)), size(px(400.), px(300.))),
                corner_radii: [0.0; 4],
                opacity: 1.0,
            });
            assert_eq!(host.sidebar_fallback(), None);
            host.cover_sidebar_pill(2.0);
            host.end_frame();
            let pill = host.pills[slot].as_ref().unwrap();
            assert!(!pill.clip.isHidden());
            assert_ne!(pill.color_bgra, plain);
            let cutouts = &pill.mask_key.as_ref().unwrap().cutouts;
            assert_eq!((cutouts[0].x0, cutouts[0].x1), (200, 400));

            // Closed: the same layer, undimmed and whole, and nothing left for Metal to draw.
            host.begin_frame(true);
            host.set_mounted_scopes(HoverScope::Sidebar.bit());
            assert_eq!(host.sidebar_fallback(), None);
            host.cover_sidebar_pill(2.0);
            host.end_frame();
            let pill = host.pills[slot].as_ref().unwrap();
            assert!(!pill.clip.isHidden());
            assert_eq!(pill.color_bgra, plain);
            assert!(pill.mask_key.is_none() && pill.pill.mask().is_none());
        }

        #[test]
        fn closing_settings_detaches_the_fade_once() {
            let mut host = NativeLayerHost::new();
            let parent = CALayer::new();
            host.begin_frame(false);
            host.allow_settings_native();
            let fade = SettingsFadeLayer::attach(&parent);
            let layer = fade.layer.clone();
            host.settings_fade = Some(fade);
            host.end_frame();
            assert!(layer.superlayer().is_some());

            host.begin_frame(true);
            host.end_frame();
            assert!(layer.superlayer().is_none());
            assert!(host.settings_fade.is_none());
        }

        #[test]
        fn settings_can_highlight_rows_without_uncovering_playback_layers() {
            let mut host = NativeLayerHost::new();
            let row = Bounds::new(point(px(10.), px(40.)), size(px(200.), px(40.)));
            host.begin_frame(false);
            assert!(!host.allows_hover(row));
            assert!(!host.allows_pill(PillSlot::Sidebar));
            assert!(!host.allows_pill(PillSlot::Settings));
            host.allow_row_hover();
            assert!(host.allows_hover(row));
            assert!(!host.allows_layer(row));
            assert!(!host.allows_pill(PillSlot::Sidebar));
            assert!(host.allows_pill(PillSlot::Settings));
            assert_eq!(host.active_scopes_in_z_order(), &[HoverScope::Settings]);
            host.set_tooltip_bounds(row);
            assert!(!host.allows_hover(row));
            host.begin_frame(false);
            assert!(!host.allows_hover(row));
            assert!(!host.allows_pill(PillSlot::Settings));
            host.begin_frame(true);
            assert!(host.allows_hover(row));
            assert!(host.allows_pill(PillSlot::Sidebar));
            assert!(!host.allows_pill(PillSlot::Settings));
            assert_eq!(
                host.active_scopes_in_z_order(),
                &[HoverScope::TrackList, HoverScope::Browser, HoverScope::Sidebar]
            );
        }

        #[test]
        fn mounted_scopes_and_pill_permissions_stay_isolated() {
            let mut host = NativeLayerHost::new();
            let row = Bounds::new(point(px(10.), px(40.)), size(px(200.), px(40.)));
            host.set_mounted_scopes(HoverScope::Sidebar.bit() | HoverScope::TrackList.bit());
            host.begin_frame(true);
            assert!(host.allows_pill(PillSlot::Sidebar));
            assert!(!host.allows_pill(PillSlot::Settings));
            assert!(host.allows_hover(row));
            assert_eq!(
                host.mounted_scopes & HoverScope::Browser.bit(),
                0,
                "unmounted Browser scope stays masked out"
            );

            host.begin_frame(false);
            host.set_mounted_scopes(HoverScope::Settings.bit());
            host.allow_settings_native();
            assert!(!host.allows_pill(PillSlot::Sidebar));
            assert!(host.allows_pill(PillSlot::Settings));
            assert!(!host.allows_layer(row));
            assert_eq!(host.active_scopes_in_z_order(), &[HoverScope::Settings]);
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

        #[test]
        fn signal_path_popover_keeps_sidebar_pill_and_waveform_visible_while_occluding_overlap() {
            let mut host = NativeLayerHost::new();
            let parent = CALayer::new();
            let sidebar_clip = Bounds::new(point(px(8.), px(60.)), size(px(220.), px(500.)));
            let sidebar_row = Bounds::new(point(px(18.), px(120.)), size(px(200.), px(32.)));
            let waveform = Bounds::new(point(px(260.), px(100.)), size(px(600.), px(60.)));
            let popover = Bounds::new(point(px(245.), px(240.)), size(px(340.), px(260.)));
            let occluded_bars = Bounds::new(point(px(270.), px(280.)), size(px(16.), px(16.)));
            let clear_bars = Bounds::new(point(px(270.), px(540.)), size(px(16.), px(16.)));
            let tooltip_over_waveform = Bounds::new(point(px(300.), px(110.)), size(px(90.), px(28.)));

            // Frame 1: normal playback with sidebar selection pill visible.
            host.begin_frame(true);
            assert!(host.sync_pill_on_layer(
                PillSlot::Sidebar,
                "folder-1",
                sidebar_row,
                sidebar_clip,
                false,
                &parent,
            ));
            host.end_frame();
            assert!(!host.pills[PillSlot::Sidebar as usize].as_ref().unwrap().clip.isHidden());

            // Frame 2: Signal Path popover opens in the main column (below waveform, right of
            // sidebar). Sidebar is cached (no sync_pill call). Pill and waveform stay allowed,
            // while bars/hover underneath the popover yield.
            host.begin_frame(true);
            host.add_occluder_bounds(popover);
            assert!(host.allows_layer(waveform));
            assert!(host.allows_layer(clear_bars));
            assert!(!host.allows_layer(occluded_bars));
            assert!(!host.allows_hover(occluded_bars));
            assert!(host.allows_hover(sidebar_row));
            host.end_frame();
            assert!(!host.pills[PillSlot::Sidebar as usize].as_ref().unwrap().clip.isHidden());

            // Frame 3: simultaneous tooltip over waveform + Signal Path popover over track list
            // both apply without overwriting each other, while sidebar pill still stays visible.
            host.begin_frame(true);
            host.add_occluder_bounds(popover);
            host.set_tooltip_bounds(tooltip_over_waveform);
            assert!(host.waveform_allowed());
            let mask = collect_local_cutouts(&host.waveform_cutouts, waveform, 1.0, 600, 60);
            assert_eq!(mask.len(), 1);
            assert_eq!((mask[0].x0, mask[0].x1), (40, 130));
            assert!(!host.allows_layer(waveform));
            assert!(!host.allows_layer(occluded_bars));
            assert!(host.allows_layer(clear_bars));
            host.end_frame();
            assert!(!host.pills[PillSlot::Sidebar as usize].as_ref().unwrap().clip.isHidden());

            // Frame 4: popover and tooltip dismissed -> everything immediately allowed again.
            host.begin_frame(true);
            assert!(host.waveform_cutouts.is_empty());
            assert!(host.allows_layer(waveform));
            assert!(host.allows_layer(occluded_bars));
            assert!(host.allows_hover(occluded_bars));
            host.end_frame();
            assert!(!host.pills[PillSlot::Sidebar as usize].as_ref().unwrap().clip.isHidden());
        }

        #[test]
        fn a_fading_dialog_reveals_the_cursor_along_with_the_underlying_bars() {
            let strip = Bounds::new(point(px(0.), px(0.)), size(px(16.), px(8.)));
            for (opacity, expected) in [(1.0, 0), (0.5, 127), (0.0, 255)] {
                let panel = WaveformCutout {
                    bounds: Bounds::new(point(px(0.), px(4.)), size(px(16.), px(8.))),
                    opacity,
                    corner_radii: [0.0; 4],
                };
                let cutouts = collect_local_cutouts(&[panel], strip, 1.0, 16, 8);
                assert_eq!(cutouts.is_empty(), opacity == 0.0);
                let key = WaveformMaskKey { w_px: 16, h_px: 8, flip_y: false, cutouts };
                let mask = rasterize_mask_bytes(&key).unwrap();
                assert_eq!(mask[3], 255);
                assert_eq!(mask[7 * 16 * 4 + 3], expected);
            }
        }

        #[test]
        fn waveform_cutout_mask_punches_flags_and_lines_and_keeps_bars_visible() {
            let strip = Bounds::new(point(px(100.), px(50.)), size(px(200.), px(60.)));
            let flag = WaveformCutout {
                bounds: Bounds::new(point(px(120.), px(50.)), size(px(13.), px(14.))),
                opacity: 1.0,
                corner_radii: [0.0, 0.0, 3.0, 3.0],
            };
            let line = WaveformCutout {
                bounds: Bounds::new(point(px(126.), px(50.)), size(px(1.), px(60.))),
                opacity: 1.0,
                corner_radii: [0.0; 4],
            };
            let outside = WaveformCutout {
                bounds: Bounds::new(point(px(0.), px(0.)), size(px(20.), px(20.))),
                opacity: 1.0,
                corner_radii: [0.0; 4],
            };
            let cutouts = collect_local_cutouts(&[flag, line, outside], strip, 2.0, 400, 120);
            assert_eq!(cutouts.len(), 2);

            let key = WaveformMaskKey {
                w_px: 400,
                h_px: 120,
                flip_y: false,
                cutouts: cutouts.clone(),
            };
            let bytes = rasterize_mask_bytes(&key).expect("mask bytes");
            let alpha = |x: u32, y: u32| bytes[((y * 400 + x) * 4 + 3) as usize];

            // Inside the marker flag (local logical x=26, y=6 -> physical x=52, y=12): punched out.
            assert_eq!(alpha(52, 12), 0);
            // Along the 1px vertical line below the flag (local x=26, y=40 -> physical x=52, y=80).
            assert_eq!(alpha(52, 80), 0);
            // Elsewhere in the waveform (local x=100, y=30 -> physical x=200, y=60): fully visible.
            assert_eq!(alpha(200, 60), 255);

            // Flipped parent flips Y rows cleanly.
            let flipped = rasterize_mask_bytes(&WaveformMaskKey {
                flip_y: true,
                ..key
            })
            .expect("flipped mask bytes");
            let alpha_flipped = |x: u32, y: u32| flipped[((y * 400 + x) * 4 + 3) as usize];
            assert_eq!(alpha_flipped(52, 120 - 1 - 12), 0);
            assert_eq!(alpha_flipped(52, 12), 0); // 1px line spans full height
            assert_eq!(alpha_flipped(44, 12), 255); // flag is at bottom in flipped buffer
            assert_eq!(alpha_flipped(44, 120 - 1 - 12), 0);
        }

        #[test]
        fn levels_layers_only_updates_changed_segments() {
            let parent = CALayer::new();
            let mut levels = LevelsLayers::attach(&parent);
            let rect = CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(600.0, 58.0));
            let quiet = [LevelChannel::default(); 2];
            levels.sync(rect, 600.0, 58.0, false, quiet);
            assert!(levels.visible);
            assert!(!levels.segments.is_empty());
            assert_eq!(levels.apply_channels(quiet), 0);

            let loud = [LevelChannel::default().step(Some(1.0), 0.0, 0.016); 2];
            let lit_changes = levels.apply_channels(loud);
            assert_eq!(lit_changes, levels.segment_count * 2);
            // Repeating the exact same levels touches zero layers.
            assert_eq!(levels.apply_channels(loud), 0);

            levels.hide();
            assert!(!levels.visible);
        }

        #[test]
        fn bars_slots_claim_and_hide_independently() {
            let mut host = NativeLayerHost::new();
            let parent = CALayer::new();
            host.bars[BarsSlot::TrackList as usize] =
                Some(BarsLayers::attach(&parent, BarsSlot::TrackList.heights()));
            host.bars[BarsSlot::Queue as usize] =
                Some(BarsLayers::attach(&parent, BarsSlot::Queue.heights()));
            host.bars[BarsSlot::TrackList as usize].as_mut().unwrap().visible = true;
            host.bars[BarsSlot::Queue as usize].as_mut().unwrap().visible = true;

            host.begin_frame(true);
            host.bars_claimed_gen[BarsSlot::Queue as usize] = host.frame_gen;
            host.end_frame();
            assert!(!host.bars[BarsSlot::TrackList as usize].as_ref().unwrap().visible);
            assert!(host.bars[BarsSlot::Queue as usize].as_ref().unwrap().visible);
        }
    }
}
