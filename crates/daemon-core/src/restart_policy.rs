use fl_proto_services::restart_window::RestartWindow;
use tokio::runtime::Handle;

use crate::timer::Timer;

/// Brings back a runtime nobody asked to stop. Each failure in a row waits longer; once the delays
/// are used up the runtime stays down until a command asks for it, so a build that cannot start does
/// not spin forever.
pub struct RestartPolicy {
    window: RestartWindow,
    timer: Option<Timer>,
    runtime: Handle,
}

impl RestartPolicy {
    /// Restarts are planned on `runtime`.
    pub fn new(runtime: Handle) -> Self {
        Self {
            window: RestartWindow::default(),
            timer: None,
            runtime,
        }
    }

    /// Whether a restart is planned.
    pub fn is_pending(&self) -> bool {
        self.timer.as_ref().is_some_and(|timer| !timer.is_over())
    }

    /// Plans `restart` after the next delay. False when the attempts are used up.
    pub fn schedule(&mut self, restart: Box<dyn FnOnce() + Send>) -> bool {
        let Some(delay) = self.window.next_delay() else {
            return false;
        };
        self.timer = Some(Timer::new(&self.runtime, delay, restart));
        true
    }

    /// Starts measuring healthy uptime on the first status.
    pub fn recovered(&mut self) {
        self.window.ready();
    }

    /// Drops a planned restart, because the runtime starts or stops for another reason.
    pub fn cancel(&mut self) {
        self.timer = None;
    }
}
