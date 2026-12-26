//! The `hooks` section of the settings: one list per event.

use serde::{Deserialize, Serialize};

use crate::check::{count, join};
use crate::hooks::{HookConfiguration, MAX_HOOKS_PER_EVENT};
use crate::hooks_events::HookName;
use crate::{Issue, Validate, parsed};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct HooksConfig {
    pub session_start: Vec<HookConfiguration>,
    pub user_prompt_submit: Vec<HookConfiguration>,
    pub pre_tool_use: Vec<HookConfiguration>,
    pub post_tool_use: Vec<HookConfiguration>,
    pub post_tool_use_failure: Vec<HookConfiguration>,
    pub stop: Vec<HookConfiguration>,
    pub session_end: Vec<HookConfiguration>,
    pub permission: Vec<HookConfiguration>,
    pub compact: Vec<HookConfiguration>,
    pub post_compact: Vec<HookConfiguration>,
    pub notification: Vec<HookConfiguration>,
    pub subagent: Vec<HookConfiguration>,
    pub tool_batch: Vec<HookConfiguration>,
}

impl HooksConfig {
    pub fn get(&self, event: HookName) -> &[HookConfiguration] {
        match event {
            HookName::SessionStart => &self.session_start,
            HookName::UserPromptSubmit => &self.user_prompt_submit,
            HookName::PreToolUse => &self.pre_tool_use,
            HookName::PostToolUse => &self.post_tool_use,
            HookName::PostToolUseFailure => &self.post_tool_use_failure,
            HookName::Stop => &self.stop,
            HookName::SessionEnd => &self.session_end,
            HookName::Permission => &self.permission,
            HookName::Compact => &self.compact,
            HookName::PostCompact => &self.post_compact,
            HookName::Notification => &self.notification,
            HookName::Subagent => &self.subagent,
            HookName::ToolBatch => &self.tool_batch,
        }
    }

    pub fn get_mut(&mut self, event: HookName) -> &mut Vec<HookConfiguration> {
        match event {
            HookName::SessionStart => &mut self.session_start,
            HookName::UserPromptSubmit => &mut self.user_prompt_submit,
            HookName::PreToolUse => &mut self.pre_tool_use,
            HookName::PostToolUse => &mut self.post_tool_use,
            HookName::PostToolUseFailure => &mut self.post_tool_use_failure,
            HookName::Stop => &mut self.stop,
            HookName::SessionEnd => &mut self.session_end,
            HookName::Permission => &mut self.permission,
            HookName::Compact => &mut self.compact,
            HookName::PostCompact => &mut self.post_compact,
            HookName::Notification => &mut self.notification,
            HookName::Subagent => &mut self.subagent,
            HookName::ToolBatch => &mut self.tool_batch,
        }
    }
}

impl Validate for HooksConfig {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        for &event in HookName::ALL {
            let hooks = self.get_mut(event);
            let at = join(path, event.as_str());
            count(hooks.len(), 0, MAX_HOOKS_PER_EVENT, &at, "")?;
            hooks.validate(&at)?;
        }
        Ok(())
    }
}

parsed!(HooksConfig);
