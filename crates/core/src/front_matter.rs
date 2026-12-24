//! The metadata block at the top of a markdown text.

/// The front matter's block, between a first line of `+++` and the next line of `+++`, and the text after its
/// closing line. Lines end in LF or CRLF. `None` when the text has no such block.
pub fn split_front_matter(text: &str) -> Option<(&str, &str)> {
    let mut lines = text.split_inclusive('\n');
    if lines.next()?.trim_end_matches(['\r', '\n']) != "+++" {
        return None;
    }
    let start = text.find('\n')? + 1;
    let mut end = start;
    for line in lines {
        if line.trim_end_matches(['\r', '\n']) == "+++" {
            return Some((&text[start..end], &text[end + line.len()..]));
        }
        end += line.len();
    }
    None
}
