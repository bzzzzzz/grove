//! A record's Markdown text, split where it holds a top-level `mermaid` or `html` fenced block, found as Upheap finds
//! a document's. An answer about a record sends the parts in order ([`parts`]) and a frames endpoint finds the nth
//! `html` block from the same split ([`nth_html`]), so the app and the server number the blocks alike by construction.

use grove_pages::fences::{Fence, MAX_HTML_BYTES, top_level};
use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Any Markdown, rendered as it is: everything between the special blocks.
    Markdown,
    /// A fenced block whose info string's first word is `mermaid`, in any case: a diagram.
    Mermaid,
    /// A fenced block whose info string's first word is `html`, in any case: a page shown in a sandboxed frame.
    Html,
}

/// A part of the text: a run of Markdown, or one special fenced block with its fence lines, up to the end of its
/// closing fence line without the line break. The parts, in order, are the whole text.
#[derive(Debug, PartialEq, Eq)]
pub struct Part<'a> {
    pub kind: Kind,
    pub text: &'a str,
}

/// Splits `text` into its parts, in order. Text with no special block is one Markdown part; empty text has none.
pub fn split(text: &str) -> Vec<Part<'_>> {
    let mut parts = Vec::new();
    let mut at = 0;
    for block in top_level(text) {
        let kind = match block.tag.as_ref().and_then(Fence::of) {
            Some(Fence::Mermaid) => Kind::Mermaid,
            Some(Fence::Html) => Kind::Html,
            None => continue,
        };
        let (start, end) = (block.range.start, block.range.end);
        if start > at {
            parts.push(Part {
                kind: Kind::Markdown,
                text: &text[at..start],
            });
        }
        parts.push(Part {
            kind,
            text: &text[start..end],
        });
        at = end;
    }
    if at < text.len() {
        parts.push(Part {
            kind: Kind::Markdown,
            text: &text[at..],
        });
    }
    parts
}

/// The parts of a Markdown text for the web app, which shows them with the shared `RecordText`: `markdown`, `mermaid`, or
/// `html` with its number `block` among the text's `html` blocks, from 0, for the frames endpoint, and `tooLarge` when
/// it holds more than that endpoint serves.
pub fn parts(text: &str) -> Vec<Value> {
    let mut html = 0;
    split(text)
        .into_iter()
        .map(|part| match part.kind {
            Kind::Markdown => json!({"kind": "markdown", "text": part.text}),
            Kind::Mermaid => json!({"kind": "mermaid", "text": part.text}),
            Kind::Html => {
                html += 1;
                json!({
                    "kind": "html",
                    "text": part.text,
                    "block": html - 1,
                    "tooLarge": part.text.len() > MAX_HTML_BYTES,
                })
            }
        })
        .collect()
}

/// The `n`th top-level `html` block of `text`, from 0, with its fence lines.
pub fn nth_html(text: &str, n: usize) -> Option<&str> {
    split(text)
        .into_iter()
        .filter(|part| part.kind == Kind::Html)
        .nth(n)
        .map(|part| part.text)
}

#[cfg(test)]
mod tests {
    use googletest::prelude::*;

    use super::*;

    fn kinds(text: &str) -> Vec<(Kind, &str)> {
        split(text).into_iter().map(|part| (part.kind, part.text)).collect()
    }

    /// The cases the reader's rendering is checked against too, in its `web/e2e`: what is drawn and what stays code.
    #[gtest]
    fn the_special_blocks_are_found_in_order_and_the_parts_are_the_whole_text() {
        let text = "# Title\n\n```mermaid\ngraph TD; A-->B\n```\n\nBetween.\n\n```html\n<b>0</b>\n```\n\n\
                    ~~~HTML page\n<b>1</b>\n~~~\n";

        let parts = kinds(text);

        expect_that!(
            parts,
            elements_are![
                eq(&(Kind::Markdown, "# Title\n\n")),
                eq(&(Kind::Mermaid, "```mermaid\ngraph TD; A-->B\n```")),
                eq(&(Kind::Markdown, "\n\nBetween.\n\n")),
                eq(&(Kind::Html, "```html\n<b>0</b>\n```")),
                eq(&(Kind::Markdown, "\n\n")),
                eq(&(Kind::Html, "~~~HTML page\n<b>1</b>\n~~~")),
                eq(&(Kind::Markdown, "\n")),
            ]
        );
        expect_that!(parts.iter().map(|(_, text)| *text).collect::<String>(), eq(text));
    }

    #[gtest]
    fn a_fence_inside_a_longer_fence_is_code() {
        let text =
            "````md\n```html\n<b>no</b>\n```\n````\n\n~~~\n```mermaid\nA\n```\n~~~\n\n```html\n<b>yes</b>\n```\n";

        expect_that!(nth_html(text, 0), some(eq("```html\n<b>yes</b>\n```")));
        expect_that!(nth_html(text, 1), none());
        expect_that!(
            split(text).iter().filter(|part| part.kind == Kind::Mermaid).count(),
            eq(0)
        );
    }

    #[gtest]
    fn a_fence_indented_up_to_three_spaces_counts_and_four_is_code() {
        let text = "   ```html\n   <i>x</i>\n   ```\n\n    ```html\n    <i>code</i>\n    ```\n";

        let parts = kinds(text);

        expect_that!(parts[0], eq((Kind::Html, "   ```html\n   <i>x</i>\n   ```")));
        expect_that!(parts.iter().filter(|(kind, _)| *kind == Kind::Html).count(), eq(1));
    }

    #[gtest]
    fn an_unclosed_fence_runs_to_the_end() {
        let text = "Before.\n\n```html\n<b>open</b>\n\nstill in it\n";

        expect_that!(nth_html(text, 0), some(eq("```html\n<b>open</b>\n\nstill in it\n")));
    }

    #[gtest]
    fn a_fence_in_a_list_or_a_quote_is_not_top_level() {
        let text = "> ```html\n> <b>q</b>\n> ```\n\n- ```mermaid\n  A\n  ```\n";

        expect_that!(kinds(text), elements_are![eq(&(Kind::Markdown, text))]);
    }

    #[gtest]
    fn a_fence_whose_info_only_starts_with_the_word_is_code() {
        let text = "```htmlx\n<b>a</b>\n```\n\n```mermaid-ish\nA\n```\n";

        expect_that!(kinds(text), elements_are![eq(&(Kind::Markdown, text))]);
    }

    #[gtest]
    fn empty_text_has_no_parts() {
        expect_that!(split(""), is_empty());
    }
}
