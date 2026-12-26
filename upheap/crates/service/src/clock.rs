use domain::Timestamp;

/// Source of the current time, which the caller gives.
pub trait Clock: Send + Sync {
    fn now(&self) -> Timestamp;
}

/// The system's wall clock.
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> Timestamp {
        let millis = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX));
        // The system clock is always well inside the supported range; the epoch is a safe floor if it isn't.
        Timestamp::from_millis(millis).unwrap_or(Timestamp::EPOCH)
    }
}
