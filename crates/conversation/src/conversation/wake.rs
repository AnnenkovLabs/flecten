//! When the Talker hears of the Worker: by a run of the program, or within a run in progress.

use std::sync::Arc;

use fl_base::strings::trim;
use fl_base::task;
use fl_events::command::RunCommand;
use fl_events::event::MessageFinished;
use fl_events::{AssistantMessage, Command, Event, EventKind, UserMessage};
use fl_provider_wire::{QuotaScope, rate_limit_delay};
use serde_json::{Value, json};

use super::core::Core;
use crate::worker::notices::{Halt, Notice, Plan, Situation, message};

impl Core {
    /// How the chat stands; `None` when the Worker may wake nobody.
    fn situation(&self) -> Option<Situation> {
        let (executing, roles) = {
            let state = self.state();
            if state.disposed || state.muted {
                return None;
            }
            (state.run.executing, state.roles.clone())
        };
        let quota = QuotaScope {
            provider_id: roles.talker.provider_id.clone(),
            model: Some(roles.talker.model.clone()),
            group: None,
        };
        Some(Situation {
            can_wake: rate_limit_delay(&quota).is_zero(),
            talker_idle: !self.talker.is_busy(),
            worker_active: executing && self.worker.peek().approvals == 0,
        })
    }

    /// Looks whether something waits for the Talker, and when to tell him.
    pub fn schedule(self: &Arc<Self>) {
        let Some(now) = self.situation() else {
            return;
        };
        let plan = self.state().notices.plan(now);
        match plan {
            Some(Plan::Wake(id)) => self.mail.post(move |core| core.wake(id)),
            Some(Plan::Update(id, delay)) => {
                let timer = self.after(delay, move |core| core.update_talker(id));
                self.state().notices.arm(id, timer);
            }
            None => {}
        }
    }

    fn wake(self: &Arc<Self>, id: u64) {
        if !self.state().notices.wake_due(id) {
            return;
        }
        self.settle_halt();
        // The end of a run in progress looks again.
        if self.talker.is_busy() {
            return;
        }
        let (result, notice) = {
            let mut state = self.state();
            if state.disposed || state.muted {
                return;
            }
            let result = state.notices.get(Notice::Result).map(str::to_owned);
            (result, state.notices.take())
        };
        if let Some(notice) = notice {
            self.tell_talker(notice, result);
        }
    }

    fn update_talker(self: &Arc<Self>, id: u64) {
        if !self.state().notices.update_due(id) {
            return;
        }
        if !self.situation().is_some_and(Situation::is_ready) {
            return;
        }
        let update = self.state().notices.take_update();
        if let Some(update) = update {
            self.tell_talker(update, None);
        }
    }

    /// Starts a run of the Talker. `result` comes back when he cannot run.
    fn tell_talker(self: &Arc<Self>, prompt: String, result: Option<String>) {
        let run = self.talker.send(Command::Run(Box::new(RunCommand {
            prompt,
            session_id: Some(self.parent_id.clone()),
            internal: true,
            ..RunCommand::default()
        })));
        let core = self.clone();
        let work = async move {
            let failure = run.await.err();
            core.mail.post(move |core| {
                if let Some(error) = failure {
                    if let Some(result) = result {
                        core.state().notices.put_back(result);
                    }
                    // A message of the user that came first is no failure.
                    if !core.talker.is_busy() {
                        core.report(&error);
                    }
                }
                core.schedule();
            });
        };
        task::spawn("talker wake", Box::pin(work));
    }

    /// Takes in an incident of the Worker, or with `None` its end.
    pub fn alert(self: &Arc<Self>, message: Option<String>) {
        let is_alert = message.is_some();
        let is_news = {
            let mut state = self.state();
            match message {
                Some(message) => state.notices.put(Notice::Watchdog, message),
                None => state.notices.drop_alert(),
            }
            std::mem::replace(&mut state.alerted, is_alert) || is_alert
        };
        if is_alert {
            self.schedule();
        }
        // Every run ends with an end of all incidents, which is news only after one.
        if let Some(state) = self.talker.peek().state.filter(|_| is_news) {
            let event = json!({
                "type": "session.state",
                "sessionId": self.parent_id,
                "state": state,
                "watchdog": self.watchdog.view(),
            });
            if let Value::Object(event) = event {
                let event = Event::new(&self.parent_id, EventKind::Unknown(event));
                self.outlet.bus.emit(&event);
            }
        }
    }

    /// Keeps the end of work that brought no result, until the Talker or the thread has it.
    pub fn halted(self: &Arc<Self>, halt: Halt) {
        if trim(&halt.text).is_empty() {
            return;
        }
        self.state().notices.set_halt(halt);
        self.settle_halt();
    }

    /// Writes the end of the work into the chat without a request. A run in progress hears of it
    /// itself: nothing may come between the calls and the results of its history.
    pub fn settle_halt(&self) {
        if self.talker.is_busy() {
            return;
        }
        let Some(halt) = self.state().notices.take_halt() else {
            return;
        };
        let notice = UserMessage {
            content: message(&halt.notice),
            synthetic: true,
            ..UserMessage::default()
        };
        let answer = AssistantMessage {
            content: halt.text.clone(),
            ..AssistantMessage::default()
        };
        self.talker
            .append_history(vec![notice.into(), answer.into()]);
        let shown = MessageFinished {
            text: halt.text,
            complete: Some(false),
            ..MessageFinished::default()
        };
        self.emit(Event::new(&self.parent_id, EventKind::MessageStarted));
        self.emit(Event::new(
            &self.parent_id,
            EventKind::MessageFinished(Box::new(shown)),
        ));
    }
}
