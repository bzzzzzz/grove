//! The HTTP client: the server's base URL, the request's credential, the `Time-Zone` header, and problem+json errors.
//!
//! Calls return the server's body as well as the value read from it, so `--json` can print the body unchanged.

use std::sync::{Arc, OnceLock};
use std::time::Duration;

use api_types::problem::Problem;
use reqwest::{Method, RequestBuilder, Response, StatusCode, Url};
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::config::is_loopback;

/// Whether requests to `server` may go through a proxy from `HTTPS_PROXY`, `HTTP_PROXY` or `ALL_PROXY`. Not for a
/// server on this machine: plain `http` is allowed only there, and a proxy would see its tokens in the clear (reqwest
/// doesn't leave loopback out by itself).
fn uses_proxy(server: &Url) -> bool {
    !is_loopback(server)
}

/// The HTTP clients of a process, one that may go through a proxy and one that never does. Each is built the first time it's needed and then shared by every [`ApiClient`]: a build
/// loads the system's root certificates, which on macOS asks securityd, one daemon for the whole machine, and `work
/// run` makes a client for every claim, heartbeat and finish. Cheap to clone; clones share the clients. A build that
/// fails isn't kept.
#[derive(Clone, Default)]
pub struct HttpClients {
    proxied: Arc<OnceLock<reqwest::Client>>,
    direct: Arc<OnceLock<reqwest::Client>>,
}

impl HttpClients {
    /// The client for requests to `server`.
    pub fn for_server(&self, server: &Url) -> Result<reqwest::Client, ClientError> {
        let proxied = uses_proxy(server);
        let shared = if proxied { &self.proxied } else { &self.direct };
        if let Some(http) = shared.get() {
            return Ok(http.clone());
        }
        let http = Self::builder(proxied).build().map_err(ClientError::Setup)?;
        Ok(shared.get_or_init(|| http).clone())
    }

    /// What every client has in common.
    fn builder(proxied: bool) -> reqwest::ClientBuilder {
        let builder = reqwest::Client::builder()
            .user_agent(concat!("upheap/", env!("CARGO_PKG_VERSION")))
            .timeout(Duration::from_secs(30))
            // A redirect could carry a token to another host.
            .redirect(reqwest::redirect::Policy::none());
        if proxied { builder } else { builder.no_proxy() }
    }
}

/// What a request proves its sender with.
#[derive(Clone)]
pub enum Credential {
    /// `Authorization: Bearer <token>`: a personal token, a worker's or a run's.
    Bearer(String),
    /// Nothing: a worker that asks to be let in. The header says that no web page made the request.
    Nobody,
}

impl Credential {
    fn apply(&self, request: RequestBuilder) -> RequestBuilder {
        match self {
            Credential::Bearer(token) => request.bearer_auth(token),
            Credential::Nobody => request.header("X-CSRF-Protection", "1"),
        }
    }
}

/// `request` for a row at `version`, which the server wants in `If-Match`, quoted (`"3"`).
fn at_version(request: RequestBuilder, version: u32) -> RequestBuilder {
    request.header(reqwest::header::IF_MATCH, format!("\"{version}\""))
}

/// The query of a request that has none.
pub const NO_QUERY: &[(&str, &str)] = &[];

/// A client of one server, as one caller. Cheap to clone.
#[derive(Clone)]
pub struct ApiClient {
    http: reqwest::Client,
    server: Url,
    credential: Credential,
    time_zone: Option<String>,
    /// The run to write in, sent as `Upheap-Run` with every request.
    run: Option<String>,
    /// The run whose review to write in, sent as `Upheap-Review` with every request.
    review: Option<String>,
}

/// A value read from a response, with the body it was read from.
pub struct Fetched<T> {
    pub value: T,
    pub body: String,
}

