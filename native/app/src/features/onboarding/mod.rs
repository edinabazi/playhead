//! First-run onboarding over the whole window: four steps for a new listener (hello, how you
//! listen, your music, fine-tune) or for a library carried over from 0.x (what 1.0 is, how you
//! listen with a guess, what's new for you, ready). Every choice is saved as it is made, so
//! quitting part-way keeps what was picked.

mod facts;
mod layout;
mod listeners;
mod new_flow;
mod strip;
mod tune;
mod upgrade_flow;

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
use crate::window as frame;

const NEW_STEPS: [&str; 4] = ["Hello", "How you listen", "Your music", "Fine-tune"];
const UPGRADE_STEPS: [&str; 4] = ["Playhead 1.0", "How you listen", "What's new", "Ready"];

pub struct OnboardingStores {
    pub library: Entity<LibraryStore>,
    pub playback: Entity<PlaybackStore>,
    pub scan: Entity<ScanStore>,
    pub integrations: Entity<IntegrationsStore>,
}

type AddFolder = Rc<dyn Fn(&mut Window, &mut App)>;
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
    /// The upgrade flow's guess, tagged on its cards.
    guessed: Vec<Listener>,
    /// Whether the person changed the picks, so a late guess doesn't overwrite them.
    touched: bool,
    /// Settings as they were when onboarding opened, under the listener types' defaults.
    base: AppSettings,
    stores: OnboardingStores,
    hooks: OnboardingHooks,
    focus: FocusHandle,
    committed: bool,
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
                    if !this.touched {
                        this.picked = this.guessed.clone();
                    }
                    cx.notify();
                });
            })
        });
        Self {
            flow,
            step: 0,
            picked: Vec::new(),
            guessed: Vec::new(),
            touched: false,
            base,
            stores,
            hooks,
            focus,
            committed: false,
            _guess: guess_task,
            _subscriptions: subscriptions,
        }
    }

    fn steps(&self) -> &'static [&'static str] {
        match self.flow {
            Flow::NewListener => &NEW_STEPS,
            Flow::Upgrade => &UPGRADE_STEPS,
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

    fn toggle(&mut self, listener: Listener, cx: &mut Context<Self>) {
        self.touched = true;
        if let Some(at) = self.picked.iter().position(|picked| *picked == listener) {
            self.picked.remove(at);
        } else {
            self.picked.push(listener);
        }
        cx.notify();
    }

    fn next(&mut self, cx: &mut Context<Self>) {
        if self.step == 1 {
            let (base, picked) = (self.base.clone(), self.picked.clone());
            self.set(cx, |settings| reapply(&base, &picked, settings));
        }
        if self.step + 1 >= self.steps().len() {
            cx.emit(OnboardingEvent::Done);
        } else {
            self.step += 1;
            cx.notify();
        }
    }

    fn back(&mut self, cx: &mut Context<Self>) {
        self.step = self.step.saturating_sub(1);
        cx.notify();
    }

    fn finish(&mut self, cx: &mut Context<Self>) {
        cx.emit(OnboardingEvent::Done);
    }

    fn screen(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        match (self.flow, self.step) {
            (Flow::NewListener, 0) => new_flow::welcome(cx),
            (Flow::NewListener, 1) | (Flow::Upgrade, 1) => self.listeners(cx),
            (Flow::NewListener, 2) => new_flow::folders(self, cx),
            (Flow::NewListener, _) => tune::screen(self, window, cx),
            (Flow::Upgrade, 0) => upgrade_flow::welcome(self, cx),
            (Flow::Upgrade, 2) => upgrade_flow::whats_new(self, cx),
            (Flow::Upgrade, _) => upgrade_flow::ready(self, cx),
        }
    }

    fn listeners(&self, cx: &mut Context<Self>) -> AnyElement {
        let line = match self.flow {
            Flow::NewListener => {
                "Pick whatever fits, even all four. It only sets defaults, and nothing's locked in."
                    .to_string()
            }
            Flow::Upgrade => upgrade_flow::guess_line(&self.guessed, &self.stores.library, cx),
        };
        let this = cx.entity().downgrade();
        let grid = listeners::grid(&self.picked, &self.guessed, move |listener, _, cx| {
            let _ = this.update(cx, |this, cx| this.toggle(listener, cx));
        });
        layout::page()
            .child(layout::screen("How do you listen?", &line, grid))
            .child(layout::nav(
                Some(("Back", Box::new(cx.listener(|this, _, _, cx| this.back(cx))))),
                None,
                ("Continue", Box::new(cx.listener(|this, _, _, cx| this.next(cx)))),
            ))
            .into_any_element()
    }
}

impl Render for Onboarding {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let width = f32::from(window.viewport_size().width);
        let skippable = self.flow == Flow::Upgrade;
        div()
            .id("onboarding")
            .track_focus(&self.focus)
            .key_context("Onboarding")
            .capture_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                if skippable && event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    this.finish(cx);
                }
            }))
            .absolute()
            .inset_0()
            .bg(theme::frame())
            .font_family(theme::sans_family())
            .text_color(theme::ink())
            .text_style(theme::TextStyle::Body)
            .occlude()
            // The window's own drop target sits under this cover, so folders land here instead.
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                (this.hooks.add_paths)(paths.paths().to_vec(), cx);
            }))
            .child(frame::drag_region(div()).absolute().top_0().left_0().right_0().h(px(48.0)))
            .child(self.screen(window, cx))
            .child(strip::strip(self.step, self.steps(), width))
    }
}
