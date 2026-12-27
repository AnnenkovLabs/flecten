//! Client-side video calls of the Responses protocol.
use crate::fields::{JsonObject, has_type, text};
use crate::input_media::data_url;
use fl_config::ModelConfig;
use fl_events::message::{Message, ToolMessage, UserMessage};
use fl_events::provider::ModelRequest;
use serde_json::{Value, json};

pub(super) fn enabled(request: &ModelRequest, model: Option<&ModelConfig>) -> bool {
    let Some(model) = model else {
        return false;
    };
    let accepts = model.video.unwrap_or_else(|| {
        model
            .modalities
            .as_ref()
            .and_then(|m| m.input.as_ref())
            .is_some_and(|m| m.iter().any(|kind| kind == "video"))
    });
    accepts
        && request
            .tools
            .iter()
            .chain(request.deferred_tools.iter().flatten())
            .any(|tool| tool.name == "media_read")
}

pub(super) fn video_id(path: &str) -> String {
    format!(
        "video-{}",
        &fl_base::hash::sha256_hex(path.as_bytes())[..16]
    )
}

pub(super) fn native(item: &JsonObject) -> bool {
    has_type(item, "video_metadata_call") || has_type(item, "video_read_call")
}
pub(super) fn is_call(item: &Value) -> bool {
    item.as_object().is_some_and(native)
}

pub(super) fn arguments(item: &Value, history: &[Message]) -> Value {
    let id = item["video_id"].as_str().unwrap_or_default();
    let path = history
        .iter()
        .filter_map(Message::as_user)
        .flat_map(|user| user.recordings.iter().flatten())
        .find(|video| video_id(&video.path) == id)
        .map_or(id, |recording| recording.path.as_str());
    let mut args = json!({"path":path});
    if item["type"] == "video_read_call" {
        let frames = &item["frames"];
        for (key, value) in [
            ("startSeconds", &item["start_seconds"]),
            ("endSeconds", &item["end_seconds"]),
            ("modalities", &item["modalities"]),
            ("framesPerSecond", &frames["fps"]),
            (
                "width",
                frames["size"].get("width").unwrap_or(&frames["size"][0]),
            ),
            (
                "height",
                frames["size"].get("height").unwrap_or(&frames["size"][1]),
            ),
            ("crop", &frames["crop"]),
        ] {
            if !value.is_null() {
                args[key] = value.clone();
            }
        }
    }
    args
}

pub(super) fn same_connection(data: &JsonObject, account: Option<&str>, provider: &str) -> bool {
    text(data, "account") == account && text(data, "provider").is_none_or(|saved| saved == provider)
}

fn kind<'a>(
    history: &'a [Message],
    id: &str,
    account: Option<&str>,
    provider: &str,
) -> Option<&'a str> {
    history
        .iter()
        .filter_map(Message::as_assistant)
        .find_map(|answer| {
            let data = answer.provider_data.as_ref()?.as_object()?;
            if text(data, "kind") != Some("openai-responses")
                || !same_connection(data, account, provider)
            {
                return None;
            }
            let items = data.get("items")?.as_array()?;
            let item = items
                .iter()
                .find(|item| is_call(item) && item["call_id"] == id)?;
            item["type"].as_str()
        })
}

fn fragment(user: &UserMessage) -> Option<Value> {
    let mut frames = Vec::new();
    let mut output = json!({});
    let mut last: Option<f64> = None;
    for part in user.images.iter().flatten() {
        let time = part.at_seconds?;
        if part.media_type.starts_with("audio/") {
            output["audio"] = json!({"start_seconds":time,"audio_url":data_url(part)});
        } else if last.is_none_or(|previous| time > previous) {
            frames.push(json!({"timestamp_seconds":time,"image_url":data_url(part)}));
            last = Some(time);
        }
    }
    if frames.is_empty() && output["audio"].is_null() {
        return None;
    }
    output["frames"] = frames.into();
    Some(output)
}

fn output(tool: &ToolMessage, metadata: bool, history: &[Message]) -> Option<Value> {
    // The model reads why, such as too many frames, and asks for less.
    if tool.is_error == Some(true) {
        return Some(tool.content.as_str().into());
    }
    if metadata {
        let facts = tool.media_facts.as_ref()?;
        return Some(
            json!({"duration_seconds":facts.duration_seconds,"width":facts.width,"height":facts.height,"source_fps":facts.source_fps,"has_audio":facts.has_audio}),
        );
    }
    let media = history
        .iter()
        .filter_map(Message::as_user)
        .find(|u| u.media_of.as_deref() == Some(tool.tool_call_id.as_str()))?;
    fragment(media)
}

