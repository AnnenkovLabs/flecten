//! Where the cards that describe skills are kept.

use std::collections::HashMap;

use fl_base::{BoxFuture, Result};
use fl_proto::model_choice::ModelChoice;
use fl_proto::skills::SkillCard;

/// The saved cards and the model the user chose to write them.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SavedSkillCards {
    pub model: Option<ModelChoice>,
    /// By the hash of the skill file, so an edited skill simply has no card yet.
    pub cards: HashMap<String, SkillCard>,
}

/// The file of skill cards, shared between projects.
pub trait SkillCardStorage: Send + Sync {
    /// The saved cards. A damaged file is an error, so nothing replaces it.
    fn read(&self) -> BoxFuture<'static, Result<SavedSkillCards>>;

    /// Remembers the model that writes cards.
    fn save_model(&self, model: ModelChoice) -> BoxFuture<'static, Result<()>>;

    /// Saves the card of one skill file.
    fn save_card(&self, revision: &str, card: SkillCard) -> BoxFuture<'static, Result<()>>;
}
