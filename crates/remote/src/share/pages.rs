//! The pages of the extensions here: where each is served, as its own `url` says, and passing requests on to it.

use super::devices::{self, Device};
use super::serve::{App, answer_of_a_page, failed, invalid};
use super::workers;
use crate::api::{PATH, PagePath};
use crate::proxy;
use axum::body::Body;
use axum::extract::Request;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::Response;
use grove_local::answer::Refused;
use grove_local::devices::{DEVICE_HEADER, DEVICES_HEADER};
use grove_local::graph_limit::{GRAPHS_HEADER, encode_graphs};
use grove_pages::app_path::AppPath;
use grove_person::home;
use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

/// The port each page is served on, once it was asked for.
#[derive(Default)]
pub struct Ports(Mutex<HashMap<String, u16>>);

impl Ports {
    pub fn get(&self, extension: &str) -> Option<u16> {
        let ports = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        ports.get(extension).copied()
    }

    /// The page that is served on `port`, among those asked for already.
    pub fn at(&self, port: u16) -> Option<String> {
        let ports = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let (extension, _) = ports.iter().find(|(_, on)| **on == port)?;
        Some(extension.clone())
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

/// The port and the path of a link that an extension's `url` printed, when it is one of this computer.
pub fn read_link(printed: &str) -> Option<(u16, AppPath)> {
    let rest = printed.trim().strip_prefix("http://127.0.0.1:")?;
    let (port, path) = rest.split_at(rest.find('/')?);
    let port = port.parse::<u16>().ok().filter(|port| *port != 0)?;
    Some((port, path.parse().ok()?))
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
    let Some((port, path)) = read_link(&printed) else {
        return Err(is_down(format!(
            "grove {extension} url gave no address of this computer"
        )));
    };
    app.ports.put(extension, Some(port));
    Ok(PagePath { path: path.to_string() })
}

/// Passes the request of the device on, as one for the page's own address, limited to `graphs`: those it was given. The
/// page is told which device it is, and which there are.
pub async fn pass(
    app: &App,
    device: &Device,
    extension: &str,
    graphs: &[String],
    request: Request,
) -> Result<Response, Refused> {
    let devices = devices::read(&home()).map_err(|_| failed("the devices can't be read"))?;
    let limit = HeaderValue::from_str(&encode_graphs(graphs)).unwrap_or(HeaderValue::from_static(""));
    let mut added = HeaderMap::new();
    added.insert(GRAPHS_HEADER, limit);
    added.insert(DEVICES_HEADER, workers::ids(&devices)?);
    if let Ok(id) = HeaderValue::from_str(device.id()) {
        added.insert(DEVICE_HEADER, id);
    }
    send(app, extension, added, request).await
}

/// Gets one of the scripts and styles of the page's app, for whoever asks: they are the same for everyone. The
/// caller has made sure that the path is of one of them.
pub async fn asset(app: &App, extension: &str, request: Request) -> Result<Response, Refused> {
    send(app, extension, HeaderMap::new(), request).await
}

/// Passes the request on with what is `added` to its headers. What it says itself of who asks, and from where, is left
/// out.
pub async fn send(app: &App, extension: &str, added: HeaderMap, request: Request) -> Result<Response, Refused> {
    let (parts, body) = request.into_parts();
    let path = proxy::text(&parts.headers, PATH).and_then(|path| path.parse::<AppPath>().ok());
    let path = path.ok_or_else(|| invalid("the request names no path of the page"))?;
    if app.ports.get(extension).is_none() {
        link(app, extension, &AppPath::default()).await?;
    }
    let port = app
        .ports
        .get(extension)
        .ok_or_else(|| is_down("it has no port".to_owned()))?;
    let mut headers = proxy::request_headers(&parts.headers);
    headers.extend(added);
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
        .map_err(|error| {
            // It may be on another port when it is back. Not when what was asked broke off, which is no fault of the page.
            if error.is_connect() {
                app.ports.put(extension, None);
            }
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
