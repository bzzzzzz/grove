//! A browser that was let in, such as a phone's, where `grove remote` can't run.
//!
//! - **Which page.** The apps have addresses from `/`, so each has an origin of its own: the port in the address that was
//!   asked for is the page's own port here. The address the browser was let in at lists the pages.
//! - **Who asks.** A cookie holds the browser's token. It is the only one the browser gets: a page's own sign-in is made
//!   here, with the page's one-time link, and its cookies stay here.
//! - **Another site** can't ask for anything with it: the cookie is `SameSite=Strict`, and what a browser says came from
//!   elsewhere is refused. The pages here are of one host, so to go from one to another is let in, and nothing more.

use super::pages::{self, asset, pass};
use super::serve::{App, Refused};
use super::{Failure, devices, extensions, home};
use crate::api::{ANSWERS, PATH};
use axum::body::{Body, to_bytes};
use axum::extract::{Request, State};
use axum::http::uri::Authority;
use axum::http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, header, request::Parts};
use axum::response::{Html, IntoResponse, Response};
use devices::Device;
use grove_local::app_path::AppPath;
use qrcode::QrCode;
use qrcode::types::Color;
use std::collections::{BTreeMap, HashMap};
use std::io;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime};

/// `__Host-` has the browser keep it for this host alone, and only over HTTPS. A host's ports share it.
const COOKIE: &str = "__Host-grove-share";
/// Where a link leads. No page has it: theirs are under `/api`, `/g` and such.
const LET_IN: &str = "/let-in";
const ASKS_AFTER: Duration = Duration::from_secs(5);
const FETCH_SITE: HeaderName = HeaderName::from_static("sec-fetch-site");

/// The cookies of each page's own sign-in, by the browser's sign-in and the extension.
#[derive(Default)]
pub struct SignedIn {
    kept: Mutex<HashMap<(String, String), BTreeMap<String, String>>>,
    /// Held while signing in to a page, so that what a page asks for at once signs in once.
    turn: tokio::sync::Mutex<()>,
    /// When each browser's pages were last asked where they are. Held while they are.
    asked: tokio::sync::Mutex<HashMap<String, Instant>>,
}

impl SignedIn {
    fn get(&self, device: &Device, extension: &str) -> Option<BTreeMap<String, String>> {
        let kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        kept.get(&(device.id().to_owned(), extension.to_owned())).cloned()
    }

    /// Takes the cookies out of a page's answer and keeps them, beside those before unless this is a new sign-in.
    fn keep(&self, device: &Device, extension: &str, is_new: bool, answer: &mut HeaderMap) {
        let set: Vec<_> = answer
            .get_all(header::SET_COOKIE)
            .iter()
            .filter_map(|value| value.to_str().ok().map(str::to_owned))
            .collect();
        answer.remove(header::SET_COOKIE);
        if set.is_empty() && !is_new {
            return;
        }
        let mut kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        let cookies = kept.entry((device.id().to_owned(), extension.to_owned())).or_default();
        if is_new {
            cookies.clear();
        }
        for cookie in set {
            let mut parts = cookie.split(';').map(str::trim);
            let Some((name, value)) = parts.next().and_then(|pair| pair.split_once('=')) else {
                continue;
            };
            if parts.any(|part| part.eq_ignore_ascii_case("max-age=0")) {
                cookies.remove(name);
            } else {
                cookies.insert(name.to_owned(), value.to_owned());
            }
        }
    }
}

/// The address a browser is given: a host with HTTPS and no path, since each page is on a port of it.
pub fn check_address(address: &str) -> Result<String, Failure> {
    let kept = crate::client::check_address(address).map_err(Failure::Said)?;
    if kept.split_once("://").is_some_and(|(_, host)| host.contains('/')) {
        return Err(Failure::Said(format!(
            "{address:?} isn't an address to use: it has a path, and each page needs a port of the host"
        )));
    }
    Ok(kept)
}

/// The port of such an address.
pub fn port_of(address: &str) -> u16 {
    let (scheme, host) = address.split_once("://").unwrap_or(("https", address));
    let port = host.parse::<Authority>().ok().and_then(|host| host.port_u16());
    port.unwrap_or(if scheme == "http" { 80 } else { 443 })
}

