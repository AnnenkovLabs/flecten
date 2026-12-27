//! What a shell checkpoint saw change but left out.

use fl_ports::CheckpointGap;

pub(crate) const SPECIAL: &str = "symlinks and submodules";
pub(crate) const STALE: &str = "files over 16 MB or unreadable";
pub(crate) const LIMIT: &str = "file count or size limit exceeded";
pub(crate) const TIME: &str = "snapshot timed out";
pub(crate) const EARLIER: &str = "files that git ignored before";
pub(crate) const SHARED: &str = "files that something else changed at the same time";
pub(crate) const MISSING: &str = "snapshot object missing";

#[derive(Default)]
pub(crate) struct Gap {
    files: u64,
    pub bytes: u64,
    reasons: Vec<&'static str>,
}

impl Gap {
    pub fn add(&mut self, files: u64, reason: &'static str) {
        self.files += files;
        if !self.reasons.contains(&reason) {
            self.reasons.push(reason);
        }
    }

    pub fn value(&self) -> Option<CheckpointGap> {
        (self.files > 0 || !self.reasons.is_empty()).then(|| CheckpointGap {
            files: self.files,
            bytes: self.bytes,
            reason: self.reasons.join(", "),
        })
    }
}
