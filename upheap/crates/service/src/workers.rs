//! Workers let in by the person, and the tokens of runs.
//!
//! A worker is an agent loop on another machine. It shows a code ([`Services::ask_to_join`]), the person lets it in
//! ([`Services::let_worker_in`]), and it is given a token, once ([`Services::wait_to_join`]). Or the person makes a token
//! for its environment ([`Services::make_worker_token`]). Its name and heaps are those of the agent the token is for,
//! whatever a request says. The API lists what it may call (`api`'s `extract.rs`).
//!
//! A run token is the secret a claim gives a run, so that a request with it is always a request in that run. It is live
//! while its run is: not ended and not lapsed. Once the run has ended it stays live only for the run's review, from when
//! it starts until it finishes or its grant lapses (`Run::check_review_grant`); a request with it in that time is the
//! run's, which is over, unless it carries `Upheap-Review`. It ends with the worker that claimed the run.
//!
//! All of it is in memory, by the SHA-256 of each secret, and nothing is in the database or the graph. The server keeps
//! [`Tokens`] in a file of its own over a restart; who waits to be let in isn't kept.

use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, MutexGuard, PoisonError};

use domain::device_name::DeviceName;
use domain::heap::{Heap, within_reach};
use domain::personal_token::TokenExpiry;
use domain::run::Run;
use domain::team::Team;
use domain::worker::{
    CODE_GOOD_FOR, MAX_WAITING, RUN_TOKEN_PREFIX, SignedOutOf, WORKER_TOKEN_PREFIX, WorkerCode, WorkerEnd,
};
use domain::{AgentId, Duration, HeapId, RunId, TeamId, Timestamp, UserId, ValidationError};
use rand::RngCore;
use uuid::Uuid;

use crate::agent_heaps::working_set_of;
use crate::auth::{TokenSecret, random_token, sha256_hex};
use crate::sight::Sees;
use crate::{Principal, ServiceError, Services, commit};

/// A longer time between two looks at the clock means the computer slept or the server was off, and no worker could be
/// heard then.
const ASLEEP_AFTER: Duration = Duration::from_minutes(30);

/// How long a worker that was let in can fetch its token, again when an answer didn't reach it.
const TOKEN_WAITS_FOR: Duration = Duration::from_minutes(2);

/// A worker that was let in, or that has a token for its environment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Worker {
    pub id: Uuid,
    pub user_id: UserId,
    pub agent_id: AgentId,
    /// The agent's name.
    pub name: String,
    pub token_hash: String,
    pub made_at: Timestamp,
    /// The last request with its token, or when it was made.
    pub heard_at: Timestamp,
    pub end: WorkerEnd,
    /// The device of the person's that let it in, by the ID `grove share` gives it. `None` when it was let in on this
    /// computer. The worker is out once the device is.
    pub device: Option<String>,
    /// The version of `upheap` on its machine, as it says.
    pub version: Option<String>,
    /// The sign-ins of its machine that are gone.
    pub signed_out_of: Vec<SignedOutOf>,
}

/// A run's token.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunToken {
    pub token_hash: String,
    pub run_id: RunId,
    /// The worker that claimed the run, if one did.
    pub worker: Option<Uuid>,
    /// The hash of the context of each heap the run was given at the claim: what a change it suggests is made against.
    pub saw: HashMap<HeapId, String>,
}

/// What a server keeps over a restart.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tokens {
    pub workers: Vec<Worker>,
    pub runs: Vec<RunToken>,
}

/// A worker that asked to be let in.
struct Waiting {
    code: WorkerCode,
    secret_hash: String,
    name: DeviceName,
    version: Option<String>,
    asked_at: Timestamp,
    /// The token it gets when it asks the next time, and when it was let in.
    given: Option<(TokenSecret, Timestamp)>,
}

impl Waiting {
    fn ends_at(&self) -> Option<Timestamp> {
        match self.given {
            Some((_, let_in_at)) => let_in_at.checked_add(TOKEN_WAITS_FOR),
            None => self.asked_at.checked_add(CODE_GOOD_FOR),
        }
    }
}

