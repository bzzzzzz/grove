//! The person's graphs that a worker's runs may read. The server at the person's computer that passes a worker on to
//! Upheap also answers for graphs (`grove share`), and lets a run in with its token, for as long as it goes on.

use reqwest::Url;
use serde::Deserialize;

use crate::agent::Tool;

/// On every answer of `grove share`, so that another server's isn't taken for its own.
const ANSWERS: &str = "grove-share";

/// The graphs that are open, one or more.
pub(super) struct OpenGraphs {
    pub names: Vec<String>,
    server: String,
    token: String,
}

impl OpenGraphs {
    /// Asks the server for them. `None` when there are none, when something else answers, such as Upheap itself, and
    /// when nothing does: a run does without them.
    pub(super) async fn read(http: &reqwest::Client, server: &Url, run_token: &str) -> Option<Self> {
        #[derive(Deserialize)]
        struct About {
            graphs: Vec<String>,
        }
        let server = server.as_str().trim_end_matches('/').to_owned();
        let asked = http.get(format!("{server}/v1/about")).bearer_auth(run_token).send();
        let answer = asked
            .await
            .inspect_err(|error| tracing::debug!(%error, "couldn't ask which graphs are open"))
            .ok()?;
        if !answer.status().is_success() || !answer.headers().contains_key(ANSWERS) {
            return None;
        }
        let about: About = answer.json().await.ok()?;
        (!about.graphs.is_empty()).then(|| Self {
            names: about.graphs,
            server,
            token: run_token.to_owned(),
        })
    }

    /// What has `grove` use these graphs, and no others.
    pub(super) fn env(&self) -> [(String, String); 2] {
        [
            ("GROVE_SERVER".to_owned(), self.server.clone()),
            ("GROVE_TOKEN".to_owned(), self.token.clone()),
        ]
    }
}

/// What lets the tool run `grove`, which the server holds to reading.
pub(super) fn allow_rules(tool: Tool) -> Vec<String> {
    let rules: &[&str] = match tool {
        Tool::Claude => &["Bash(grove graphs:*)", "Bash(grove guide:*)", "Bash(grove --graph:*)"],
        Tool::Copilot => &["shell(grove:*)"],
    };
    rules.iter().map(|rule| (*rule).to_owned()).collect()
}
