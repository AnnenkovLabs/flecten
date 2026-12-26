//! What windows are told about the computer.

use super::*;

impl Connection {
    pub(crate) fn computer(&self) -> Computer {
        let state = self.state();
        let saved = &state.saved;
        let (route, address, secure) = match &saved.route {
            SavedRoute::Ssh { host, .. } => (ComputerLinkKind::Ssh, host.clone(), true),
            SavedRoute::Link { url } => {
                let peer = peer_address(url).ok();
                let secure = peer.as_ref().is_none_or(|peer| peer.secure);
                let host = peer.map(|peer| peer.host).unwrap_or_default();
                (ComputerLinkKind::Link, host, secure)
            }
        };
        let active = state.link.as_ref().map(|link| way_key(&link.way));
        Computer {
            id: saved.id.clone(),
            name: saved.name.clone(),
            route,
            address,
            secure,
            status: state.status,
            error: state.error,
            version: saved.version.clone(),
            platform: saved.platform.clone(),
            latency_ms: state.latency_ms,
            last_seen_at: saved.last_seen_at.clone(),
            features: saved.features.clone().unwrap_or_default(),
            routes: ways(saved, &self.options.network)
                .iter()
                .map(|way| describe_way(way, active))
                .collect(),
            load: state.load.clone(),
            models: saved.models.clone(),
            wakeable: state.status == ComputerStatus::Offline && Self::wakeable(saved),
            revision: state.revision,
            activity_revision: state.activity_revision,
        }
    }

    /// The folders are left out for a caller that already has them as of `known`.
    pub(crate) fn listed(&self, known: Option<u64>) -> serde_json::Value {
        let state = self.state();
        let full = ComputerProjects {
            id: self.id.clone(),
            revision: state.revision,
            activity_revision: state.activity_revision,
            projects: state.projects.clone(),
            activity: state.activity.clone(),
        };
        let mut value = serde_json::to_value(full).unwrap_or_default();
        if known == Some(state.revision)
            && let Some(fields) = value.as_object_mut()
        {
            fields.shift_remove("projects");
        }
        value
    }
}
