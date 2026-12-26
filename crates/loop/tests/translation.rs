//! A model that works in English for a user who reads Russian.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use fl_base::Abort;
use fl_events::provider::StopReason;
use fl_events::{EventKind, Message, UsagePrice};
use fl_loop::translation::{LanguageRun, TranslationClient};
use fl_ports::testing::{ScriptedProvider, Turn};
use fl_ports::{
    LanguageOptions, LanguageStart, PromptTextPart, RunLanguage, SessionLanguage, Translation,
    TranslationUsage, Translator,
};
use serde_json::{Value, json};

use crate::support::{call, chat, done, receipt, says, text};

fn reply(args: Value) -> Turn {
    vec![
        call("t", "translation_result", args),
        receipt(10, 5),
        done(StopReason::ToolUse),
    ]
}

fn translated(language: &str, texts: &[&str]) -> Turn {
    reply(json!({"sourceLanguage": language, "allEnglish": language == "en", "texts": texts}))
}

fn client(turns: Vec<Turn>) -> (Arc<TranslationClient>, Arc<ScriptedProvider>) {
    let provider = ScriptedProvider::new(turns);
    let client = TranslationClient::new(provider.clone(), Duration::from_secs(5), None);
    (Arc::new(client), provider)
}

struct Run {
    language: Arc<LanguageRun>,
    usages: Arc<Mutex<Vec<TranslationUsage>>>,
    failures: Arc<Mutex<usize>>,
}

fn run(turns: Vec<Turn>, setting: &str) -> Run {
    let usages = Arc::<Mutex<Vec<TranslationUsage>>>::default();
    let failures = Arc::<Mutex<usize>>::default();
    let (log, count) = (usages.clone(), failures.clone());
    let price: UsagePrice = Arc::new(|_| Some(0.0));
    let language = LanguageRun::new(LanguageStart {
        options: LanguageOptions {
            client: client(turns).0,
            language: setting.to_owned(),
            price,
            provider_id: "t".to_owned(),
        },
        signal: Abort::new(),
        on_usage: Arc::new(move |usage| log.lock().unwrap().push(usage)),
        on_failure: Arc::new(move || *count.lock().unwrap() += 1),
    });
    Run {
        language: Arc::new(language),
        usages,
        failures,
    }
}

async fn translate(client: &TranslationClient, text: &str) -> fl_base::Result<Translation> {
    client
        .translate(text, "en", Abort::new(), Arc::new(|_| {}))
        .await
}

#[tokio::test]
async fn english_stays_as_it_is_and_costs_one_request() {
    let (client, provider) = client(vec![translated("en", &[])]);
    for _ in 0..2 {
        let result = translate(&client, "Keep  THIS\nexactly.").await.unwrap();
        assert_eq!(result.text, "Keep  THIS\nexactly.");
        assert_eq!(result.language, "en");
    }
    let requests = provider.requests();
    assert_eq!(requests.len(), 1);
    let asked = requests[0].messages[0].content();
    assert!(asked.starts_with("# Target language\n\nen\n\n"));
    assert!(asked.contains("Segment 1"));
    assert_eq!(
        (requests[0].max_tokens, requests[0].unforced_max_tokens),
        (1024, Some(5120))
    );
}

#[tokio::test]
async fn a_mixed_text_translates_what_is_not_english() {
    let answer = json!({
        "sourceLanguage": "en", "allEnglish": false,
        "texts": ["Work carefully.", "Keep the API."],
    });
    let (client, _) = client(vec![reply(answer)]);
    let result = translate(&client, "Work carefully.\n\nСохрани API.")
        .await
        .unwrap();
    assert_eq!(result.text, "Work carefully.\n\nKeep the API.");
}

#[tokio::test]
async fn a_broken_answer_is_refused() {
    let whole = || translated("ru", &["Fix"]);
    let cut = || vec![whole().remove(0), done(StopReason::MaxTokens)];
    let twice = || whole().into_iter().chain(whole()).collect::<Turn>();
    let turns = [
        translated("ru", &[]),
        translated("ru", &[""]),
        translated("nonsense!", &["Fix"]),
        twice(),
        cut(),
        reply(json!({"texts": ["Fix"]})),
        vec![
            call("x", "other_tool", json!({})),
            done(StopReason::ToolUse),
        ],
        says("Fix"),
    ];
    for turn in turns {
        let (client, _) = client(vec![turn]);
        translate(&client, "Исправь").await.unwrap_err();
    }
}

