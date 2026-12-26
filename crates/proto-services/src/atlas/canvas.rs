//! JSON Canvas 1.0 (jsoncanvas.org), stored as `*.canvas`. Unknown keys are kept.

use fl_proto::check::{ensure, join, len, number, opt_len};
use fl_proto::{Issue, Validate, parsed, str_enum};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

str_enum!(CanvasNodeType { Text = "text", File = "file", Link = "link", Group = "group" });
str_enum!(CanvasSide { Top = "top", Right = "right", Bottom = "bottom", Left = "left" });
str_enum!(CanvasEnd { None = "none", Arrow = "arrow" });

/// One node. What depends on `type` (`text`, `file`, `subpath`, `url`, `label`,
/// `background`) stays in `extra` and is read with `text`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CanvasNode {
    pub id: String,
    #[serde(serialize_with = "number")]
    pub x: f64,
    #[serde(serialize_with = "number")]
    pub y: f64,
    #[serde(serialize_with = "number")]
    pub width: f64,
    #[serde(serialize_with = "number")]
    pub height: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(rename = "type")]
    pub node_type: CanvasNodeType,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl CanvasNode {
    /// A string field of the node's type.
    pub fn text(&self, key: &str) -> Option<&str> {
        self.extra.get(key).and_then(Value::as_str)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CanvasEdge {
    pub id: String,
    pub from_node: String,
    pub to_node: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from_side: Option<CanvasSide>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to_side: Option<CanvasSide>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from_end: Option<CanvasEnd>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to_end: Option<CanvasEnd>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A whole canvas file.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AtlasCanvas {
    #[serde(default)]
    pub nodes: Vec<CanvasNode>,
    #[serde(default)]
    pub edges: Vec<CanvasEdge>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for CanvasNode {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        len(&self.id, 1, usize::MAX, path, "id")?;
        opt_len(&self.color, 0, 16, path, "color")?;
        let (required, optional): (&[&str], &[&str]) = match self.node_type {
            CanvasNodeType::Text => (&["text"], &[]),
            CanvasNodeType::File => (&["file"], &["subpath"]),
            CanvasNodeType::Link => (&["url"], &[]),
            CanvasNodeType::Group => (&[], &["label", "background"]),
        };
        for key in required {
            ensure(self.text(key).is_some(), path, key, "Expected a string")?;
        }
        for key in optional {
            let ok = self.extra.get(*key).is_none_or(Value::is_string);
            ensure(ok, path, key, "Expected a string")?;
        }
        Ok(())
    }
}

impl Validate for CanvasEdge {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        len(&self.id, 1, usize::MAX, path, "id")?;
        opt_len(&self.color, 0, 16, path, "color")
    }
}

impl Validate for AtlasCanvas {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        self.nodes.validate(&join(path, "nodes"))?;
        self.edges.validate(&join(path, "edges"))
    }
}

parsed!(AtlasCanvas);
