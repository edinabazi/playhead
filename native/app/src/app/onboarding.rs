//! First-run onboarding: which flow, if any, opens over the window at launch, and the marker in
//! `native-runtime.json` that keeps it from opening again.

use std::rc::Rc;

use gpui_kit::{AppContext, Context, Entity, Subscription, Window};
use playhead_model::onboarding::{flow, ONBOARDING_VERSION};
use playhead_model::paths::DataPaths;
use playhead_model::runtime::RuntimeState;

use super::{shortcuts, PlayheadApp, Views};
use crate::features::onboarding::{Onboarding, OnboardingEvent, OnboardingHooks, OnboardingStores};

/// Opens onboarding when this install hasn't been through the current one: the new listener's
/// steps on an empty library, the upgrade's on a library carried over from 0.x.
pub(super) fn open(
    paths: &DataPaths,
    views: &Views,
    window: &mut Window,
    cx: &mut Context<PlayheadApp>,
) -> Option<(Entity<Onboarding>, Subscription)> {
    let seen = RuntimeState::load(&paths.native_runtime()).onboarded;
    let library = views.library.read(cx);
    let has_music = !library.shell().folders.is_empty() || !library.network_servers().is_empty();
    let flow = flow(seen.as_deref(), has_music)?;
    let stores = OnboardingStores {
        library: views.library.clone(),
        playback: views.playback.clone(),
        scan: views.scan.clone(),
        integrations: views.integrations.clone(),
    };
    let app = cx.weak_entity();
    let hooks = OnboardingHooks {
        add_folder: Rc::new({
            let app = app.clone();
            move |window, cx| {
                app.update(cx, |this, cx| this.add_folder(window, cx)).ok();
            }
        }),
        add_paths: Rc::new(move |paths, cx| {
            app.update(cx, |this, cx| this.add_folder_paths(paths, cx)).ok();
        }),
    };
    let view = cx.new(|cx| Onboarding::new(flow, stores, hooks, window, cx));
    let subscription = cx.subscribe_in(&view, window, PlayheadApp::on_onboarding);
    Some((view, subscription))
}

impl PlayheadApp {
    fn on_onboarding(
        &mut self,
        _: &Entity<Onboarding>,
        event: &OnboardingEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let path = self.paths.native_runtime();
        let marked = RuntimeState::update(&path, |rt| rt.onboarded = Some(ONBOARDING_VERSION.into()));
        if let Err(error) = marked {
            log::warn!("could not save onboarding: {error}");
        }
        if let OnboardingEvent::Done = event {
            if let Ok(views) = &self.views {
                crate::telemetry::track(
                    &views.library,
                    "onboarding_completed",
                    Default::default(),
                    cx,
                );
            }
            self.onboarding = None;
            shortcuts::focus_root(window, &self.focus, cx);
            cx.notify();
        }
    }
}
