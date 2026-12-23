//! First-run onboarding over the whole window. A new listener goes welcome, add music, how you
//! listen, pick a look; a library carried over from 0.x goes welcome, what's new, pick a look.
//! Every choice is saved as it is made, so quitting part-way keeps what was picked.

mod facts;
mod footer;
mod layout;
mod listeners;
mod look;
mod mark;
mod motion;
mod new_flow;
mod themes;
mod upgrade_flow;
mod upgrade_welcome;

use std::path::PathBuf;
use std::rc::Rc;

use gpui_kit::{
    div, prelude::*, px, AnyElement, App, Context, Entity, EventEmitter, FocusHandle, Focusable,
    ExternalPaths, IntoElement, KeyDownEvent, ParentElement, Render, Styled, Subscription, Task, Window,
};
use playhead_model::onboarding::{guess, reapply, Flow, Listener};
use playhead_model::settings::AppSettings;
use playhead_model::actions::Change;
use playhead_model::shell::ShellKey;
use playhead_model::source;

use crate::stores::{IntegrationsStore, LibraryStore, PlaybackStore, ScanStore};
use crate::theme::{self, TypeStyled};
use crate::widgets::motion as app_motion;
use motion::Clock;
use crate::window as frame;

/// How many steps each flow has, the welcome included.
const NEW_STEPS: usize = 4;
const UPGRADE_STEPS: usize = 3;

pub struct OnboardingStores {
    pub library: Entity<LibraryStore>,
    pub playback: Entity<PlaybackStore>,
    pub scan: Entity<ScanStore>,
    pub integrations: Entity<IntegrationsStore>,
}

pub(super) type AddFolder = Rc<dyn Fn(&mut Window, &mut App)>;
type AddPaths = Rc<dyn Fn(Vec<PathBuf>, &mut App)>;

/// What onboarding asks of the app: the folder picker, and folders dropped on the window.
pub struct OnboardingHooks {
    pub add_folder: AddFolder,
    pub add_paths: AddPaths,
}

pub enum OnboardingEvent {
    /// A new listener added their first folder: from here on the library isn't empty, so the
    /// next launch must not mistake it for an upgrade.
    Committed,
    /// Finished or skipped.
    Done,
}

pub struct Onboarding {
    flow: Flow,
    step: usize,
    picked: Vec<Listener>,
    /// The upgrade flow's guess at how they listen, read from their library. It only orders
    /// what's new: an upgrade keeps the settings it came with.
    guessed: Vec<Listener>,
    /// Settings as they were when onboarding opened, under the listener types' defaults.
    base: AppSettings,
    stores: OnboardingStores,
    hooks: OnboardingHooks,
    focus: FocusHandle,
    committed: bool,
    /// When onboarding opened and when the current step did, on the app's motion clock.
    opened_at: f64,
    entered_at: f64,
    _guess: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<OnboardingEvent> for Onboarding {}

impl Focusable for Onboarding {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Onboarding {
    pub fn new(
        flow: Flow,
        stores: OnboardingStores,
        hooks: OnboardingHooks,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let base = stores.library.read(cx).shell().settings.clone();
        let subscriptions = vec![
            cx.observe(&stores.library, |this, library, cx| {
                let has_folders = !library.read(cx).shell().folders.is_empty();
                if this.flow == Flow::NewListener && has_folders && !this.committed {
                    this.committed = true;
                    cx.emit(OnboardingEvent::Committed);
                }
                cx.notify();
            }),
            cx.observe(&stores.scan, |_, _, cx| cx.notify()),
            cx.observe(&stores.integrations, |_, _, cx| cx.notify()),
            cx.observe(&stores.playback, |_, _, cx| cx.notify()),
        ];
        let guess_task = (flow == Flow::Upgrade).then(|| {
            let library = stores.library.clone();
            cx.spawn(async move |this, cx| {
                let Some(facts) = facts::read(library, cx).await else {
                    return;
                };
                let _ = this.update(cx, |this, cx| {
                    this.guessed = guess(facts);
                    cx.notify();
                });
            })
        });
        let (step, picked) = preview();
        let this = Self {
            flow,
            step,
            picked,
            guessed: Vec::new(),
            base,
            stores,
            hooks,
            focus,
            committed: false,
            opened_at: app_motion::now(),
            entered_at: app_motion::now(),
            _guess: guess_task,
            _subscriptions: subscriptions,
        };
        if !this.picked.is_empty() {
            let (base, picked) = (this.base.clone(), this.picked.clone());
            this.set(cx, |settings| reapply(&base, &picked, settings));
        }
        this
    }

