//! Playlist file formats Playhead reads and writes (`PlaylistExportFormat` in `library.ts`).

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PlaylistFormat {
    M3u,
    M3u8,
    Playhead,
    Rekordbox,
    Traktor,
    /// Import only.
    SeratoCrate,
}

impl PlaylistFormat {
    /// Export formats in the order the sidebar menu lists them.
    pub const EXPORT: [Self; 5] = [
        Self::M3u,
        Self::M3u8,
        Self::Playhead,
        Self::Rekordbox,
        Self::Traktor,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::M3u => "m3u",
            Self::M3u8 => "m3u8",
            Self::Playhead => "playhead",
            Self::Rekordbox => "rekordbox",
            Self::Traktor => "traktor",
            Self::SeratoCrate => "serato-crate",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::M3u => "M3U",
            Self::M3u8 => "M3U8",
            Self::Playhead => "Playhead JSON",
            Self::Rekordbox => "rekordbox XML",
            Self::Traktor => "Traktor NML",
            Self::SeratoCrate => "Serato crate",
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::M3u => "m3u",
            Self::M3u8 => "m3u8",
            Self::Playhead => "json",
            Self::Rekordbox => "xml",
            Self::Traktor => "nml",
            Self::SeratoCrate => "crate",
        }
    }
}
