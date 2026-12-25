//! Cutting a text into passages, each short enough to be about one thing.

use typed_graph_contents::Kind;

/// How long a passage gets, in characters.
const LONGEST: usize = 1200;
/// From where on it ends at the next paragraph.
const LONG: usize = 700;
/// What has fewer letters says nothing: a page's number, a row of figures.
const FEWEST_LETTERS: usize = 20;
/// Of a long book, the first two million characters or so.
const MOST: usize = 2000;
/// Of tables, code and data: what they are about shows at their start.
const MOST_OF_DATA: usize = 20;

/// How many passages of a file with this extension are read for their meaning.
pub fn most(extension: &str) -> usize {
    match Kind::of(extension) {
        _ if ["md", "markdown", "txt", ""].contains(&extension.to_lowercase().as_str()) => MOST,
        Some(Kind::Sheet | Kind::Flight | Kind::Plain) | None => MOST_OF_DATA,
        Some(_) => MOST,
    }
}

/// The passages of the text, at most so many.
pub fn split(text: &str, most: usize) -> Vec<String> {
    let (mut passages, mut passage, mut length) = (Vec::new(), String::new(), 0);
    for line in text.lines().flat_map(|line| cut(line.trim_end())) {
        let added = line.chars().count() + 1;
        let is_full = length + added > LONGEST || (length > LONG && line.is_empty());
        if is_full {
            push(&mut passages, &mut passage);
            length = 0;
            if passages.len() == most {
                return passages;
            }
        }
        passage.push_str(line);
        passage.push('\n');
        length += added;
    }
    push(&mut passages, &mut passage);
    passages.truncate(most);
    passages
}

fn push(passages: &mut Vec<String>, passage: &mut String) {
    let text = std::mem::take(passage);
    if text.chars().filter(|c| c.is_alphabetic()).take(FEWEST_LETTERS).count() == FEWEST_LETTERS {
        passages.push(text.trim().to_owned());
    }
}

/// A line in parts that fit, each ending at a space where there is one.
fn cut(line: &str) -> Vec<&str> {
    let (mut parts, mut rest) = (Vec::new(), line);
    while let Some((end, _)) = rest.char_indices().nth(LONGEST - 1) {
        let at = rest[..end].rfind(' ').map_or(end, |space| space + 1);
        parts.push(&rest[..at]);
        rest = &rest[at..];
    }
    parts.push(rest);
    parts
}

#[cfg(test)]
mod tests {
    use super::*;
    use googletest::prelude::*;

    #[gtest]
    fn a_short_text_is_one_passage_and_one_with_no_words_none() {
        expect_eq!(split("Some words that say a thing.\n\nAnd more.\n", 9).len(), 1);
        expect_eq!(split("12 34 56\n\n7\n", 9).len(), 0);
    }

    #[gtest]
    fn a_long_text_is_cut_between_paragraphs_lines_or_words_and_loses_nothing() {
        for text in [
            "слово и ещё слово\n\n".repeat(400),
            "a line of a page\n".repeat(400),
            "word ".repeat(2000),
            "x".repeat(5000),
        ] {
            let passages = split(&text, 1000);

            let letters = |text: &str| text.chars().filter(|c| !c.is_whitespace()).count();
            expect_eq!(passages.iter().map(|p| letters(p)).sum::<usize>(), letters(&text));
            expect_that!(passages.iter().map(|p| p.chars().count()).max(), some(le(LONGEST)));
        }
        expect_eq!(split(&"some words here\n".repeat(4000), 3).len(), 3);
    }
}
