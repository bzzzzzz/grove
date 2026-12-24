//! The time a read may spend on diffs: history's page and a document's diff both make many word diffs, and one long
//! text with its words reordered can take seconds, so each diff gets a deadline and each read a budget, and the work runs
//! off the async workers.

use std::sync::Arc;
use std::time::{Duration, Instant};

use domain::text_diff::{WordDiff, diff_words};
use tokio::sync::Semaphore;

use crate::{ServiceError, Services};

/// How long one word diff may take. Most take well under a millisecond; a long text with its words reordered can take
/// seconds, so past this the change shows both versions in full, as it does when too little stayed the same.
const DIFF_DEADLINE: Duration = Duration::from_millis(20);

/// How long the diffs of one read may take together: its word diffs, and for a document the matching of its blocks. Past it, the read's later changes show both versions in
/// full, so a read of many costly edits costs this, not a deadline per edit.
pub(crate) const READ_DIFF_BUDGET: Duration = Duration::from_millis(500);

/// The time left for a read's diffs.
pub(crate) struct DiffBudget {
    ends: Instant,
}

impl DiffBudget {
    pub(crate) fn start() -> Self {
        Self {
            ends: Instant::now() + READ_DIFF_BUDGET,
        }
    }

    /// When the read's diffs must have finished.
    pub(crate) const fn ends(&self) -> Instant {
        self.ends
    }

    /// The word diff from `before` to `after`, or `None` when [`diff_words`] gives none, the read's budget is spent, or
    /// the diff doesn't finish by its deadline: one cut short would mark text as changed that wasn't.
    pub(crate) fn diff(&self, before: &str, after: &str) -> Option<WordDiff> {
        let now = Instant::now();
        if now >= self.ends {
            return None;
        }
        let deadline = (now + DIFF_DEADLINE).min(self.ends);
        diff_words(before, after, Some(deadline)).filter(|_| Instant::now() < deadline)
    }
}

/// How long a request waits for a permit. Well under the 30 s request timeout, and long enough to ride out a
/// burst.
const PERMIT_WAIT: Duration = Duration::from_secs(5);
/// What `Retry-After` says when no permit came: as long as the wait.
const PERMIT_RETRY_AFTER: domain::Duration = domain::Duration::from_millis(5_000);

impl Services {
    /// Runs CPU-heavy work off the async workers, one of at most `permits` at a time. Waits up
    /// to [`PERMIT_WAIT`] for its turn, and fails with [`ServiceError::Busy`] when it doesn't come.
    ///
    /// The permit is taken here and moves into the blocking task, so a request dropped while the work runs doesn't
    /// free it early.
    pub(crate) async fn run_blocking<T: Send + 'static>(
        &self,
        permits: &Arc<Semaphore>,
        work: impl FnOnce() -> Result<T, ServiceError> + Send + 'static,
    ) -> Result<T, ServiceError> {
        let permit = tokio::time::timeout(PERMIT_WAIT, Arc::clone(permits).acquire_owned())
            .await
            .map_err(|_| ServiceError::Busy {
                retry_after: PERMIT_RETRY_AFTER,
            })?
            .map_err(|e| ServiceError::BlockingTask(e.to_string()))?;
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            work()
        })
        .await
        .map_err(|e| ServiceError::BlockingTask(e.to_string()))?
    }
}

/// `work` on a blocking thread, since its diffs may take up to [`READ_DIFF_BUDGET`] of CPU.
pub(crate) async fn run_off_workers<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    tokio::task::spawn_blocking(work)
        .await
        // The task fails only if `work` panics, which carries on as it would have inline, or if the runtime shuts down
        // before it starts, when `into_panic` panics in its place: the server is stopping either way.
        .unwrap_or_else(|err| std::panic::resume_unwind(err.into_panic()))
}

/// Texts whose word diff is costly, for tests.
#[cfg(test)]
pub(crate) mod costly {
    use std::time::Duration;

