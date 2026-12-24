//! Which requests a server on 127.0.0.1 answers: its own pages', and no other web page's.

use axum::http::{HeaderMap, Uri, header};

/// Keeps every web page but the server's own out, DNS rebinding included, with no token.
///
/// - `Host` must be the server's own address. A page on another site that rebinds its name to 127.0.0.1 still sends
///   its own name as the host, so it is refused.
/// - `Sec-Fetch-Site`, which a browser sets and no page can change, must be `same-origin` or `none` (typed in the
///   address bar, a bookmark). `same-site` is refused too: any other port on localhost is the same site.
/// - A request without `Sec-Fetch-Site` is let in. Every current browser sends it, on every request, so its absence
///   means a program that isn't a browser, such as curl, which runs as the person and could read their files
///   anyway. Refusing it would add nothing against a web page, which can't strip the header.
#[derive(Clone, Copy, Debug)]
pub struct Guard {
    port: u16,
    open_assets: bool,
}

impl Guard {
    /// For the server on `port`.
    pub fn new(port: u16) -> Guard {
        Guard {
            port,
            open_assets: false,
        }
    }

    /// The app's built scripts and styles, under `/assets/`, are let in from any site that names the server's host. The
    /// frame Mermaid draws in has an opaque origin, so its module scripts are fetched `cross-site`; they are the app's
    /// own code, the same for everyone, and hold nothing of the person's.
    pub fn with_open_assets(self) -> Guard {
        Guard {
            open_assets: true,
            ..self
        }
    }

    /// Whether to answer the request for `uri` with these headers. One that isn't is answered 403.
    pub fn admits(&self, uri: &Uri, request: &HeaderMap) -> bool {
        let port = self.port;
        let host_ok = request
            .get(header::HOST)
            .and_then(|host| host.to_str().ok())
            .is_some_and(|host| host == format!("127.0.0.1:{port}") || host == format!("localhost:{port}"));
        let site_ok = self.open_assets && uri.path().starts_with("/assets/")
            || request
                .get("sec-fetch-site")
                .is_none_or(|site| site == "same-origin" || site == "none");
        host_ok && site_ok
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;
    use googletest::prelude::*;

    fn admits(guard: Guard, path: &str, host: Option<&'static str>, site: Option<&'static str>) -> bool {
        let mut request = HeaderMap::new();
        if let Some(host) = host {
            request.insert(header::HOST, HeaderValue::from_static(host));
        }
        if let Some(site) = site {
            request.insert("sec-fetch-site", HeaderValue::from_static(site));
        }
        guard.admits(&path.parse().expect("a path"), &request)
    }

    #[gtest]
    fn only_the_servers_own_pages_and_programs_are_let_in() {
        let guard = Guard::new(4871);
        for host in ["127.0.0.1:4871", "localhost:4871"] {
            for site in [None, Some("same-origin"), Some("none")] {
                expect_true!(admits(guard, "/", Some(host), site));
            }
            for site in ["same-site", "cross-site", ""] {
                expect_false!(admits(guard, "/", Some(host), Some(site)), "{site}");
            }
        }
        for host in [
            None,
            Some("evil.example:4871"),
            Some("127.0.0.1"),
            Some("127.0.0.1:4870"),
        ] {
            expect_false!(admits(guard, "/", host, Some("same-origin")), "{host:?}");
        }
    }

    #[gtest]
    fn the_assets_are_open_to_other_sites_only_when_asked_for_and_never_to_other_hosts() {
        let host = Some("127.0.0.1:4871");
        let closed = Guard::new(4871);
        let open = closed.with_open_assets();

        expect_false!(admits(closed, "/assets/a.js", host, Some("cross-site")));
        expect_true!(admits(open, "/assets/a.js", host, Some("cross-site")));
        expect_false!(admits(open, "/", host, Some("cross-site")));
        expect_false!(admits(
            open,
            "/assets/a.js",
            Some("evil.example:4871"),
            Some("cross-site")
        ));
    }
}
