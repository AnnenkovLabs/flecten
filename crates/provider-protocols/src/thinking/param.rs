//! The field in which a chat endpoint takes a reasoning level.

use fl_proto::provider_protection::GatewayKind;
use fl_proto::reasoning_effort::ThinkingParam;
use fl_provider_wire::ProviderRuntime;

use super::claude_at_least;

pub(super) fn is_provider(runtime: &ProviderRuntime, id: &str, host: &str) -> bool {
    runtime.provider_id == id || runtime.base_url.to_lowercase().contains(host)
}

/// The field that this endpoint reads, by its address when the settings leave it open.
pub(super) fn thinking_param(runtime: &ProviderRuntime, model_id: &str) -> ThinkingParam {
    if runtime.config.thinking_param != ThinkingParam::Auto {
        return runtime.config.thinking_param;
    }
    let is = |id: &str, host: &str| is_provider(runtime, id, host);
    let url = runtime.base_url.to_lowercase();
    if is("deepseek", "deepseek.com")
        || is("moonshotai", "moonshot.")
        || is("zai", "api.z.ai")
        || url.contains("bigmodel.cn")
    {
        return ThinkingParam::Thinking;
    }
    if is("alibaba", "dashscope") || url.contains("aliyuncs.com") {
        return ThinkingParam::EnableThinking;
    }
    if is("nvidia", "integrate.api.nvidia.com") {
        return ThinkingParam::ChatTemplateKwargs;
    }
    // Older new-api releases turn reasoning_effort into thinking.type "enabled", which Claude 4.7+
    // answers with 400. They skip reasoning.effort, and newer releases map it to adaptive thinking.
    let inspection = runtime
        .config
        .protection
        .as_ref()
        .and_then(|protection| protection.inspection.as_ref());
    if inspection.is_some_and(|found| found.gateway != GatewayKind::Unknown)
        && claude_at_least(model_id, 4, 7)
    {
        return ThinkingParam::Reasoning;
    }
    ThinkingParam::None
}
