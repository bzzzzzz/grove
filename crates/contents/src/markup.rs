//! The text of HTML and of XML, whether it is well formed or not.

use quick_xml::escape::resolve_predefined_entity;

/// What isn't shown.
const HIDDEN: [&str; 4] = ["head", "script", "style", "svg"];
/// What goes on in the same word or line. Any other element ends it.
const INLINE: [&str; 17] = [
    "a", "abbr", "b", "code", "em", "font", "i", "mark", "q", "s", "small", "span", "strong", "sub", "sup", "u", "wbr",
];

/// The text between the tags, a line for each block.
pub fn strip(markup: &str) -> String {
    let mut text = String::with_capacity(markup.len() / 2);
    let mut rest = markup;
    while let Some(at) = rest.find('<') {
        push_text(&mut text, &rest[..at]);
        rest = &rest[at..];
        if let Some(comment) = rest.strip_prefix("<!--") {
            rest = comment.split_once("-->").map_or("", |(_, after)| after);
            continue;
        }
        let Some(end) = rest.find('>') else {
            return text;
        };
        let tag = &rest[1..end];
        rest = &rest[end + 1..];
        let is_end = tag.starts_with('/');
        let name = tag
            .trim_start_matches('/')
            .split(|c: char| c.is_whitespace() || c == '/')
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase();
        if !INLINE.contains(&name.as_str()) && !text.ends_with('\n') {
            text.push('\n');
        }
        if !is_end && !tag.ends_with('/') && HIDDEN.contains(&name.as_str()) {
            rest = skip(rest, &name);
        }
    }
    push_text(&mut text, rest);
    text
}

/// What comes after the end of the element.
fn skip<'a>(rest: &'a str, name: &str) -> &'a str {
    let end = format!("</{name}");
    let found = rest.match_indices("</").find(|(at, _)| {
        rest.get(*at..at + end.len())
            .is_some_and(|tag| tag.eq_ignore_ascii_case(&end))
    });
    found.map_or("", |(at, _)| &rest[at..])
}

/// Adds the text with its entities resolved.
fn push_text(text: &mut String, raw: &str) {
    let mut rest = raw;
    while let Some(at) = rest.find('&') {
        text.push_str(&rest[..at]);
        rest = &rest[at..];
        let entity = rest[1..].split_once(';').filter(|(name, _)| name.len() < 12);
        match entity.and_then(|(name, after)| Some((resolve(name)?, after))) {
            Some((character, after)) => {
                text.push(character);
                rest = after;
            }
            None => {
                text.push('&');
                rest = &rest[1..];
            }
        }
    }
    text.push_str(rest);
}

fn resolve(name: &str) -> Option<char> {
    if let Some(number) = name.strip_prefix('#') {
        let code = match number.strip_prefix(['x', 'X']) {
            Some(hex) => u32::from_str_radix(hex, 16),
            None => number.parse(),
        };
        return char::from_u32(code.ok()?);
    }
    match name {
        "nbsp" => Some(' '),
        "shy" => Some('\u{AD}'),
        "mdash" => Some('—'),
        "ndash" => Some('–'),
        "hellip" => Some('…'),
        "laquo" => Some('«'),
        "raquo" => Some('»'),
        "lsquo" => Some('‘'),
        "rsquo" => Some('’'),
        "ldquo" => Some('“'),
        "rdquo" => Some('”'),
        name => resolve_predefined_entity(name)?.chars().next(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use googletest::prelude::*;

    #[gtest]
    fn the_text_is_kept_and_what_is_not_shown_goes() {
        let page = "<html><head><title>T</title></head><body><p>One <b>wo</b>rd &amp; caf&#233;</p>\
                    <!-- no --><script>if (a < b) {}</script><p>Two&nbsp;x &unknown; &</p></body>";

        let text = strip(page);

        let lines: Vec<&str> = text.lines().filter(|line| !line.is_empty()).collect();
        expect_eq!(lines, ["One word & café", "Two x &unknown; &"]);
    }

    #[gtest]
    fn what_is_broken_ends_nothing_but_itself() {
        expect_eq!(strip("a <b"), "a ");
        expect_eq!(strip("<style>x").trim(), "");
        expect_eq!(strip("&#xD800; ü</"), "&#xD800; ü");
    }
}