pub fn link(address: &str, code: &str) -> String {
    format!("{address}{LET_IN}?code={code}")
}

/// The link for a phone's camera: black on white whatever the terminal's colours are, two rows to a line.
pub fn qr_code(link: &str) -> String {
    // A link is far shorter than what a code can hold.
    let Ok(code) = QrCode::new(link) else {
        return String::new();
    };
    const QUIET: usize = 4;
    let width = code.width() + 2 * QUIET;
    let is_dark = |x: usize, y: usize| {
        let inside = |at: usize| (QUIET..width - QUIET).contains(&at);
        inside(x) && inside(y) && code[(x - QUIET, y - QUIET)] == Color::Dark
    };
    let line = |y: usize| {
        let cells: String = (0..width)
            .map(|x| match (is_dark(x, y), is_dark(x, y + 1)) {
                (true, true) => '█',
                (true, false) => '▀',
                (false, true) => '▄',
                (false, false) => ' ',
            })
            .collect();
        format!("\x1b[38;5;16;48;5;231m{cells}\x1b[0m\n")
    };
    (0..width).step_by(2).map(line).collect()
}

/// Answers everything that isn't under `/v1`.
pub async fn answer(State(app): State<Arc<App>>, request: Request) -> Response {
    let mut answer = match respond(&app, request).await {
        Ok(answer) => answer,
        Err(refused) => say(refused.status(), refused.message()),
    };
    // It tells `grove remote` who answers, and is nothing to a browser.
    answer.headers_mut().remove(ANSWERS);
    answer
}

async fn respond(app: &App, request: Request) -> Result<Response, Refused> {
    let (mut parts, body) = request.into_parts();
    if parts.uri.path() == LET_IN {
        return Ok(let_in(&parts, body).await);
    }
    let host = parts
        .headers
        .get(header::HOST)
        .and_then(|host| host.to_str().ok()?.parse::<Authority>().ok());
    let port = host.as_ref().and_then(Authority::port_u16);
    // The list's own. A page's is asked for from the page, by `is_asset`.
    if parts.uri.path() == HOME_ICON && port.is_none_or(|port| app.ports.at(port).is_none()) {
        return Ok(([(header::CONTENT_TYPE, "image/png")], ICON).into_response());
    }
    // The frame Mermaid draws in has an opaque origin, so its scripts are asked for without the cookie, and so may a
    // phone ask for the icon.
    if parts.method == Method::GET
        && is_asset(&parts)
        && let Some(extension) = port.and_then(|port| app.ports.at(port))
    {
        set_path(&mut parts)?;
        for name in [header::COOKIE, header::CONTENT_LENGTH, header::TRANSFER_ENCODING] {
            parts.headers.remove(name);
        }
        return asset(app, &extension, Request::from_parts(parts, Body::empty())).await;
    }
    let Some(device) = device_of(&parts.headers) else {
        if opens_from(&parts, "cross-site") {
            return Ok(ask_to_open(&parts));
        }
        return Ok(say(
            StatusCode::UNAUTHORIZED,
            "This browser isn't let in, or was let in too long ago. On the computer with the graphs, run \
             grove share link with the name of this device, and open the link it prints here.",
        ));
    };
    if !is_own(&mut parts) {
        return Err(Refused::new(
            StatusCode::FORBIDDEN,
            "not_allowed",
            "Only the pages here may ask for this.".to_owned(),
        ));
    }
    let first = device.browser.as_ref().map(|browser| port_of(&browser.address));
    match port {
        Some(port) if Some(port) != first => {
            let extension = page_at(app, &device, port).await.ok_or_else(|| {
                let why = "There is no page for this device at this address, or it isn't running.";
                Refused::new(StatusCode::NOT_FOUND, "not_found", why.to_owned())
            })?;
            page(app, &device, &extension, parts, body).await
        }
        _ if parts.uri.path() == "/" => list(app, &device, host.as_ref()).await,
        _ => Ok(say(StatusCode::NOT_FOUND, "There is nothing here.")),
    }
}