#[derive(Default)]
struct State {
    workers: Vec<Worker>,
    runs: HashMap<String, RunToken>,
    waiting: Vec<Waiting>,
    /// When the clock was last looked at.
    seen_at: Option<Timestamp>,
    /// Goes up when a token is made or ends, which a restart mustn't undo.
    changes: u64,
}

impl State {
    /// Drops the workers for which `is_out` holds, with their runs' tokens.
    fn sign_out(&mut self, is_out: impl Fn(&Worker) -> bool) -> usize {
        let gone: HashSet<Uuid> = self
            .workers
            .iter()
            .filter(|one| is_out(one))
            .map(|one| one.id)
            .collect();
        if !gone.is_empty() {
            self.workers.retain(|one| !gone.contains(&one.id));
            self.runs
                .retain(|_, run| run.worker.is_none_or(|worker| !gone.contains(&worker)));
            self.changes += 1;
        }
        gone.len()
    }

    /// Moves on to `now`: the time this server was off or asleep isn't counted against a worker, and what has ended is
    /// dropped.
    fn move_on(&mut self, now: Timestamp) {
        if let Some(seen_at) = self.seen_at {
            let gap = now.since(seen_at);
            if gap > ASLEEP_AFTER {
                for worker in &mut self.workers {
                    worker.heard_at = worker.heard_at.checked_add(gap).map_or(now, |heard| heard.min(now));
                }
            }
        }
        self.seen_at = Some(now);
        self.sign_out(|worker| worker.end.has_come(worker.heard_at, now));
        self.waiting
            .retain(|waiting| waiting.ends_at().is_some_and(|end| end > now));
    }
}

/// The workers, those who ask to be let in, and the runs' tokens.
#[derive(Default)]
pub(crate) struct Workers(Mutex<State>);

impl Workers {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// What a worker that asked to be let in shows, and asks with.
#[derive(Debug)]
pub struct Asked {
    pub code: WorkerCode,
    pub secret: TokenSecret,
    pub ends_at: Timestamp,
}

/// Where a worker that asked stands.
#[derive(Debug)]
pub enum Joining {
    Waiting,
    /// It was let in.
    LetIn(TokenSecret),
}

/// The heaps a worker takes work from, and whether its runs may read the whole list.
#[derive(Debug)]
pub struct WorkerHeaps {
    /// By name.
    pub heaps: Vec<(Heap, Team)>,
    pub reaches_everything: bool,
}

/// What the person is shown of a worker before letting it in.
#[derive(Debug)]
pub struct WaitingWorker {
    pub name: String,
    pub asked_at: Timestamp,
    pub heaps: WorkerHeaps,
    /// Whether one of that name is let in, and is signed out by this.
    pub replaces: bool,
}

/// A token made for a worker's environment, with the only copy of its secret.
#[derive(Debug)]
pub struct MadeWorkerToken {
    pub worker: Worker,
    pub secret: TokenSecret,
}

impl Principal {
    /// The agent of the worker whose own token the request came with.
    pub(crate) const fn worker(self) -> Option<AgentId> {
        match self.sees {
            Sees::Agent(agent_id) => Some(agent_id),
            Sees::Everything | Sees::Run(_) => None,
        }
    }
}

/// Whether the token of `run` works: while the run is live, and in its review.
fn lets_in(run: &Run, now: Timestamp) -> bool {
    if run.ended.is_none() {
        !run.is_lapsed(now)
    } else {
        run.check_review_grant(now).is_ok()
    }
}

/// Whether the token of `run` works, or may again: between the run's end and its review's start it is refused but kept.
fn keeps_token(run: &Run, now: Timestamp) -> bool {
    lets_in(run, now) || run.ended.is_some() && run.check_review_start(now).is_ok()
}

impl Services {
    /// Has a worker called `name` wait to be let in. At most [`MAX_WAITING`] do at a time; one more gets
    /// [`ServiceError::Busy`].
    pub fn ask_to_join(&self, name: DeviceName, version: Option<String>) -> Result<Asked, ServiceError> {
        let now = self.now();
        let ends_at = now
            .checked_add(CODE_GOOD_FOR)
            .ok_or(ServiceError::Invalid(ValidationError::TimestampOutOfRange))?;
        let mut state = self.workers.lock();
        state.move_on(now);
        if state.waiting.iter().filter(|one| one.given.is_none()).count() >= MAX_WAITING {
            return Err(ServiceError::Busy {
                retry_after: Duration::from_minutes(1),
            });
        }
        let code = loop {
            let mut bytes = [0u8; 8];
            rand::rng().fill_bytes(&mut bytes);
            let code = WorkerCode::from_random(bytes);
            if state.waiting.iter().all(|waiting| waiting.code != code) {
                break code;
            }
        };
        let secret = TokenSecret::from_client(random_token());
        state.waiting.push(Waiting {
            code: code.clone(),
            secret_hash: sha256_hex(secret.expose()),
            name,
            version,
            asked_at: now,
            given: None,
        });
        Ok(Asked { code, secret, ends_at })
    }

