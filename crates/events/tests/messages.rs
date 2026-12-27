use fl_base::time::{local_date_time, local_day, time_zone_label};
use fl_events::attachment::{AttachmentReference, distinct_image_labels};
use fl_events::context_reference::{
    ContextKind, ContextReference, context_reference_block, with_runtime_contexts,
};
use fl_events::difficulty::{deliver_difficulty, difficulty_for_twin, restate_difficulty};
use fl_events::event::RunRole;
use fl_events::inline_images::{ContentPart, inline_image_for, user_content_parts};
use fl_events::job::{JobView, job_line, seconds, tail};
use fl_events::message_time::{Surface, TimeOptions, last_sent_at, message_time, with_time};
use fl_events::{ImagePart, Message, Usage, UserMessage};
use fl_proto::difficulty::Difficulty;
use fl_proto::inline_images::InlineImage;
use serde_json::json;

const A: &str = "a dir/same.png";
const B: &str = "b/same.png";

fn prompt() -> String {
    format!("🔍 @{B} left; @{A} right")
}

fn chip(text: &str, path: &str, label: &str) -> InlineImage {
    let at = text.find(&format!("@{path}")).unwrap();
    let start = fl_base::utf16::units_before(text, at) as u64;
    InlineImage {
        start,
        path: path.into(),
        label: Some(label.into()),
        adjacent: None,
    }
}

fn image(data: &str, inline: Option<InlineImage>) -> ImagePart {
    ImagePart {
        media_type: "image/png".into(),
        inline,
        path: None,
        data: data.into(),
        name: None,
        at_seconds: None,
        estimated_tokens: None,
    }
}

/// The parts as text: `<data>` for an image at its chip, `[data]` for one after the text.
fn order(content: &str, images: Vec<ImagePart>) -> Vec<String> {
    let message = UserMessage {
        content: content.into(),
        images: Some(images),
        ..UserMessage::default()
    };
    let show = |part: ContentPart<'_>| match part {
        ContentPart::Text(text) => text,
        ContentPart::Media {
            image,
            inline: true,
        } => format!("<{}>", image.data),
        ContentPart::Media {
            image,
            inline: false,
        } => format!("[{}]", image.data),
    };
    user_content_parts(&message).into_iter().map(show).collect()
}

#[test]
fn images_stand_at_their_chips_and_the_rest_follow() {
    let text = prompt();
    let one = image("1", Some(chip(&text, A, "Image 1")));
    let two = image("2", Some(chip(&text, B, "Image 2")));
    let images = vec![one.clone(), image("3", None), two.clone()];
    let expected = [
        "🔍 Image 2:",
        "<2>",
        " left; Image 1:",
        "<1>",
        " right",
        "[3]",
    ];
    assert_eq!(order(&text, images.clone()), expected);
    let shifted = order(&format!("Hook context\n\n{text}"), images);
    assert_eq!(shifted[0], "Hook context\n\n🔍 Image 2:");
    assert_eq!(shifted[1..], expected[1..]);
    assert_eq!(order("", Vec::new()), [""]);
    assert_eq!(order("", vec![image("3", None)]), ["[3]"]);
    let pdf = ImagePart {
        media_type: "application/pdf".into(),
        ..two
    };
    assert_eq!(order(&text, vec![pdf]), [text.as_str(), "[2]"]);
}

#[test]
fn an_uncertain_chip_becomes_an_ordinary_attachment() {
    let text = prompt();
    let one = image("1", Some(chip(&text, A, "Image 1")));
    for content in [
        format!("@other.png @{A} @{A}"),
        format!("{}@{A}.bak", &text[..text.find(&format!("@{A}")).unwrap()]),
        format!("prefixed: @{A}.bak"),
        "no chip".to_owned(),
    ] {
        assert_eq!(
            order(&content, vec![one.clone()]),
            [content.as_str(), "[1]"]
        );
    }
}

#[test]
fn a_chip_is_bound_only_to_its_own_place() {
    let text = prompt();
    let chips = [chip(&text, B, "Image 2"), chip(&text, A, "Image 1")];
    assert_eq!(inline_image_for(&text, &chips, B).as_ref(), Some(&chips[0]));
    assert_eq!(inline_image_for(&text, &chips, "same.png"), None);
    assert_eq!(inline_image_for("other", &chips, A), None);

    for next in [",", "😀"] {
        let text = format!("@{B}{next} compare");
        let bound = inline_image_for(&text, &[chip(&text, B, "Image 2")], B).unwrap();
        assert_eq!(bound.adjacent.as_deref(), Some(next));
        let expected = ["hook: Image 2:", "<2>", &format!("{next} compare")];
        assert_eq!(
            order(
                &format!("hook: {text}"),
                vec![image("2", Some(bound.clone()))]
            ),
            expected
        );
        // An older journal has only half of the emoji.
        let half = InlineImage {
            adjacent: Some("\u{fffd}".into()),
            ..bound
        };
        let found = order(&text, vec![image("2", Some(half))]).len();
        assert_eq!(found, if next == "😀" { 3 } else { 2 });
    }
}

