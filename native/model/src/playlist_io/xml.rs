//! The small amount of XML the DJ formats need: escaping, attributes, and finding tags. Electron
//! does the same with regular expressions rather than a full parser, and so does this.

pub fn escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

pub fn unescape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut rest = value;
    while let Some(start) = rest.find("&#") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let (radix, digits_from) = match after.as_bytes().first() {
            Some(b'x' | b'X') => (16, 1),
            _ => (10, 0),
        };
        let digits = &after[digits_from..];
        let end = digits
            .find(|c: char| !c.is_digit(radix))
            .unwrap_or(digits.len());
        let decoded = (end > 0 && digits[end..].starts_with(';'))
            .then(|| u32::from_str_radix(&digits[..end], radix).ok())
            .flatten()
            .and_then(char::from_u32);
        match decoded {
            Some(character) => {
                out.push(character);
                rest = &digits[end + 1..];
            }
            None => {
                out.push_str("&#");
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out.replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

/// `name="value"` and `name='value'` pairs, unescaped, in order.
pub fn attributes(raw: &str) -> Vec<(String, String)> {
    let mut found = Vec::new();
    let bytes = raw.as_bytes();
    let mut index = 0;
    let is_name = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b':' | b'-');
    while index < bytes.len() {
        if !is_name(bytes[index]) {
            index += 1;
            continue;
        }
        let name_start = index;
        while index < bytes.len() && is_name(bytes[index]) {
            index += 1;
        }
        let name = &raw[name_start..index];
        let mut cursor = index;
        while cursor < bytes.len() && bytes[cursor].is_ascii_whitespace() {
            cursor += 1;
        }
        if bytes.get(cursor) != Some(&b'=') {
            continue;
        }
        cursor += 1;
        while cursor < bytes.len() && bytes[cursor].is_ascii_whitespace() {
            cursor += 1;
        }
        let Some(&quote) = bytes.get(cursor).filter(|b| matches!(b, b'"' | b'\'')) else {
            continue;
        };
        let value_start = cursor + 1;
        let Some(length) = raw[value_start..].find(quote as char) else {
            break;
        };
        found.push((
            name.to_string(),
            unescape(&raw[value_start..value_start + length]),
        ));
        index = value_start + length + 1;
    }
    found
}

pub fn attribute<'a>(attrs: &'a [(String, String)], name: &str) -> Option<&'a str> {
    attrs
        .iter()
        .rev()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.as_str())
        .filter(|value| !value.is_empty())
}

/// The raw attribute text of every `<name ...>` or `<name .../>` tag, in order.
pub fn tags<'a>(text: &'a str, name: &str) -> Vec<&'a str> {
    let open = format!("<{name}");
    let mut found = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find(&open) {
        let after = &rest[start + open.len()..];
        // `\b` in the regex: the name must end here.
        let boundary = after
            .chars()
            .next()
            .is_none_or(|c| !(c.is_alphanumeric() || c == '_'));
        let Some(end) = after.find('>') else { break };
        if boundary {
            found.push(after[..end].trim_end_matches('/'));
        }
        rest = &after[end + 1..];
    }
    found
}

/// `<name attrs>body</name>` blocks whose attributes satisfy `keep`, non-greedy like
/// Electron's `[\s\S]*?`: each body ends at the first closing tag.
pub fn blocks<'a>(
    text: &'a str,
    name: &str,
    keep: impl Fn(&str) -> bool,
) -> Vec<(&'a str, &'a str)> {
    let open = format!("<{name}");
    let close = format!("</{name}>");
    let mut found = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find(&open) {
        let after = &rest[start + open.len()..];
        let boundary = after
            .chars()
            .next()
            .is_none_or(|c| !(c.is_alphanumeric() || c == '_'));
        let Some(end) = after.find('>') else { break };
        let attrs = &after[..end];
        if !boundary || attrs.ends_with('/') || !keep(attrs) {
            rest = &after[end + 1..];
            continue;
        }
        let body_and_rest = &after[end + 1..];
        let Some(body_end) = body_and_rest.find(&close) else {
            rest = body_and_rest;
            continue;
        };
        found.push((attrs, &body_and_rest[..body_end]));
        rest = &body_and_rest[body_end + close.len()..];
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_escapes_and_reads_attributes() {
        assert_eq!(escape(r#"A & "B" <C>"#), "A &amp; &quot;B&quot; &lt;C&gt;");
        assert_eq!(unescape("&#x41;&#66;&amp;lt;"), "AB&lt;");
        let attrs = attributes(r#" Name="Kick &amp; Snare" Type='1' Key = "7" "#);
        assert_eq!(attribute(&attrs, "Name"), Some("Kick & Snare"));
        assert_eq!(attribute(&attrs, "Type"), Some("1"));
        assert_eq!(attribute(&attrs, "Key"), Some("7"));
        assert_eq!(
            tags(r#"<TRACK Key="1" /><TRACKS><TRACK Key="2"/>"#, "TRACK"),
            [r#" Key="1" "#, r#" Key="2""#]
        );
    }
}
