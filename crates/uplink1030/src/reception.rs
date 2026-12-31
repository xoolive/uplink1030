//! State of a live source.
use std::time::{Duration, Instant};

const INITIAL_BACKOFF: Duration = Duration::from_secs(1);
const MAX_BACKOFF: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum State {
    Connecting,
    Receiving,
    Reconnecting,
}

/// The last failure, and how many times in a row it came.
#[derive(Debug, PartialEq)]
pub struct Failure {
    pub time: String,
    pub message: String,
    pub count: usize,
}

/// Connection to a device, opened again when it fails, as in jet1090.
pub struct Link {
    pub state: State,
    pub since: Instant,
    pub retry_at: Option<Instant>,
    pub failure: Option<Failure>,
    /// Streams lost after samples had come.
    pub losses: usize,
    backoff: Duration,
}

impl Link {
    pub fn new() -> Self {
        Self {
            state: State::Connecting,
            since: Instant::now(),
            retry_at: None,
            failure: None,
            losses: 0,
            backoff: INITIAL_BACKOFF,
        }
    }
    pub fn name(&self) -> &'static str {
        match self.state {
            State::Connecting => "connecting",
            State::Receiving => "receiving",
            State::Reconnecting => "reconnecting",
        }
    }
    pub fn received(&mut self) {
        if self.state != State::Receiving {
            self.state = State::Receiving;
            self.since = Instant::now();
            self.backoff = INITIAL_BACKOFF;
        }
    }
    /// The delay before the next attempt: 1 s, doubled at each failure up to 30 s.
    pub fn failed(&mut self, message: String) -> Duration {
        let now = Instant::now();
        if self.state == State::Receiving {
            self.losses += 1;
        }
        if self.state != State::Reconnecting {
            self.since = now;
        }
        self.state = State::Reconnecting;
        let count = match &self.failure {
            Some(last) if last.message == message => last.count + 1,
            _ => 1,
        };
        self.failure = Some(Failure {
            time: chrono::Local::now().format("%H:%M:%S").to_string(),
            message,
            count,
        });
        let delay = self.backoff;
        self.backoff = (delay * 2).min(MAX_BACKOFF);
        self.retry_at = Some(now + delay);
        delay
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retries_slow_down_until_samples_come() {
        let mut link = Link::new();
        let mut fail = |n: usize| -> Vec<u64> {
            (0..n)
                .map(|_| link.failed("not found".into()).as_secs())
                .collect()
        };
        assert_eq!(fail(7), [1, 2, 4, 8, 16, 30, 30]);
        assert_eq!((link.losses, link.state), (0, State::Reconnecting));
        assert_eq!(link.failure.as_ref().unwrap().count, 7);
        link.received();
        assert_eq!(link.failed("unplugged".into()).as_secs(), 1);
        assert_eq!((link.losses, link.failure.unwrap().count), (1, 1));
    }
}
