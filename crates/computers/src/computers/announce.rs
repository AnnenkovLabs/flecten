//! Telling windows about changes, and watching the own load for them.

use super::*;

impl Computers {
    pub(super) fn watch_self(&self) {
        let needed = self
            .hub
            .connections()
            .iter()
            .any(|connection| connection.status() == ComputerStatus::Online);
        let mut watching = lock(&self.watching);
        if needed == watching.is_some() {
            return;
        }
        if needed {
            let this = self.this.clone();
            *watching = Some(watch_load(
                Arc::clone(&self.hub.options.running),
                Arc::new(move |load| {
                    if let Some(computers) = this.upgrade() {
                        *lock(&computers.hub.load) = Some(load);
                        computers.changed();
                    }
                }),
                Arc::new(|| {}),
            ));
        } else {
            *watching = None;
            *lock(&self.hub.load) = None;
        }
    }

    /// Announces at most every 50 ms, and not for latency or the time a computer was last seen.
    pub(crate) fn changed(&self) {
        if self.stopping.load(Ordering::SeqCst) {
            return;
        }
        self.watch_self();
        if let Some(observe) = &self.hub.options.observe {
            observe();
        }
        self.led.changed();
        if std::mem::replace(&mut lock(&self.announced).scheduled, true) {
            return;
        }
        let this = self.this.clone();
        let stop = self.stop.clone();
        fl_base::task::spawn(
            "computers announce",
            Box::pin(async move {
                if stop.sleep(ANNOUNCE).await.is_err() {
                    return;
                }
                if let Some(computers) = this.upgrade() {
                    computers.announce();
                }
            }),
        );
    }

    pub(super) fn announce(&self) {
        lock(&self.announced).scheduled = false;
        let state = self.hub.state();
        let mut quiet = state.clone();
        for computer in &mut quiet.computers {
            computer.latency_ms = None;
            computer.last_seen_at = None;
        }
        let key = serde_json::to_string(&(&quiet.this.load, &quiet.computers));
        let key = match key {
            Ok(key) => key,
            Err(error) => {
                self.hub
                    .log(&format!("computers: {}", redact(&error.to_string())));
                return;
            }
        };
        {
            let mut announced = lock(&self.announced);
            if announced.last == key {
                return;
            }
            announced.last = key;
        }
        (self.hub.options.announce)(wire::computers_changed(&state));
    }
}
