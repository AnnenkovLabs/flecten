//! Brings saved model settings up to what the provider says now, keeping the user's edits.

use fl_config::ModelConfig;
use indexmap::IndexMap;
use serde::Serialize;

/// The fields of one model that changed.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ModelDiffEntry {
    pub id: String,
    pub fields: Vec<String>,
}

/// The models after the update and what it did.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ActualizeResult {
    pub models: IndexMap<String, ModelConfig>,
    pub added: Vec<String>,
    pub removed: Vec<String>,
    pub updated: Vec<ModelDiffEntry>,
}

/// An automatic refresh: fields that differ from their last automatic value are the user's.
#[derive(Debug, Clone, Copy, Default)]
pub struct ActualizeOptions<'a> {
    pub baseline: Option<&'a IndexMap<String, ModelConfig>>,
    pub overwrite_manual: bool,
}

macro_rules! take {
    ($merge:ident, $($field:ident => $name:literal),+) => {$(
        if let Some(value) = &$merge.incoming.$field
            && $merge.current.$field.as_ref() != Some(value)
        {
            let protected = $merge.guarded && match $merge.baseline {
                Some(baseline) => $merge.current.$field != baseline.$field,
                None => $merge.current.$field.is_some(),
            };
            if !protected {
                $merge.merged.$field = Some(value.clone());
                $merge.fields.push($name.to_owned());
            }
        }
    )+};
}

struct Merge<'a> {
    current: &'a ModelConfig,
    incoming: &'a ModelConfig,
    baseline: Option<&'a ModelConfig>,
    guarded: bool,
    merged: ModelConfig,
    fields: Vec<String>,
}

impl Merge<'_> {
    fn facts(&mut self) {
        take!(self,
            protocol => "protocol", context => "context", input => "input", output => "output",
            tools => "tools", reasoning => "reasoning", reasoning_mode => "reasoningMode",
            reasoning_levels => "reasoningLevels", reasoning_budget => "reasoningBudget",
            reasoning_toggle => "reasoningToggle", vision => "vision",
            temperature => "temperature", structured_output => "structuredOutput",
            audio => "audio",video => "video", pdf => "pdf", computer_use => "computerUse",
            prompt_cache => "promptCache", parallel_tool_calls => "parallelToolCalls",
            interleaved_reasoning => "interleavedReasoning", cost => "cost",
            knowledge => "knowledge", release_date => "releaseDate",
            open_weights => "openWeights", attachment => "attachment",
            modalities => "modalities", canonical_id => "canonicalId", source => "source"
        );
    }

    /// A protected manual limit can conflict with fresh facts; the last valid limits stay.
    fn keep_limits_valid(&mut self) {
        let over = |limit: Option<u64>| limit.zip(self.merged.context).is_some_and(|(l, c)| l > c);
        if !over(self.merged.input) && !over(self.merged.output) {
            return;
        }
        self.merged.context = self.current.context;
        self.merged.input = self.current.input;
        self.merged.output = self.current.output;
        self.fields
            .retain(|field| !["context", "input", "output"].contains(&field.as_str()));
    }

    /// Only this one flag of `compat` comes from the provider; the rest is the user's.
    fn effort_updates(&mut self) {
        let flag = |model: Option<&ModelConfig>| model?.compat.as_ref()?.effort_updates;
        let current = flag(Some(self.current));
        let manual = self.guarded && current != flag(self.baseline);
        if let Some(updates) = flag(Some(self.incoming))
            && Some(updates) != current
            && !manual
        {
            let mut compat = self.current.compat.clone().unwrap_or_default();
            compat.effort_updates = Some(updates);
            self.merged.compat = Some(compat);
            self.fields.push("compat".to_owned());
        }
    }
}

/// `options` turn on the automatic refresh; without them every discovered fact is taken.
pub fn actualize_models(
    existing: &IndexMap<String, ModelConfig>,
    discovered: &IndexMap<String, ModelConfig>,
    options: Option<ActualizeOptions<'_>>,
) -> ActualizeResult {
    let guarded = options.is_some_and(|options| !options.overwrite_manual);
    let mut result = ActualizeResult {
        models: IndexMap::new(),
        added: Vec::new(),
        removed: Vec::new(),
        updated: Vec::new(),
    };
    for (id, incoming) in discovered {
        let baseline = options.and_then(|options| options.baseline?.get(id));
        let Some(current) = existing.get(id) else {
            // A model the user removed does not come back on its own.
            if !(guarded && baseline.is_some()) {
                result.models.insert(id.clone(), incoming.clone());
                result.added.push(id.clone());
            }
            continue;
        };
        let mut merge = Merge {
            current,
            incoming,
            baseline,
            guarded,
            merged: current.clone(),
            fields: Vec::new(),
        };
        if options.is_some() {
            take!(merge, name => "name");
        }
        merge.facts();
        if options.is_some() {
            merge.keep_limits_valid();
        }
        merge.effort_updates();
        result.models.insert(id.clone(), merge.merged);
        if !merge.fields.is_empty() {
            result.updated.push(ModelDiffEntry {
                id: id.clone(),
                fields: merge.fields,
            });
        }
    }
    result.removed = existing
        .keys()
        .filter(|id| !discovered.contains_key(*id))
        .cloned()
        .collect();
    result
}