/// The browser whose cookie comes with the request.
fn device_of(headers: &HeaderMap) -> Option<Device> {
    let devices = devices::read(&home())
        .inspect_err(|error| println!("the devices can't be read: {}", error.kind()))
        .ok()?;
    let token = headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .find_map(|pair| pair.trim().strip_prefix(COOKIE)?.strip_prefix('='))?;
    devices::find_browser(devices, token, SystemTime::now())
}

/// The icon of an app for a phone's home screen, or a built script or style of it: a file directly in `/assets`, and no
/// path that could lead out of it. Vite names them with letters, digits, `-`, `_` and `.`.
fn is_asset(parts: &Parts) -> bool {
    if parts.uri == HOME_ICON {
        return true;
    }
    let name = parts.uri.path().strip_prefix("/assets/").unwrap_or_default();
    parts.uri.query().is_none()
        && name.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        && name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'.'))
}

/// Whether the request is of the pages here, by what the browser says of it, which no page can change. To open one of them
/// from the list, or from another, is from another port of the same host. The page's own server takes that for another
/// site, so to it the address was typed.
fn is_own(parts: &mut Parts) -> bool {
    if opens_from(parts, "same-site") {
        parts.headers.insert(FETCH_SITE, HeaderValue::from_static("none"));
        return true;
    }
    parts
        .headers
        .get(FETCH_SITE)
        .is_none_or(|site| site == "same-origin" || site == "none")
}

/// Whether a link on another `site`, as the browser calls it, opens an address here in a tab.
fn opens_from(parts: &Parts, site: &str) -> bool {
    let says = |name: &str, value: &str| parts.headers.get(name).is_some_and(|said| said == value);
    parts.method == Method::GET
        && says("sec-fetch-mode", "navigate")
        && says("sec-fetch-dest", "document")
        && says(FETCH_SITE.as_str(), site)
}

/// A link on another website comes without the cookie, so nobody knows here whether the browser was let in. A link to the
/// same address, on a page from here, comes with it.
fn ask_to_open(parts: &Parts) -> Response {
    let path = parts.uri.path_and_query().map_or("/", |path| path.as_str());
    // `//host` would lead elsewhere.
    let path = path.parse::<AppPath>().unwrap_or_default();
    let open = format!(
        "<h1>Grove</h1><p>Another website led here.<p><a href=\"{}\">Open the page</a>",
        escape(path.as_str())
    );
    html(StatusCode::OK, &open)
}

/// Names the path for `pages`, which takes it from a header.
fn set_path(parts: &mut Parts) -> Result<(), Refused> {
    let path = parts.uri.path_and_query().map_or("/", |path| path.as_str());
    let path = HeaderValue::from_str(path).map_err(|_| Refused::invalid("That is no address of a page."))?;
    parts.headers.insert(PATH, path);
    Ok(())
}

/// The page of the device's that is on `port` here. When none is known to be, its pages are asked where they are, as one
/// may have started or moved; not again within `ASKS_AFTER`, since one that is stopped would slow down the others.
async fn page_at(app: &App, device: &Device, port: u16) -> Option<String> {
    let known = || {
        let mut pages = device.pages.iter();
        pages.find(|extension| app.ports.get(extension) == Some(port)).cloned()
    };
    if let Some(extension) = known() {
        return Some(extension);
    }
    let mut asked = app.signed_in.asked.lock().await;
    let is_recent = |at: &Instant| at.elapsed() < ASKS_AFTER;
    if known().is_none() && !asked.get(device.id()).is_some_and(is_recent) {
        for extension in &device.pages {
            let _ = pages::link(app, extension, &AppPath::default()).await;
        }
        asked.insert(device.id().to_owned(), Instant::now());
    }
    known()
}