    /// Where the worker that got `secret` stands. [`ServiceError::NotFound`] once its code is too old, or some
    /// minutes after it was let in: until then it gets its token each time it asks, as an answer may not reach it.
    pub fn wait_to_join(&self, secret: &TokenSecret) -> Result<Joining, ServiceError> {
        let hash = sha256_hex(secret.expose());
        let mut state = self.workers.lock();
        state.move_on(self.now());
        let waiting = state
            .waiting
            .iter()
            .find(|waiting| waiting.secret_hash == hash)
            .ok_or(ServiceError::NotFound)?;
        Ok(match &waiting.given {
            Some((token, _)) => Joining::LetIn(token.clone()),
            None => Joining::Waiting,
        })
    }

    /// The name of the worker that shows `code` and wasn't let in yet, and since when it asks.
    fn waiting_name(&self, code: &WorkerCode) -> Result<(DeviceName, Timestamp), ServiceError> {
        let mut state = self.workers.lock();
        state.move_on(self.now());
        state
            .waiting
            .iter()
            .find(|waiting| waiting.code == *code && waiting.given.is_none())
            .map(|waiting| (waiting.name.clone(), waiting.asked_at))
            .ok_or(ServiceError::NotFound)
    }

    /// The worker that shows `code`, as the person is asked about it.
    pub async fn show_waiting_worker(
        &self,
        principal: Principal,
        code: &WorkerCode,
    ) -> Result<WaitingWorker, ServiceError> {
        let (name, asked_at) = self.waiting_name(code)?;
        let agent_id = store::agents::find_agent_by_name(&self.db, principal.user_id, name.as_str()).await?;
        let heaps = self.worker_heaps(principal.user_id, agent_id).await?;
        let replaces =
            agent_id.is_some_and(|id| self.workers.lock().workers.iter().any(|worker| worker.agent_id == id));
        Ok(WaitingWorker {
            name: name.as_str().to_owned(),
            asked_at,
            heaps,
            replaces,
        })
    }

    /// Lets in the worker that shows `code`, as the caller's agent of its name, which this makes when there is none. A
    /// worker that has the name is signed out. `device` is the person's device this is done on, when it isn't this
    /// computer.
    pub async fn let_worker_in(
        &self,
        principal: Principal,
        code: &WorkerCode,
        device: Option<String>,
    ) -> Result<Worker, ServiceError> {
        let (name, _) = self.waiting_name(code)?;
        let agent_id = self.worker_agent(principal, &name).await?;
        let now = self.now();
        let mut state = self.workers.lock();
        // It may have been let in, or its code have lapsed, while the agent was made.
        let waiting = state
            .waiting
            .iter_mut()
            .find(|waiting| waiting.code == *code && waiting.given.is_none())
            .ok_or(ServiceError::NotFound)?;
        let secret = TokenSecret::from_client(format!("{WORKER_TOKEN_PREFIX}{}", random_token()));
        waiting.given = Some((secret.clone(), now));
        let worker = Worker {
            id: self.new_id(now),
            user_id: principal.user_id,
            agent_id,
            name: name.as_str().to_owned(),
            token_hash: sha256_hex(secret.expose()),
            made_at: now,
            heard_at: now,
            end: WorkerEnd::WhenIdle,
            device,
            version: waiting.version.clone(),
            signed_out_of: Vec::new(),
        };
        state.sign_out(|other| other.agent_id == agent_id);
        state.workers.push(worker.clone());
        state.changes += 1;
        tracing::info!(user_id = %principal.user_id, %agent_id, "worker let in");
        Ok(worker)
    }

