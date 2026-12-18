//! Which tools the player offers. Lyrics start off; the equalizer and the level meters start
//! on. New in the native app, so Electron neither reads nor writes them.

use serde::{Deserialize, Serialize};

use super::PlaybackSettings;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PlayerTools {
    /// The Lyrics button and panel.
    pub lyrics: bool,
    /// The Sound button and its panel: equalizer, volume boost and speed. Off, the button is
    /// gone and none of them touches the sound.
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
    /// The playback settings the audio should follow: with the Sound panel turned off here,
    /// the equalizer, boost and speed are bypassed whatever they say, and come back as they
    /// were when it is turned on.
    pub fn sound(&self, playback: &PlaybackSettings) -> PlaybackSettings {
        let mut sound = playback.clone();
        if !self.equalizer {
            sound.equalizer.enabled = false;
            sound.crossfeed_enabled = false;
            sound.volume_boost_enabled = false;
            sound.playback_rate = 1.0;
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
    fn turning_the_sound_panel_off_bypasses_it() {
        let mut playback = PlaybackSettings::default();
        playback.equalizer.enabled = true;
        playback.volume_boost_enabled = true;
        playback.playback_rate = 1.5;
        let off = PlayerTools {
            equalizer: false,
            ..PlayerTools::default()
        };
        let bypassed = off.sound(&playback);
        assert!(!bypassed.equalizer.enabled && !bypassed.volume_boost_enabled);
        assert_eq!(bypassed.playback_rate, 1.0);
        let on = PlayerTools::default().sound(&playback);
        assert!(on.equalizer.enabled && on.volume_boost_enabled);
        assert_eq!(on.playback_rate, 1.5);
    }

    #[test]
    fn reads_partial_and_unknown_values() {
        let tools: PlayerTools = serde_json::from_str(r#"{"lyrics":true}"#).unwrap_or_default();
        assert!(tools.lyrics && tools.equalizer);
    }
}
