use super::*;

#[test]
fn parses_standard_eac_cue_sheet_with_timestamps_and_metadata() {
    let cue = r#"
REM GENRE "Electronic"
REM DATE 1998
REM DISCNUMBER 1
PERFORMER "Boards of Canada"
TITLE "Music Has the Right to Children"
FILE "Boards of Canada - MHTRTC.flac" WAVE
  TRACK 01 AUDIO
TITLE "Wildlife Analysis"
PERFORMER "Boards of Canada"
INDEX 01 00:00:00
  TRACK 02 AUDIO
TITLE "An Eagle in Your Mind"
INDEX 00 01:15:00
INDEX 01 01:17:37
  TRACK 03 AUDIO
TITLE "The Color of the Fire"
PERFORMER "BoC"
INDEX 01 07:41:00
"#;
    let tracks = parse_cue_str(cue, Path::new("/music/boc"));
    assert_eq!(tracks.len(), 3);

    assert_eq!(tracks[0].track_number, 1);
    assert_eq!(tracks[0].title, "Wildlife Analysis");
    assert_eq!(tracks[0].artist.as_deref(), Some("Boards of Canada"));
    assert_eq!(
        tracks[0].album.as_deref(),
        Some("Music Has the Right to Children")
    );
    assert_eq!(tracks[0].genre.as_deref(), Some("Electronic"));
    assert_eq!(tracks[0].year, Some(1998));
    assert_eq!(tracks[0].disc_number, Some(1));
    assert_eq!(tracks[0].start_seconds, 0.0);
    assert!((tracks[0].end_seconds.unwrap() - (77.0 + 37.0 / 75.0)).abs() < 1e-9);

    assert_eq!(tracks[1].track_number, 2);
    assert_eq!(tracks[1].artist.as_deref(), Some("Boards of Canada")); // inherited
    assert!((tracks[1].start_seconds - (77.0 + 37.0 / 75.0)).abs() < 1e-9);
    assert!((tracks[1].end_seconds.unwrap() - 461.0).abs() < 1e-9);

    assert_eq!(tracks[2].track_number, 3);
    assert_eq!(tracks[2].artist.as_deref(), Some("BoC"));
    assert_eq!(tracks[2].start_seconds, 461.0);
    assert_eq!(tracks[2].end_seconds, None);
}

#[test]
fn converts_cd_frames_at_75_fps() {
    assert_eq!(parse_cue_timestamp("00:00:00"), Some(0.0));
    assert!((parse_cue_timestamp("02:30:37").unwrap() - (150.0 + 37.0 / 75.0)).abs() < 1e-9);
}

/// EAC's default "gaps appended" multi-file layout: each pregap sits at the end of the previous
/// track's file, with the next track's INDEX 01 under the next FILE line.
#[test]
fn eac_gaps_appended_sheet_puts_each_track_in_its_own_file() {
    let cue = r#"REM GENRE Rock
REM DATE 1994
REM DISCID 8A0B6C0B
REM COMMENT "ExactAudioCopy v1.6"
PERFORMER "Portishead"
TITLE "Dummy"
FILE "01 - Mysterons.wav" WAVE
  TRACK 01 AUDIO
    TITLE "Mysterons"
    PERFORMER "Portishead"
    INDEX 01 00:00:00
  TRACK 02 AUDIO
    TITLE "Sour Times"
    PERFORMER "Portishead"
    INDEX 00 05:02:30
FILE "02 - Sour Times.wav" WAVE
    INDEX 01 00:00:00
  TRACK 03 AUDIO
    TITLE "Strangers"
    PERFORMER "Portishead"
    INDEX 00 04:11:45
FILE "03 - Strangers.wav" WAVE
    INDEX 01 00:00:00
  TRACK 04 AUDIO
    TITLE "It Could Be Sweet"
    PERFORMER "Portishead"
FILE "04 - It Could Be Sweet.wav" WAVE
    INDEX 01 00:00:00
"#;
    let dir = Path::new("/music/portishead");
    let tracks = parse_cue_str(cue, dir);
    assert_eq!(tracks.len(), 4);
    let names = [
        "01 - Mysterons",
        "02 - Sour Times",
        "03 - Strangers",
        "04 - It Could Be Sweet",
    ];
    for (track, name) in tracks.iter().zip(names) {
        let expected = dir.join(format!("{name}.wav"));
        assert_eq!(track.audio_path, expected, "track {}", track.track_number);
        assert_eq!(track.start_seconds, 0.0);
        // Each track plays its whole file, including the next track's pregap at its end.
        assert_eq!(track.end_seconds, None);
    }
    assert_eq!(tracks[1].title, "Sour Times");
    assert_eq!(tracks[3].title, "It Could Be Sweet");
}

#[test]
fn audio_before_track_one_plays_as_the_start_of_track_one() {
    let cue = r#"FILE "image.flac" WAVE
  TRACK 01 AUDIO
    TITLE "Intro"
    INDEX 00 00:00:00
    INDEX 01 01:30:00
  TRACK 02 AUDIO
    TITLE "Song"
    INDEX 00 04:00:00
    INDEX 01 04:02:00
"#;
    let tracks = parse_cue_str(cue, Path::new("/music"));
    assert_eq!(tracks[0].start_seconds, 0.0);
    // Track 2's pregap stays at the end of track 1.
    assert_eq!(tracks[0].end_seconds, Some(242.0));
    assert_eq!(tracks[1].start_seconds, 242.0);
}

#[test]
fn gaps_prepended_files_start_at_their_pregap() {
    let cue = r#"FILE "01.flac" WAVE
  TRACK 01 AUDIO
    INDEX 01 00:00:00
FILE "02.flac" WAVE
  TRACK 02 AUDIO
    INDEX 00 00:00:00
    INDEX 01 00:02:00
"#;
    let tracks = parse_cue_str(cue, Path::new("/music"));
    assert_eq!(tracks[0].end_seconds, None);
    assert_eq!(tracks[1].audio_path, Path::new("/music/02.flac"));
    assert_eq!(tracks[1].start_seconds, 0.0);
}

#[test]
fn reads_legacy_code_page_sheets_from_disk() {
    let dir = std::env::temp_dir().join(format!("playhead-cue-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("album.cue");
    let text = "PERFORMER \"椎名林檎\"\nTITLE \"無罪モラトリアム\"\nFILE \"image.flac\" WAVE\n  \
                TRACK 01 AUDIO\n    TITLE \"正しい街\"\n    INDEX 01 00:00:00\n";
    let (bytes, _, _) = encoding_rs::SHIFT_JIS.encode(text);
    std::fs::write(&path, &bytes).unwrap();
    let sheet = parse_cue_file(&path).unwrap();
    std::fs::remove_dir_all(&dir).ok();
    assert_eq!(sheet.tracks[0].title, "正しい街");
    assert_eq!(sheet.tracks[0].album.as_deref(), Some("無罪モラトリアム"));
    assert_eq!(sheet.tracks[0].artist.as_deref(), Some("椎名林檎"));
}
