//! The output of a terminal command on the card of its call, while the command runs.

use std::sync::{Arc, Mutex, PoisonError};

use fl_base::redact::RedactionStream;
use fl_ports::ToolContext;
use fl_ports::{
    OutputChannel, OutputGuard, Subscription, TerminalEvent, TerminalSession, TextSink,
};
use fl_text::AnsiStripper;

use crate::support::output_sink;

/// Shows the output of a terminal until it is finished. Secrets stay out, also those that come in
/// two pieces.
pub(super) struct TerminalStream {
    sink: TextSink,
    clean: Arc<Mutex<Clean>>,
    subscription: Subscription,
}

/// A guard shows nothing before it has seen everything; redaction works as the text comes.
enum Clean {
    Guard(Box<dyn OutputGuard>),
    Redact(Box<RedactionStream>, AnsiStripper),
}

impl Clean {
    fn push(&mut self, data: &str) -> String {
        match self {
            Self::Guard(guard) => {
                guard.push(data, OutputChannel::Stdout);
                String::new()
            }
            Self::Redact(redaction, stripper) => redaction.push(&stripper.push(data)),
        }
    }

    fn finish(&mut self) -> String {
        match self {
            Self::Guard(guard) => guard.finish(),
            Self::Redact(redaction, _) => redaction.finish(),
        }
    }
}

impl TerminalStream {
    /// Nothing where nobody watches the call.
    pub fn start(session: &dyn TerminalSession, context: &ToolContext) -> Option<Self> {
        let sink = output_sink(context)?;
        let clean = Arc::new(Mutex::new(match &context.provider_protection {
            Some(protection) => Clean::Guard(protection.output_guard()),
            None => Clean::Redact(
                Box::new(RedactionStream::new(&context.secrets)),
                AnsiStripper::default(),
            ),
        }));
        let (shown, cleaning) = (sink.clone(), clean.clone());
        let subscription = session.on_event(Arc::new(move |event| {
            if let TerminalEvent::Data { data, .. } = event {
                show(&shown, &with(&cleaning, |clean| clean.push(data)));
            }
        }));
        Some(Self {
            sink,
            clean,
            subscription,
        })
    }

    pub fn finish(self) {
        drop(self.subscription);
        show(&self.sink, &with(&self.clean, Clean::finish));
    }
}

fn with(clean: &Mutex<Clean>, work: impl FnOnce(&mut Clean) -> String) -> String {
    work(&mut clean.lock().unwrap_or_else(PoisonError::into_inner))
}

fn show(sink: &TextSink, text: &str) {
    if !text.is_empty() {
        sink(text);
    }
}
