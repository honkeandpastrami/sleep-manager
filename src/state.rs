//! What the waker knows about the sleeper.
//!
//! Never reads a clock: every method takes the time, in seconds.

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum State {
    /// No heartbeats: the sleeper is asleep.
    Off,
    /// Wake packet sent, waiting for the first heartbeat.
    Waking,
    /// Heartbeats arrive.
    On,
    /// Wake packet sent, and no heartbeat came within the wake timeout.
    Failed,
}

impl State {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Off => "OFF",
            Self::Waking => "WAKING",
            Self::On => "ON",
            Self::Failed => "FAILED",
        }
    }
}

/// Until the first heartbeat, in seconds.
const DEFAULT_INTERVAL: f64 = 60.0;

/// Longest a sleeper that accepted a suspend may go on sending heartbeats, in
/// seconds. sleep-manager-delay.service takes the first 5.
const SUSPEND_GRACE: f64 = 20.0;

#[derive(Debug)]
pub struct Settings {
    pub wake_timeout: f64,
    /// Heartbeats missed in a row before the sleeper counts as off.
    pub miss_threshold: f64,
}

#[derive(Debug)]
pub struct Sleeper {
    settings: Settings,
    state: State,
    last_heartbeat: f64,
    wake_requested: f64,
    suspend_requested: Option<f64>,
    /// Seconds between heartbeats. The sleeper says it in each one.
    interval: f64,
}

impl Sleeper {
    pub fn new(settings: Settings) -> Self {
        Self {
            settings,
            state: State::Off,
            last_heartbeat: 0.0,
            wake_requested: 0.0,
            suspend_requested: None,
            interval: DEFAULT_INTERVAL,
        }
    }

    pub fn state(&self) -> State {
        self.state
    }

    /// The wake packet was sent. Restarts the wake timeout if already waking.
    pub fn wake_requested(&mut self, now: f64) -> State {
        self.suspend_requested = None;
        if self.state != State::On {
            self.wake_requested = now;
            self.set(State::Waking, "wake requested");
        }
        self.state
    }

    /// Off right away. Heartbeats sent before the sleeper is really asleep
    /// must not turn it back on, so they are ignored for a while.
    pub fn suspend_requested(&mut self, now: f64) {
        self.suspend_requested = Some(now);
        self.set(State::Off, "suspend requested");
    }

    /// The sleeper answered, so it's on.
    pub fn suspend_refused(&mut self, now: f64) {
        self.suspend_requested = None;
        self.last_heartbeat = now;
        self.set(State::On, "suspend refused");
    }

    /// `interval` is when to expect the next one, if the sleeper said so.
    pub fn heartbeat(&mut self, now: f64, interval: Option<f64>) -> State {
        self.interval = interval.unwrap_or(self.interval);
        if self
            .suspend_requested
            .is_some_and(|at| now - at < SUSPEND_GRACE)
        {
            tracing::debug!("heartbeat ignored: suspend requested");
            return self.state;
        }
        self.suspend_requested = None;
        self.last_heartbeat = now;
        self.set(State::On, "heartbeat received");
        self.state
    }

    /// Applies the timeouts. Called every second.
    pub fn check_timeouts(&mut self, now: f64) {
        let silence = self.interval * self.settings.miss_threshold;
        match self.state {
            State::Waking if now - self.wake_requested >= self.settings.wake_timeout => {
                self.set(State::Failed, "no heartbeat within wake_timeout");
            }
            State::On if now - self.last_heartbeat > silence => {
                self.set(State::Off, "heartbeats stopped");
            }
            _ => {}
        }
    }

    fn set(&mut self, state: State, reason: &str) {
        if self.state != state {
            tracing::info!(
                "sleeper: {} -> {} ({reason})",
                self.state.as_str(),
                state.as_str()
            );
            self.state = state;
        }
    }
}

#[cfg(test)]
mod tests;