/// Passes the request on to the page, signed in to it.
async fn page(app: &App, device: &Device, extension: &str, mut parts: Parts, body: Body) -> Result<Response, Refused> {
    let graphs = app.graphs_of(device).await?;
    let graphs: Vec<_> = graphs.into_iter().map(|graph| graph.name).collect();
    set_path(&mut parts)?;
    let mut cookies = app.signed_in.get(device, extension);
    // A page that is opened anew is signed in anew: its server may have been started again since, and some of them answer
    // then as if nobody had signed in.
    let opens = parts.method == Method::GET
        && parts
            .headers
            .get("sec-fetch-dest")
            .is_some_and(|dest| dest == "document");
    if opens || cookies.is_none() {
        cookies = sign_in(app, device, extension, &graphs, cookies).await?;
    }
    let again = (parts.method == Method::GET).then(|| parts.clone());
    let first = Request::from_parts(with_cookies(parts, cookies.as_ref()), body);
    let mut answer = pass(app, extension, &graphs, first).await?;
    if answer.status() == StatusCode::UNAUTHORIZED {
        cookies = sign_in(app, device, extension, &graphs, cookies).await?;
        // What writes isn't asked twice: the person does it again, and is signed in then.
        if let Some(again) = again {
            let again = Request::from_parts(with_cookies(again, cookies.as_ref()), Body::empty());
            answer = pass(app, extension, &graphs, again).await?;
        }
    }
    app.signed_in.keep(device, extension, false, answer.headers_mut());
    Ok(answer)
}

/// In place of the browser's.
fn with_cookies(mut parts: Parts, cookies: Option<&BTreeMap<String, String>>) -> Parts {
    parts.headers.remove(header::COOKIE);
    let pairs: Vec<_> = cookies
        .into_iter()
        .flatten()
        .map(|(name, value)| format!("{name}={value}"))
        .collect();
    if let Ok(value) = HeaderValue::from_str(&pairs.join("; "))
        && !pairs.is_empty()
    {
        parts.headers.insert(header::COOKIE, value);
    }
    parts
}

/// Signs in to the page with a link of its own, unless another request did since the cookies were `before`, and returns the
/// cookies to use.
async fn sign_in(
    app: &App,
    device: &Device,
    extension: &str,
    graphs: &[String],
    before: Option<BTreeMap<String, String>>,
) -> Result<Option<BTreeMap<String, String>>, Refused> {
    let _turn = app.signed_in.turn.lock().await;
    let now = app.signed_in.get(device, extension);
    if now != before {
        return Ok(now);
    }
    let link = pages::link(app, extension, &AppPath::default()).await?;
    let path = HeaderValue::from_str(&link.path).map_err(|_| Refused::invalid("The page gave no link."))?;
    let mut request = Request::new(Body::empty());
    request.headers_mut().insert(PATH, path);
    let mut answer = pass(app, extension, graphs, request).await?;
    app.signed_in.keep(device, extension, true, answer.headers_mut());
    Ok(app.signed_in.get(device, extension))
}

/// The pages the device was given, as links to their ports of the same host.
async fn list(app: &App, device: &Device, host: Option<&Authority>) -> Result<Response, Refused> {
    let rows = extensions(&app.grove, false).await.map_err(|_| {
        Refused::new(
            StatusCode::BAD_GATEWAY,
            "failed",
            "The pages can't be listed.".to_owned(),
        )
    })?;
    let host = host.map_or("", Authority::host);
    let mut items = String::new();
    for extension in &device.pages {
        // Asked each time, as it may have moved.
        let is_up = pages::link(app, extension, &AppPath::default()).await.is_ok();
        let row = rows.iter().find(|row| row["name"] == extension.as_str());
        let title = row.and_then(|row| row["description"]["title"].as_str());
        let title = escape(title.unwrap_or(extension));
        items += &match app.ports.get(extension).filter(|_| is_up) {
            Some(port) => format!("<li><a href=\"//{}:{port}/\">{title}</a>", escape(host)),
            None => format!("<li>{title} isn't running"),
        };
    }
    Ok(html(StatusCode::OK, &format!("<h1>Grove</h1><ul>{items}</ul>")))
}

