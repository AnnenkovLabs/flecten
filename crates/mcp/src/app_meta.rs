//! What a tool says about the widget that shows its results.

use fl_base::json::JsonObject;
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpToolAppMeta {
    /// `ui://` address of the widget that shows results of the tool.
    pub uri: Option<String>,
    /// The model may call the tool.
    pub model: bool,
    /// Widgets of the server may call the tool.
    pub app: bool,
}

/// Reads `_meta` of a tool. A part that does not fit is ignored.
pub fn mcp_app_meta(meta: Option<&JsonObject>) -> McpToolAppMeta {
    let ui = meta
        .and_then(|meta| meta.get("ui"))
        .and_then(Value::as_object);
    let uri = ui
        .and_then(|ui| ui.get("resourceUri"))
        .filter(|uri| !uri.is_null())
        // The older flat form.
        .or_else(|| meta?.get("ui/resourceUri"))
        .and_then(Value::as_str)
        .filter(|uri| uri.starts_with("ui://"))
        .map(str::to_owned);
    let visibility = ui
        .and_then(|ui| ui.get("visibility"))
        .and_then(Value::as_array)
        .filter(|list| list.iter().all(|entry| entry == "model" || entry == "app"));
    let has = |name: &str| visibility.is_none_or(|list| list.iter().any(|entry| entry == name));
    McpToolAppMeta {
        uri,
        model: has("model"),
        app: has("app"),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn read(meta: Value) -> McpToolAppMeta {
        mcp_app_meta(meta.as_object())
    }

    #[test]
    fn a_tool_without_meta_is_for_everyone() {
        assert_eq!(
            mcp_app_meta(None),
            McpToolAppMeta {
                uri: None,
                model: true,
                app: true
            }
        );
    }

    #[test]
    fn reads_both_forms_of_the_address_and_only_widgets() {
        assert_eq!(
            read(json!({"ui": {"resourceUri": "ui://a"}}))
                .uri
                .as_deref(),
            Some("ui://a")
        );
        assert_eq!(
            read(json!({"ui/resourceUri": "ui://b"})).uri.as_deref(),
            Some("ui://b")
        );
        assert_eq!(read(json!({"ui": {"resourceUri": "https://a"}})).uri, None);
    }

    #[test]
    fn visibility_limits_who_calls_and_a_broken_one_is_ignored() {
        let app = read(json!({"ui": {"visibility": ["app"]}}));
        assert!(app.app && !app.model);
        let broken = read(json!({"ui": {"visibility": ["app", "root"]}}));
        assert!(broken.app && broken.model);
    }
}