#[derive(Debug, thiserror::Error)]
pub enum ClientError {
    #[error("can't set up the HTTP client")]
    Setup(#[source] reqwest::Error),
    #[error("can't reach the server at {server}")]
    Unreachable {
        server: String,
        #[source]
        source: reqwest::Error,
    },
    /// The server refused the request, or failed, with a problem response.
    #[error("{} ({})", problem.title, problem.code)]
    Problem { problem: Box<Problem>, body: String },
    /// The server sent the request elsewhere. The CLI doesn't follow redirects, so its tokens go only where it was
    /// told to send them.
    #[error("{server} answered with a redirect ({status}) to {location}; set the server to the address it's served at")]
    Redirected {
        server: String,
        status: StatusCode,
        location: String,
    },
    /// A response the CLI can't read: a success whose body isn't what the endpoint answers, most often a server of
    /// another version, or a failure that isn't a problem, such as a proxy's page. `source` says what doesn't fit,
    /// when the body was read as the endpoint's answer.
    #[error("the server answered {status} to {path} with a body the CLI doesn't understand")]
    Unreadable {
        status: StatusCode,
        /// The request's path, such as `/api/v1/me`, without its query.
        path: String,
        body: String,
        #[source]
        source: Option<serde_json::Error>,
    },
}

impl ClientError {
    /// Whether the server answered `404`: the thing isn't there, or the heap isn't the caller's, which it doesn't tell
    /// apart.
    pub fn is_not_found(&self) -> bool {
        matches!(self, Self::Problem { problem, .. } if problem.status == 404)
    }

    /// Whether the server refused with one of `codes`.
    pub fn has_code(&self, codes: &[&str]) -> bool {
        matches!(self, Self::Problem { problem, .. } if codes.contains(&problem.code.as_str()))
    }
}

impl ApiClient {
    /// A client of `server`, over `http`, as the holder of `credential`, that sends `time_zone`, an IANA name, with
    /// every request, so labels and dates come back in the machine's timezone. Without one, the server uses UTC.
    pub fn new(http: reqwest::Client, server: Url, credential: Credential, time_zone: Option<String>) -> Self {
        Self {
            http,
            server,
            credential,
            time_zone,
            run: None,
            review: None,
        }
    }

    /// This client writing in `run`, a run ID, when there is one: every request then says so, and the server holds it
    /// to what a run may do.
    #[must_use]
    pub fn in_run(mut self, run: Option<String>) -> Self {
        self.run = run;
        self
    }

    /// This client writing in the review of `run`, a run ID, when there is one: every request then says so, and the
    /// server holds it to what a review may do.
    #[must_use]
    pub fn in_review(mut self, run: Option<String>) -> Self {
        self.review = run;
        self
    }

    /// The server's base URL.
    pub fn server(&self) -> &Url {
        &self.server
    }

    /// `GET /api/v1/<path>` with `query`.
    pub async fn get<T: DeserializeOwned>(
        &self,
        path: &[&str],
        query: &(impl Serialize + ?Sized),
    ) -> Result<Fetched<T>, ClientError> {
        self.fetch(self.http.get(self.api_url(path)).query(query)).await
    }

    /// `POST /api/v1/<path>` with `body` as JSON.
    pub async fn post<T: DeserializeOwned>(
        &self,
        path: &[&str],
        body: &(impl Serialize + ?Sized),
    ) -> Result<Fetched<T>, ClientError> {
        self.post_with_query(path, NO_QUERY, body).await
    }

    /// `POST /api/v1/<path>` with `bytes` as the body, as `application/octet-stream`.
    pub async fn post_bytes<T: DeserializeOwned>(
        &self,
        path: &[&str],
        bytes: Vec<u8>,
    ) -> Result<Fetched<T>, ClientError> {
        let request = self
            .http
            .post(self.api_url(path))
            .header(reqwest::header::CONTENT_TYPE, "application/octet-stream")
            .body(bytes);
        self.fetch(request).await
    }

    /// [`ApiClient::post`] with `query` on the URL.
    pub async fn post_with_query<T: DeserializeOwned>(
        &self,
        path: &[&str],
        query: &(impl Serialize + ?Sized),
        body: &(impl Serialize + ?Sized),
    ) -> Result<Fetched<T>, ClientError> {
        self.with_query(Method::POST, path, query, body).await
    }

    /// `DELETE /api/v1/<path>`, for an endpoint that answers with a body.
    pub async fn delete<T: DeserializeOwned>(&self, path: &[&str]) -> Result<Fetched<T>, ClientError> {
        self.delete_with_query(path, NO_QUERY).await
    }

    /// [`ApiClient::delete`] with `query` on the URL.
    pub async fn delete_with_query<T: DeserializeOwned>(
        &self,
        path: &[&str],
        query: &(impl Serialize + ?Sized),
    ) -> Result<Fetched<T>, ClientError> {
        self.fetch(self.http.delete(self.api_url(path)).query(query)).await
    }

    /// [`ApiClient::delete`] of the resource at `version`.
    pub async fn delete_at_version<T: DeserializeOwned>(
        &self,
        path: &[&str],
        version: u32,
    ) -> Result<Fetched<T>, ClientError> {
        self.fetch(at_version(self.http.delete(self.api_url(path)), version))
            .await
    }

