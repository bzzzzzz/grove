//! How `work run` becomes a worker: the loop on another machine, with a token of its own that does only what a loop
//! does. It shows a code, waits until the person lets it in with it, and holds the token it is given in memory: never in
//! a file, an argument or the environment of what it starts. A token made for the environment goes the same way, once no
//! other program can read it there.

use std::fmt::Write;
use std::sync::Mutex;
use std::time::Duration;

use api_types::workers::{
    SignedOutOfDto, WorkerAskedDto, WorkerDto, WorkerJoinDto, WorkerJoinWaitDto, WorkerJoinedDto, WorkerReportDto,
};
use domain::worker::WORKER_TOKEN_PREFIX;
use reqwest::Url;
use tokio::sync::mpsc::UnboundedReceiver;

use super::NamedHeap;
use super::run::is_unreachable;
use crate::agent::{Interrupt, Machine, SignIn, SignedIn, Tool};
use crate::client::{ApiClient, NO_QUERY};
use crate::commands::UsageError;
use crate::config::server_key;
use crate::lookup::HeapHandle;
use crate::output::Output;
use crate::{App, CliError};

/// How the loop signs in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SignsIn {
    /// As the person: with their personal token, or the local server's.
    AsThePerson,
    /// As a worker, with the token in `UPHEAP_TOKEN`.
    WithTheEnvironment,
    /// As a worker that the person lets in.
    ByCode,
}

impl SignsIn {
    pub(super) fn to(server: &Url, app: &App) -> Self {
        match &app.env.token {
            Some(token) if token.starts_with(WORKER_TOKEN_PREFIX) => Self::WithTheEnvironment,
            None if !app.has_credential_for(server) => Self::ByCode,
            _ => Self::AsThePerson,
        }
    }
}

/// The worker the loop runs as.
pub(super) struct Worker {
    pub name: String,
    pub heaps: Vec<NamedHeap>,
    /// Whether its token was in the environment: it then stays good when the loop stops.
    from_environment: bool,
    /// The sign-ins of the machine that are gone, as the server was last told.
    signed_out_of: Mutex<Vec<SignIn>>,
}

impl Worker {
    /// The sign-ins that are gone. None is claimed for until they are back.
    pub(super) fn signed_out_of(&self) -> Vec<SignIn> {
        super::run::lock(&self.signed_out_of).clone()
    }

    /// Whether the loop signs out when it stops.
    pub(super) fn leaves(&self) -> bool {
        !self.from_environment
    }
}

/// What the loop signs in with, and as.
pub(super) struct SigningIn<'a> {
    pub how: SignsIn,
    /// What the worker is called; `None` when the host's name can't be read.
    pub name: Option<String>,
    pub tool: Tool,
    pub server: &'a Url,
    pub app: &'a App,
    pub machine: &'a dyn Machine,
    /// How often to ask whether the person let it in.
    pub join_every: Duration,
    /// How long to wait before asking for a new code when the server can't give one.
    pub idle_wait: Duration,
}

impl SigningIn<'_> {
    /// Makes the loop a worker: checks the machine's sign-ins, then gets the token, by the code or from the
    /// environment. Everything it says goes to stderr. `None` when the person stopped it meanwhile.
    pub(super) async fn finish(
        &self,
        interrupts: &mut UnboundedReceiver<Interrupt>,
        out: &mut Output,
    ) -> Result<Option<Worker>, CliError> {
        let from_environment = self.how == SignsIn::WithTheEnvironment;
        if let Some(token) = self.app.env.token.as_deref().filter(|_| from_environment)
            && let Some(sight) = self.machine.token_in_sight(token)
        {
            return Err(CliError::TokenInSight(sight));
        }
        out.note(&check_sign_ins(self.machine, self.tool).await?)?;
        if !from_environment {
            let token = tokio::select! {
                token = self.join(out) => token?,
                // Nobody left to interrupt is no interruption.
                Some(_) = interrupts.recv() => return Ok(None),
            };
            self.app.sign_in_as_worker(token);
        }
        let client = self.app.connect_to(self.server.clone()).await?;
        let worker = client
            .get::<WorkerDto>(&["worker"], NO_QUERY)
            .await
            .map_err(|err| CliError::from(err).signed_out_worker())?
            .value;
        report(&client, &[]).await?;
        if let Some(name) = self
            .name
            .as_ref()
            .filter(|name| from_environment && **name != worker.name)
        {
            out.note(&format!(
                "The token in UPHEAP_TOKEN was made for {}, so this worker is that and not {name}.",
                worker.name
            ))?;
        }
        Ok(Some(Worker {
            name: worker.name,
            heaps: worker
                .heaps
                .into_iter()
                .map(|heap| NamedHeap {
                    handle: format!("{}/{}", heap.team_slug, heap.slug),
                    path: HeapHandle {
                        team: heap.team_slug,
                        heap: heap.slug,
                    },
                    name: heap.name,
                })
                .collect(),
            from_environment,
            signed_out_of: Mutex::new(Vec::new()),
        }))
    }

    /// Asks to be let in, says how, and waits for it: the worker's token. A code that lapses is followed by a new one.
    async fn join(&self, out: &mut Output) -> Result<String, CliError> {
        let name = self.name.clone().ok_or(UsageError::NoWorkerName)?;
        let client = self.app.connect_as_nobody(self.server.clone())?;
        let request = WorkerJoinDto {
            name,
            version: Some(grove_person::VERSION.to_owned()),
        };
        let mut asked_before = false;
        loop {
            let asked = match client.post::<WorkerAskedDto>(&["workers", "join"], &request).await {
                Ok(asked) => asked.value,
                // Home may be off by the time a code lapses, and five others may be asking.
                Err(err) => {
                    let err = CliError::from(err);
                    if !(asked_before && is_unreachable(&err)) {
                        return Err(err);
                    }
                    tokio::time::sleep(self.idle_wait).await;
                    continue;
                }
            };
            if asked_before {
                out.note("Nobody let this worker in with that code, so it is no longer good. Here is a new one.")?;
            }
            asked_before = true;
            for line in how_to_let_in(self.server, &asked.code) {
                out.note(&line)?;
            }
            if let Some(token) = wait_to_be_let_in(&client, asked.secret, self.join_every).await? {
                return Ok(token);
            }
        }
    }
}

