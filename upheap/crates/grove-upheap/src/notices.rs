//! Telling the owner, through `grove notify`, what their agents leave for them: a question or a review, a turn that is
//! stuck, and a run that failed.
//!
//! What waits is read before and after a request that an agent or its loop makes, from the source the web app's Waiting
//! for me and `grove upheap status` have. So what the owner does themself, and what an import brings, tells of nothing.
//! A notice that can't be sent is only missed: a request never waits for one, nor fails for it.

use axum::extract::Request;
use axum::http::header;
use domain::question::QuestionKind;
use domain::run::{RunEnd, STOPPED_BY_PERSON};
use domain::{HeapId, ItemId, RunId, UserId};
use serde_json::{Value, json};
use service::auth::TokenSecret;
use service::waiting::{WaitingRow, WaitingSubject};
use service::{Principal, Sees, ServiceError, Services};
use std::collections::HashSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;
use store::DatabaseConnection;

/// Where the loop that runs the agents claims, ends and wakes runs, with the owner's token.
const LOOP: &str = "/api/v1/work/";

pub struct Notices {
    services: Services,
    db: DatabaseConnection,
    owner: Principal,
    sender: Sender<Value>,
}

/// A request that an agent or its loop makes.
pub struct AgentsRequest {
    /// The run whose end it sends.
    finishes: Option<RunId>,
}

/// How things stood before an agent's request.
pub struct Before {
    waiting: HashSet<Waits>,
    /// The run that the request is to finish, when it hadn't ended.
    finishing: Option<RunId>,
}

/// One thing that waits: a question by its number, or without one the item's stuck turn.
type Waits = (ItemId, Option<u32>);

impl Notices {
    /// Sends through `grove`, one after another.
    pub fn new(services: Services, db: DatabaseConnection, owner: UserId, grove: PathBuf, graph: PathBuf) -> Notices {
        let (sender, notices) = channel();
        thread::spawn(move || send_each(&grove, &graph, &notices));
        Notices {
            services,
            db,
            owner: Principal {
                user_id: owner,
                run: None,
                review: None,
                sees: Sees::Everything,
            },
            sender,
        }
    }

    /// The request, when an agent or its loop makes it; `None` for the owner's own, which tells of nothing.
    pub fn agents(&self, request: &Request) -> Option<AgentsRequest> {
        self.is_agents(request).then(|| AgentsRequest {
            finishes: finished_run(request.uri().path()),
        })
    }

    /// How things stand before the request; `None` when that can't be read.
    pub async fn look(&self, request: AgentsRequest) -> Option<Before> {
        let before = async {
            Ok::<_, ServiceError>(Before {
                waiting: self.waiting().await?.iter().filter_map(waits).collect(),
                finishing: self.unended(request.finishes).await?,
            })
        };
        before.await.inspect_err(log).ok()
    }

    /// Tells of what has come to wait since, and of the run that failed.
    pub async fn tell(&self, before: Before) {
        match self.find_new(before).await {
            Ok(notices) => {
                for notice in notices {
                    // The thread lives as long as this.
                    let _ = self.sender.send(notice);
                }
            }
            Err(error) => log(&error),
        }
    }

    /// Whether an agent makes the request, in its run or that run's review, or the loop that runs it.
    fn is_agents(&self, request: &Request) -> bool {
        let headers = request.headers();
        let is_run_token = || {
            let given = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
            let (_, token) = given.split_once(' ')?;
            Some(
                self.services
                    .is_run_token(&TokenSecret::from_client(token.trim().to_owned())),
            )
        };
        headers.contains_key("upheap-run")
            || headers.contains_key("upheap-review")
            || request.uri().path().starts_with(LOOP)
            || is_run_token().unwrap_or(false)
    }

    async fn waiting(&self) -> Result<Vec<WaitingRow>, ServiceError> {
        Ok(self.services.list_waiting(self.owner).await?.rows)
    }

    /// The run, unless it has ended.
    async fn unended(&self, run: Option<RunId>) -> Result<Option<RunId>, ServiceError> {
        let Some(id) = run else { return Ok(None) };
        let run = store::runs::find_run(&self.db, id).await?;
        Ok(run.filter(|run| run.ended.is_none()).map(|run| run.id))
    }

