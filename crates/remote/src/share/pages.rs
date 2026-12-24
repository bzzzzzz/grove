//! The pages of the extensions here: where each is served, as its own `url` says, and passing requests on to it.

use super::serve::{App, Refused, answer_of_a_page};
use crate::api::{PATH, PagePath};
use crate::proxy;
use axum::body::Body;
use axum::extract::Request;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::Response;
use grove_local::app_path::AppPath;
use grove_local::graph_limit::{GRAPHS_HEADER, encode_graphs};
use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

/// The port each page is served on, once it was asked for.
#[derive(Default)]
pub struct Ports(Mutex<HashMap<String, u16>>);

impl Ports {
    fn get(&self, extension: &str) -> Option<u16> {
        let ports = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        ports.get(extension).copied()
    }

    fn put(&self, extension: &str, port: Option<u16>) {
        let mut ports = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        match port {
            Some(port) => ports.insert(extension.to_owned(), port),
            None => ports.remove(extension),
        };
    }
}

fn is_down(why: String) -> Refused {
    Refused::new(StatusCode::BAD_GATEWAY, "page_down", why)
}

/// Asks the extension for a link to a page of its own, and returns the link without the host.
pub async fn link(app: &App, extension: &str, page: &AppPath) -> Result<PagePath, Refused> {
    // Asked before each link and before a port is known, so no request reaches a page that doesn't.
    let rows = super::extensions(&app.grove, false)
        .await
        .map_err(|_| is_down("the extensions there can't be listed".to_owned()))?;
    if !rows
        .iter()
        .any(|row| row["name"] == extension && super::is_shareable(row))
    {
        app.ports.put(extension, None);
        let message = format!("{extension} has no page there that can be shared");
        return Err(Refused::new(StatusCode::FORBIDDEN, "not_allowed", message));
    }
    let args = [extension, "url", "--path", page.as_str()];
    // Why isn't said: it may quote the configuration, or name what the device wasn't given.
    let printed = app
        .grove
        .print(&args, None)
        .await
        .map_err(|_| is_down(format!("{extension} gives no link there: look whether it is running")))?;
    let rest = printed.trim().strip_prefix("http://127.0.0.1:").unwrap_or_default();
    let (port, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    let port = port.parse::<u16>().ok().filter(|port| *port != 0);
    let path: Option<AppPath> = path.parse().ok();
    let (Some(port), Some(path)) = (port, path) else {
        return Err(is_down(format!(
            "grove {extension} url gave no address of this computer"
        )));
    };
    app.ports.put(extension, Some(port));
    Ok(PagePath { path: path.to_string() })
}

/// Passes the request on, as one for the page's own address, limited to the graphs of the device.
pub async fn pass(app: &App, extension: &str, graphs: &[String], request: Request) -> Result<Response, Refused> {
    let (parts, body) = request.into_parts();
    let path = proxy::text(&parts.headers, PATH).and_then(|path| path.parse::<AppPath>().ok());
    let path = path.ok_or_else(|| Refused::invalid("the request names no path of the page"))?;
    if app.ports.get(extension).is_none() {
        link(app, extension, &AppPath::default()).await?;
    }
    let port = app.ports.get(extension).unwrap_or_default();
    let mut headers = proxy::request_headers(&parts.headers);
    let limit = encode_graphs(graphs);
    headers.insert(
        GRAPHS_HEADER,
        HeaderValue::from_str(&limit).unwrap_or(HeaderValue::from_static("")),
    );
    let own = format!("127.0.0.1:{port}");
    let host = HeaderValue::from_str(&own).map_err(|_| is_down("it has no port".to_owned()))?;
    headers.insert(header::HOST, host);
    let body = if proxy::has_body(&parts.headers) {
        reqwest::Body::wrap_stream(body.into_data_stream())
    } else {
        reqwest::Body::default()
    };
    let answered = app
        .http
        .request(parts.method, format!("http://{own}{path}"))
        .headers(headers)
        .body(body)
        .send()
        .await
        .map_err(|_| {
            // It may be on another port when it is back.
            app.ports.put(extension, None);
            is_down(format!("{extension} doesn't answer there"))
        })?;
    let mut answer = Response::new(Body::empty());
    *answer.status_mut() = answered.status();
    *answer.headers_mut() = proxy::answer_headers(answered.headers());
    // One that names its own address would lead the browser to another computer's 127.0.0.1.
    let location = answer.headers().get(header::LOCATION).and_then(|to| to.to_str().ok());
    let inside = location.and_then(|to| to.strip_prefix(&format!("http://{own}")));
    if let Some(inside) = inside.and_then(|inside| HeaderValue::from_str(inside).ok()) {
        answer.headers_mut().insert(header::LOCATION, inside);
    }
    *answer.body_mut() = Body::from_stream(answered.bytes_stream());
    answer_of_a_page(&mut answer);
    Ok(answer)
}
