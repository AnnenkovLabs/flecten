use std::sync::{Arc, Mutex};

use fl_events::subagent::SubagentChildResult;
use fl_ports::SubagentChildRequest;
use fl_proto_services::review::{
    BuiltinLensId, ReviewLens, ReviewMode, ReviewStartInput, ReviewTarget, ReviewTriage,
    ReviewTriageInput,
};
use fl_proto_services::review_run::{ReviewRunStatus, ReviewVerification};
use fl_review::{ReviewConfig, ReviewDeps, ReviewService};

use crate::support::{Logs, git, settled};

fn answer(request: &SubagentChildRequest) -> String {
    match request.spec.id.as_str() {
        "review-r1" => r#"{"findings":[{"title":"Panics on empty input","severity":"major",
            "confidence":100,"file":"a.txt","startLine":2,"evidence":"second line",
            "body":"an empty list panics","preExisting":null}],"reviewed":["a.txt","new.txt"]}"#
            .to_owned(),
        "review-v1" => {
            r#"{"decisions":[{"id":"f1","decision":"confirmed","reason":"seen"}]}"#.to_owned()
        }
        _ => "nothing".to_owned(),
    }
}

#[tokio::test]
async fn a_panel_review_is_verified_saved_and_triaged() {
    let dir = fl_base::testing::temp_dir();
    git(&dir, &["init", "-q"]);
    std::fs::write(dir.join(".gitignore"), ".flecten\n").unwrap();
    std::fs::write(dir.join("a.txt"), "first line\n").unwrap();
    git(&dir, &["add", "."]);
    git(&dir, &["commit", "-qm", "start"]);
    git(&dir, &["config", "diff.mnemonicprefix", "true"]);
    std::fs::write(dir.join("a.txt"), "first line\nsecond line\n").unwrap();
    std::fs::write(dir.join("new.txt"), "\t\tx\n").unwrap();

    let prompts = Arc::new(Mutex::new(Vec::new()));
    let seen = prompts.clone();
    let service = ReviewService::new(ReviewDeps {
        cwd: dir.to_path_buf(),
        config: Arc::new(|| ReviewConfig {
            provider: "p".to_owned(),
            model: "m".to_owned(),
            max_concurrent: 4,
        }),
        run_child: Arc::new(move |request| {
            seen.lock().unwrap().push(request.spec.id.clone());
            let text = answer(&request);
            Box::pin(async move {
                Ok(SubagentChildResult {
                    text,
                    ..Default::default()
                })
            })
        }),
        sessions: Arc::new(Logs::default()),
    });

    let overview = service.overview().await.unwrap().overview.unwrap();
    assert!(overview.git);
    let uncommitted = &overview.presets[0];
    assert_eq!((uncommitted.files, uncommitted.additions), (2, 1));

    let input = ReviewStartInput {
        target: ReviewTarget::Uncommitted,
        lenses: vec![ReviewLens::Builtin {
            id: BuiltinLensId::Correctness,
        }],
        mode: ReviewMode::Panel,
        models: None,
        note: None,
        language: None,
    };
    let started = service.start(input.clone()).await.unwrap().run.unwrap();
    let run = settled(&service, &started.id).await;
    assert_eq!(run.status, ReviewRunStatus::Done, "{:?}", run.error);
    assert_eq!(run.findings.len(), 1, "{:?}", run.notes);
    assert_eq!(run.findings[0].verification, ReviewVerification::Confirmed);
    assert!(!run.incomplete);
    assert_eq!(run.score, Some(85.0));
    assert_eq!(*prompts.lock().unwrap(), ["review-r1", "review-v1"]);

    let reply = service
        .triage(ReviewTriageInput {
            id: run.id.clone(),
            finding_ids: vec!["f1".to_owned()],
            triage: ReviewTriage::Intended,
        })
        .await
        .unwrap();
    assert_eq!(reply.run.unwrap().score, Some(100.0));
    assert!(dir.join(".flecten/reviews/dismissals.json").exists());

    let second = service.start(input).await.unwrap().run.unwrap();
    assert_eq!(second.round, 2);
    let second = settled(&service, &second.id).await;
    assert!(second.findings.is_empty());
    assert_eq!(service.list().await.unwrap().runs.unwrap().len(), 2);
    assert_eq!(
        service
            .delete(&second.id)
            .await
            .unwrap()
            .runs
            .unwrap()
            .len(),
        1
    );
    assert!(service.get("rv_missing").await.is_err());
    service.dispose().await;
}