    /// `POST /api/v1/<path>` with no body, for an endpoint that answers `204`.
    pub async fn post_empty(&self, path: &[&str]) -> Result<(), ClientError> {
        self.send_for_no_content(self.http.post(self.api_url(path))).await
    }

    /// `POST /api/v1/<path>` with `body` as JSON, for an endpoint that answers `204`.
    pub async fn post_for_no_content(
        &self,
        path: &[&str],
        body: &(impl Serialize + ?Sized),
    ) -> Result<(), ClientError> {
        self.send_for_no_content(self.http.post(self.api_url(path)).json(body))
            .await
    }

    /// `PUT /api/v1/<path>` with `body` as JSON, for an endpoint that answers `204`.
    pub async fn put_for_no_content(&self, path: &[&str], body: &(impl Serialize + ?Sized)) -> Result<(), ClientError> {
        self.send_for_no_content(self.http.put(self.api_url(path)).json(body))
            .await
    }

    /// `DELETE /api/v1/<path>`, for an endpoint that answers `204`.
    pub async fn delete_for_no_content(&self, path: &[&str]) -> Result<(), ClientError> {
        self.send_for_no_content(self.http.delete(self.api_url(path))).await
    }

    /// `PATCH /api/v1/<path>` with `body` as JSON, for the item or other row at `version`, which the server answers
    /// with `409 version_conflict` if the row has moved on.
    pub async fn patch<T: DeserializeOwned>(
        &self,
        path: &[&str],
        body: &(impl Serialize + ?Sized),
        version: u32,
    ) -> Result<Fetched<T>, ClientError> {
        self.patch_with_query(path, NO_QUERY, body, version).await
    }

    /// [`ApiClient::patch`] with `query` on the URL.
    pub async fn patch_with_query<T: DeserializeOwned>(
        &self,
        path: &[&str],
        query: &(impl Serialize + ?Sized),
        body: &(impl Serialize + ?Sized),
        version: u32,
    ) -> Result<Fetched<T>, ClientError> {
        let request = self.http.patch(self.api_url(path)).query(query);
        self.fetch(at_version(request, version).json(body)).await
    }

    /// `PUT /api/v1/<path>` with `body` as JSON and no `If-Match`, for an endpoint that says what something should end
    /// up as, so repeating it is safe.
    pub async fn put<T: DeserializeOwned>(
        &self,
        path: &[&str],
        body: &(impl Serialize + ?Sized),
    ) -> Result<Fetched<T>, ClientError> {
        self.put_with_query(path, NO_QUERY, body).await
    }

    /// [`ApiClient::put`] with `query` on the URL.
    pub async fn put_with_query<T: DeserializeOwned>(
        &self,
        path: &[&str],
        query: &(impl Serialize + ?Sized),
        body: &(impl Serialize + ?Sized),
    ) -> Result<Fetched<T>, ClientError> {
        self.with_query(Method::PUT, path, query, body).await
    }

    /// `POST /api/v1/<path>` with `body` as JSON, for the item or other row at `version`, as [`ApiClient::patch`].
    pub async fn post_at_version<T: DeserializeOwned>(
        &self,
        path: &[&str],
        body: &(impl Serialize + ?Sized),
        version: u32,
    ) -> Result<Fetched<T>, ClientError> {
        self.fetch(at_version(self.http.post(self.api_url(path)), version).json(body))
            .await
    }

    /// `method /api/v1/<path>` with `query` on the URL and `body` as JSON.
    async fn with_query<T: DeserializeOwned>(
        &self,
        method: Method,
        path: &[&str],
        query: &(impl Serialize + ?Sized),
        body: &(impl Serialize + ?Sized),
    ) -> Result<Fetched<T>, ClientError> {
        let request = self.http.request(method, self.api_url(path));
        self.fetch(request.query(query).json(body)).await
    }

    /// Sends `request` and reads the body of its answer as `T`.
    async fn fetch<T: DeserializeOwned>(&self, request: RequestBuilder) -> Result<Fetched<T>, ClientError> {
        let response = self.send(request).await?;
        self.read_json(response).await
    }

    /// Sends `request` to an endpoint that answers `204`.
    async fn send_for_no_content(&self, request: RequestBuilder) -> Result<(), ClientError> {
        let response = self.send(request).await?;
        if !response.status().is_success() {
            return Err(self.read_failure(response).await);
        }
        Ok(())
    }