#[tokio::test]
async fn an_old_chat_keeps_the_language_of_its_user() {
    let run = run(
        vec![translated("en", &[]), translated("ru", &["Fix it."])],
        "auto",
    );
    let mut history = vec![Message::user("Почини.".to_owned())];
    let input = run
        .language
        .prepare("Continue.", "Continue.", &mut history, true)
        .await;
    assert_eq!(input.unwrap(), "Continue.");
    assert_eq!(run.language.language(), "ru");
    let message = history[0].as_user().unwrap();
    assert_eq!(message.content, "Fix it.");
    assert_eq!(message.source_language.as_deref(), Some("ru"));
    assert!(message.working_language.is_some());
    assert_eq!(run.usages.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn the_instructions_stay_in_front_of_what_changes() {
    let run = run(vec![translated("ru", &["Keep tests clean."])], "auto");
    let part = |text: &str, english, dynamic| PromptTextPart {
        text: text.to_owned(),
        english,
        dynamic,
        ..PromptTextPart::default()
    };
    let parts = [
        part("BASE_EN", true, false),
        part("# Environment\nDate", true, true),
        part("Держи тесты чистыми.", false, false),
    ];
    let whole = "BASE_EN\n\n# Environment\nDate\n\nДержи тесты чистыми.";
    let system = run.language.system(whole, Some(&parts)).await.unwrap();
    assert!(system.text.starts_with("BASE_EN\n\nKeep tests clean.\n\n"));
    assert!(system.text.ends_with("\n\n# Environment\nDate"));
    let texts: Vec<&str> = system.parts.iter().map(|part| part.text.as_str()).collect();
    assert_eq!(texts.join("\n\n"), system.text);
    assert!(system.parts.iter().all(|part| part.english));
    run.language
        .system("another", Some(&parts))
        .await
        .unwrap_err();
}

#[tokio::test]
async fn a_failed_request_names_the_translator() {
    let run = run(vec![says("no tool")], "auto");
    let error = run.language.input("Почини.").await.unwrap_err();
    assert_eq!(
        error.message,
        "Could not translate request (t / scripted-model). Translation was incomplete"
    );
}

/// A run with an answer in English for a user who reads Russian.
async fn answer(turns: Vec<Turn>, worker: Vec<Turn>) -> (Run, crate::support::Chat) {
    let mut start = vec![translated("ru", &["Fix it."])];
    start.extend(turns);
    let run = run(start, "auto");
    let input = run
        .language
        .prepare("Почини.", "Почини.", &mut Vec::new(), false)
        .await;
    let mut chat = chat(worker, vec![]);
    chat.run.prompt = input.unwrap();
    chat.run.options.base.language = Some(run.language.clone());
    (run, chat)
}

#[tokio::test]
async fn the_user_reads_the_translation_and_the_model_its_own_words() {
    let (_, chat) = answer(
        vec![translated("en", &["Всё готово."])],
        vec![says("<summary><p>All done.</p></summary>")],
    )
    .await;
    let result = chat.go().await.unwrap();
    assert_eq!(result.summary, "<p>All done.</p>");
    assert_eq!(
        result.messages[1].content(),
        "<summary><p>All done.</p></summary>"
    );
    let events = chat.events();
    let shown: String = events
        .iter()
        .filter_map(|event| match event {
            EventKind::MessageDelta { text } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert!(
        shown.contains("Всё готово.") && !shown.contains("All done."),
        "{shown}"
    );
    let finished = events.iter().find_map(|event| match event {
        EventKind::MessageFinished(message) => Some(message),
        _ => None,
    });
    let finished = finished.unwrap();
    let display = finished.display.as_ref().unwrap();
    assert_eq!(display.summary.as_deref(), Some("<p>Всё готово.</p>"));
    assert_eq!(finished.summary.as_deref(), Some("<p>All done.</p>"));
}

#[tokio::test]
async fn an_answer_that_cannot_be_translated_is_shown_as_it_is() {
    let (run, chat) = answer(
        vec![says("no tool")],
        vec![says("<summary>All done.</summary>")],
    )
    .await;
    let result = chat.go().await.unwrap();
    assert_eq!(result.summary, "All done.");
    assert_eq!(chat.provider.requests().len(), 1);
    assert_eq!(*run.failures.lock().unwrap(), 1);
}

#[tokio::test]
async fn long_answers_are_shown_while_they_are_written() {
    let start: String = (1..=8)
        .map(|number| format!("Step number {number} is completed. "))
        .collect();
    let turn = vec![text(&start), text("Tail"), done(StopReason::End)];
    let (_, mut chat) = answer(
        vec![
            translated("en", &["Перевод один."]),
            translated("en", &["Хвост"]),
        ],
        vec![turn],
    )
    .await;
    chat.run.options.response_format = Some(fl_ports::ResponseFormat::Conversation);
    let result = chat.go().await.unwrap();
    assert_eq!(result.summary, format!("{}Tail", start));
    let shown: String = chat
        .events()
        .iter()
        .filter_map(|event| match event {
            EventKind::MessageDelta { text } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(shown, "Перевод один. Хвост");
}
