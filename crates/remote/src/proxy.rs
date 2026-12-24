//! What of a request or an answer is passed on, by either end.

use axum::http::{HeaderMap, HeaderName, HeaderValue, header};

/// Headers of one connection, not of the message (RFC 9110, 7.6.1).
const OF_THE_CONNECTION: [&str; 8] = [
    "connection",
    "keep-alive",
    "proxy-authenticate",
    "proxy-authorization",
    "te",
    "trailer",
    "transfer-encoding",
    "upgrade",
];

/// What a request says of who asks and from where. The device's token is in `authorization`; the rest is of the proxies
/// between, or names a page of the other computer's address. `expect` is answered by the server nearest.
const OF_THE_WAY: [&str; 8] = [
    "authorization",
    "expect",
    "forwarded",
    "host",
    "origin",
    "referer",
    "via",
    "x-real-ip",
];
const OF_THE_WAY_TOO: [&str; 4] = ["cf-", "grove-", "tailscale-", "x-forwarded-"];

pub fn request_headers(from: &HeaderMap) -> HeaderMap {
    keep(from, |name| {
        !OF_THE_WAY.contains(&name) && !OF_THE_WAY_TOO.iter().any(|prefix| name.starts_with(prefix))
    })
}

pub fn answer_headers(from: &HeaderMap) -> HeaderMap {
    keep(from, |name| !name.starts_with("grove-"))
}

fn keep(from: &HeaderMap, is_kept: impl Fn(&str) -> bool) -> HeaderMap {
    // Those that `Connection` names are of the connection too.
    let named: Vec<String> = from
        .get_all(header::CONNECTION)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .map(|name| name.trim().to_ascii_lowercase())
        .collect();
    let mut kept = HeaderMap::new();
    for (name, value) in from {
        let text = name.as_str();
        if !OF_THE_CONNECTION.contains(&text) && !named.iter().any(|named| named == text) && is_kept(text) {
            kept.append(name.clone(), value.clone());
        }
    }
    kept
}

/// Whether a body comes with the request.
pub fn has_body(headers: &HeaderMap) -> bool {
    [header::CONTENT_LENGTH, header::TRANSFER_ENCODING]
        .iter()
        .any(|name| headers.contains_key(name))
}

/// Cookies as the browser of the laptop has them. It sends a cookie to every port of 127.0.0.1, so a page's own have the
/// port of the laptop's end ahead of their names, and only those are its own.
pub struct Cookies {
    prefix: String,
}

impl Cookies {
    pub fn new(port: u16) -> Cookies {
        Cookies {
            prefix: format!("remote-{port}-"),
        }
    }

    /// Leaves the page's own, under the names it knows.
    pub fn send(&self, headers: &mut HeaderMap) {
        let own: Vec<String> = headers
            .get_all(header::COOKIE)
            .iter()
            .filter_map(|value| value.to_str().ok())
            .flat_map(|value| value.split(';'))
            .filter_map(|pair| pair.trim().strip_prefix(&self.prefix))
            .map(str::to_owned)
            .collect();
        headers.remove(header::COOKIE);
        if let Ok(value) = HeaderValue::from_str(&own.join("; "))
            && !own.is_empty()
        {
            headers.insert(header::COOKIE, value);
        }
    }

    pub fn receive(&self, headers: &mut HeaderMap) {
        let set: Vec<_> = headers
            .get_all(header::SET_COOKIE)
            .iter()
            .filter_map(|value| HeaderValue::from_str(&format!("{}{}", self.prefix, value.to_str().ok()?)).ok())
            .collect();
        headers.remove(header::SET_COOKIE);
        for value in set {
            headers.append(header::SET_COOKIE, value);
        }
    }
}

/// The value of a header of ours, when it is text.
pub fn text<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers
        .get(HeaderName::from_bytes(name.as_bytes()).ok()?)?
        .to_str()
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use googletest::prelude::*;

    fn headers(pairs: &[(&'static str, &'static str)]) -> HeaderMap {
        pairs
            .iter()
            .map(|(name, value)| (HeaderName::from_static(name), HeaderValue::from_static(value)))
            .collect()
    }

    #[gtest]
    fn the_token_and_what_the_way_adds_are_not_passed_on() {
        let asked = headers(&[
            ("authorization", "Bearer secret"),
            ("grove-graphs", "Papers"),
            ("x-forwarded-for", "10.0.0.1"),
            ("connection", "close, x-hop"),
            ("x-hop", "1"),
            ("host", "home.example"),
            ("x-csrf-protection", "1"),
            ("sec-fetch-site", "same-origin"),
        ]);

        expect_eq!(
            request_headers(&asked),
            headers(&[("x-csrf-protection", "1"), ("sec-fetch-site", "same-origin")])
        );
    }

    #[gtest]
    fn a_page_gets_its_own_cookies_and_no_other() {
        let cookies = Cookies::new(21000);
        let mut set = headers(&[("set-cookie", "grove-classify-4872=t; Path=/; HttpOnly")]);
        cookies.receive(&mut set);
        expect_eq!(
            set["set-cookie"],
            "remote-21000-grove-classify-4872=t; Path=/; HttpOnly"
        );

        let mut sent = headers(&[("cookie", "heap=x; remote-21000-grove-classify-4872=t; remote-21001-a=b")]);
        cookies.send(&mut sent);
        expect_eq!(sent["cookie"], "grove-classify-4872=t");

        let mut none = headers(&[("cookie", "heap=x")]);
        cookies.send(&mut none);
        expect_true!(none.is_empty());
    }
}
