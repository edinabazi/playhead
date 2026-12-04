//! Lucide icons, the set the Electron UI uses, bundled under `assets/icons`.

use gpui_kit::{px, svg, Hsla, Styled, Svg};

#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    ArrowDown,
    ArrowUp,
    AudioWaveform,
    Captions,
    Check,
    ChevronDown,
    ChevronRight,
    Clock,
    Columns3,
    Ellipsis,
    FolderOpen,
    FolderPlus,
    Gauge,
    Hash,
    Heart,
    HeartFilled,
    ListFilter,
    ListMusic,
    ListPlus,
    Moon,
    Music,
    Pause,
    PauseFilled,
    Play,
    PlayFilled,
    Plus,
    RadioTower,
    Repeat,
    Repeat1,
    RotateCcw,
    Search,
    Settings,
    Shuffle,
    SkipBackFilled,
    SkipForwardFilled,
    SlidersHorizontal,
    SquareLibrary,
    Tag,
    Trash,
    Upload,
    User,
    Volume,
    Volume1,
    Volume2,
    VolumeX,
    X,
}

impl Icon {
    pub fn path(self) -> &'static str {
        match self {
            Icon::ArrowDown => "icons/arrow-down.svg",
            Icon::ArrowUp => "icons/arrow-up.svg",
            Icon::AudioWaveform => "icons/audio-waveform.svg",
            Icon::Captions => "icons/captions.svg",
            Icon::Check => "icons/check.svg",
            Icon::ChevronDown => "icons/chevron-down.svg",
            Icon::ChevronRight => "icons/chevron-right.svg",
            Icon::Clock => "icons/clock.svg",
            Icon::Columns3 => "icons/columns-3.svg",
            Icon::Ellipsis => "icons/ellipsis.svg",
            Icon::FolderOpen => "icons/folder-open.svg",
            Icon::FolderPlus => "icons/folder-plus.svg",
            Icon::Gauge => "icons/gauge.svg",
            Icon::Hash => "icons/hash.svg",
            Icon::Heart => "icons/heart.svg",
            Icon::HeartFilled => "icons/heart-filled.svg",
            Icon::ListFilter => "icons/list-filter.svg",
            Icon::ListMusic => "icons/list-music.svg",
            Icon::ListPlus => "icons/list-plus.svg",
            Icon::Moon => "icons/moon.svg",
            Icon::Music => "icons/music.svg",
            Icon::Pause => "icons/pause.svg",
            Icon::PauseFilled => "icons/pause-filled.svg",
            Icon::Play => "icons/play.svg",
            Icon::PlayFilled => "icons/play-filled.svg",
            Icon::Plus => "icons/plus.svg",
            Icon::RadioTower => "icons/radio-tower.svg",
            Icon::Repeat => "icons/repeat.svg",
            Icon::Repeat1 => "icons/repeat-1.svg",
            Icon::RotateCcw => "icons/rotate-ccw.svg",
            Icon::Search => "icons/search.svg",
            Icon::Settings => "icons/settings.svg",
            Icon::Shuffle => "icons/shuffle.svg",
            Icon::SkipBackFilled => "icons/skip-back-filled.svg",
            Icon::SkipForwardFilled => "icons/skip-forward-filled.svg",
            Icon::SlidersHorizontal => "icons/sliders-horizontal.svg",
            Icon::SquareLibrary => "icons/square-library.svg",
            Icon::Tag => "icons/tag.svg",
            Icon::Trash => "icons/trash.svg",
            Icon::Upload => "icons/upload.svg",
            Icon::User => "icons/user.svg",
            Icon::Volume => "icons/volume.svg",
            Icon::Volume1 => "icons/volume-1.svg",
            Icon::Volume2 => "icons/volume-2.svg",
            Icon::VolumeX => "icons/volume-x.svg",
            Icon::X => "icons/x.svg",
        }
    }
}

/// An icon `size` pixels square, tinted `color`.
pub fn icon(name: Icon, size: f32, color: Hsla) -> Svg {
    svg()
        .path(name.path())
        .size(px(size))
        .flex_none()
        .text_color(color)
}
