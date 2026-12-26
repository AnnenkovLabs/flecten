//! Saves the rules of an "always" answer: they count only after the settings have all of them.

use std::sync::Arc;

use fl_base::{Abort, BoxFuture, Result};
use fl_events::approval::PermissionRule;
use fl_ports::{OnDrop, PermissionEngine};

use super::{RuleEngine, policy_changed};

impl RuleEngine {
    pub(super) fn save(
        &self,
        id: &str,
        rules: Vec<PermissionRule>,
        signal: Abort,
    ) -> BoxFuture<'static, Result<()>> {
        // From here on a change of the rules or a cancel stops the saving, though it waits still.
        let done = self.enter_saving(id, signal.clone());
        let revision = self.revision();
        let version = self.state().version;
        let above = self.0.parent.as_ref();
        let above = above.map(|parent| {
            parent
                .authority()
                .save_rules(id, rules.clone(), signal.clone())
        });
        let engine = self.clone();
        Box::pin(async move {
            let _done = done;
            signal.check()?;
            let additions = engine.missing(&rules);
            match (above, &engine.0.remember) {
                (Some(above), _) => above.await?,
                (None, Some(remember)) if !additions.is_empty() => {
                    remember(additions.clone(), signal.clone()).await?;
                }
                _ => {}
            }
            signal.check()?;
            if engine.revision() != revision {
                return Err(policy_changed());
            }
            {
                let mut state = engine.state();
                if state.version != version {
                    return Err(policy_changed());
                }
                Arc::make_mut(&mut state.rules).extend(additions);
            }
            engine.notify();
            Ok(())
        })
    }

    /// Lists the saving under its approval until the handle is dropped.
    fn enter_saving(&self, id: &str, signal: Abort) -> OnDrop {
        let mut state = self.state();
        state.counter += 1;
        let number = state.counter;
        state.saving.insert(id.to_owned(), (number, signal));
        let (engine, id) = (Arc::downgrade(&self.0), id.to_owned());
        OnDrop::new(Box::new(move || {
            let Some(engine) = engine.upgrade().map(RuleEngine) else {
                return;
            };
            let mut state = engine.state();
            if state
                .saving
                .get(&id)
                .is_some_and(|(current, _)| *current == number)
            {
                state.saving.remove(&id);
            }
        }))
    }

    /// The rules that are not there yet, whatever their notes say.
    fn missing(&self, rules: &[PermissionRule]) -> Vec<PermissionRule> {
        let known = self.state().rules.clone();
        let is_same = |a: &PermissionRule, b: &PermissionRule| {
            a.request_key == b.request_key
                && a.risk == b.risk
                && a.policy == b.policy
                && a.action == b.action
                && a.path_prefix == b.path_prefix
                && a.tool == b.tool
                && a.cwd == b.cwd
        };
        let missing = rules
            .iter()
            .filter(|rule| !known.iter().any(|other| is_same(other, rule)));
        missing.cloned().collect()
    }
}
