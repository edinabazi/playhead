//! What a menu shows: items (`MenuItem`), separators (`DropdownSeparator`), labels
//! (`DropdownLabel`) and submenus, built fresh on every render so checks follow the library.

use std::rc::Rc;

use gpui_kit::{App, Hsla, SharedString, Window};

use crate::theme;
use crate::widgets::Icon;

/// `py-2` around 13 px text on the body's 1.5 line height.
pub const ITEM_HEIGHT: f32 = 35.5;
/// `h-px` with `my-1`.
pub const SEPARATOR_HEIGHT: f32 = 9.0;
/// The column menu's label: `pt-2 pb-2` around 11 px text.
pub const LABEL_HEIGHT: f32 = 32.5;
/// `gap-0.5`.
pub const GAP: f32 = 2.0;
/// `p-1`.
pub const PADDING: f32 = 4.0;

pub type Select = Rc<dyn Fn(&mut Window, &mut App)>;
pub type Build = Rc<dyn Fn(&App) -> MenuSpec>;

/// How a menu enters and leaves. Each matches one renderer menu's `initial`/`animate`/`exit`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum MenuMotion {
    /// No motion: the row, sidebar and submenus appear and vanish at once.
    #[default]
    None,
    /// `TrackListColumnMenu`: y −4 (or +4 above) and opacity 0 in with `springs.moderate` and
    /// opacity over 0.12 s; out to y −2, opacity 0 over 0.1 s.
    Columns,
    /// `LyricsMenu`: y −4 and opacity 0 in over 0.12 s; out to opacity 0.
    Lyrics,
    /// `SleepTimerButton`: y −6, scale 0.98, opacity 0 in with a 520/36/0.6 spring; out to y −4.
    Sleep,
}

#[derive(Clone)]
pub struct MenuItem {
    /// `None` for the select's plain options.
    pub icon: Option<Icon>,
    pub label: SharedString,
    pub checked: bool,
    pub disabled: bool,
    /// Stays open when chosen (the column menu's checkboxes).
    pub keep_open: bool,
    pub on_select: Option<Select>,
    pub submenu: Option<Submenu>,
}

#[derive(Clone)]
pub struct Submenu {
    pub build: Build,
}

impl MenuItem {
    pub fn new(icon: Icon, label: impl Into<SharedString>) -> Self {
        Self {
            icon: Some(icon),
            label: label.into(),
            checked: false,
            disabled: false,
            keep_open: false,
            on_select: None,
            submenu: None,
        }
    }

    /// An option without an icon.
    pub fn text(label: impl Into<SharedString>) -> Self {
        Self {
            icon: None,
            ..Self::new(Icon::Check, label)
        }
    }

    pub fn checked(mut self, checked: bool) -> Self {
        self.checked = checked;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn keep_open(mut self) -> Self {
        self.keep_open = true;
        self
    }

    pub fn on_select(mut self, select: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_select = Some(Rc::new(select));
        self
    }

    /// Opens `build`'s menu beside this item on hover.
    pub fn submenu(mut self, build: impl Fn(&App) -> MenuSpec + 'static) -> Self {
        self.submenu = Some(Submenu {
            build: Rc::new(build),
        });
        self
    }
}

#[derive(Clone)]
pub enum MenuEntry {
    Item(MenuItem),
    Separator,
    Label {
        text: SharedString,
        detail: Option<SharedString>,
    },
}

#[derive(Clone)]
pub struct MenuSpec {
    pub width: f32,
    pub background: Hsla,
    /// `0 8px 32px rgba(0,0,0,0.5)` unless a menu sets its own.
    pub shadow: (f32, f32, f32),
    pub entries: Vec<MenuEntry>,
}

impl MenuSpec {
    /// A `Dropdown` `width` wide on the menus' `bg-[rgba(10,10,10,0.96)]`.
    pub fn new(width: f32) -> Self {
        Self {
            width,
            background: theme::menu_background(),
            shadow: (8.0, 32.0, 0.5),
            entries: Vec::new(),
        }
    }

    pub fn shadow(mut self, y: f32, blur: f32, alpha: f32) -> Self {
        self.shadow = (y, blur, alpha);
        self
    }

    pub fn item(mut self, item: MenuItem) -> Self {
        self.entries.push(MenuEntry::Item(item));
        self
    }

    pub fn items(mut self, items: impl IntoIterator<Item = MenuItem>) -> Self {
        self.entries.extend(items.into_iter().map(MenuEntry::Item));
        self
    }

    pub fn separator(mut self) -> Self {
        self.entries.push(MenuEntry::Separator);
        self
    }

    pub fn label(mut self, text: impl Into<SharedString>, detail: Option<SharedString>) -> Self {
        self.entries.push(MenuEntry::Label {
            text: text.into(),
            detail,
        });
        self
    }

    /// The panel's height: border, `p-1`, rows and their `gap-0.5`.
    pub fn height(&self) -> f32 {
        let rows: f32 = self
            .entries
            .iter()
            .map(|entry| match entry {
                MenuEntry::Item(_) => ITEM_HEIGHT,
                MenuEntry::Separator => SEPARATOR_HEIGHT,
                MenuEntry::Label { .. } => LABEL_HEIGHT,
            })
            .sum();
        let gaps = GAP * self.entries.len().saturating_sub(1) as f32;
        2.0 + 2.0 * PADDING + rows + gaps
    }

    pub fn item_count(&self) -> usize {
        self.entries
            .iter()
            .filter(|entry| matches!(entry, MenuEntry::Item(_)))
            .count()
    }

    /// The `index`th item, counting items only.
    pub fn nth_item(&self, index: usize) -> Option<&MenuItem> {
        self.entries
            .iter()
            .filter_map(|entry| match entry {
                MenuEntry::Item(item) => Some(item),
                _ => None,
            })
            .nth(index)
    }
}