    /// How far past [`super::READ_DIFF_BUDGET`] a test lets a read of costly diffs run: the work around the budget takes a
    /// fraction of a second in a debug build, and the full diffs a test makes would take tens of seconds or more. 5 s
    /// tells those apart with room for a slow or loaded runner.
    pub(crate) const SLACK: Duration = Duration::from_secs(5);

    /// `count` one-letter words, from a fixed linear congruential sequence: they read as random, but every run is the
    /// same. 10,000 is the most a 20,000-character text holds.
    pub(crate) fn random_words(count: usize) -> Vec<String> {
        let mut state: u32 = 1;
        (0..count)
            .map(|_| {
                state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                let letter = u8::try_from((state >> 16) % 26).unwrap_or(0);
                char::from(b'a' + letter).to_string()
            })
            .collect()
    }

    /// The words, and the same words with the last `reversed` of them in reverse order.
    pub(crate) fn reordered_pair(words: &[String], reversed: usize) -> (String, String) {
        let (kept, tail) = words.split_at(words.len() - reversed);
        let after: Vec<&str> = kept.iter().chain(tail.iter().rev()).map(String::as_str).collect();
        (words.join(" "), after.join(" "))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use googletest::prelude::*;

    use super::costly::{random_words, reordered_pair};
    use super::*;

    #[gtest]
    fn a_diff_that_misses_its_deadline_is_dropped() {
        // The unchanged opening keeps enough words for a diff, but the reordered rest takes longer than a diff may, so
        // the diff is cut short and would mark kept words as removed and added.
        let (before, after) = reordered_pair(&random_words(10_000), 4_000);

        expect_that!(DiffBudget::start().diff(&before, &after), none());
    }

    /// Services with time paused from then on, so waiting for a permit takes no real time. The database is opened
    /// first, while time still runs.
    async fn services_with_time_paused() -> std::result::Result<Services, Box<dyn std::error::Error>> {
        let db = store::connect("sqlite::memory:", 1).await?;
        let services = Services::new(
            db,
            Arc::new(crate::ManualClock::new(domain::Timestamp::EPOCH)),
            crate::Settings::default(),
        );
        tokio::time::pause();
        Ok(services)
    }

    #[gtest]
    #[tokio::test]
    async fn one_permit_runs_one_job_at_a_time() -> std::result::Result<(), Box<dyn std::error::Error>> {
        // Arrange
        let services = services_with_time_paused().await?;
        let permits = Arc::new(Semaphore::new(1));
        let running = Arc::new(AtomicUsize::new(0));
        let most = Arc::new(AtomicUsize::new(0));

        // Act
        let jobs: Vec<_> = (0..4)
            .map(|_| {
                let (services, permits) = (services.clone(), permits.clone());
                let (running, most) = (running.clone(), most.clone());
                tokio::spawn(async move {
                    services
                        .run_blocking(&permits, move || {
                            let now = running.fetch_add(1, Ordering::SeqCst) + 1;
                            most.fetch_max(now, Ordering::SeqCst);
                            std::thread::sleep(std::time::Duration::from_millis(50));
                            running.fetch_sub(1, Ordering::SeqCst);
                            Ok(())
                        })
                        .await
                })
            })
            .collect();
        for job in jobs {
            job.await??;
        }

        // Assert
        expect_that!(most.load(Ordering::SeqCst), eq(1));
        Ok(())
    }

    #[gtest]
    #[tokio::test]
    async fn no_permit_in_time_is_busy() -> std::result::Result<(), Box<dyn std::error::Error>> {
        // Arrange
        let services = services_with_time_paused().await?;
        let permits = Arc::new(Semaphore::new(1));
        let _held = Arc::clone(&permits).acquire_owned().await?;

        // Act
        let result = services.run_blocking(&permits, || Ok(())).await;

        // Assert
        expect_that!(result, err(matches_pattern!(ServiceError::Busy { .. })));
        Ok(())
    }
}