    fn steps(&self) -> usize {
        match self.flow {
            Flow::NewListener => NEW_STEPS,
            Flow::Upgrade => UPGRADE_STEPS,
        }
    }

    fn settings<'a>(&self, cx: &'a App) -> &'a AppSettings {
        &self.stores.library.read(cx).shell().settings
    }

    /// Saves a settings change at once, as Settings does.
    fn set(&self, cx: &mut App, edit: impl FnOnce(&mut AppSettings)) {
        self.stores.library.update(cx, |library, cx| {
            library.update(cx, |shell| {
                edit(&mut shell.settings);
                source::normalize_for_mode(shell);
                Change::keys(&[ShellKey::Settings, ShellKey::SelectedSource])
            });
        });
    }

    /// Picks or unpicks a listener type and sets the app up for the new picks at once, over the
    /// settings onboarding opened with, so unpicking undoes what the pick set.
    fn toggle(&mut self, listener: Listener, cx: &mut Context<Self>) {
        if let Some(at) = self.picked.iter().position(|picked| *picked == listener) {
            self.picked.remove(at);
        } else {
            self.picked.push(listener);
        }
        let (base, picked) = (self.base.clone(), self.picked.clone());
        self.set(cx, |settings| reapply(&base, &picked, settings));
        cx.notify();
    }

    fn clock(&self, cx: &App) -> Clock {
        let now = app_motion::now();
        Clock {
            t: (now - self.entered_at) as f32,
            live: (now - self.opened_at) as f32,
            reduced: app_motion::reduced(cx),
        }
    }

    fn go(&mut self, step: usize, cx: &mut Context<Self>) {
        self.entered_at = app_motion::now();
        self.step = step;
        cx.notify();
    }

    fn next(&mut self, cx: &mut Context<Self>) {
        if self.step + 1 >= self.steps() {
            cx.emit(OnboardingEvent::Done);
        } else {
            self.go(self.step + 1, cx);
        }
    }

    fn back(&mut self, cx: &mut Context<Self>) {
        self.go(self.step.saturating_sub(1), cx);
    }

    fn finish(&mut self, cx: &mut Context<Self>) {
        cx.emit(OnboardingEvent::Done);
    }

    fn screen(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        match (self.flow, self.step) {
            (Flow::NewListener, 0) => new_flow::welcome(self, window, cx),
            (Flow::NewListener, 1) => new_flow::folders(self, cx),
            (Flow::NewListener, 2) => listeners::screen(self, cx),
            (Flow::Upgrade, 0) => upgrade_welcome::welcome(self, window, cx),
            (Flow::Upgrade, 1) => upgrade_flow::whats_new(self, cx),
            _ => look::screen(self, cx),
        }
    }
}

/// Debug builds only: `PLAYHEAD_ONBOARDING_STEP=2` opens on that step and
/// `PLAYHEAD_ONBOARDING_PICK=dj,audiophile` starts with those picked, so each screen can be
/// checked without clicking through the ones before it.
fn preview() -> (usize, Vec<Listener>) {
    if !cfg!(debug_assertions) {
        return (0, Vec::new());
    }
    let step = std::env::var("PLAYHEAD_ONBOARDING_STEP").ok().and_then(|s| s.parse().ok()).unwrap_or(0);
    let picked = std::env::var("PLAYHEAD_ONBOARDING_PICK")
        .unwrap_or_default()
        .split(',')
        .filter_map(|id| Listener::ALL.into_iter().find(|l| l.id() == id.trim()))
        .collect();
    (step, picked)
}

impl Render for Onboarding {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let skippable = self.flow == Flow::Upgrade;
        let clock = self.clock(cx);
        if clock.entering() {
            window.request_animation_frame();
        }
        div()
            .id("onboarding")
            .track_focus(&self.focus)
            .key_context("Onboarding")
            .capture_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                match event.keystroke.key.as_str() {
                    "escape" if skippable => {
                        cx.stop_propagation();
                        this.finish(cx);
                    }
                    "enter" if !event.keystroke.modifiers.modified() => {
                        cx.stop_propagation();
                        this.next(cx);
                    }
                    _ => {}
                }
            }))
            .absolute()
            .inset_0()
            .font_family(theme::sans_family())
            .text_color(theme::ink())
            .text_style(theme::TextStyle::Body)
            .occlude()
            // The window's own drop target sits under this cover, so folders land here instead.
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                (this.hooks.add_paths)(paths.paths().to_vec(), cx);
            }))
            .child(frame::caption_strip(div()).absolute().top_0().left_0().right_0().h(px(48.0)))
            .child(self.screen(window, cx))
            .child(footer::footer(self, cx))
    }
}