    async fn send(&self, request: RequestBuilder) -> Result<Response, ClientError> {
        let request = self.credential.apply(request);
        let request = match &self.time_zone {
            Some(zone) => request.header("Time-Zone", zone),
            None => request,
        };
        let request = match &self.run {
            Some(run) => request.header("Upheap-Run", run),
            None => request,
        };
        let request = match &self.review {
            Some(run) => request.header("Upheap-Review", run),
            None => request,
        };
        let response = request.send().await.map_err(|source| ClientError::Unreachable {
            server: self.server.to_string(),
            source,
        })?;
        if response.status().is_redirection() {
            let location = response
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|value| value.to_str().ok())
                .unwrap_or("nowhere")
                .to_owned();
            return Err(ClientError::Redirected {
                server: self.server.to_string(),
                status: response.status(),
                location,
            });
        }
        Ok(response)
    }

    /// The body of a successful response, read as `T`. A failure is read as a problem.
    async fn read_json<T: DeserializeOwned>(&self, response: Response) -> Result<Fetched<T>, ClientError> {
        let status = response.status();
        if !status.is_success() {
            return Err(self.read_failure(response).await);
        }
        let path = response.url().path().to_owned();
        let body = self.read_body(response).await?;
        match serde_json::from_str(&body) {
            Ok(value) => Ok(Fetched { value, body }),
            Err(source) => {
                tracing::debug!(%status, path, body, "unreadable response");
                Err(ClientError::Unreadable {
                    status,
                    path,
                    body,
                    source: Some(source),
                })
            }
        }
    }

    /// The error a failed response stands for: a problem, or neither.
    async fn read_failure(&self, response: Response) -> ClientError {
        let status = response.status();
        let path = response.url().path().to_owned();
        let body = match self.read_body(response).await {
            Ok(body) => body,
            Err(err) => return err,
        };
        if let Ok(problem) = serde_json::from_str::<Problem>(&body) {
            return ClientError::Problem {
                problem: Box::new(problem),
                body,
            };
        }
        tracing::debug!(%status, path, body, "unreadable failure");
        ClientError::Unreadable {
            status,
            path,
            body,
            source: None,
        }
    }

    /// The body as text. A connection that breaks or times out halfway is the server being out of reach, like one
    /// that never connects.
    async fn read_body(&self, response: Response) -> Result<String, ClientError> {
        response.text().await.map_err(|source| ClientError::Unreachable {
            server: self.server.to_string(),
            source,
        })
    }

    fn api_url(&self, path: &[&str]) -> Url {
        let mut full = vec!["api", "v1"];
        full.extend_from_slice(path);
        self.url_of(&full)
    }

    /// The server's URL with `segments` added to its path, each escaped as needed.
    fn url_of(&self, segments: &[&str]) -> Url {
        let mut url = self.server.clone();
        if let Ok(mut path) = url.path_segments_mut() {
            path.pop_if_empty().extend(segments);
        }
        url
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use googletest::prelude::*;

    use super::*;
    use crate::CliError;

    /// The server's refusal with `status` and `code`.
    pub(crate) fn problem(status: u16, code: &str) -> ClientError {
        ClientError::Problem {
            problem: Box::new(api_types::problem::Problem {
                code: code.to_owned(),
                title: "Refused".to_owned(),
                status,
                field: None,
                hint: None,
                item_key: None,
                highest: None,
                merge_reach: None,
                descendants: None,
                request_id: None,
            }),
            body: String::new(),
        }
    }

    /// The failure of a command whose request was refused with `status`.
    pub(crate) fn refused(status: u16) -> CliError {
        CliError::Client(problem(status, "some_code"))
    }

    /// The failure of a command whose server is out of reach.
    pub(crate) fn unreachable_error() -> CliError {
        // The cheapest `reqwest::Error` to make: a request to an address that isn't one.
        let source = reqwest::Client::new().get("not a url").build().map(|_| ()).unwrap_err();
        CliError::Client(ClientError::Unreachable {
            server: "http://127.0.0.1:1".to_owned(),
            source,
        })
    }

    #[gtest]
    fn a_server_on_this_machine_is_reached_without_a_proxy() -> googletest::Result<()> {
        for local in [
            "http://127.0.0.1:8080",
            "http://localhost:8080",
            "http://[::1]:8080",
            "https://localhost",
        ] {
            expect_that!(uses_proxy(&Url::parse(local)?), eq(false), "{local}");
        }
        expect_that!(uses_proxy(&Url::parse("https://upheap.example.test")?), eq(true));
        Ok(())
    }
}