    /// Makes a token for the environment of a worker called `name`, good for `expiry`, which has to end. A worker that
    /// has the name is signed out.
    pub async fn make_worker_token(
        &self,
        principal: Principal,
        name: &DeviceName,
        expiry: TokenExpiry,
    ) -> Result<MadeWorkerToken, ServiceError> {
        let now = self.now();
        let end = expiry
            .duration()
            .and_then(|lifetime| now.checked_add(lifetime))
            .ok_or(ServiceError::Invalid(ValidationError::TimestampOutOfRange))?;
        let agent_id = self.worker_agent(principal, name).await?;
        let secret = TokenSecret::from_client(format!("{WORKER_TOKEN_PREFIX}{}", random_token()));
        let worker = Worker {
            id: self.new_id(now),
            user_id: principal.user_id,
            agent_id,
            name: name.as_str().to_owned(),
            token_hash: sha256_hex(secret.expose()),
            made_at: now,
            heard_at: now,
            end: WorkerEnd::At(end),
            device: None,
            version: None,
            signed_out_of: Vec::new(),
        };
        let mut state = self.workers.lock();
        state.move_on(now);
        state.sign_out(|other| other.agent_id == agent_id);
        state.workers.push(worker.clone());
        state.changes += 1;
        tracing::info!(user_id = %principal.user_id, %agent_id, "worker token made");
        Ok(MadeWorkerToken { worker, secret })
    }

    async fn worker_agent(&self, principal: Principal, name: &DeviceName) -> Result<AgentId, ServiceError> {
        let txn = self.begin().await?;
        let agent_id = self
            .find_or_insert_agent_within_cap(&txn, principal.user_id, name, self.now())
            .await?;
        commit(txn).await?;
        Ok(agent_id)
    }

    /// The caller's workers that are let in, by the ID of their agent.
    pub fn list_workers(&self, principal: Principal) -> HashMap<AgentId, Worker> {
        let mut state = self.workers.lock();
        state.move_on(self.now());
        let own = state
            .workers
            .iter()
            .filter(|worker| worker.user_id == principal.user_id);
        own.map(|worker| (worker.agent_id, worker.clone())).collect()
    }

    /// Signs out the caller's worker called `name`: its token and those of its runs stop working at once. Succeeds when
    /// none of that name is let in.
    pub fn sign_worker_out(&self, principal: Principal, name: &str) {
        let count = self
            .workers
            .lock()
            .sign_out(|worker| worker.user_id == principal.user_id && worker.name == name);
        if count > 0 {
            tracing::info!(user_id = %principal.user_id, "worker signed out");
        }
    }

    /// Signs out the worker of the agent, which was removed.
    pub(crate) fn sign_out_agent(&self, agent_id: AgentId) {
        self.workers.lock().sign_out(|worker| worker.agent_id == agent_id);
    }

    /// The worker whose token the caller came with, for what only a worker asks.
    pub fn own_worker(&self, principal: Principal) -> Result<Worker, ServiceError> {
        let agent_id = principal.worker().ok_or(ServiceError::NotFound)?;
        let state = self.workers.lock();
        let found = state.workers.iter().find(|worker| worker.agent_id == agent_id);
        found.cloned().ok_or(ServiceError::Unauthenticated)
    }

    /// The heaps the caller's worker takes work from.
    pub async fn own_worker_heaps(&self, principal: Principal) -> Result<WorkerHeaps, ServiceError> {
        let agent_id = principal.worker().ok_or(ServiceError::NotFound)?;
        self.worker_heaps(principal.user_id, Some(agent_id)).await
    }

