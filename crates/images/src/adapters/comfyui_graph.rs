//! The node graph ComfyUI runs: the person's workflow with its placeholders filled, or a plain one.

use fl_base::Result;
use serde_json::{Value, json};

use crate::error::invalid;

pub(super) struct Graph<'a> {
    pub(super) workflow: Option<&'a str>,
    pub(super) model: &'a str,
    pub(super) prompt: &'a str,
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) seed: u32,
    pub(super) images: &'a [String],
}

struct Filler<'a> {
    graph: &'a Graph<'a>,
    found_prompt: bool,
    found_image: bool,
}

impl Filler<'_> {
    fn fill(&mut self, value: &mut Value) {
        match value {
            Value::String(text) => {
                let graph = self.graph;
                match text.as_str() {
                    "{{width}}" => *value = json!(graph.width),
                    "{{height}}" => *value = json!(graph.height),
                    "{{seed}}" => *value = json!(graph.seed),
                    _ => {
                        self.found_prompt |= text.contains("{{prompt}}");
                        self.found_image |= text.contains("{{image}}");
                        let image = |at: usize| graph.images.get(at).map_or("", String::as_str);
                        // The prompt comes last, so its own braces are not filled.
                        for (placeholder, replacement) in [
                            ("{{model}}", graph.model),
                            ("{{image}}", image(0)),
                            ("{{image2}}", image(1)),
                            ("{{image3}}", image(2)),
                            ("{{prompt}}", graph.prompt),
                        ] {
                            *text = text.replace(placeholder, replacement);
                        }
                    }
                }
            }
            Value::Array(items) => items.iter_mut().for_each(|item| self.fill(item)),
            Value::Object(entries) => entries.values_mut().for_each(|item| self.fill(item)),
            _ => {}
        }
    }
}

fn filled(graph: &Graph, workflow: &str) -> Result<Value> {
    let format = || invalid("The ComfyUI workflow must be exported in API format");
    let mut nodes: Value = serde_json::from_str(workflow).map_err(|_| format())?;
    let mut filler = Filler {
        graph,
        found_prompt: false,
        found_image: false,
    };
    for node in nodes.as_object_mut().ok_or_else(format)?.values_mut() {
        if !node.get("class_type").is_some_and(Value::is_string) {
            return Err(format());
        }
        let inputs = node.get_mut("inputs").filter(|inputs| inputs.is_object());
        filler.fill(inputs.ok_or_else(format)?);
    }
    if !filler.found_prompt {
        return Err(invalid(
            "Put {{prompt}} into the ComfyUI workflow where the prompt belongs",
        ));
    }
    if !graph.images.is_empty() && !filler.found_image {
        return Err(invalid(
            "Put {{image}} into the ComfyUI workflow to use input images",
        ));
    }
    Ok(nodes)
}

pub(super) fn comfy_graph(graph: &Graph) -> Result<Value> {
    if let Some(workflow) = graph.workflow {
        return filled(graph, workflow);
    }
    if !graph.images.is_empty() {
        return Err(invalid("ComfyUI needs a workflow for input images"));
    }
    let encode = |text: &str| json!({ "class_type": "CLIPTextEncode", "inputs": { "text": text, "clip": ["1", 1] } });
    Ok(json!({
        "1": { "class_type": "CheckpointLoaderSimple", "inputs": { "ckpt_name": graph.model } },
        "2": encode(graph.prompt),
        "3": encode(""),
        "4": { "class_type": "EmptyLatentImage", "inputs": { "width": graph.width, "height": graph.height, "batch_size": 1 } },
        "5": {
            "class_type": "KSampler",
            "inputs": {
                "seed": graph.seed,
                "steps": 25,
                "cfg": 7,
                "sampler_name": "euler",
                "scheduler": "normal",
                "denoise": 1,
                "model": ["1", 0],
                "positive": ["2", 0],
                "negative": ["3", 0],
                "latent_image": ["4", 0],
            },
        },
        "6": { "class_type": "VAEDecode", "inputs": { "samples": ["5", 0], "vae": ["1", 2] } },
        "7": { "class_type": "SaveImage", "inputs": { "filename_prefix": "flecten", "images": ["6", 0] } },
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placeholders_are_filled_and_the_prompt_one_is_required() {
        let images = ["ref.png".to_owned()];
        let mut graph = Graph {
            workflow: None,
            model: "model.ckpt",
            prompt: "mountain",
            width: 768,
            height: 512,
            seed: 42,
            images: &images,
        };
        let workflow = r#"{"1":{"class_type":"Node","inputs":{"width":"{{width}}","nested":["{{height}}",{"seed":"{{seed}}","text":"A {{prompt}} with {{image}}"}],"model":"{{model}}"}}}"#;
        let filled = filled(&graph, workflow).expect("a graph");
        assert_eq!(
            filled["1"]["inputs"],
            json!({"width":768,"nested":[512,{"seed":42,"text":"A mountain with ref.png"}],"model":"model.ckpt"})
        );
        let without = workflow.replace("{{prompt}}", "mountain");
        graph.workflow = Some(&without);
        let error = comfy_graph(&graph).expect_err("no prompt");
        assert!(error.message.starts_with("Put {{prompt}}"));
    }
}
