//! The tokens of the workers that are let in and of the runs going on, kept over a restart: a worker runs for weeks, and
//! an update of Grove mustn't end what it does. Only their hashes are in the file, which only the owner can read.

use axum::extract::{Request, State};
use axum::http::Method;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use domain::worker::{SignedOutOf, WorkerEnd};
use domain::{AgentId, HeapId, RunId, Timestamp, UserId};
use serde::{Deserialize, Serialize};
use service::Services;
use service::workers::{RunToken, Tokens, Worker};
use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use uuid::Uuid;

/// How often they are kept when nothing changes, for when each worker was last heard from. It is also how the service
/// tells that this computer was asleep, so it has to be well below half an hour.
const EVERY: Duration = Duration::from_secs(10 * 60);

#[derive(Serialize, Deserialize)]
struct File {
    kept_at: i64,
    workers: Vec<KeptWorker>,
    runs: Vec<KeptRun>,
}

#[derive(Serialize, Deserialize)]
struct KeptWorker {
    id: Uuid,
    agent_id: Uuid,
    name: String,
    hash: String,
    made_at: i64,
    heard_at: i64,
    /// None for one that ends when it isn't heard from.
    ends_at: Option<i64>,
    device: Option<String>,
    version: Option<String>,
    signed_out_of: Vec<String>,
}

#[derive(Serialize, Deserialize)]
struct KeptRun {
    hash: String,
    run_id: Uuid,
    worker: Option<Uuid>,
    /// The hash of each heap's context that the run was given.
    #[serde(default)]
    saw: HashMap<Uuid, String>,
}

pub struct KeptWorkers {
    file: PathBuf,
    services: Services,
    /// The number of changes that the file holds. Held while it is written, so an older list never replaces a newer one.
    kept: tokio::sync::Mutex<u64>,
}

#[derive(Debug, thiserror::Error)]
pub enum KeptError {
    #[error("the file of the workers: {0}")]
    File(#[from] io::Error),
    #[error(transparent)]
    Service(#[from] service::ServiceError),
}

impl KeptWorkers {
    /// Gives the service the tokens of the file.
    pub fn load(home: &Path, services: Services, owner: UserId) -> Result<KeptWorkers, KeptError> {
        let file = home.join(".local/state/typed-graph/upheap-workers.json");
        match std::fs::read(&file) {
            Ok(text) => {
                let kept: File = serde_json::from_slice(&text).map_err(io::Error::from)?;
                let (tokens, kept_at) = read(kept, owner).ok_or(io::Error::from(io::ErrorKind::InvalidData))?;
                services.restore_tokens(tokens, kept_at);
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
        Ok(KeptWorkers {
            file,
            kept: tokio::sync::Mutex::new(services.token_changes()),
            services,
        })
    }

    async fn save(&self) -> Result<(), KeptError> {
        let mut kept = self.kept.lock().await;
        let changes = self.services.token_changes();
        let (tokens, kept_at) = self.services.kept_tokens().await?;
        let text = serde_json::to_vec(&write(tokens, kept_at)).map_err(io::Error::from)?;
        grove_person::write_whole(&self.file, &text)?;
        *kept = changes;
        Ok(())
    }

    async fn has_changed(&self) -> bool {
        *self.kept.lock().await != self.services.token_changes()
    }
}

fn read(kept: File, owner: UserId) -> Option<(Tokens, Timestamp)> {
    let time = Timestamp::from_millis;
    let workers = kept.workers.into_iter().map(|one| {
        Some(Worker {
            id: one.id,
            user_id: owner,
            agent_id: AgentId::from_uuid(one.agent_id),
            name: one.name,
            token_hash: one.hash,
            made_at: time(one.made_at)?,
            heard_at: time(one.heard_at)?,
            end: match one.ends_at {
                Some(end) => WorkerEnd::At(time(end)?),
                None => WorkerEnd::WhenIdle,
            },
            device: one.device,
            version: one.version,
            signed_out_of: one
                .signed_out_of
                .iter()
                .filter_map(|of| SignedOutOf::from_code(of))
                .collect(),
        })
    });
    let runs = kept.runs.into_iter().map(|one| RunToken {
        token_hash: one.hash,
        run_id: RunId::from_uuid(one.run_id),
        worker: one.worker,
        saw: one
            .saw
            .into_iter()
            .map(|(heap, hash)| (HeapId::from_uuid(heap), hash))
            .collect(),
    });
    let tokens = Tokens {
        workers: workers.collect::<Option<_>>()?,
        runs: runs.collect(),
    };
    Some((tokens, time(kept.kept_at)?))
}

fn write(tokens: Tokens, kept_at: Timestamp) -> File {
    let workers = tokens.workers.into_iter().map(|one| KeptWorker {
        id: one.id,
        agent_id: *one.agent_id.as_uuid(),
        name: one.name,
        hash: one.token_hash,
        made_at: one.made_at.as_millis(),
        heard_at: one.heard_at.as_millis(),
        ends_at: match one.end {
            WorkerEnd::At(end) => Some(end.as_millis()),
            WorkerEnd::WhenIdle => None,
        },
        device: one.device,
        version: one.version,
        signed_out_of: one.signed_out_of.iter().map(|of| of.code().to_owned()).collect(),
    });
    let runs = tokens.runs.into_iter().map(|one| KeptRun {
        hash: one.token_hash,
        run_id: *one.run_id.as_uuid(),
        worker: one.worker,
        saw: one
            .saw
            .into_iter()
            .map(|(heap, hash)| (*heap.as_uuid(), hash))
            .collect(),
    });
    File {
        kept_at: kept_at.as_millis(),
        workers: workers.collect(),
        runs: runs.collect(),
    }
}

/// After a request that made or ended a token, keeps those there are. When that fails for what changes something, the
/// answer says so: a worker would be out after a restart, or worse, one that was signed out back in.
pub async fn keep(State(workers): State<Arc<KeptWorkers>>, request: Request, next: Next) -> Response {
    let reads = matches!(*request.method(), Method::GET | Method::HEAD);
    let response = next.run(request).await;
    if workers.has_changed().await
        && let Err(error) = workers.save().await
    {
        tracing::error!(%error, "the workers' tokens can't be kept for the next start");
        if !reads && response.status().is_success() {
            return api::ApiError::Internal("the workers' tokens can't be kept for the next start").into_response();
        }
    }
    response
}

pub async fn keep_now_and_then(workers: Arc<KeptWorkers>) {
    loop {
        tokio::time::sleep(EVERY).await;
        if let Err(error) = workers.save().await {
            tracing::error!(%error, "the workers' tokens can't be kept for the next start");
        }
    }
}
