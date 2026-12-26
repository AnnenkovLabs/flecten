use std::sync::{Arc, Mutex};

use fl_base::{Abort, BoxFuture, Result, codes};
use fl_delegation::delivery::{NextTurn, deliver_modules, deliver_skills};
use fl_events::hooks::HookDefinitions;
use fl_events::module_surface::{ModuleDelivery, ModuleSurfaceInput};
use fl_events::{EventKind, Message, ToolResult};
use fl_ports::{ModuleSessionPort, Services, SkillDelivery, SkillSessionPort, ToolContext};
use fl_proto::modules::ModuleReference;

use crate::support::{Events, Tools};

struct Modules(String);

impl ModuleSessionPort for Modules {
    fn share_session<'a>(&'a self, _: &'a str, _: &'a str) -> BoxFuture<'a, Result<()>> {
        Box::pin(async { Ok(()) })
    }

    fn services(&self, _: Option<&str>) -> Arc<dyn Services> {
        unimplemented!()
    }

    fn prepare<'a>(&'a self, _: &'a str, _: &'a [Message], _: Abort) -> BoxFuture<'a, Result<()>> {
        Box::pin(async { Ok(()) })
    }

    fn before_turn<'a>(
        &'a self,
        _: &'a str,
        _: &'a [Message],
        _: Abort,
    ) -> BoxFuture<'a, Result<Option<ModuleDelivery>>> {
        let references = vec![ModuleReference {
            name: "maps".into(),
            revision: "1".into(),
            requested: true,
            context_revision: None,
        }];
        let text = self.0.clone();
        Box::pin(async move { Ok(Some(ModuleDelivery { text, references })) })
    }

    fn hooks(&self, _: &str) -> HookDefinitions {
        HookDefinitions::default()
    }

    fn invoke_surface(
        &self,
        _: ModuleSurfaceInput,
        _: ToolContext,
    ) -> BoxFuture<'static, Result<ToolResult>> {
        unimplemented!()
    }

    fn close<'a>(&'a self, _: &'a str) -> BoxFuture<'a, Result<()>> {
        Box::pin(async { Ok(()) })
    }
}

#[derive(Default)]
struct Skills(Mutex<Vec<usize>>);

impl SkillSessionPort for Skills {
    fn before_turn<'a>(
        &'a self,
        _: &'a str,
        _: &'a [Message],
        max_tokens: usize,
    ) -> BoxFuture<'a, Result<Option<SkillDelivery>>> {
        self.0.lock().unwrap().push(max_tokens);
        let delivery = SkillDelivery {
            text: "Use the skill.".into(),
            references: Vec::new(),
        };
        Box::pin(async { Ok(Some(delivery)) })
    }
}

#[tokio::test]
async fn module_text_is_appended_and_recorded_unless_it_overflows_the_context() {
    let events = Events::default();
    let (emit, signal) = (events.sink(), Abort::new());
    let turn = NextTurn {
        session_id: "chat",
        system: "system",
        tools: &Tools(Vec::new()),
        context_window: 4_000,
        working_set_tokens: None,
        reserve_tokens: 1_000,
        signal: &signal,
        emit: &emit,
    };
    let mut messages = vec![Message::user("Hello".into())];
    deliver_modules(&Modules("Instructions".into()), &mut messages, turn)
        .await
        .unwrap();
    let added = messages[1].as_user().unwrap();
    assert!(added.synthetic && added.content == "Instructions");
    assert_eq!(added.module_references.as_ref().unwrap()[0].name, "maps");
    let [EventKind::NoticeApplied(notice)] = &events.all()[..] else {
        panic!("one notice")
    };
    assert_eq!(
        (notice.text.as_str(), notice.internal),
        ("Instructions", None)
    );
    assert_eq!(notice.module_references, added.module_references);

    let long = Modules("word ".repeat(4_000));
    let error = deliver_modules(&long, &mut messages, turn)
        .await
        .unwrap_err();
    assert_eq!(error.code, codes::CONTEXT_OVERFLOW);
    assert_eq!((messages.len(), events.all().len()), (2, 1));
}

#[tokio::test]
async fn skills_get_a_share_of_the_smaller_window() {
    let events = Events::default();
    let (emit, signal, skills) = (events.sink(), Abort::new(), Skills::default());
    let turn = NextTurn {
        session_id: "chat",
        system: "",
        tools: &Tools(Vec::new()),
        context_window: 100_001,
        working_set_tokens: None,
        reserve_tokens: 0,
        signal: &signal,
        emit: &emit,
    };
    let mut messages = Vec::new();
    deliver_skills(&skills, &mut messages, turn).await.unwrap();
    let small = NextTurn {
        working_set_tokens: Some(10_000),
        ..turn
    };
    deliver_skills(&skills, &mut messages, small).await.unwrap();
    assert_eq!(*skills.0.lock().unwrap(), [15_000, 1_500]);
    assert_eq!((messages.len(), events.all().len()), (2, 2));
}