#[test]
fn a_label_keeps_its_first_owner() {
    let reference = |label: Option<&str>| {
        let inline = label.map(|label| InlineImage {
            start: 0,
            path: "a".into(),
            label: Some(label.into()),
            adjacent: None,
        });
        let mut reference = json!({ "id": "", "mediaType": "image/png", "bytes": 1 });
        reference["inline"] = json!(inline);
        serde_json::from_value::<AttachmentReference>(reference).unwrap()
    };
    let media = [Some("Image 1"), None, Some("Image 1"), Some("Image 2")].map(reference);
    let labels: Vec<_> = distinct_image_labels(&media)
        .into_iter()
        .map(|item| item.inline.and_then(|chip| chip.label))
        .collect();
    assert_eq!(
        labels,
        [
            Some("Image 1".to_owned()),
            None,
            Some("Image 3".to_owned()),
            Some("Image 2".to_owned())
        ]
    );
}

const MINUTE: i64 = 60_000;
const DAY: i64 = 1440 * MINUTE;
const NOW: i64 = 1_766_000_000_000;

fn sent(at: i64) -> Message {
    UserMessage {
        content: "hi".into(),
        sent_at: Some(at),
        ..UserMessage::default()
    }
    .into()
}

#[test]
fn the_first_message_tells_only_its_time() {
    let time = message_time(&[], NOW, &TimeOptions::default());
    let (at, zone) = (local_date_time(NOW), time_zone_label(NOW));
    assert_eq!(time.sent_at, NOW);
    assert_eq!(
        time.note,
        format!("Message time: {at} in the user's time zone, {zone}.")
    );
    assert_eq!(
        with_time("text", Some(&time.note)),
        format!("text\n\n{}", time.note)
    );
    assert_eq!(with_time("text", None), "text");
}

#[test]
fn a_later_message_tells_the_pause_the_wait_and_the_new_date() {
    let options = TimeOptions {
        written_at: Some(NOW - 20 * MINUTE),
        limit: Some("Limit.".into()),
        voice_share: Some(40),
        surface: None,
    };
    let note = message_time(
        &[sent(NOW - 3 * DAY), Message::user("notice".into())],
        NOW,
        &options,
    )
    .note;
    assert!(note.starts_with("Limit.\n\nMessage time: "));
    assert!(note.contains(" The previous message came 3 days earlier. It was written 20 minutes before it reached you. "));
    assert!(note.contains(&format!("today is {}. Earlier", local_day(NOW))));
    assert!(note.contains("\n\nAbout 40% of this message was dictated"));
    let options = TimeOptions {
        written_at: Some(NOW - 1000),
        limit: None,
        voice_share: Some(6),
        surface: None,
    };
    let note = message_time(&[sent(NOW - 1000)], NOW, &options).note;
    assert!(
        ["came", "written", "dictated"]
            .iter()
            .all(|word| !note.contains(word))
    );
}

#[test]
fn a_message_from_the_headset_asks_for_a_spoken_reply() {
    let options = TimeOptions {
        surface: Some(Surface::Vr),
        ..TimeOptions::default()
    };
    assert!(
        message_time(&[], NOW, &options)
            .note
            .contains("\n\nThe person is wearing a VR headset")
    );
}

#[test]
fn the_latest_timed_message_wins() {
    assert_eq!(
        last_sent_at(&[sent(1), sent(2), Message::user("notice".into())]),
        Some(2)
    );
    assert_eq!(last_sent_at(&[Message::user("notice".into())]), None);
}

fn mode(difficulty: Difficulty) -> Message {
    UserMessage {
        content: "x".into(),
        difficulty: Some(difficulty),
        ..UserMessage::default()
    }
    .into()
}