pub(super) fn reply(
    message: &Message,
    history: &[Message],
    account: Option<&str>,
    provider: &str,
) -> Option<Vec<Value>> {
    if let Some(user) = message.as_user() {
        let id = user.media_of.as_deref()?;
        return (kind(history, id, account, provider) == Some("video_read_call")).then(Vec::new);
    }
    let tool = message.as_tool()?;
    let name = kind(history, &tool.tool_call_id, account, provider)?;
    let metadata = name == "video_metadata_call";
    let result =
        output(tool, metadata, history).unwrap_or_else(|| json!("Video data unavailable."));
    let mut item = json!({"type":format!("{name}_output"),"execution":"client","call_id":tool.tool_call_id,"output":result});
    if !metadata {
        item["status"] = "completed".into();
    }
    Some(vec![item])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input_media::responses_media;
    use crate::responses::input::input_items;

    #[test]
    fn audio_input() {
        let part = serde_json::from_value(json!({"mediaType":"audio/mpeg","data":"AAAA"})).unwrap();
        assert_eq!(
            responses_media(&part).unwrap(),
            json!({"type":"input_audio","audio_url":"data:audio/mpeg;base64,AAAA"})
        );
    }

    fn history() -> Vec<Message> {
        let id = video_id("/demo.mp4");
        let items = json!([
        {"type":"video_metadata_call","call_id":"meta","video_id":id},
        {"type":"video_read_call","call_id":"read","video_id":id,"start_seconds":1,"end_seconds":3,"modalities":["frames","audio"],"frames":{"fps":2,"size":{"width":256,"height":144},"crop":{"x":0,"y":0,"width":320,"height":180}},"compression":"jpeg"}
        ]);
        let calls=items.as_array().unwrap().iter().map(|item|{
            json!({"id":item["call_id"],"name":"media_read","args":{"path":"/demo.mp4"}})
        }).collect::<Vec<_>>();
        serde_json::from_value(json!([
{"role":"user","content":"look","recordings":[{"path":"/demo.mp4","mediaType":"video/mp4"}]},
{"role":"assistant","content":"","reasoning":"","toolCalls":calls,"providerData":{"kind":"openai-responses","items":items}},
{"role":"tool","toolCallId":"meta","name":"media_read","content":"meta","mediaFacts":{"durationSeconds":4,"width":320,"height":180,"sourceFps":30,"hasAudio":true}},
{"role":"tool","toolCallId":"read","name":"media_read","content":"ok"},
{"role":"user","content":"media","mediaOf":"read","images":[{"atSeconds":1.0,"mediaType":"image/jpeg","data":"AAAA"},{"atSeconds":1.0,"mediaType":"audio/wav","data":"AAAA"}]}
])).unwrap()
    }

    #[test]
    fn native_to_media_read() {
        let history = history();
        let item = &history[1]
            .as_assistant()
            .unwrap()
            .provider_data
            .as_ref()
            .unwrap()["items"][1];
        assert_eq!(
            arguments(item, &history),
            json!({"path":"/demo.mp4","startSeconds":1,"endSeconds":3,"framesPerSecond":2,"modalities":["frames","audio"],"width":256,"height":144,"crop":{"x":0,"y":0,"width":320,"height":180}})
        );
    }
    #[test]
    fn native_results() {
        let history = history();
        let items = |i: usize| input_items(&history[i], None, true, &history, "one").unwrap();
        assert_eq!(items(0)[0]["content"][0]["type"], "input_video_reference");
        assert_eq!(items(1)[1]["compression"], "jpeg");
        assert_eq!(items(2)[0]["output"]["duration_seconds"], 4.);
        let reply = items(3);
        assert_eq!(reply[0]["type"], "video_read_call_output");
        assert_eq!(reply[0]["output"]["frames"][0]["timestamp_seconds"], 1.);
        assert_eq!(
            reply[0]["output"]["audio"]["audio_url"],
            "data:audio/wav;base64,AAAA"
        );
        assert!(items(4).is_empty());
    }

    #[test]
    fn ordinary_function_fallback() {
        let history = history();
        for (account, native) in [(None, false), (Some("another"), true)] {
            let items =
                |i: usize| input_items(&history[i], account, native, &history, "one").unwrap();
            assert_eq!(items(1)[1]["type"], "function_call");
            assert_eq!(items(3)[0]["type"], "function_call_output");
            assert_eq!(items(4)[0]["role"], "user");
        }
    }
}
