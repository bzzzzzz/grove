use std::sync::{Arc, Once};

use anyhow::{Context, Result};
use domain::{Duration, Timestamp};
use service::{RandomSource, Services, Settings};
use store::DatabaseConnection;
use tracing_subscriber::EnvFilter;

use crate::ManualClock;

/// 2027-01-01T12:00:00Z, when the clock of [`TestServices`] starts.
pub const START: i64 = 1_798_804_800_000;

/// The real services on a new in-memory database, for a test to serve the API from.
pub struct TestServices {
    pub services: Services,
    pub clock: Arc<ManualClock>,
    /// The database the services use, for what the API can't create or show.
    pub db: DatabaseConnection,
}

impl TestServices {
    /// Services that draw from `random` and write links that start with `base_url`.
    pub async fn new(random: Arc<dyn RandomSource>, base_url: &str) -> Result<Self> {
        init_tracing();
        let db = store::open().await?;
        let clock = Arc::new(ManualClock::new(
            Timestamp::from_millis(START).context("start in range")?,
        ));
        let settings = Settings {
            session_ttl: Duration::from_days(30),
            base_url: base_url.to_owned(),
        };
        let services = Services::new(db.clone(), clock.clone(), random, settings);
        Ok(Self { services, clock, db })
    }
}

/// Initialises tracing once per test binary; the level comes from `RUST_LOG`.
fn init_tracing() {
    static INIT: Once = Once::new();
    INIT.call_once(|| {
        let _ = tracing_subscriber::fmt()
            .with_env_filter(EnvFilter::from_default_env())
            .with_test_writer()
            .try_init();
    });
}
