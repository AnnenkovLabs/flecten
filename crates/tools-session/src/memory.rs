//! `memory`: the notes of the project.

use std::sync::Arc;

use fl_base::{BoxFuture, Result};
use fl_events::ToolResult;
use fl_events::memory_command::MemoryCommand;
use fl_ports::{ArgumentIssue, InputSchema, Tool, ToolContext, ToolSpec};
use serde_json::{Value, json};

use crate::input::refused;
use crate::util::{self, fail};

pub fn memory_tool() -> Arc<dyn Tool> {
    Arc::new(Memory {
        spec: util::spec(&fl_base::schema!("tools/memory.json")),
        read_only: false,
    })
}

/// The same tool for a subagent, which only reads.
pub fn memory_read_tool() -> Arc<dyn Tool> {
    Arc::new(Memory {
        spec: util::spec(&fl_base::schema!("tools/memory.subagent.json")),
        read_only: true,
    })
}

struct Memory {
    spec: ToolSpec,
    read_only: bool,
}

impl Tool for Memory {
    fn spec(&self) -> &ToolSpec {
        &self.spec
    }

    fn input_schema(&self) -> InputSchema<'_> {
        InputSchema::Unchecked
    }

    fn refine(&self, args: Value) -> std::result::Result<Value, Vec<ArgumentIssue>> {
        let parsed = if self.read_only {
            MemoryCommand::parse_read(args.clone())
        } else {
            MemoryCommand::parse(args.clone())
        };
        match parsed {
            Ok(MemoryCommand::Save(record)) => {
                let mut save = json!(record);
                save["operation"] = "save".into();
                // What was filled in follows what was sent.
                for key in ["kind", "priority"]
                    .into_iter()
                    .filter(|key| args.get(*key).is_none())
                {
                    if let Some(value) =
                        save.as_object_mut().and_then(|save| save.shift_remove(key))
                    {
                        save[key] = value;
                    }
                }
                Ok(save)
            }
            Ok(MemoryCommand::Reconcile { save, forget }) => {
                Ok(json!({ "operation": "reconcile", "save": save, "forget": forget }))
            }
            Ok(_) => Ok(args),
            Err(error) => Err(refused(&self.spec.parameters, "operation", &args, error)),
        }
    }

    fn execute(&self, args: Value, context: ToolContext) -> BoxFuture<'static, Result<ToolResult>> {
        match context.memory {
            Some(memory) => Box::pin(async move { Ok(memory.execute(args).await) }),
            None => util::done(fail(
                "Project memory is not available in this execution scope.",
            )),
        }
    }
}
