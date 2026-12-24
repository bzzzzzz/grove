//! Run tokens: the secret a claim gives a run, so that a request with it is always a request in that run.
//!
//! A run token is `uph_` and a random 256-bit value, made as personal tokens are. The service keeps only its SHA-256,
//! in memory: a restart ends every token, which only matters to a run in flight across a restart of the server, and
//! that run's next call is refused as unauthenticated. Nothing about a token is in the database or the graph.
//!
//! A token is live while its run is: not ended and not lapsed. Once the run has ended it stays live only for the
//! run's review, from when it starts until it finishes or its grant lapses (`Run::check_review_grant`); a request
//! with it in that time is the run's, which is over, unless it carries `Upheap-Review`. A refused token is dropped.

use domain::RunId;
use domain::personal_token::PERSONAL_TOKEN_PREFIX;

use crate::auth::{TokenSecret, random_token, sha256_hex};
use crate::{Principal, ServiceError, Services};

impl Services {
    /// Makes the token of the run `run_id` and keeps it until the run's end (see the module). The only copy of the
    /// secret is the one returned.
    pub(crate) fn issue_run_token(&self, run_id: RunId) -> TokenSecret {
        let secret = TokenSecret::from_client(format!("{PERSONAL_TOKEN_PREFIX}{}", random_token()));
        self.run_tokens
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(sha256_hex(secret.expose()), run_id);
        secret
    }

    /// Whether `secret` is a run token this server has made and not dropped, without checking that its run is live.
    #[must_use]
    pub fn is_run_token(&self, secret: &TokenSecret) -> bool {
        self.run_tokens
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .contains_key(&sha256_hex(secret.expose()))
    }

    /// Resolves a run token to the run's person, with the run in [`Principal::run`]. Fails with
    /// [`ServiceError::Unauthenticated`] for a token this server doesn't know or whose run no longer lets it in (the
    /// token is then dropped).
    pub async fn authenticate_run_token(&self, secret: &TokenSecret) -> Result<Principal, ServiceError> {
        let hash = sha256_hex(secret.expose());
        let run_id = self
            .run_tokens
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(&hash)
            .copied()
            .ok_or(ServiceError::Unauthenticated)?;
        let now = self.now();
        let found = store::runs::find_run(&self.db, run_id).await?;
        // Between the run's end and its review's start the token is refused but kept, for the review.
        let (live, keep) = match &found {
            None => (false, false),
            Some(run) if run.ended.is_none() => (!run.is_lapsed(now), !run.is_lapsed(now)),
            Some(run) => (
                run.check_review_grant(now).is_ok(),
                run.check_review_grant(now).is_ok() || run.check_review_start(now).is_ok(),
            ),
        };
        if !keep {
            self.run_tokens
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .remove(&hash);
        }
        let run = found.filter(|_| live).ok_or(ServiceError::Unauthenticated)?;
        Ok(Principal {
            user_id: run.user_id,
            run: Some(run_id),
            review: None,
        })
    }
}