/// Two ways to one page: a link where it can be copied or clicked, the code where it can't.
fn how_to_let_in(server: &Url, code: &str) -> [String; 2] {
    [
        format!(
            "To let this worker in, open  {}/let-in-worker#{code}",
            server_key(server)
        ),
        format!("or in Upheap open Agents, press Let a worker in, and type  {code}"),
    ]
}

/// The token once the person let the worker in, or `None` once its code is no longer good.
async fn wait_to_be_let_in(client: &ApiClient, secret: String, every: Duration) -> Result<Option<String>, CliError> {
    let wait = WorkerJoinWaitDto { secret };
    loop {
        tokio::time::sleep(every).await;
        match client
            .post::<WorkerJoinedDto>(&["workers", "join", "wait"], &wait)
            .await
        {
            Ok(joined) => {
                if let Some(token) = joined.value.token {
                    return Ok(Some(token));
                }
            }
            Err(err) if err.is_not_found() => return Ok(None),
            Err(err) => {
                let err = CliError::from(err);
                if !is_unreachable(&err) {
                    return Err(err);
                }
            }
        }
    }
}

/// `GitHub: signed in as ada.  Claude: signed in.`, or the error that says which sign-ins are missing.
async fn check_sign_ins(machine: &dyn Machine, tool: Tool) -> Result<String, CliError> {
    let mut said = String::new();
    let mut missing = Vec::new();
    for &sign_in in SignIn::needed_by(tool) {
        match machine.signed_in(sign_in).await {
            SignedIn::As(account) => {
                let gap = if said.is_empty() { "" } else { "  " };
                let who = account.map(|account| format!(" as {account}")).unwrap_or_default();
                // Writing to a string never fails.
                let _ = write!(said, "{gap}{}: signed in{who}.", sign_in.name());
            }
            SignedIn::No | SignedIn::NotInstalled => missing.push(sign_in),
        }
    }
    if missing.is_empty() {
        Ok(said)
    } else {
        Err(CliError::MachineSignedOut { missing })
    }
}

/// Looks at the machine's sign-ins again, and tells the server when they changed. Returns what to say of it.
pub(super) async fn look_at_sign_ins(
    worker: &Worker,
    tool: Tool,
    machine: &dyn Machine,
    client: &ApiClient,
) -> Result<Option<String>, CliError> {
    let mut gone = Vec::new();
    for &sign_in in SignIn::needed_by(tool) {
        if !matches!(machine.signed_in(sign_in).await, SignedIn::As(_)) {
            gone.push(sign_in);
        }
    }
    if gone == worker.signed_out_of() {
        return Ok(None);
    }
    // Kept first: nothing is claimed without the sign-ins, whether or not the server hears of it.
    *super::run::lock(&worker.signed_out_of) = gone.clone();
    report(client, &gone).await?;
    Ok(Some(if gone.is_empty() {
        "This machine is signed in again.".to_owned()
    } else {
        format!(
            "This machine is no longer signed in to {}. Taking no work until it is: run {}.",
            names(&gone, SignIn::name),
            names(&gone, |sign_in| sign_in.command())
        )
    }))
}

/// `GitHub and Claude`.
pub(crate) fn names(sign_ins: &[SignIn], of: impl Fn(SignIn) -> &'static str) -> String {
    let names: Vec<&str> = sign_ins.iter().map(|sign_in| of(*sign_in)).collect();
    names.join(" and ")
}

/// Tells the server the worker's version, and which sign-ins of its machine are gone.
async fn report(client: &ApiClient, gone: &[SignIn]) -> Result<(), CliError> {
    let report = WorkerReportDto {
        version: Some(grove_person::VERSION.to_owned()),
        signed_out_of: gone
            .iter()
            .map(|sign_in| match sign_in {
                SignIn::GitHub => SignedOutOfDto::GitHub,
                SignIn::Claude => SignedOutOfDto::Claude,
            })
            .collect(),
    };
    Ok(client.put_for_no_content(&["worker"], &report).await?)
}

/// Signs the worker out, as it stops.
pub(super) async fn leave(client: &ApiClient) -> Result<(), CliError> {
    Ok(client.delete_for_no_content(&["worker"]).await?)
}
