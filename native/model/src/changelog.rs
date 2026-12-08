//! Parses a version's section out of `CHANGELOG.md` for the post-update "What's new" modal, and
//! decides whether a launch just updated from an older version.

use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpanKind {
    Bold,
    Code,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InlineSpan {
    pub range: Range<usize>,
    pub kind: SpanKind,
}

/// Plain text with UTF-8 byte ranges for bold and inline-code highlights.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FormattedText {
    pub text: String,
    pub spans: Vec<InlineSpan>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangelogSection {
    pub heading: String,
    pub items: Vec<FormattedText>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseNotes {
    pub version: String,
    pub callout: Option<FormattedText>,
    pub sections: Vec<ChangelogSection>,
}

/// Whether the post-update changelog modal should open on launch (assuming onboarding is not
/// currently running).
///
/// - Already seen `current` → don't show again.
/// - Updated from a previously recorded version → show.
/// - Existing 1.0 user who already finished onboarding before `last_seen_version` existed → show
///   once on their next update.
/// - Brand-new install with neither `last_seen` nor `onboarded` → don't show.
pub fn should_show_post_update(
    current: &str,
    last_seen: Option<&str>,
    onboarded: Option<&str>,
) -> bool {
    if last_seen == Some(current) {
        return false;
    }
    last_seen.is_some() || onboarded.is_some()
}

/// Extracts the `## <version>` (or `## v<version>`) section from `CHANGELOG.md`.
pub fn for_version(markdown: &str, version: &str) -> Option<ReleaseNotes> {
    let target = version.trim().trim_start_matches('v');
    let mut in_section = false;
    let mut callout_lines: Vec<String> = Vec::new();
    let mut sections: Vec<ChangelogSection> = Vec::new();

    for raw in markdown.lines() {
        let trimmed = raw.trim();
        if let Some(rest) = trimmed.strip_prefix("## ") {
            if in_section {
                break;
            }
            let heading_version = rest
                .split_whitespace()
                .next()
                .unwrap_or("")
                .trim_start_matches('v');
            if heading_version == target {
                in_section = true;
            }
            continue;
        }
        if !in_section {
            continue;
        }
        if let Some(heading) = trimmed.strip_prefix("### ") {
            let heading = heading.trim();
            if !heading.is_empty() {
                sections.push(ChangelogSection {
                    heading: heading.to_string(),
                    items: Vec::new(),
                });
            }
        } else if let Some(quote) = trimmed.strip_prefix('>') {
            let text = quote.trim();
            if !text.is_empty() {
                callout_lines.push(text.to_string());
            }
        } else if let Some(bullet) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
        {
            let bullet = bullet.trim();
            if bullet.is_empty() {
                continue;
            }
            if sections.is_empty() {
                sections.push(ChangelogSection {
                    heading: String::new(),
                    items: Vec::new(),
                });
            }
            if let Some(section) = sections.last_mut() {
                section.items.push(parse_inline(bullet));
            }
        }
    }

    if !in_section {
        return None;
    }
    sections.retain(|s| !s.items.is_empty());
    let callout = (!callout_lines.is_empty()).then(|| parse_inline(&callout_lines.join(" ")));
    if callout.is_none() && sections.is_empty() {
        return None;
    }
    Some(ReleaseNotes {
        version: target.to_string(),
        callout,
        sections,
    })
}

/// Converts simple inline markdown (`**bold**`, `` `code` ``, `[label](url)`) into plain text
/// with highlight byte ranges.
pub fn parse_inline(input: &str) -> FormattedText {
    let mut text = String::with_capacity(input.len());
    let mut spans = Vec::new();
    let mut rest = input;

    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix("**") {
            if let Some(end) = after.find("**") {
                let inner = &after[..end];
                let start_idx = text.len();
                push_links_stripped(&mut text, inner);
                if text.len() > start_idx {
                    spans.push(InlineSpan {
                        range: start_idx..text.len(),
                        kind: SpanKind::Bold,
                    });
                }
                rest = &after[end + 2..];
                continue;
            }
        }
        if let Some(after) = rest.strip_prefix('`') {
            if let Some(end) = after.find('`') {
                let inner = &after[..end];
                let start_idx = text.len();
                text.push_str(inner);
                if text.len() > start_idx {
                    spans.push(InlineSpan {
                        range: start_idx..text.len(),
                        kind: SpanKind::Code,
                    });
                }
                rest = &after[end + 1..];
                continue;
            }
        }
        if let Some(after) = rest.strip_prefix('[') {
            if let Some(label_end) = after.find("](") {
                let url_rest = &after[label_end + 2..];
                if let Some(url_end) = url_rest.find(')') {
                    text.push_str(&after[..label_end]);
                    rest = &url_rest[url_end + 1..];
                    continue;
                }
            }
        }
        let mut chars = rest.chars();
        if let Some(ch) = chars.next() {
            text.push(ch);
            rest = chars.as_str();
        }
    }

    FormattedText { text, spans }
}

fn push_links_stripped(out: &mut String, mut rest: &str) {
    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix('[') {
            if let Some(label_end) = after.find("](") {
                let url_rest = &after[label_end + 2..];
                if let Some(url_end) = url_rest.find(')') {
                    out.push_str(&after[..label_end]);
                    rest = &url_rest[url_end + 1..];
                    continue;
                }
            }
        }
        let mut chars = rest.chars();
        if let Some(ch) = chars.next() {
            out.push(ch);
            rest = chars.as_str();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "\
# Changelog

## 1.0.0-beta.2

> **Beta note:** Please [report it on GitHub](https://example.com) if anything looks off.

### SoundCloud, the whole track

- **Full tracks, start to finish:** SoundCloud tracks play cleanly — press `⌘J` to jump.
- **The SoundCloud badge is back:** Wears the orange badge again.

### Fixes

- **Quieter in the background:** Fewer events when idle.

## 1.0.0-beta.1

### Old

- **Older item:** Should not be included.
";

    #[test]
    fn parses_requested_version_with_callout_and_highlights() {
        let notes = for_version(SAMPLE, "1.0.0-beta.2").expect("beta.2 notes");
        assert_eq!(notes.version, "1.0.0-beta.2");
        let callout = notes.callout.expect("callout");
        assert_eq!(
            callout.text,
            "Beta note: Please report it on GitHub if anything looks off."
        );
        assert_eq!(callout.spans.len(), 1);
        assert_eq!(&callout.text[callout.spans[0].range.clone()], "Beta note:");
        assert_eq!(callout.spans[0].kind, SpanKind::Bold);

        assert_eq!(notes.sections.len(), 2);
        assert_eq!(notes.sections[0].heading, "SoundCloud, the whole track");
        assert_eq!(notes.sections[0].items.len(), 2);
        let first = &notes.sections[0].items[0];
        assert_eq!(
            first.text,
            "Full tracks, start to finish: SoundCloud tracks play cleanly — press ⌘J to jump."
        );
        assert_eq!(first.spans.len(), 2);
        assert_eq!(
            &first.text[first.spans[0].range.clone()],
            "Full tracks, start to finish:"
        );
        assert_eq!(first.spans[0].kind, SpanKind::Bold);
        assert_eq!(&first.text[first.spans[1].range.clone()], "⌘J");
        assert_eq!(first.spans[1].kind, SpanKind::Code);

        assert_eq!(notes.sections[1].heading, "Fixes");
        assert_eq!(notes.sections[1].items.len(), 1);
    }

    #[test]
    fn returns_none_for_missing_version() {
        assert!(for_version(SAMPLE, "9.9.9").is_none());
    }

    #[test]
    fn post_update_decision_covers_all_upgrade_cases() {
        assert!(!should_show_post_update("1.0.0-beta.3", None, None));
        assert!(should_show_post_update(
            "1.0.0-beta.3",
            None,
            Some("1.0")
        ));
        assert!(should_show_post_update(
            "1.0.0-beta.3",
            Some("1.0.0-beta.2"),
            Some("1.0")
        ));
        assert!(!should_show_post_update(
            "1.0.0-beta.3",
            Some("1.0.0-beta.3"),
            Some("1.0")
        ));
    }
}