    async fn find_new(&self, before: Before) -> Result<Vec<Value>, ServiceError> {
        let mut notices = Vec::new();
        let mut stuck = HashSet::new();
        for row in self.waiting().await? {
            let Some(waits) = waits(&row).filter(|waits| !before.waiting.contains(waits)) else {
                continue;
            };
            let wanted = match &row.subject {
                WaitingSubject::Question(view) => {
                    let text = view.question.text.as_str();
                    match view.question.kind {
                        QuestionKind::Question => format!("Asks: {text}"),
                        QuestionKind::Request => format!("Asks you to do this: {text}"),
                        QuestionKind::Review | QuestionKind::DocumentReview => format!("Ready for your review: {text}"),
                        QuestionKind::DoneProposal => format!("Proposes to close it: {text}"),
                    }
                }
                WaitingSubject::Stuck(view) => {
                    if view.reason.as_deref() == Some(STOPPED_BY_PERSON) {
                        continue;
                    }
                    stuck.insert(waits.0);
                    let what = format!("Its agent failed {} times in a row", view.failed_runs);
                    with_reason(&what, view.reason.as_deref())
                }
                WaitingSubject::BlockerGone(_) => continue,
            };
            notices.push(notice(
                row.item.title.as_str(),
                &wanted,
                row.team.slug.as_str(),
                row.heap.slug.as_str(),
                &row.item.key.to_string(),
            ));
        }
        if let Some(id) = before.finishing {
            notices.extend(self.find_failure(id, &stuck).await?);
        }
        Ok(notices)
    }

    /// The notice of the run, when it failed, the owner didn't stop it, and its item isn't told of as stuck.
    async fn find_failure(&self, id: RunId, stuck: &HashSet<ItemId>) -> Result<Option<Value>, ServiceError> {
        let Some(run) = store::runs::find_run(&self.db, id).await? else {
            return Ok(None);
        };
        let failed = run.ended.filter(|ended| ended.end == RunEnd::Failed);
        let Some(reason) = failed.map(|ended| ended.failure) else {
            return Ok(None);
        };
        if reason.as_deref() == Some(STOPPED_BY_PERSON) || stuck.contains(&run.item_id) {
            return Ok(None);
        }
        let Some(item) = store::items::find_item(&self.db, run.item_id).await? else {
            return Ok(None);
        };
        let Some((team, heap)) = self.find_place(item.heap_id).await? else {
            return Ok(None);
        };
        Ok(Some(notice(
            item.title.as_str(),
            &with_reason("Its agent's run failed", reason.as_deref()),
            &team,
            &heap,
            &item.key.to_string(),
        )))
    }

    /// The handles of the heap's team and of the heap.
    async fn find_place(&self, heap: HeapId) -> Result<Option<(String, String)>, ServiceError> {
        let Some(heap) = store::heaps::find_heap(&self.db, heap).await? else {
            return Ok(None);
        };
        let team = store::teams::find_team(&self.db, heap.team_id).await?;
        Ok(team.map(|team| (team.slug.to_string(), heap.slug.to_string())))
    }
}

fn waits(row: &WaitingRow) -> Option<Waits> {
    match &row.subject {
        WaitingSubject::Question(view) => Some((row.item.id, Some(view.question.number.get()))),
        WaitingSubject::Stuck(_) => Some((row.item.id, None)),
        WaitingSubject::BlockerGone(_) => None,
    }
}

fn with_reason(what: &str, reason: Option<&str>) -> String {
    reason.map_or_else(|| what.to_owned(), |reason| format!("{what}: {reason}"))
}

fn notice(title: &str, wanted: &str, team: &str, heap: &str, key: &str) -> Value {
    json!({
        "title": title,
        "body": wanted,
        "open": format!("/teams/{team}/heaps/{heap}/items/{key}"),
        "key": key,
    })
}

/// The run that a request to this path finishes.
fn finished_run(path: &str) -> Option<RunId> {
    let id = path
        .strip_prefix(LOOP)?
        .strip_prefix("runs/")?
        .strip_suffix("/finish")?;
    id.parse().ok().map(RunId::from_uuid)
}

/// Only the kind of failure: other errors of the service can quote what they are about.
fn log(error: &ServiceError) {
    let kind = match error {
        ServiceError::Store(error) => error.to_string(),
        _ => "the service refused".to_owned(),
    };
    tracing::warn!(error = %kind, "can't tell what waits for the owner, so no notice is sent");
}

fn send_each(grove: &Path, graph: &Path, notices: &Receiver<Value>) {
    for notice in notices {
        // What `grove` says isn't repeated.
        match send(grove, graph, &notice) {
            Ok(status) if status.success() => {}
            Ok(status) => tracing::warn!("a notice wasn't sent: grove notify failed ({status})"),
            Err(error) => tracing::warn!("a notice wasn't sent: {}", error.kind()),
        }
    }
}

fn send(grove: &Path, graph: &Path, notice: &Value) -> std::io::Result<std::process::ExitStatus> {
    let mut child = Command::new(grove)
        // Another computer is told only of the graphs it was given.
        .arg("--graph")
        .arg(graph)
        .arg("notify")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        // `grove` may refuse without reading it. Dropped here, which ends the input.
        let _ = stdin.write_all(notice.to_string().as_bytes());
    }
    child.wait()
}