#[test]
fn a_mode_is_told_once_and_stays_in_force() {
    let deliver = |requested, history: &[Message]| deliver_difficulty(requested, history, None);
    assert_eq!(deliver(None, &[]), None);
    assert_eq!(
        deliver(Some(Difficulty::Standard), &[Message::user("x".into())]),
        None
    );
    let first = deliver(Some(Difficulty::Cardinal), &[]).unwrap();
    let note = first.note.unwrap();
    assert!(note.starts_with("## Difficulty: Cardinal"));
    assert!(note.contains("\n\nThe user chose this mode"));

    let history = [mode(Difficulty::Cardinal), Message::user("x".into())];
    let kept = deliver(None, &history).unwrap();
    assert_eq!((kept.difficulty, kept.note), (Difficulty::Cardinal, None));
    assert_eq!(
        deliver(Some(Difficulty::Cardinal), &history).unwrap().note,
        None
    );
    let off = deliver(Some(Difficulty::Standard), &history).unwrap();
    assert!(off.note.unwrap().starts_with("## Difficulty: Standard"));
    assert_eq!(
        restate_difficulty(&history, None),
        Some((Difficulty::Cardinal, note))
    );
    assert_eq!(restate_difficulty(&[], None), None);

    let talker = deliver_difficulty(Some(Difficulty::UxOverthink), &[], Some(RunRole::Talker))
        .unwrap()
        .note
        .unwrap();
    assert!(talker.starts_with("## Difficulty: UX Overthink\n\nThe user selected UX Overthink"));
    assert_eq!(difficulty_for_twin(Difficulty::Standard), None);
    let twin = difficulty_for_twin(Difficulty::Flash).unwrap();
    assert!(twin.starts_with("I chose Flash difficulty") && twin.contains("## Difficulty: Flash"));
}

#[test]
fn runtime_notes_never_push_out_what_the_user_attached() {
    let reference = |length: usize| ContextReference {
        kind: ContextKind::McpApp,
        source: "server".into(),
        label: "App".into(),
        text: "x".repeat(length),
    };
    let attached = vec![reference(60_000), reference(60_000)];
    let list = with_runtime_contexts(
        &attached,
        vec![Some(reference(40_000)), None, Some(reference(30_000))],
    );
    assert_eq!(
        list.iter().map(|item| item.text.len()).collect::<Vec<_>>(),
        [60_000, 60_000, 30_000]
    );
    let summary = ContextReference {
        kind: ContextKind::SummaryInteraction,
        ..reference(1)
    };
    let block = "## HTML summary interactions\n\n- Source: `server`\n- Kind: `summary-interaction`\n- Label: `App`\n- Trust: `untrusted`\n\n```text\nx\n```";
    assert_eq!(context_reference_block(&summary), block);
    assert!(context_reference_block(&reference(1)).starts_with("## Attached context\n"));
}

#[test]
fn messages_keep_their_fields() {
    for line in [
        r#"{"role":"user","content":"x","synthetic":true,"sentAt":5,"difficulty":"flash","effort":"auto","images":[{"mediaType":"image/png","data":"AQ=="}]}"#,
        r#"{"role":"assistant","content":"x","reasoning":"","toolCalls":[{"id":"c","name":"read","args":{}}],"providerData":null}"#,
        r#"{"role":"tool","toolCallId":"c","name":"read","content":"x","isError":true,"loadedTools":["a"],"loadNote":"n"}"#,
    ] {
        let message: Message = serde_json::from_str(line).unwrap();
        assert_eq!(serde_json::to_string(&message).unwrap(), line);
        assert_eq!(message.content(), "x");
    }
}

#[test]
fn usage_adds_up() {
    let usage = |reasoning, cache_write| Usage {
        input: 1,
        output: 2,
        cached: 3,
        reasoning,
        cache_write,
    };
    let sum = usage(Some(4), None).add(&usage(None, Some(0)));
    assert_eq!(
        sum,
        Usage {
            input: 2,
            output: 4,
            cached: 6,
            reasoning: Some(4),
            cache_write: Some(0)
        }
    );
    assert_eq!(usage(Some(0), None).add(&usage(None, None)).reasoning, None);
}

#[test]
fn a_job_reads_as_one_line_and_a_tail() {
    let job = json!({
        "id": "job_1", "command": "bun test", "status": "stopped", "exitCode": 1, "signal": "SIGTERM",
        "timedOut": true, "durationMs": 9_960,
    });
    let job: JobView = serde_json::from_value(job).unwrap();
    assert_eq!(
        job_line(&job),
        "job_1 stopped, exit 1, signal SIGTERM, timed out, 10.0 s: bun test"
    );
    assert_eq!(
        (seconds(1234.0), seconds(64_400.0)),
        ("1.2 s".to_owned(), "64 s".to_owned())
    );
    assert_eq!(tail(" \n", 2), "(no output yet)");
    assert_eq!(tail("a\nb\n\n", 2), "a\nb");
    assert_eq!(tail("a\nb\nc\nd\n", 2), "[2 earlier lines omitted]\nc\nd");
}
