//! Settings › General applied to the app: the menu bar icon, what closing the window does, and
//! the mini player staying above other windows.

use gpui_kit::{Context, Window};

use super::PlayheadApp;
use crate::platform::menu;
use crate::platform::menubar::MenuBarController;
use crate::window::native;

impl PlayheadApp {
    /// Follows a change to Settings › General; other settings changing leave everything here.
    pub(super) fn apply_general(
        &mut self,
        _: gpui_kit::Entity<crate::stores::LibraryStore>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Ok(views) = &mut self.views else { return };
        let general = views.library.read(cx).shell().settings.general.clone();
        if self.applied_general.as_ref() == Some(&general) {
            return;
        }
        menu::set_keep_playing_on_close(general.keep_playing_on_close);
        if !general.menu_bar_icon {
            views.menubar = None;
        } else if views.menubar.is_none() {
            views.menubar = MenuBarController::start(
                views.library.clone(),
                views.playback.clone(),
                views.toggle_mini.clone(),
                cx,
            );
        }
        if self.mini_player {
            native::set_floating(window, general.mini_player_on_top);
        }
        self.applied_general = Some(general);
    }

    /// Whether the mini player stays above other windows (Settings › General).
    pub(super) fn mini_player_on_top(&self, cx: &Context<Self>) -> bool {
        self.views.as_ref().is_ok_and(|views| {
            views
                .library
                .read(cx)
                .shell()
                .settings
                .general
                .mini_player_on_top
        })
    }
}