    /// Keeps what a worker says of its machine: its version, and the sign-ins that are gone.
    pub fn report_worker(
        &self,
        principal: Principal,
        version: Option<String>,
        signed_out_of: Vec<SignedOutOf>,
    ) -> Result<(), ServiceError> {
        let agent_id = principal.worker().ok_or(ServiceError::NotFound)?;
        let mut state = self.workers.lock();
        let worker = state
            .workers
            .iter_mut()
            .find(|worker| worker.agent_id == agent_id)
            .ok_or(ServiceError::Unauthenticated)?;
        worker.version = version;
        worker.signed_out_of = signed_out_of;
        Ok(())
    }

    /// The heaps an agent takes work from, by name. A name nobody has yet gets the default set.
    async fn worker_heaps(&self, user_id: UserId, agent_id: Option<AgentId>) -> Result<WorkerHeaps, ServiceError> {
        let mut heaps = working_set_of(&self.db, user_id, agent_id).await?;
        heaps.sort_by(|a, b| (a.name.as_str(), a.id).cmp(&(b.name.as_str(), b.id)));
        let teams: HashMap<TeamId, Team> = store::teams::list_teams_for_user(&self.db, user_id)
            .await?
            .into_iter()
            .map(|team| (team.id, team))
            .collect();
        let team_ids: Vec<TeamId> = teams.keys().copied().collect();
        let all = store::heaps::list_heaps_for_teams(&self.db, &team_ids).await?;
        let mut reached: HashSet<HeapId> = HashSet::new();
        for heap in &heaps {
            let of_team: Vec<Heap> = all.iter().filter(|one| one.team_id == heap.team_id).cloned().collect();
            reached.extend(within_reach(heap.id, &of_team));
        }
        let reaches_everything = !heaps.is_empty() && all.iter().all(|heap| reached.contains(&heap.id));
        let heaps = heaps
            .into_iter()
            .filter_map(|heap| teams.get(&heap.team_id).cloned().map(|team| (heap, team)))
            .collect();
        Ok(WorkerHeaps {
            heaps,
            reaches_everything,
        })
    }

    /// Resolves a worker's token to its person, limited to what the worker sees, and records that it was heard from.
    /// Fails with [`ServiceError::Unauthenticated`] when it was signed out, its time is over or its agent was removed.
    pub async fn authenticate_worker_token(&self, secret: &TokenSecret) -> Result<Principal, ServiceError> {
        let hash = sha256_hex(secret.expose());
        let now = self.now();
        let (user_id, agent_id) = {
            let mut state = self.workers.lock();
            state.move_on(now);
            let worker = state
                .workers
                .iter_mut()
                .find(|worker| worker.token_hash == hash)
                .ok_or(ServiceError::Unauthenticated)?;
            worker.heard_at = now;
            (worker.user_id, worker.agent_id)
        };
        // One removed in the graph, not through this server.
        if !store::agents::is_live(&self.db, agent_id).await? {
            return Err(ServiceError::Unauthenticated);
        }
        Ok(Principal {
            sees: Sees::Agent(agent_id),
            ..Principal::outside_run(user_id)
        })
    }

    /// Signs out the worker that holds `secret`, or whose run does, when it was let in on a device that isn't among
    /// `devices`, those the person still has. Returns whether it did.
    pub fn sign_out_without_device(&self, secret: &TokenSecret, devices: &[&str]) -> bool {
        let hash = sha256_hex(secret.expose());
        let mut state = self.workers.lock();
        let of_run = state.runs.get(&hash).and_then(|run| run.worker);
        state.sign_out(|worker| {
            (worker.token_hash == hash || Some(worker.id) == of_run)
                && worker
                    .device
                    .as_deref()
                    .is_some_and(|device| !devices.contains(&device))
        }) > 0
    }

    /// Makes the token of the run `run_id`, which the caller just claimed, and keeps it until the run's end. The only
    /// copy of the secret is the one returned.
    pub(crate) fn issue_run_token(
        &self,
        principal: Principal,
        run_id: RunId,
        saw: HashMap<HeapId, String>,
    ) -> Result<TokenSecret, ServiceError> {
        let secret = TokenSecret::from_client(format!("{RUN_TOKEN_PREFIX}{}", random_token()));
        let token_hash = sha256_hex(secret.expose());
        let mut state = self.workers.lock();
        let worker = match principal.worker() {
            None => None,
            // Signed out while it claimed.
            Some(agent_id) => Some(
                state
                    .workers
                    .iter()
                    .find(|worker| worker.agent_id == agent_id)
                    .ok_or(ServiceError::Unauthenticated)?
                    .id,
            ),
        };
        state.runs.insert(
            token_hash.clone(),
            RunToken {
                token_hash,
                run_id,
                worker,
                saw,
            },
        );
        state.changes += 1;
        Ok(secret)
    }

