//! `dialog-motion.tsx`: the scrim fades and the panel rises and fades, in and out. The app keeps
//! a dismissed dialog on screen while its exit plays (`App.tsx`'s `AnimatePresence`), marking it
//! here so the dialog draws its exit.

use std::collections::HashSet;
use std::time::Duration;

use gpui_kit::{
    px, AnimationExt, AnyElement, App, ElementId, EntityId, Global, IntoElement, ParentElement, Styled,
};
use playhead_model::motion::{CubicBezier, Transition};

use super::motion::{self, Track};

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

/// How long the exit runs: until the panel's spring settles, as Framer waits for it.
pub fn exit_length() -> Duration {
    let length = [overlay(), rise(), fade()]
        .iter()
        .map(|transition| transition.length(0.0))
        .fold(0.0, f64::max);
    Duration::from_secs_f64(length)
}

fn id(name: &'static str, dialog: EntityId) -> ElementId {
    ElementId::NamedInteger(name.into(), dialog.as_u64())
}

/// The scrim: opacity 0 → 1, and back to 0 when exiting.
pub fn overlay_motion<E>(backdrop: E, dialog: EntityId, exiting: bool, cx: &App) -> AnyElement
where
    E: IntoElement + Styled + 'static,
{
    if motion::reduced(cx) {
        return backdrop.into_any_element();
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
            move |el, p| el.opacity(from + (to - from) * p),
        )
        .into_any_element()
}

/// The panel: rises 18 px into place and fades in; when exiting, sinks 10 px and fades out.
pub fn panel_motion<E>(panel: E, dialog: EntityId, exiting: bool, cx: &App) -> AnyElement
where
    E: IntoElement + ParentElement + Styled + 'static,
{
    #[cfg(target_os = "macos")]
    let panel = panel.child(crate::window::native_layers::waveform_cutout([0.0; 4]));
    if motion::reduced(cx) {
        return panel.into_any_element();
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
                _ => el.opacity(1.0 - p.clamp(0.0, 1.0)),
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
                _ => el.opacity(p.clamp(0.0, 1.0)),
            },
        )
        .into_any_element()
    }
}
