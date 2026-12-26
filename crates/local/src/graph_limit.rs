//! The graphs a page may show, when the request comes from another computer: `grove share` names those the device was
//! given. Without the header a page shows all it has. Nobody gains by sending it: it only takes away.

use axum::extract::FromRequestParts;
use axum::http::HeaderMap;
use axum::http::request::Parts;
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};
use std::collections::HashSet;
use std::convert::Infallible;

/// The names of the graphs, each encoded, with commas between.
pub const GRAPHS_HEADER: &str = "grove-graphs";

/// What stays as it is in a part of an address's path.
const PLAIN: &AsciiSet = &NON_ALPHANUMERIC.remove(b'-').remove(b'.').remove(b'_').remove(b'~');

/// A name as it stands in one part of an address's path.
pub fn encode_part(name: &str) -> String {
    utf8_percent_encode(name, PLAIN).to_string()
}

/// The path of a record in a page that has it under its graph, by the names on the way to it.
pub fn record_path<T: AsRef<str>>(graph: &str, names: impl IntoIterator<Item = T>) -> String {
    let below: String = names
        .into_iter()
        .map(|name| format!("/{}", encode_part(name.as_ref())))
        .collect();
    format!("/g/{}{below}", encode_part(graph))
}

pub fn encode_graphs(names: &[String]) -> String {
    let names: Vec<_> = names.iter().map(|name| encode_part(name)).collect();
    names.join(",")
}

/// Which graphs a request may see.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraphLimit(Option<HashSet<String>>);

impl GraphLimit {
    pub fn of(request: &HeaderMap) -> GraphLimit {
        let mut values = request.get_all(GRAPHS_HEADER).iter().peekable();
        if values.peek().is_none() {
            return GraphLimit(None);
        }
        // One that can't be read names no graph.
        let names = values
            .flat_map(|value| value.to_str().unwrap_or_default().split(','))
            .filter_map(|name| percent_decode_str(name).decode_utf8().ok())
            .map(|name| name.into_owned());
        GraphLimit(Some(names.collect()))
    }

    /// Whether it keeps anything back.
    pub fn is_set(&self) -> bool {
        self.0.is_some()
    }

    pub fn admits(&self, name: &str) -> bool {
        self.0.as_ref().is_none_or(|names| names.contains(name))
    }
}

/// Read from the request's headers, so a handler takes it as it takes the graph's name.
impl<S: Sync> FromRequestParts<S> for GraphLimit {
    type Rejection = Infallible;

    async fn from_request_parts(request: &mut Parts, _: &S) -> Result<GraphLimit, Infallible> {
        Ok(GraphLimit::of(&request.headers))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;
    use googletest::prelude::*;

    fn limit(value: &str) -> GraphLimit {
        let value = HeaderValue::from_str(value).expect("a value");
        GraphLimit::of(&[(GRAPHS_HEADER.parse().expect("a name"), value)].into_iter().collect())
    }

    #[gtest]
    fn only_the_graphs_named_are_seen_and_without_the_header_all() {
        let names = ["Life", "Notes (Work, Old)", "Записки"].map(str::to_owned);
        let some = limit(&encode_graphs(&names));

        for name in &names {
            expect_true!(some.admits(name), "{name}");
        }
        for name in ["Papers", "Notes (Work", "life", ""] {
            expect_false!(some.admits(name), "{name}");
        }
        expect_false!(limit("").admits("Life"));
        expect_true!(GraphLimit::of(&HeaderMap::new()).admits("Papers"));
    }
}