/// Shows the link's page, whose button spends the code: a program that only looks at a link, such as one that makes a
/// preview of it, doesn't use it up.
async fn let_in(parts: &Parts, body: Body) -> Response {
    let refused = || {
        say(
            StatusCode::FORBIDDEN,
            "This link was used already, or is too old. On the computer with the graphs, run grove share link with the \
             name of this device for a new one.",
        )
    };
    match parts.method {
        Method::GET => match code_in(parts.uri.query().unwrap_or_default()) {
            Some(code) => html(
                StatusCode::OK,
                &format!(
                    "<h1>Grove</h1><p>Let this browser open your graphs? Do so only on a device of your own.\
                     <form method=\"post\" action=\"{LET_IN}\"><input type=\"hidden\" name=\"code\" value=\"{code}\">\
                     <button>Let this browser in</button></form>"
                ),
            ),
            None => refused(),
        },
        Method::POST => {
            let site = parts.headers.get(FETCH_SITE);
            if site.is_some_and(|site| site != "same-origin") {
                return refused();
            }
            let form = to_bytes(body, 1024).await.unwrap_or_default();
            let Some(code) = std::str::from_utf8(&form).ok().and_then(code_in) else {
                return refused();
            };
            // Looked at first, so that a guess writes nothing.
            let now = SystemTime::now();
            if !devices::read(&home()).is_ok_and(|devices| devices::is_good(&devices, code, now)) {
                return refused();
            }
            let spent = devices::update(&home(), |devices| {
                Ok::<_, io::Error>(devices::spend(devices, code, now))
            });
            let token = match spent {
                Ok(Some(token)) => token,
                Ok(None) => return refused(),
                Err(error) => {
                    println!("the devices can't be written: {}", error.kind());
                    return say(StatusCode::INTERNAL_SERVER_ERROR, "This browser can't be let in now.");
                }
            };
            let cookie = format!(
                "{COOKIE}={token}; Path=/; Secure; HttpOnly; SameSite=Strict; Max-Age={}",
                devices::BROWSER_GOOD_FOR.as_secs()
            );
            (
                StatusCode::SEE_OTHER,
                [
                    (header::LOCATION, "/".to_owned()),
                    (header::SET_COOKIE, cookie),
                    (header::CACHE_CONTROL, "no-store".to_owned()),
                    (header::REFERRER_POLICY, "no-referrer".to_owned()),
                ],
            )
                .into_response()
        }
        _ => say(StatusCode::METHOD_NOT_ALLOWED, "That can't be done here."),
    }
}

/// The code in a query or a form that holds nothing else.
fn code_in(form: &str) -> Option<&str> {
    let code = form.strip_prefix("code=")?;
    (code.len() == 64 && code.bytes().all(|c| c.is_ascii_hexdigit())).then_some(code)
}

fn say(status: StatusCode, what: &str) -> Response {
    html(status, &format!("<h1>Grove</h1><p>{}", escape(what)))
}

