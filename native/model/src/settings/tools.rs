//! Which tools the player offers. Lyrics start off; the equalizer and the level meters start
//! on. New in the native app, so Electron neither reads nor writes them.

use serde::{Deserialize, Serialize};

use super::PlaybackSettings;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PlayerTools {
    /// The Lyrics button and panel.
    pub lyrics: bool,
    /// The equalizer in the Sound panel. Off, the panel keeps boost and speed and the
    /// equalizer stops shaping the sound.
    pub equalizer: bool,
    /// The Levels button and the meters above the player.
    pub level_meters: bool,
}

impl Default for PlayerTools {
    fn default() -> Self {
        Self {
            lyrics: false,
            equalizer: true,
            level_meters: true,
        }
    }
}

impl PlayerTools {
    /// The playback settings the audio should follow: with the equalizer turned off here, it
    /// is bypassed whatever its own switch says, and comes back as it was when turned on.
    pub fn sound(&self, playback: &PlaybackSettings) -> PlaybackSettings {
        let mut sound = playback.clone();
        if !self.equalizer {
            sound.equalizer.enabled = false;
        }
        sound
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lyrics_start_off() {
        let tools = PlayerTools::default();
        assert!(!tools.lyrics && tools.equalizer && tools.level_meters);
    }

    #[test]
    fn turning_the_equalizer_off_bypasses_it() {
        let mut playback = PlaybackSettings::default();
        playback.equalizer.enabled = true;
        let off = PlayerTools {
            equalizer: false,
            ..PlayerTools::default()
        };
        assert!(!off.sound(&playback).equalizer.enabled);
        assert!(PlayerTools::default().sound(&playback).equalizer.enabled);
        assert!(playback.equalizer.enabled);
    }

    #[test]
    fn reads_partial_and_unknown_values() {
        let tools: PlayerTools = serde_json::from_str(r#"{"lyrics":true}"#).unwrap_or_default();
        assert!(tools.lyrics && tools.equalizer);
    }
}
