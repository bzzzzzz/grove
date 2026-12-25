//! The page an `html` block is shown as, in a sandboxed frame. The web apps show it with the shared `HtmlFrame`
//! (`web/shared`), which reads the height script's message.

use crate::html_tail::close_left_open;
use crate::shell;
use axum::http::header;
use axum::response::{IntoResponse, Response};
use pulldown_cmark::{Event, Parser};

/// The text between the fence lines of a fenced block `text`, as the Markdown parser reads it: the indent of an
/// indented fence taken off each line, as CommonMark says.
fn fence_content(text: &str) -> String {
    Parser::new(text)
        .filter_map(|event| match event {
            Event::Text(content) => Some(content.into_string()),
            _ => None,
        })
        .collect()
}

/// What the page says about itself: it runs in an opaque origin (`sandbox` without `allow-same-origin`), can't load
/// or send anything (`default-src 'none'`, styles only inline, images only `data:`), and may be framed only by the web
/// app. It runs only the height script, allowed by its hash. The block's own scripts never run, because a script
/// could reach the network over WebRTC, which no CSP directive stops in any browser.
///
/// The hash is `base64(sha256(...))` of the text between `<script>` and `</script>` in `HEIGHT_SCRIPT`, and it must
/// change with that text.
const FRAME_CSP: &str = "sandbox allow-scripts; default-src 'none'; script-src 'sha256-n0jVdI9k5L2FxTKhheW+jE/pgs01mU0GBstt3K3WTPk='; style-src 'unsafe-inline'; img-src data:";

/// Appended after the block's HTML, so a `<!doctype html>` page stays in standards mode: tells the page showing the
/// frame how tall the content is. `"*"` because the frame's origin is opaque and it doesn't know the app's; the
/// message carries only a height. Opened in a tab, `parent` is the window itself and the message is ignored.
///
/// The height is where the body's content ends, not `scrollHeight`: that is never less than the frame, and a page
/// whose body fills the window (`min-height: 100vh`) would grow with the frame up to its cap. The end is the lowest
/// bottom, with its margin, of the body's descendants and of the text directly in it, then the body's and the root's
/// padding and border and the body's margin. Margins are added, not collapsed, and text and inline boxes directly in
/// the body get half a line more for the line box below them (an `<svg>` sits on the baseline): a few pixels too many
/// rather than content cut off. `position: fixed` boxes are left out, since they sit on the frame and would follow it
/// down, and a box that clips its overflow counts with its own bottom only. Every box, shown or hidden, is watched for
/// resizes, so a menu that CSS shows (`:hover`, `:checked`) is measured, and the body for changes, since a body that
/// fills the window doesn't resize when its content does. A change in the body is reported only if the height moved.
///
/// The root and the body come from `Document`'s own getters, and the range from its constructor: the block's elements
/// with a `name` (`<img name="body">`) shadow `document`'s properties of that name.
const HEIGHT_SCRIPT: &str = r#"<script>(()=>{const g=p=>Object.getOwnPropertyDescriptor(Document.prototype,p).get.call(document),d=g("documentElement"),b=g("body"),px=(s,p)=>parseFloat(s[p])||0;let last;
const height=()=>{if(!b)return d.scrollHeight;const bs=getComputedStyle(b),lead=(px(bs,"lineHeight")||1.2*px(bs,"fontSize"))/2;let end=0;
const walk=p=>{for(const n of p.childNodes){
if(n.nodeType===3){if(p===b&&n.textContent.trim()){const r=new Range();r.selectNode(n);end=Math.max(end,r.getBoundingClientRect().bottom+lead);}continue;}
if(n.nodeType!==1)continue;const s=getComputedStyle(n);if(s.position==="fixed")continue;o.observe(n);if(s.display==="none")continue;
end=Math.max(end,n.getBoundingClientRect().bottom+px(s,"marginBottom")+(p===b&&s.display.startsWith("inline")?lead:0));if(s.overflowY==="visible")walk(n);}};
walk(b);const ds=getComputedStyle(d);
return Math.ceil(end+scrollY+px(bs,"paddingBottom")+px(bs,"borderBottomWidth")+px(bs,"marginBottom")+px(ds,"paddingBottom")+px(ds,"borderBottomWidth"));};
const post=always=>{const h=height();if(always||h!==last)parent.postMessage({upheapFrameHeight:h},"*");last=h;};
const o=new ResizeObserver(()=>post(true));o.observe(d);
if(b)new MutationObserver(()=>post(false)).observe(b,{childList:true,subtree:true,attributes:true,characterData:true});})();</script>"#;

/// The page of an `html` block `block`, with its fence lines: the content of its fence, then what closes a comment, a tag
/// or a `<textarea>` it leaves open, so the script after it isn't read as text, then the height script.
fn page(block: &str) -> String {
    let html = fence_content(block);
    let closer = close_left_open(&html);
    html + &closer + HEIGHT_SCRIPT
}

/// The page of the `html` block `block`, with its fence lines, as an answer. It is for a frame alone, which the caller
/// checks ([`crate::asked_by_frame`]): opened as the page of a tab, the block would be the top of it, and no sandbox
/// stops a page navigating its own tab, so it could send what a reader types in it to any site. In a frame, the web
/// app's `frame-src 'self'` stops that.
pub fn response(block: &str) -> Response {
    let headers = [
        (header::CONTENT_TYPE, "text/html; charset=utf-8".to_owned()),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff".to_owned()),
        (header::CONTENT_SECURITY_POLICY, shell::framed_by_own(FRAME_CSP)),
        (header::CACHE_CONTROL, "private, no-cache".to_owned()),
        (header::REFERRER_POLICY, "no-referrer".to_owned()),
    ];
    (headers, page(block)).into_response()
}

#[cfg(test)]
mod tests {
    use base64::Engine;
    use base64::engine::general_purpose::STANDARD;
    use googletest::prelude::*;
    use sha2::{Digest, Sha256};

    use super::*;

    #[gtest]
    fn the_policy_allows_the_height_script_by_its_hash() -> googletest::Result<()> {
        let script = HEIGHT_SCRIPT
            .strip_prefix("<script>")
            .and_then(|rest| rest.strip_suffix("</script>"))
            .or_fail()?;
        let hash = STANDARD.encode(Sha256::digest(script.as_bytes()));

        expect_that!(FRAME_CSP, contains_substring(format!("script-src 'sha256-{hash}';")));
        Ok(())
    }

    #[gtest]
    fn the_page_is_the_content_closed_then_the_script() {
        expect_that!(
            page("```html\n<p>a</p><!-- open\n```\n"),
            eq(&format!("<p>a</p><!-- open\n-->{HEIGHT_SCRIPT}"))
        );
    }

    #[gtest]
    fn the_content_is_between_the_fence_lines() {
        expect_that!(
            fence_content("```html\n<p>a</p>\n<p>b</p>\n```\n"),
            eq("<p>a</p>\n<p>b</p>\n")
        );
        expect_that!(fence_content("~~~~html\n```\n~~~~"), eq("```\n"));
        expect_that!(fence_content("   ```html\n   <i>x</i>\n   ```"), eq("<i>x</i>\n"));
    }
}
