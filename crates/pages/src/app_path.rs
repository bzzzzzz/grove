//! A page of a server's web app, as `url --path` names it.

use percent_encoding::{AsciiSet, CONTROLS, utf8_percent_encode};
use std::fmt;
use std::str::FromStr;

/// What an address can't hold as it is. Everything else is left as written, `%` too, since a path may be encoded already.
const NOT_IN_AN_ADDRESS: &AsciiSet = &CONTROLS.add(b' ').add(b'"').add(b'<').add(b'>');

/// The path of a page of the app, with its query and fragment, as in an address:
/// `/waiting`, `/g/Life/Notes/a%20b?x=1#h`. It can only lead to the server
/// that answers with it, so a browser may be sent to it: it starts with one `/`, as `//host` and `/\host` name another
/// host, and has no control characters, which a browser drops (`/<tab>/host`) and which could end a header. It is
/// ASCII, as a `Location` must be.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppPath(String);

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
#[error("a path of the app starts with one / and has no control characters, such as /waiting")]
pub struct NotAPath;

impl AppPath {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The app's first page.
impl Default for AppPath {
    fn default() -> AppPath {
        AppPath("/".to_owned())
    }
}

impl FromStr for AppPath {
    type Err = NotAPath;

    fn from_str(raw: &str) -> Result<AppPath, NotAPath> {
        let rest = raw.strip_prefix('/').ok_or(NotAPath)?;
        if rest.starts_with(['/', '\\']) || raw.contains(char::is_control) {
            return Err(NotAPath);
        }
        Ok(AppPath(utf8_percent_encode(raw, NOT_IN_AN_ADDRESS).to_string()))
    }
}

impl fmt::Display for AppPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use googletest::prelude::*;

    #[gtest]
    fn a_path_of_the_app_is_kept_as_written() {
        for path in [
            "/",
            "/waiting",
            "/g/Life/Notes/a%20b?x=1",
            "/a//b",
            "/a?next=https://b.example",
            "/a#b",
        ] {
            expect_that!(path.parse::<AppPath>().map(|path| path.to_string()), ok(eq(path)));
        }
    }

    #[gtest]
    fn what_could_lead_to_another_host_or_end_a_header_is_refused() {
        for path in [
            "",
            "waiting",
            "//evil.example",
            "///evil.example",
            "/\\evil.example",
            "\\\\evil.example",
            "https:",
            "https://evil.example",
            "javascript:alert(1)",
            " /waiting",
            "%2F%2Fevil.example",
            "/\t/evil.example",
            "/\n/evil.example",
            "\t//evil.example",
            "/a\r\nSet-Cookie: b=c",
            "/a\0",
            "/a\u{7f}",
            "/a\u{85}b",
        ] {
            expect_that!(path.parse::<AppPath>(), err(eq(&NotAPath)), "{path:?}");
        }
    }

    /// A browser doesn't decode a path before it reads the host, so these stay on the server.
    #[gtest]
    fn encoded_forms_stay_encoded() {
        for path in [
            "/%2Fevil.example",
            "/%2f%2fevil.example",
            "/%5Cevil.example",
            "/%09/evil.example",
            "/a%0d%0aSet-Cookie:%20b=c",
        ] {
            expect_that!(path.parse::<AppPath>().map(|path| path.to_string()), ok(eq(path)));
        }
    }

    #[gtest]
    fn what_an_address_cannot_hold_is_encoded() {
        let path: AppPath = "/g/Life/a b/é".parse().expect("a path");

        expect_that!(path.as_str(), eq("/g/Life/a%20b/%C3%A9"));
    }
}
