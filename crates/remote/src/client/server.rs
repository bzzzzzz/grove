//! Asking `grove share` on another computer.

use super::{Failure, capture};
use crate::api::{self, ANSWERS, About, Captured, Notices, PagePath, Ran, Refusal, Rows, Run};
use grove_elsewhere::command::{CaptureOptions, Command};
use reqwest::{Client, RequestBuilder, Response, StatusCode, Url, redirect};
use serde::de::DeserializeOwned;
use std::path::PathBuf;
use std::sync::{PoisonError, RwLock};
use std::time::Duration;
use tokio::sync::oneshot;
use tokio_util::io::{ReaderStream, SyncIoBridge};

const CONNECTS_WITHIN: Duration = Duration::from_secs(5);
/// How long a command may take there.
const RUNS_FOR: Duration = Duration::from_secs(120);
/// Longer than the other end waits for a notice.
const WAITS_FOR: Duration = Duration::from_secs(40);

/// How long an answer to what a page asked, or to a capture, may take to start once all was sent.
const STARTS_WITHIN: Duration = Duration::from_secs(60);

pub struct Server {
    pub name: String,
    base: String,
    /// Changed while `serve` runs, when the person adds the server again.
    token: RwLock<String>,
    /// The token is a run's of Upheap's, and not this computer's.
    is_of_a_run: bool,
    pub http: Client,
}

/// The address as it is kept: HTTPS, since the token goes with every request. Only this computer may be asked without.
pub fn check_address(address: &str) -> Result<String, Failure> {
    let fault = |why: &str| Failure::Said(format!("{address:?} isn't an address to use: {why}"));
    let url = Url::parse(address.trim()).map_err(|_| fault("give it as https://home.example"))?;
    match url.scheme() {
        "https" => {}
        "http" if is_here(&url) => {}
        "http" => return Err(fault("without https the token could be read on the way")),
        _ => return Err(fault("give it as https://home.example")),
    }
    if !url.username().is_empty() || url.password().is_some() || url.query().is_some() || url.fragment().is_some() {
        return Err(fault("it has more than a host and a path"));
    }
    Ok(url.as_str().trim_end_matches('/').to_owned())
}

fn is_here(url: &Url) -> bool {
    matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"))
}

pub fn unreachable(server: &str, why: &str) -> Failure {
    Failure::Said(format!("{server} can't be reached: {why}"))
}

/// Why a request got no answer, without the address, which is in the configuration.
fn reason(error: &reqwest::Error) -> String {
    if error.is_timeout() {
        return "it doesn't answer".to_owned();
    }
    let mut cause: &dyn std::error::Error = error;
    while let Some(deeper) = cause.source() {
        cause = deeper;
    }
    cause.to_string()
}

/// Waits for the answer: as long as the request is being sent, and `STARTS_WITHIN` from then on. `sending` ends when its
/// other half is dropped, which goes with the body. None when it took longer.
pub async fn answer_in_time<T>(answer: impl Future<Output = T>, sending: oneshot::Receiver<()>) -> Option<T> {
    tokio::select! {
        answer = answer => Some(answer),
        () = async {
            let _ = sending.await;
            tokio::time::sleep(STARTS_WITHIN).await;
        } => None,
    }
}

impl Server {
    pub fn new(name: &str, address: &str, token: &str) -> Result<Server, Failure> {
        let base = check_address(address)?;
        let mut client = Client::builder()
            // Another address would get the token.
            .redirect(redirect::Policy::none())
            .connect_timeout(CONNECTS_WITHIN)
            .tcp_keepalive(Duration::from_secs(20));
        if base.starts_with("http:") {
            client = client.no_proxy();
        }
        let http = client
            .build()
            .map_err(|e| Failure::Said(format!("no connection can be made: {}", reason(&e))))?;
        Ok(Server {
            name: name.to_owned(),
            base,
            token: RwLock::new(token.to_owned()),
            is_of_a_run: false,
            http,
        })
    }

    pub fn of_a_run(self) -> Server {
        Server {
            is_of_a_run: true,
            ..self
        }
    }

    pub fn request(&self, method: reqwest::Method, path: &str) -> RequestBuilder {
        self.http
            .request(method, format!("{}{path}", self.base))
            .bearer_auth(self.token.read().unwrap_or_else(PoisonError::into_inner))
    }

    pub fn use_token(&self, token: &str) {
        token.clone_into(&mut self.token.write().unwrap_or_else(PoisonError::into_inner));
    }

    fn get(&self, path: &str) -> RequestBuilder {
        self.request(reqwest::Method::GET, path)
    }

    fn post(&self, path: &str) -> RequestBuilder {
        self.request(reqwest::Method::POST, path)
    }

    /// The answer of `share`, or why there is none. When what is asked `writes`, a connection that breaks after it was
    /// made leaves unknown whether it was done.
    async fn ask<T: DeserializeOwned>(&self, request: RequestBuilder, writes: bool) -> Result<T, Failure> {
        let unknown = |why: String| {
            let end = if writes {
                ". It may have been done all the same: look before you do it again"
            } else {
                ""
            };
            Failure::Said(format!("{} gave no answer: {why}{end}", self.name))
        };
        let answer = request.send().await.map_err(|error| {
            if error.is_connect() {
                unreachable(&self.name, &reason(&error))
            } else {
                unknown(reason(&error))
            }
        })?;
        let status = answer.status();
        if !answer.headers().contains_key(ANSWERS) {
            // A proxy says so when what is behind it broke off, which may be after it was done.
            return Err(if status.is_server_error() {
                unknown(format!("what is in front of it answered {status}"))
            } else {
                self.is_not_share()
            });
        }
        if status.is_success() {
            return answer.json().await.map_err(|error| unknown(reason(&error)));
        }
        Err(self.refusal(answer).await)
    }

