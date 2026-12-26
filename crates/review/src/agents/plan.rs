//! Turns mode, lenses, models and files into reviewer and verifier assignments.

use std::sync::Arc;

use fl_base::strings::locale_compare;
use fl_proto_services::review::{BuiltinLensId, ReviewLens, ReviewMode, ReviewModel};
use fl_proto_services::review_plan::{REVIEW_MAX_VERIFIERS, REVIEW_VERIFY_BATCH, review_plan_size};
use fl_proto_services::review_run::ReviewFinding;

use crate::runner::merge::order_findings;
use crate::scope::ScopeFile;

/// One reviewer.
#[derive(Debug, Clone)]
pub struct ReviewerPlan {
    pub id: String,
    /// It covers every lens alone, instead of being one specialist among several.
    pub alone: bool,
    pub lenses: Vec<ReviewLens>,
    pub model: ReviewModel,
    pub shard: usize,
    pub shards: usize,
    pub files: Arc<[ScopeFile]>,
}

/// One verifier batch.
#[derive(Debug, Clone)]
pub struct VerifierPlan {
    pub id: String,
    pub model: ReviewModel,
    pub findings: Vec<ReviewFinding>,
}

/// The name a model goes by in jobs and finding sources.
pub(crate) fn model_key(model: &ReviewModel) -> String {
    format!("{}/{}", model.provider, model.model)
}

/// At most `shards` runs of neighbours, so one directory stays together.
pub fn shard_files(files: &[ScopeFile], shards: usize) -> Vec<Arc<[ScopeFile]>> {
    let size = files.len().div_ceil(shards.max(1)).max(1);
    let parts: Vec<Arc<[ScopeFile]>> = files.chunks(size).map(Arc::from).collect();
    if parts.is_empty() {
        vec![Arc::from([])]
    } else {
        parts
    }
}

/// The reviewers of a run.
pub fn plan_reviewers(
    mode: ReviewMode,
    lenses: &[ReviewLens],
    models: &[ReviewModel],
    files: &[ScopeFile],
) -> Vec<ReviewerPlan> {
    let Some(first) = models.first().filter(|_| !lenses.is_empty()) else {
        return Vec::new();
    };
    let adversarial = ReviewLens::Builtin {
        id: BuiltinLensId::Adversarial,
    };
    let chosen = lenses.contains(&adversarial);
    let shards = match mode {
        ReviewMode::Swarm => {
            review_plan_size(mode, lenses.len(), models.len(), files.len(), chosen).shards
        }
        _ => 1,
    };
    let parts = shard_files(files, shards);
    let mut plans = Vec::new();
    let mut add = |lenses: Vec<ReviewLens>, model: &ReviewModel, shard: usize| {
        plans.push(ReviewerPlan {
            id: format!("r{}", plans.len() + 1),
            alone: mode == ReviewMode::Single,
            lenses,
            model: model.clone(),
            shard,
            shards: parts.len(),
            files: parts[shard].clone(),
        });
    };
    match mode {
        ReviewMode::Single => add(lenses.to_vec(), first, 0),
        ReviewMode::Panel => {
            for (index, lens) in lenses.iter().enumerate() {
                add(vec![lens.clone()], &models[index % models.len()], 0);
            }
        }
        ReviewMode::Swarm => {
            for shard in 0..parts.len() {
                for lens in lenses {
                    for model in models {
                        add(vec![lens.clone()], model, shard);
                    }
                }
                // The challenger is part of the swarm even when the user did not pick the lens.
                if !chosen {
                    add(
                        vec![adversarial.clone()],
                        &models[shard % models.len()],
                        shard,
                    );
                }
            }
        }
    }
    plans
}

/// Batches candidates for verification, each to a model that did not raise it when there is one.
/// The most important go first; what does not fit is returned and stays unverified.
pub fn plan_verifiers(
    findings: &[ReviewFinding],
    models: &[ReviewModel],
) -> (Vec<VerifierPlan>, Vec<ReviewFinding>) {
    let Some(first) = models.first() else {
        return (Vec::new(), findings.to_vec());
    };
    let mut ordered = order_findings(findings);
    let mut left = ordered.split_off(
        ordered
            .len()
            .min(REVIEW_MAX_VERIFIERS * REVIEW_VERIFY_BATCH),
    );
    let mut groups: Vec<(&ReviewModel, Vec<ReviewFinding>)> = Vec::new();
    for finding in ordered {
        let model = models
            .iter()
            .find(|model| {
                let key = model_key(model);
                !finding.sources.iter().any(|source| source.model == key)
            })
            .unwrap_or(first);
        match groups.iter_mut().find(|(known, _)| *known == model) {
            Some((_, group)) => group.push(finding),
            None => groups.push((model, vec![finding])),
        }
    }
    let mut plans: Vec<VerifierPlan> = Vec::new();
    for (model, mut group) in groups {
        // Candidates of one file share a batch, so the verifier reads the file once.
        group
            .sort_by(|a, b| locale_compare(&a.file, &b.file).then(a.start_line.cmp(&b.start_line)));
        for batch in group.chunks(REVIEW_VERIFY_BATCH) {
            if plans.len() >= REVIEW_MAX_VERIFIERS {
                left.extend_from_slice(batch);
            } else {
                plans.push(VerifierPlan {
                    id: format!("v{}", plans.len() + 1),
                    model: model.clone(),
                    findings: batch.to_vec(),
                });
            }
        }
    }
    (plans, left)
}