fn html(status: StatusCode, body: &str) -> Response {
    let headers = [
        (header::CACHE_CONTROL, "no-store"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (
            header::CONTENT_SECURITY_POLICY,
            "default-src 'none'; img-src 'self'; style-src 'unsafe-inline'; form-action 'self'; base-uri 'none'; frame-ancestors 'none'",
        ),
    ];
    let page = format!(
        "<!doctype html><html lang=\"en\"><meta charset=\"utf-8\"><title>Grove</title>\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\
         <link rel=\"apple-touch-icon\" href=\"{HOME_ICON}\"><style>{STYLE}</style>{body}"
    );
    (status, headers, Html(page)).into_response()
}

/// Drawn by `packaging/icon/icon.mjs`.
const ICON: &[u8] = include_bytes!("apple-touch-icon.png");
const HOME_ICON: &str = "/apple-touch-icon.png";

const STYLE: &str = ":root{color-scheme:light dark}\
    body{font:17px/1.5 system-ui,sans-serif;max-width:28rem;margin:0 auto;padding:3rem 1.25rem}\
    h1{font-size:1.5rem}ul{list-style:none;padding:0}li{margin:.75rem 0}\
    a,button{display:block;box-sizing:border-box;width:100%;padding:.875rem 1rem;border:1px solid GrayText;\
    border-radius:.75rem;background:none;color:inherit;font:inherit;text-align:left;text-decoration:none}";

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;
    use googletest::prelude::*;

    fn parts(method: Method, uri: &str, headers: &[(&'static str, &'static str)]) -> Parts {
        let mut request = Request::new(());
        *request.method_mut() = method;
        *request.uri_mut() = uri.parse().expect("an address");
        for (name, value) in headers {
            request.headers_mut().insert(*name, HeaderValue::from_static(value));
        }
        request.into_parts().0
    }

    #[gtest]
    fn only_a_file_directly_in_assets_is_open() {
        for asset in [
            "/assets/index-B1_x.js",
            "/assets/a.woff2",
            "/assets/_x.js",
            "/assets/-x.css",
        ] {
            expect_true!(is_asset(&parts(Method::GET, asset, &[])), "{asset}");
        }
        for other in [
            "/assets/",
            "/assets",
            "/assets/../api/graphs",
            "/assets/..",
            "/assets/.x",
            "/assets/%2e%2e/api/graphs",
            "/assets/%2e%2e%2fapi",
            "/assets/a/../../api/graphs",
            "/assets/a/b.js",
            "/assets/a\\b",
            "/assets/a.js?x=1",
            "//assets/a.js",
            "/api/graphs",
        ] {
            expect_false!(is_asset(&parts(Method::GET, other, &[])), "{other}");
        }
    }

    #[gtest]
    fn another_site_may_ask_nothing_and_another_page_here_only_be_left() {
        let own = |method: Method, headers: &[(&'static str, &'static str)]| {
            let mut parts = parts(method, "/", headers);
            is_own(&mut parts).then(|| parts.headers.get(FETCH_SITE).cloned())
        };
        let site = |site| ("sec-fetch-site", site);
        let opens = [("sec-fetch-mode", "navigate"), ("sec-fetch-dest", "document")];

        for said in ["same-origin", "none"] {
            expect_true!(own(Method::POST, &[site(said)]).is_some(), "{said}");
        }
        expect_true!(own(Method::GET, &[]).is_some());
        expect_eq!(
            own(Method::GET, &[site("same-site"), opens[0], opens[1]]),
            Some(Some(HeaderValue::from_static("none")))
        );
        for refused in [
            own(Method::POST, &[site("same-site"), opens[0], opens[1]]),
            own(Method::GET, &[site("same-site")]),
            own(
                Method::GET,
                &[site("same-site"), opens[0], ("sec-fetch-dest", "iframe")],
            ),
            own(Method::GET, &[site("cross-site"), opens[0], opens[1]]),
        ] {
            expect_eq!(refused, None);
        }
    }

    #[gtest]
    fn an_address_is_a_host_with_https() {
        for (given, kept, port) in [
            ("https://home.example.ts.net/", "https://home.example.ts.net", 443),
            ("https://home.example:8443", "https://home.example:8443", 8443),
            ("http://127.0.0.1:4873", "http://127.0.0.1:4873", 4873),
        ] {
            let checked = check_address(given).expect("an address");
            expect_eq!(checked, kept);
            expect_eq!(port_of(&checked), port);
        }
        for refused in ["http://home.example", "home.example", "https://home.example/grove"] {
            expect_true!(check_address(refused).is_err(), "{refused}");
        }
    }

    #[gtest]
    fn a_code_is_64_hexadecimal_digits_alone() {
        let code = "0a".repeat(32);
        expect_eq!(code_in(&format!("code={code}")), Some(code.as_str()));
        for other in ["", "code=", "code=<script>", &code, &format!("code={code}&a=b")] {
            expect_eq!(code_in(other), None, "{other}");
        }
    }

    #[gtest]
    fn a_pages_cookies_are_kept_and_not_passed_on() {
        let kept = SignedIn::default();
        let (device, _) = devices::make("phone".to_owned(), Vec::new(), Vec::new());
        let mut answer = HeaderMap::new();
        answer.append(header::SET_COOKIE, HeaderValue::from_static("a=1; Path=/; HttpOnly"));
        answer.append(header::SET_COOKIE, HeaderValue::from_static("b=2; Max-Age=60"));
        kept.keep(&device, "browse", true, &mut answer);
        expect_true!(answer.is_empty());
        answer.append(header::SET_COOKIE, HeaderValue::from_static("a=; Path=/; Max-Age=0"));
        kept.keep(&device, "browse", false, &mut answer);

        let cookies = kept.get(&device, "browse").expect("cookies");
        let sent = with_cookies(parts(Method::GET, "/", &[("cookie", "own=x")]), Some(&cookies));
        expect_eq!(sent.headers[header::COOKIE], "b=2");
        expect_eq!(kept.get(&device, "classify"), None);
    }
}
