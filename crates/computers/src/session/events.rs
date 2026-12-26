//! What the link in use tells about the computer.

use super::*;

impl Connection {
    /// Only the link in use speaks for the computer.
    pub(super) fn in_use(&self, link: &Link) -> bool {
        self.state()
            .link
            .as_ref()
            .is_some_and(|used| used.id == link.id)
    }

    pub(super) fn lost(&self) {
        {
            let mut state = self.state();
            state.link = None;
            state.status = ComputerStatus::Offline;
            state.latency_ms = None;
            state.load = None;
            state.activity.clear();
            state.activity_revision += 1;
        }
        self.options.store.flush_projects(&self.id);
        drop(self.update(|saved| saved.last_seen_at = Some(now_iso())));
        self.down.send_modify(|count| *count += 1);
        (self.options.changed)();
    }
}

impl LinkEvents for Connection {
    fn greeted(&self, link: &Arc<Link>, frame: ComputerFrame) {
        let ComputerFrame::Hello {
            name,
            version,
            platform,
            features,
            addresses,
            macs,
            ..
        } = frame
        else {
            return;
        };
        let old = {
            let mut state = self.state();
            let old = state.link.replace(Arc::clone(link));
            state.peer_epoch = link.epoch.clone();
            state.waking_until = None;
            old
        };
        drop(self.update(|saved| {
            saved.version = Some(version);
            saved.platform = Some(platform);
            saved.features = Some(
                features
                    .into_iter()
                    .filter(|feature| fl_base::utf16::len(feature) <= 32)
                    .take(32)
                    .collect(),
            );
            saved.addresses = Some(told_addresses(&addresses));
            saved.macs = Some(macs.into_iter().filter(|mac| is_mac(mac)).collect());
            saved.last = Some(LastWay {
                kind: link.way.kind,
                key: way_key(&link.way).to_owned(),
            });
            let told = head(&name, 80);
            if !saved.named && !told.is_empty() {
                saved.name = told;
            }
        }));
        self.set(ComputerStatus::Online, None);
        if let Some(old) = old {
            // Moved to a better way without going offline: the sockets over the old one start again.
            self.state().generation += 1;
            self.down.send_modify(|count| *count += 1);
            old.stop.cancel();
        }
    }

    fn frame(&self, link: &Arc<Link>, frame: ComputerFrame) {
        if !self.in_use(link) {
            return;
        }
        match frame {
            ComputerFrame::Projects { projects } => {
                {
                    let mut state = self.state();
                    state.projects = projects.clone();
                    state.revision += 1;
                }
                self.options.store.keep_projects(&self.id, projects);
            }
            ComputerFrame::Activity { activity } => {
                let mut state = self.state();
                state.activity = activity;
                state.activity_revision += 1;
            }
            ComputerFrame::Load { load } => self.state().load = Some(load),
            ComputerFrame::Addresses { addresses } => {
                drop(self.update(|saved| saved.addresses = Some(told_addresses(&addresses))));
            }
            ComputerFrame::Models { models } => {
                drop(self.update(|saved| {
                    saved.models = Some(
                        models
                            .into_iter()
                            .filter(|model| fl_base::utf16::len(model) <= 256)
                            .collect(),
                    );
                }));
            }
            _ => return,
        }
        (self.options.changed)();
    }

    fn latency(&self, link: &Arc<Link>, milliseconds: u64) {
        if !self.in_use(link) {
            return;
        }
        self.state().latency_ms = Some(milliseconds);
        (self.options.changed)();
    }

    fn ended(&self, link: &Arc<Link>) {
        if self.in_use(link) {
            self.lost();
        }
    }
}
