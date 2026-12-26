//! What the crates above the loop put into it.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use fl_agent_context::LoopOptions;
use fl_base::Abort;
use fl_events::provider::ModelRequest;
use fl_ports::{ModelProvider, ModelStream, OnRateLimit, RegistryMaker, Services};
use fl_prompt::goal::{GoalState, RetryPolicy};

/// Sends a request to a model, through the modules that wrap this step.
pub type OpenModelStream = Arc<
    dyn Fn(
            Arc<dyn ModelProvider>,
            ModelRequest,
            Abort,
            Option<Arc<dyn Services>>,
            Option<OnRateLimit>,
        ) -> ModelStream
        + Send
        + Sync,
>;

/// The steps other subsystems do for the loop.
#[derive(Clone)]
pub struct LoopParts {
    pub model_stream: OpenModelStream,
    /// Makes the registry for the one tool of a call inside a call.
    pub nested: RegistryMaker,
}

/// One run of the agent.
#[derive(Clone)]
pub struct LoopRun {
    pub prompt: String,
    pub options: LoopOptions,
    /// What the run has to reach; without a goal it ends with the answer of the model.
    pub goal: Option<Arc<Mutex<GoalState>>>,
    /// Without a policy the first failure of a provider ends the run.
    pub retry: Option<Arc<Mutex<RetryPolicy>>>,
    pub parts: LoopParts,
}

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
