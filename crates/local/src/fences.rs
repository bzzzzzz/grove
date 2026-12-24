//! The fenced blocks of a Markdown text that are drawn, not shown as code: `mermaid` and `html` ones at its top level.
//! Plain text work, which Upheap's `domain` uses without the feature `http`.

use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag};
use std::ops::Range;

/// The most bytes an `html` block's whole fence may hold.
pub const MAX_HTML_BYTES: usize = 262_144;

/// A fenced block that is drawn, not shown as code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fence {
    /// Its info string's first word is `mermaid`, in any case: a diagram.
    Mermaid,
    /// Its info string's first word is `html`, in any case: a page shown in a sandboxed frame.
    Html,
}

impl Fence {
    /// The kind of fence the block `tag` opens is, if it is one of these.
    pub fn of(tag: &Tag<'_>) -> Option<Fence> {
        let Tag::CodeBlock(CodeBlockKind::Fenced(info)) = tag else {
            return None;
        };
        let word = info.split_whitespace().next()?;
        if word.eq_ignore_ascii_case("mermaid") {
            Some(Fence::Mermaid)
        } else if word.eq_ignore_ascii_case("html") {
            Some(Fence::Html)
        } else {
            None
        }
    }
}

/// A top-level block: one in no list or quote.
#[derive(Debug)]
pub struct TopLevel<'a> {
    /// What opens it, or `None` for a rule (`---`), which has no tag.
    pub tag: Option<Tag<'a>>,
    /// Its bytes in the text, from the start of its first line, so an indented fence keeps its indent and an indented
    /// code block still reads as code.
    pub range: Range<usize>,
}

/// The top-level blocks of `text`, in order. Tables, strikethrough and task lists are read, and no other extension.
pub fn top_level(text: &str) -> Vec<TopLevel<'_>> {
    let options = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    let mut blocks = Vec::new();
    let mut open = None;
    let mut depth = 0_usize;
    for (event, range) in Parser::new_ext(text, options).into_offset_iter() {
        match event {
            Event::Start(tag) => {
                if depth == 0 {
                    open = Some((tag, line_start(text, range.start)));
                }
                depth += 1;
            }
            Event::End(_) => {
                depth = depth.saturating_sub(1);
                if depth == 0
                    && let Some((tag, start)) = open.take()
                {
                    blocks.push(TopLevel {
                        tag: Some(tag),
                        range: start..range.end,
                    });
                }
            }
            Event::Rule if depth == 0 => blocks.push(TopLevel {
                tag: None,
                range: line_start(text, range.start)..range.end,
            }),
            _ => {}
        }
    }
    blocks
}

/// The start of the line `start` is on.
fn line_start(text: &str, start: usize) -> usize {
    text[..start].rfind('\n').map_or(0, |index| index + 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use googletest::prelude::*;

    #[gtest]
    fn the_top_level_blocks_are_found_with_their_fences() {
        let text = "Text\n\n---\n\n  ~~~HTML page\n  a\n  ~~~\n\n> ```html\n> q\n> ```\n\n```htmlx\nb\n```\n\n```mermaid\nc\n```\n";

        let blocks = top_level(text);

        let fences: Vec<_> = blocks.iter().map(|one| one.tag.as_ref().and_then(Fence::of)).collect();
        expect_that!(
            fences,
            eq(&vec![None, None, Some(Fence::Html), None, None, Some(Fence::Mermaid)])
        );
        expect_that!(blocks[1].tag, none());
        expect_that!(&text[blocks[2].range.clone()], eq("  ~~~HTML page\n  a\n  ~~~"));
    }
}