    pub fn is_not_share(&self) -> Failure {
        Failure::Said(format!("what answers at {} isn't grove share", self.base))
    }

    /// Why `share` didn't do it.
    pub async fn refusal(&self, answer: Response) -> Failure {
        let name = &self.name;
        if answer.status() == StatusCode::UNAUTHORIZED && self.is_of_a_run {
            let message = "this run is over, and with it what it may read";
            return Failure::refused("not_allowed", message.to_owned());
        }
        if answer.status() == StatusCode::UNAUTHORIZED {
            let message = format!(
                "{name} doesn't let this computer in: its token was taken back, or is of another. Run grove share add \
                 there and grove remote add {name} here"
            );
            return Failure::refused("not_allowed", message);
        }
        let status = answer.status();
        match answer.json::<Refusal>().await {
            Ok(Refusal { code, message }) => Failure::Refused {
                code,
                message: format!("{name}: {message}"),
            },
            Err(_) => Failure::Said(format!("{name} answered {status}")),
        }
    }

    pub async fn about(&self) -> Result<About, Failure> {
        let about: About = self.ask(self.get(api::ABOUT).timeout(RUNS_FOR), false).await?;
        if about.api == api::API {
            return Ok(about);
        }
        let message = format!(
            "{} has another version of grove share: bring both computers up to date",
            self.name
        );
        Err(Failure::refused("unsupported", message))
    }

    pub async fn run(&self, graph: &str, command: Command) -> Result<Ran, Failure> {
        let writes = command.writes();
        let asked = Run {
            graph: graph.to_owned(),
            command,
        };
        self.ask(self.post(api::RUN).timeout(RUNS_FOR).json(&asked), writes)
            .await
    }

    /// Sends the file or folder as it is read.
    pub async fn capture(&self, graph: &str, path: PathBuf, options: CaptureOptions) -> Result<Ran, Failure> {
        let asked = Captured {
            graph: graph.to_owned(),
            options,
        };
        let (from, to) = tokio::io::duplex(256 << 10);
        let (sent, sending) = oneshot::channel::<()>();
        let packing = tokio::task::spawn_blocking(move || {
            let _sent = sent;
            let out = std::io::BufWriter::new(SyncIoBridge::new(from));
            capture::pack(out, &asked, &path)
        });
        let body = reqwest::Body::wrap_stream(ReaderStream::new(to));
        let asking = self.ask(self.post(api::CAPTURE).body(body), true);
        let answer = answer_in_time(asking, sending).await.unwrap_or_else(|| {
            let name = &self.name;
            Err(Failure::Said(format!(
                "{name} gave no answer: it doesn't answer. It may have been done all the same: look before you do it again"
            )))
        });
        match packing.await {
            // The other end stopped reading: it says why.
            Ok(Err(error)) if error.kind() != std::io::ErrorKind::BrokenPipe => {
                Err(Failure::Said(format!("the capture can't be read: {error}")))
            }
            _ => answer,
        }
    }

    pub async fn extensions(&self, status: bool) -> Result<Rows, Failure> {
        let request = self.get(&format!("{}?status={status}", api::EXTENSIONS));
        self.ask(request.timeout(RUNS_FOR), false).await
    }

    /// The path that leads to a page, which may sign in.
    pub async fn link(&self, extension: &str, page: PagePath) -> Result<String, Failure> {
        let request = self
            .post(&api::page_url(extension))
            .timeout(Duration::from_secs(20))
            .json(&page);
        let found: PagePath = self.ask(request, false).await?;
        let path: grove_pages::app_path::AppPath = found
            .path
            .parse()
            .map_err(|_| Failure::Said(format!("{} gave no path of a page", self.name)))?;
        Ok(path.to_string())
    }

    pub async fn notices(&self, after: Option<&str>) -> Result<Notices, Failure> {
        let mut request = self.get(api::NOTICES).timeout(WAITS_FOR);
        if let Some(after) = after {
            request = request.query(&[("after", after)]);
        }
        self.ask(request, false).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use googletest::prelude::*;

    #[gtest]
    fn the_token_goes_only_over_https_or_to_this_computer() {
        for (given, kept) in [
            ("https://home.example/", "https://home.example"),
            ("https://home.example:8443/grove/", "https://home.example:8443/grove"),
            ("http://127.0.0.1:4873", "http://127.0.0.1:4873"),
        ] {
            expect_that!(check_address(given), ok(eq(kept)));
        }
        for refused in [
            "http://home.example",
            "http://127.0.0.1.evil.example",
            "http://192.168.1.2:4873",
            "home.example",
            "https://a:b@home.example",
            "https://home.example/?a=b",
            "ftp://home.example",
        ] {
            expect_that!(check_address(refused), err(anything()), "{refused}");
        }
    }
}
