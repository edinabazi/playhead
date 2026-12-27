//! `dialog-motion.tsx`: the scrim fades and the panel rises and fades, in and out. The scrim
//! also dims the Core Animation layers, which draw over GPUI's window, frame by frame. The app keeps
//! a dismissed dialog on screen while its exit plays (`App.tsx`'s `AnimatePresence`), marking it
//! here so the dialog draws its exit.

use std::collections::HashSet;
use std::time::Duration;

use gpui_kit::{
    prelude::*, px, AnimationExt, AnyElement, App, ElementId, EntityId, Global, IntoElement,
    ParentElement, Styled,
};
use playhead_model::motion::{CubicBezier, Transition};

use super::motion::{self, Track};
use crate::theme;

/// How far a dialog drops as it leaves, and rises from as it arrives.
const EXIT_DROP: f32 = 10.0;
const ENTER_RISE: f32 = 18.0;

/// `dialogOverlayMotion`: `{ duration: 0.16, ease: [0.22, 1, 0.36, 1] }`.
fn overlay() -> Transition {
    Transition::tween(0.16, CubicBezier(0.22, 1.0, 0.36, 1.0))
}

/// `dialogPanelMotion`'s y (and scale, which GPUI cannot draw).
fn rise() -> Transition {
    Transition::physics(520.0, 38.0, 0.78)
}

/// The panel's opacity: a bare `{ duration: 0.14 }`, so easeOut.
fn fade() -> Transition {
    Transition::duration(0.14)
}

#[derive(Default)]
struct Exiting(HashSet<EntityId>);

impl Global for Exiting {}

pub fn is_exiting(dialog: EntityId, cx: &App) -> bool {
    cx.try_global::<Exiting>()
        .is_some_and(|exiting| exiting.0.contains(&dialog))
}

pub fn set_exiting(dialog: EntityId, exiting: bool, cx: &mut App) {
    let set = &mut cx.default_global::<Exiting>().0;
    if exiting {
        set.insert(dialog);
    } else {
        set.remove(&dialog);
    }
}

/// How long the exit runs: until the dialog is invisible. Its spring settles later, but waiting
/// for that kept redrawing the window, and dimming the playhead, with nothing left to see (#118).
pub fn exit_length() -> Duration {
    let length = [overlay(), fade()]
        .iter()
        .map(|transition| transition.length(0.0))
        .fold(0.0, f64::max);
    Duration::from_secs_f64(length)
}

fn id(name: &'static str, dialog: EntityId) -> ElementId {
    ElementId::NamedInteger(name.into(), dialog.as_u64())
}

/// The scrim: opacity 0 → 1, and back to 0 when exiting. `clear` leaves the window undimmed (a
/// settings preview).
pub fn overlay_motion<E>(
    backdrop: E,
    dialog: EntityId,
    exiting: bool,
    clear: bool,
    cx: &App,
) -> AnyElement
where
    E: IntoElement + ParentElement + Styled + FluentBuilder + 'static,
{
    let scrim = if clear { 0.0 } else { theme::scrim().a };
    let backdrop = backdrop.when(!clear, |backdrop| backdrop.bg(theme::scrim()));
    if motion::reduced(cx) {
        return dim_layers(backdrop, scrim).into_any_element();
    }
    let (name, from, to) = if exiting {
        ("dialog-overlay-out", 1.0, 0.0)
    } else {
        ("dialog-overlay-in", 0.0, 1.0)
    };
    backdrop
        .with_animation(
            id(name, dialog),
            motion::animation(overlay()),
            move |el, p| {
                let opacity = from + (to - from) * p;
                // Fade only the backdrop. Applying opacity to its children would
                // fade the panel twice but its native cutout only once (#129).
                let el = el.when(!clear, |el| el.bg(theme::alpha(theme::scrim(), opacity)));
                dim_layers(el, scrim * stepped(opacity))
            },
        )
        .into_any_element()
}

/// How many shades the native waveform goes through as a scrim fades.
const SHADES: f32 = 5.0;

/// `opacity` in a few steps, exact at both ends. Each shade draws the waveform's images again,
/// which on every frame cost more than the whole rest of the dialog's fade.
fn stepped(opacity: f32) -> f32 {
    (opacity * SHADES).round() / SHADES
}

/// Dims the native playback layers by a scrim of `alpha`, as the scrim dims what is under it.
fn dim_layers<E: ParentElement>(backdrop: E, alpha: f32) -> E {
    #[cfg(target_os = "macos")]
    let backdrop = backdrop.child(crate::window::native_layers::scrim(alpha));
    #[cfg(not(target_os = "macos"))]
    let _ = alpha;
    backdrop
}

/// The panel and its cutout must fade together or the cursor ends abruptly at the
/// edge of the disappearing panel while the backing waveform is already visible.
fn fade_panel<E: Styled + ParentElement>(panel: E, opacity: f32) -> E {
    #[cfg(target_os = "macos")]
    let panel = panel.child(crate::window::native_layers::dialog_cutout(opacity));
    panel.opacity(opacity)
}

/// The panel: rises 18 px into place and fades in; when exiting, sinks 10 px and fades out.
pub fn panel_motion<E>(panel: E, dialog: EntityId, exiting: bool, cx: &App) -> AnyElement
where
    E: IntoElement + ParentElement + Styled + 'static,
{
    if motion::reduced(cx) {
        return fade_panel(panel, 1.0).into_any_element();
    }
    let tracks = vec![Track::movement(rise()), Track::fade(fade())];
    if exiting {
        motion::together(
            panel,
            id("dialog-panel-out", dialog),
            tracks,
            cx,
            |el, index, p| match index {
                0 => el.top(px(EXIT_DROP * p)),
                _ => fade_panel(el, 1.0 - p.clamp(0.0, 1.0)),
            },
        )
        .into_any_element()
    } else {
        motion::together(
            panel,
            id("dialog-panel-in", dialog),
            tracks,
            cx,
            |el, index, p| match index {
                0 => el.top(px(ENTER_RISE * (1.0 - p))),
                _ => fade_panel(el, p.clamp(0.0, 1.0)),
            },
        )
        .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_waveform_ends_as_dark_as_the_scrim() {
        assert_eq!(stepped(0.0), 0.0);
        assert_eq!(stepped(1.0), 1.0);
        let mut shades: Vec<f32> = (0..=100).map(|i| stepped(i as f32 / 100.0)).collect();
        shades.dedup();
        assert_eq!(shades.len(), 6);
    }

    #[test]
    fn a_closed_dialog_leaves_once_it_is_invisible() {
        let length = exit_length().as_secs_f64();
        assert_eq!(overlay().progress(length, 0.0), 1.0);
        assert_eq!(fade().progress(length, 0.0), 1.0);
        assert!(length < 0.2);
    }
}
