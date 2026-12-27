//! The record a new run starts as.

use fl_proto_services::review::{ReviewModel, ReviewStartInput, ReviewTarget};
use fl_proto_services::review_run::{
    ReviewCoverage, ReviewRun, ReviewRunStatus, ReviewStage, ReviewUsage,
};

use crate::agents::plan::model_key;

pub(super) fn unique_models(
    models: Option<&[ReviewModel]>,
    fallback: ReviewModel,
) -> Vec<ReviewModel> {
    let mut unique: Vec<ReviewModel> = Vec::new();
    for model in models.unwrap_or_default() {
        if !unique
            .iter()
            .any(|known| model_key(known) == model_key(model))
        {
            unique.push(model.clone());
        }
    }
    if unique.is_empty() {
        vec![fallback]
    } else {
        unique
    }
}

pub(super) fn new_run(input: &ReviewStartInput, models: Vec<ReviewModel>) -> ReviewRun {
    // A described scope is the user's own instruction, so reviewers read it as the note.
    let described = match &input.target {
        ReviewTarget::Brief { text } => text.as_str(),
        _ => "",
    };
    let trim = fl_base::strings::trim;
    let note = input
        .note
        .as_deref()
        .map(trim)
        .filter(|note| !note.is_empty());
    let note = note.unwrap_or_else(|| trim(described));
    ReviewRun {
        id: fl_base::hash::new_id("rv"),
        created_at: fl_base::time::now_iso(),
        finished_at: None,
        status: ReviewRunStatus::Running,
        stage: ReviewStage::Scope,
        target: input.target.clone(),
        lenses: input.lenses.clone(),
        mode: input.mode,
        models,
        note: (!note.is_empty()).then(|| note.to_owned()),
        language: input
            .language
            .clone()
            .filter(|language| !language.is_empty()),
        // Counted again once the scope says where the change starts.
        round: 1,
        scope: None,
        jobs: Vec::new(),
        findings: Vec::new(),
        coverage: ReviewCoverage::default(),
        notes: Vec::new(),
        score: None,
        verdict: None,
        incomplete: false,
        summary: None,
        usage: ReviewUsage::default(),
        error: None,
    }
}