    /// The hash of the heap's context that the run was given, as long as its token is kept.
    pub(crate) fn context_hash_of_run(&self, run_id: RunId, heap_id: HeapId) -> Option<String> {
        let state = self.workers.lock();
        let token = state.runs.values().find(|token| token.run_id == run_id)?;
        token.saw.get(&heap_id).cloned()
    }

    /// Whether `secret` is a run token this server has made and not dropped, without checking that its run is live.
    #[must_use]
    pub fn is_run_token(&self, secret: &TokenSecret) -> bool {
        self.workers.lock().runs.contains_key(&sha256_hex(secret.expose()))
    }

    /// Resolves a run token to the run's person, with the run in [`Principal::run`]. A run that a worker claimed sees
    /// only what is in its reach. Fails with [`ServiceError::Unauthenticated`] for a token this server doesn't know or
    /// whose run no longer lets it in (the token is then dropped).
    pub async fn authenticate_run_token(&self, secret: &TokenSecret) -> Result<Principal, ServiceError> {
        let hash = sha256_hex(secret.expose());
        let now = self.now();
        let token = {
            let mut state = self.workers.lock();
            state.move_on(now);
            state.runs.get(&hash).cloned().ok_or(ServiceError::Unauthenticated)?
        };
        let found = store::runs::find_run(&self.db, token.run_id).await?;
        let lets_in = found.as_ref().is_some_and(|run| lets_in(run, now));
        if !found.as_ref().is_some_and(|run| keeps_token(run, now)) {
            let mut state = self.workers.lock();
            state.runs.remove(&hash);
            state.changes += 1;
        }
        let run = found.filter(|_| lets_in).ok_or(ServiceError::Unauthenticated)?;
        Ok(Principal {
            user_id: run.user_id,
            run: Some(run.id),
            review: None,
            sees: match token.worker {
                Some(_) => Sees::Run(run.id),
                None => Sees::Everything,
            },
        })
    }

    /// A number that differs once a token was made or ended, which a server has to keep before it answers.
    pub fn token_changes(&self) -> u64 {
        self.workers.lock().changes
    }

    /// The tokens to keep over a restart, and when that was, for [`Services::restore_tokens`]. A server also asks every
    /// few minutes: that is how the time it was asleep is told from a time when no worker was heard. Drops the tokens of
    /// runs that are over.
    pub async fn kept_tokens(&self) -> Result<(Tokens, Timestamp), ServiceError> {
        let now = self.now();
        let run_ids: Vec<RunId> = self.workers.lock().runs.values().map(|run| run.run_id).collect();
        let mut over = HashSet::new();
        for run_id in run_ids {
            let run = store::runs::find_run(&self.db, run_id).await?;
            if !run.is_some_and(|run| keeps_token(&run, now)) {
                over.insert(run_id);
            }
        }
        let mut state = self.workers.lock();
        state.move_on(now);
        state.runs.retain(|_, run| !over.contains(&run.run_id));
        let mut runs: Vec<RunToken> = state.runs.values().cloned().collect();
        runs.sort_by(|a, b| a.token_hash.cmp(&b.token_hash));
        let workers = state.workers.clone();
        Ok((Tokens { workers, runs }, now))
    }

    /// Takes back the tokens kept at `kept_at` by a server that has stopped since.
    pub fn restore_tokens(&self, tokens: Tokens, kept_at: Timestamp) {
        let mut state = self.workers.lock();
        state.workers = tokens.workers;
        state.runs = tokens
            .runs
            .into_iter()
            .map(|run| (run.token_hash.clone(), run))
            .collect();
        state.seen_at = Some(kept_at);
        state.move_on(self.now());
    }
}
