//! Ports of a session that are only handed around.

use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

use fl_base::BoxFuture;
use fl_events::approval::{
    ApprovalChoice, PermissionAction, PermissionDecision, PermissionRequest, SessionGrant,
};
use fl_events::provider::ToolSchema;
use fl_events::{Message, ToolCall, ToolResult};
use fl_ports::*;

pub struct Handed;

impl PermissionEngine for Handed {
    fn check(&self, _: &PermissionRequest) -> PermissionDecision {
        unreachable!()
    }

    fn decide(&self, _: &PermissionRequest) -> PermissionDecision {
        unreachable!()
    }

    fn approve(&self, _: &str, _: ApprovalChoice, _: Option<&str>) -> Option<ApprovalDecision> {
        unreachable!()
    }

    fn cancel(&self, _: &str) {}

    fn pending(&self) -> Vec<PendingApproval> {
        Vec::new()
    }

    fn subscribe(&self, _: Arc<dyn Fn() + Send + Sync>) -> Subscription {
        Subscription::none()
    }

    fn revision(&self) -> String {
        String::new()
    }

    fn is_unconditionally_denied(&self, _: PermissionAction, _: &str, _: &str) -> bool {
        false
    }

    fn external_roots(&self, _: Option<&str>, _: &str) -> Vec<String> {
        Vec::new()
    }

    fn external_denied_roots(&self, _: &str) -> Vec<String> {
        Vec::new()
    }

    fn lines_policy(&self, _: Option<&str>) -> Option<Arc<dyn LinesPolicy>> {
        None
    }

    fn session_grant(&self, _: &PermissionRequest) -> Option<SessionGrant> {
        None
    }

    fn restore_session_grant(&self, _: &SessionGrant, _: &str) -> bool {
        false
    }

    fn authority(&self) -> &dyn PermissionAuthority {
        unreachable!()
    }
}

impl ToolRegistry for Handed {
    fn for_session(self: Arc<Self>, _: &[Message]) -> Arc<dyn ToolRegistry> {
        self
    }

    fn for_model(self: Arc<Self>, _: ToolLoading) -> Arc<dyn ToolRegistry> {
        self
    }

    fn keep_texts(self: Arc<Self>, _: &BTreeMap<String, String>) -> Arc<dyn ToolRegistry> {
        self
    }

    fn hide_specs(self: Arc<Self>, _: &HashSet<String>) -> Arc<dyn ToolRegistry> {
        self
    }

    fn reshape(self: Arc<Self>, _: ReshapeTool<'_>) -> Arc<dyn ToolRegistry> {
        self
    }

    fn without(self: Arc<Self>, _: &HashSet<String>) -> Arc<dyn ToolRegistry> {
        self
    }

    fn set_limits(&self, _: ToolLimits) {}
    fn waits(&self, _: &str) -> bool {
        false
    }

    fn unloaded(&self, _: &str) -> bool {
        false
    }

    fn loaded_tools(&self) -> Vec<String> {
        Vec::new()
    }

    fn load(&self, _: &[String]) {}
    fn load_refused(&self, _: &ToolResult) {}
    fn get(&self, _: &str) -> Option<Arc<dyn Tool>> {
        None
    }

    fn list(&self) -> Vec<Arc<dyn Tool>> {
        Vec::new()
    }

    fn canonical_name(&self, name: &str) -> String {
        name.to_owned()
    }

    fn authorize(&self, _: &str, _: &ToolContext) -> Option<String> {
        None
    }

    fn specs(&self) -> Vec<ToolSchema> {
        Vec::new()
    }

    fn static_specs(&self) -> Vec<ToolSchema> {
        Vec::new()
    }

    fn waiting_specs(&self) -> Vec<ToolSchema> {
        Vec::new()
    }

    fn prepare(&self, _: &ToolCall) -> Result<PreparedCall, Box<ToolResult>> {
        Err(Box::new(ToolResult::default()))
    }

    fn run(&self, _: PreparedCall, _: ToolContext) -> BoxFuture<'static, ToolResult> {
        Box::pin(async { ToolResult::default() })
    }
}
