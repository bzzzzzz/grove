//! Grove's own page (`grove home`), which shows the pages of the extensions in frames under one address. Only it may
//! frame them: a page names its address in `frame-ancestors`, and every other site stays out.

use crate::config;
use axum::http::{HeaderMap, HeaderValue, header};
use std::sync::LazyLock;

/// Its table in the configuration, and the port when that names none.
pub const TABLE: &str = "home";
pub const PORT: u16 = 4874;

static ADDRESS: LazyLock<String> = LazyLock::new(|| {
    let home = std::env::home_dir().unwrap_or_default();
    // What is wrong with the configuration, `grove home` says itself.
    let port = config::port(&home, TABLE, PORT).unwrap_or(PORT);
    format!("http://127.0.0.1:{port}")
});

/// Its address on this computer, as the configuration had it when the server started.
pub fn address() -> &'static str {
    &ADDRESS
}

/// `policy`, for what may be shown in the frames of Grove's page alone.
pub fn framed(policy: &str) -> String {
    format!("{policy}; frame-ancestors {}", address())
}

/// `policy`, for what an extension's own page frames, whether that page is in a frame itself or not.
pub fn framed_by_own(policy: &str) -> String {
    format!("{policy}; frame-ancestors 'self' {}", address())
}

/// Has what a page answered be framed by Grove's page at `address` in place of the one on the page's own computer, for
/// whoever passes the answer on. What may be framed by nobody stays so.
pub fn reframe(answer: &mut HeaderMap, address: &str) {
    let policies: Vec<_> = answer
        .get_all(header::CONTENT_SECURITY_POLICY)
        .iter()
        .filter_map(|policy| {
            let directives = policy.to_str().ok()?.split(';').map(|directive| {
                if !directive.trim_start().starts_with("frame-ancestors ") {
                    return directive.to_owned();
                }
                let sources = directive.split(' ').map(|source| {
                    if source.starts_with("http://127.0.0.1:") {
                        address
                    } else {
                        source
                    }
                });
                sources.collect::<Vec<_>>().join(" ")
            });
            HeaderValue::from_str(&directives.collect::<Vec<_>>().join(";")).ok()
        })
        .collect();
    // One that can't be read is left as it is.
    if policies.len() == answer.get_all(header::CONTENT_SECURITY_POLICY).iter().count() {
        answer.remove(header::CONTENT_SECURITY_POLICY);
        for policy in policies {
            answer.append(header::CONTENT_SECURITY_POLICY, policy);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use googletest::prelude::*;

    fn reframed(policy: &str) -> String {
        let mut answer = HeaderMap::new();
        let policy = HeaderValue::from_str(policy).expect("a value");
        answer.insert(header::CONTENT_SECURITY_POLICY, policy);
        reframe(&mut answer, "https://home.example");
        answer[header::CONTENT_SECURITY_POLICY]
            .to_str()
            .expect("text")
            .to_owned()
    }

    #[gtest]
    fn only_who_may_frame_it_changes() {
        for (before, after) in [
            (
                "default-src 'self'; frame-ancestors 'self' http://127.0.0.1:4874",
                "default-src 'self'; frame-ancestors 'self' https://home.example",
            ),
            (
                "frame-ancestors http://127.0.0.1:9; img-src http://127.0.0.1:9",
                "frame-ancestors https://home.example; img-src http://127.0.0.1:9",
            ),
            ("frame-ancestors 'none'", "frame-ancestors 'none'"),
            ("default-src 'none'", "default-src 'none'"),
        ] {
            expect_eq!(reframed(before), after);
        }
    }
}
