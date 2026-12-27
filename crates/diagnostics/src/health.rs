//! Whether a server is worth asking.

use std::time::Duration;

use tokio::time::Instant;

const MAX_FAILURES: u32 = 3;
const COOLDOWN: Duration = Duration::from_secs(60);

/// Deaths and slow answers count; an answer clears them. Three in a row rest the server a minute.
#[derive(Default)]
pub(crate) struct Health {
    failures: u32,
    cooldown_until: Option<Instant>,
}

impl Health {
    /// Returns true when the server now rests, and its process should go.
    pub(crate) fn fail(&mut self) -> bool {
        self.failures += 1;
        if self.failures >= MAX_FAILURES {
            self.cooldown_until = Some(Instant::now() + COOLDOWN);
        }
        self.failures >= MAX_FAILURES
    }

    pub(crate) fn succeed(&mut self) {
        *self = Self::default();
    }

    pub(crate) fn usable(&mut self) -> bool {
        if self
            .cooldown_until
            .is_some_and(|until| Instant::now() >= until)
        {
            self.succeed();
        }
        self.failures < MAX_FAILURES
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn a_rested_server_gets_another_chance() {
        let mut health = Health::default();
        assert!(!health.fail() && !health.fail() && health.fail());
        assert!(!health.usable());
        tokio::time::advance(COOLDOWN).await;
        assert!(health.usable());
    }
}
