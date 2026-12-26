//! What the commands ask the running server: `url` and `open` a link to a page of the web app, signed in, and `status`
//! how many things wait for the owner.

use crate::sign_in::{ASK_PATH, Ask, Made, SPEND_PATH};
use crate::{Failure, config, secret};
use api_types::waiting::WaitingDto;
use clap::Args;
use grove_pages::app_path::AppPath;
use reqwest::{Method, RequestBuilder};
use serde::de::DeserializeOwned;
use std::time::Duration;

/// Longer than the server gives any request, so a server that is only slow answers for itself.
const PATIENCE: Duration = Duration::from_secs(35);

/// Which page of the web app.
#[derive(Debug, Args)]
pub struct Page {
    /// The page's path, such as `/waiting`. Without it, the first page.
    #[arg(long, default_value = "/")]
    path: AppPath,
}

/// The server the configuration names, asked with the owner's token.
struct Server {
    base: String,
    token: String,
}

impl Server {
    fn find() -> Result<Server, Failure> {
        let home = std::env::home_dir().unwrap_or_default();
        let path = config::path(&home);
        let served = config::read_served(&config::read(&path)?, &path, &home)?;
        let token = secret::token()?
            .ok_or_else(|| Failure::Said("There is no token in the Keychain. Run grove upheap setup.".to_owned()))?;
        Ok(Server {
            base: format!("http://127.0.0.1:{}", served.port),
            token,
        })
    }

    async fn ask<T: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        with: impl FnOnce(RequestBuilder) -> RequestBuilder,
    ) -> Result<T, Failure> {
        let base = &self.base;
        let request = reqwest::Client::new()
            .request(method, format!("{base}{path}"))
            .bearer_auth(&self.token)
            .timeout(PATIENCE);
        let response = with(request).send().await.map_err(|error| {
            if error.is_connect() || error.is_timeout() {
                Failure::Said(format!(
                    "nothing answers at {base}/. Turn the service on with grove serve on, or run grove upheap serve."
                ))
            } else {
                Failure::Http(error)
            }
        })?;
        if !response.status().is_success() {
            return Err(Failure::Said(format!(
                "the server at {base} answered {}. Run grove serve stop and grove serve start.",
                response.status()
            )));
        }
        Ok(response.json().await?)
    }

    /// A link that opens `page` signed in, once, within a minute.
    async fn link(&self, page: &Page) -> Result<String, Failure> {
        let ask = Ask {
            path: Some(page.path.to_string()),
        };
        let made: Made = self.ask(Method::POST, ASK_PATH, |request| request.json(&ask)).await?;
        Ok(format!("{}{SPEND_PATH}?code={}", self.base, made.code))
    }
}

pub async fn url(page: &Page) -> Result<(), Failure> {
    println!("{}", Server::find()?.link(page).await?);
    Ok(())
}

pub async fn open(page: &Page) -> Result<(), Failure> {
    let server = Server::find()?;
    let link = server.link(page).await?;
    webbrowser::open(&link).map_err(|source| Failure::Program {
        program: "the browser".to_owned(),
        source,
    })?;
    // Not the link, which is spent.
    println!("Opened {}{} in the browser.", server.base, page.path);
    Ok(())
}

/// Prints what the web app's Waiting for me counts: open questions, reviews among them, agents that are stuck and
/// blockers that are gone. And the graph, for who may not know of every one.
pub async fn status() -> Result<(), Failure> {
    let waiting: WaitingDto = Server::find()?
        .ask(Method::GET, "/api/v1/me/waiting", |request| request)
        .await?;
    let home = std::env::home_dir().unwrap_or_default();
    let path = config::path(&home);
    let graph = config::read_served(&config::read(&path)?, &path, &home)?.graph;
    let line = match waiting.count {
        0 => "Nothing waits for you".to_owned(),
        1 => "1 waits for you".to_owned(),
        n => format!("{n} wait for you"),
    };
    println!(
        "{}",
        serde_json::json!({"attention": waiting.count, "line": line, "graph": graph})
    );
    Ok(())
}
