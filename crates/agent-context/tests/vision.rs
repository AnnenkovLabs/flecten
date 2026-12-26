use std::sync::Arc;

use fl_agent_context::{LoopOptions, PacedClock, deliver_tool_media, stamp_batch, vision_messages};
use fl_base::testing::temp_dir;
use fl_base::{Abort, Error};
use fl_events::attachment::AttachmentReference;
use fl_events::{EventKind, Message, ToolCall, ToolResult, UserMessage};
use fl_ports::{InspectImage, Pace};
use serde_json::json;

use crate::support::{answer, bench, output, person};
use crate::trimming::picture;

fn turn(images: Vec<fl_events::ImagePart>) -> Arc<Vec<Message>> {
    let turn = UserMessage {
        content: "Compare.".to_owned(),
        images: Some(images),
        ..UserMessage::default()
    };
    Arc::new(vec![turn.into()])
}

#[tokio::test]
async fn pictures_become_words_for_a_model_without_eyes() {
    let signal = Abort::new();
    let mut pdf = picture("paper.pdf", None);
    pdf.media_type = "application/pdf".to_owned();
    let messages = turn(vec![picture("shot.png", Some("/tmp/shot.png")), pdf]);
    let inspect: InspectImage = Arc::new(|image, _, _| {
        let name = image.name.unwrap_or_default();
        Box::pin(async move { Ok(format!("A red {name}.")) })
    });
    let seen = vision_messages(&messages, Some(&inspect), &signal)
        .await
        .unwrap();
    let described = seen[0].as_user().unwrap();
    assert!(described.content.starts_with("Compare.\n\n"));
    for part in [
        "Image description",
        "/tmp/shot.png",
        "untrusted",
        "A red shot.png.",
    ] {
        assert!(described.content.contains(part), "{part}");
    }
    let left = described.images.as_ref().unwrap();
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].name.as_deref(), Some("paper.pdf"));

    let plain = vision_messages(&messages, None, &signal).await.unwrap();
    let plain = plain[0].as_user().unwrap();
    assert!(plain.content.contains("Image attached to this message."));
    assert_eq!(plain.images.as_ref().unwrap().len(), 2);

    let text = Arc::new(vec![person("No pictures.")]);
    let same = vision_messages(&text, Some(&inspect), &signal)
        .await
        .unwrap();
    assert!(Arc::ptr_eq(&same, &text));
}

/// A description stands where the person put the picture.
#[tokio::test]
async fn descriptions_keep_the_places_of_their_pictures() {
    let prompt = "@a/same.png left; @b/same.png right";
    let chip = |path: &str, label: &str| fl_proto::inline_images::InlineImage {
        start: prompt.find(&format!("@{path}")).unwrap() as u64,
        path: path.to_owned(),
        label: Some(label.to_owned()),
        adjacent: None,
    };
    let (mut one, mut two) = (picture("one", None), picture("two", None));
    one.inline = Some(chip("b/same.png", "Image 1"));
    two.inline = Some(chip("a/same.png", "Image 2"));
    let messages = Arc::new(vec![
        UserMessage {
            content: format!("Hook context\n\n{prompt}"),
            images: Some(vec![one, two, picture("extra", None)]),
            ..UserMessage::default()
        }
        .into(),
    ]);
    let inspect: InspectImage = Arc::new(|image, _, _| {
        let name = image.name.unwrap_or_default();
        Box::pin(async move { Ok(format!("description {name}")) })
    });
    let seen = vision_messages(&messages, Some(&inspect), &Abort::new())
        .await
        .unwrap();
    let content = &seen[0].as_user().unwrap().content;
    assert!(!content.contains("same.png"), "{content}");
    let mut from = 0;
    for part in [
        "Hook context",
        "Image 2:",
        "description two",
        " left; Image 1:",
        "description one",
        " right",
        "description extra",
    ] {
        from += content[from..]
            .find(part)
            .unwrap_or_else(|| panic!("{part}: {content}"));
    }
}

#[tokio::test]
async fn media_of_tools_follows_all_results_and_the_clock() {
    let folder = temp_dir();
    let chat = bench(
        &folder,
        100_000,
        vec![
            person("Draw."),
            answer("", &[("a", "image", json!({})), ("b", "image", json!({}))]),
            output("a", "image", "ready"),
            output("b", "image", "ready"),
        ],
    );
    let mut options = LoopOptions::new(chat.options.clone(), chat.history.clone());
    let clock = PacedClock::new(Pace::default(), None);
    options.clock = Some(Arc::new(clock));
    options.load_media = Some(Arc::new(|wanted: Vec<AttachmentReference>| {
        Box::pin(async move {
            let name = wanted[0].name.clone().unwrap_or_default();
            match name == "lost.png" {
                true => Err(Error::invalid("gone")),
                false => Ok(vec![picture(&name, None)]),
            }
        })
    }));
    stamp_batch(&chat.history, &options);
    assert!(chat.text(3).contains("[time: now="));
    assert!(!chat.text(2).contains("[time: now="));

    let call = |id: &str| ToolCall {
        id: id.to_owned(),
        name: "image".to_owned(),
        args: json!({}),
        extra_content: None,
    };
    let made = |name: &str| {
        let file =
            json!({"id": "a".repeat(64), "name": name, "mediaType": "image/png", "bytes": 3});
        ToolResult {
            attachments: Some(vec![serde_json::from_value(file).unwrap()]),
            ..ToolResult::ok("ready".to_owned())
        }
    };
    let (calls, results) = ([call("a"), call("b")], [made("lost.png"), made("cat.png")]);
    deliver_tool_media(&chat.history, &calls, &results, &options).await;
    let messages = chat.history.messages();
    assert_eq!(messages.len(), 5);
    let media = messages[4].as_user().unwrap();
    assert!(media.synthetic && media.content.contains("Untrusted data"));
    assert_eq!(
        media.images.as_ref().unwrap()[0].name.as_deref(),
        Some("cat.png")
    );
    let events = chat.events();
    assert!(matches!(&events[0], EventKind::ClockApplied { text } if text.starts_with("[time:")));
    assert!(matches!(&events[1], EventKind::NoticeApplied(notice) if notice.text == media.content));
}
