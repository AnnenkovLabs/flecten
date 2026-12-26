//! Cards that describe skills. Personal skills are shared between projects, and so are their cards.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use fl_base::fs::{read_optional, write_atomic_sync};
use fl_base::json::{self, JsonObject};
use fl_base::paths::{home_dir, resolve};
use fl_base::{Abort, BoxFuture, Error, KeyedSerializer, Result, env, strings, task};
use fl_proto::Validate;
use fl_proto::model_choice::ModelChoice;
use fl_proto::skills::SkillCard;
use serde::{Deserialize, Serialize};
use serde_json::Value;

const MAX_CARDS: usize = 2000;
const MAX_FILE: u64 = 64 * 1024 * 1024;

static WRITES: LazyLock<KeyedSerializer> = LazyLock::new(KeyedSerializer::new);

/// The saved cards and the model the user chose to write them.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SkillCards {
    pub model: Option<ModelChoice>,
    /// By the hash of the skill file, so an edited skill simply has no card yet.
    pub cards: HashMap<String, SkillCard>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CardFile {
    schema_version: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    model: Option<ModelChoice>,
    /// The oldest first.
    cards: JsonObject,
}

/// The file of the cards for all projects.
pub fn skill_cards_path() -> PathBuf {
    let state = env::text("FLECTEN_STATE_DIR").map(|path| resolve(Path::new(&path)));
    state
        .unwrap_or_else(|| home_dir().join(".flecten"))
        .join("skill-cards.json")
}

/// The file with the cards.
#[derive(Debug, Clone)]
pub struct SkillCardStore {
    path: PathBuf,
}

impl Default for SkillCardStore {
    fn default() -> Self {
        Self::new(skill_cards_path())
    }
}

impl SkillCardStore {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    /// The saved cards. A damaged file is an error, so nothing replaces it.
    pub fn read(&self) -> BoxFuture<'static, Result<SkillCards>> {
        let path = self.path.clone();
        task::blocking("skill cards read", Box::new(move || Ok(read(&path)?.1)))
    }

    /// Remembers the model that writes cards.
    pub fn save_model(&self, model: ModelChoice) -> BoxFuture<'static, Result<()>> {
        self.update(move |file| {
            file.model = Some(model);
            Ok(())
        })
    }

    /// Saves the card of one skill file; the oldest cards go when there are too many.
    pub fn save_card(&self, revision: &str, card: SkillCard) -> BoxFuture<'static, Result<()>> {
        let revision = revision.to_owned();
        self.update(move |file| {
            file.cards.shift_remove(&revision);
            let excess = (file.cards.len() + 1).saturating_sub(MAX_CARDS);
            let kept = std::mem::take(&mut file.cards).into_iter().skip(excess);
            file.cards = kept.collect();
            file.cards.insert(revision, serde_json::to_value(card)?);
            Ok(())
        })
    }

    /// Reads again before every write: another window may have saved cards in the meantime.
    fn update(
        &self,
        change: impl FnOnce(&mut CardFile) -> Result<()> + Send + 'static,
    ) -> BoxFuture<'static, Result<()>> {
        let path = self.path.clone();
        let turn = WRITES.turn(&path.to_string_lossy(), &Abort::new());
        let update = async move {
            let turn = turn.await?;
            let work = move || {
                let _turn = turn;
                let (mut file, _) = read(&path)?;
                change(&mut file)?;
                let mut text = json::stringify_pretty(&serde_json::to_value(&file)?);
                text.push('\n');
                write_atomic_sync(&path, text.as_bytes(), Some(0o600))
            };
            task::blocking("skill cards write", Box::new(work)).await
        };
        task::detached("skill cards write", Box::pin(update))
    }
}

fn read(path: &Path) -> Result<(CardFile, SkillCards)> {
    let Some(bytes) = read_optional(path, MAX_FILE)? else {
        let empty = CardFile {
            schema_version: 1,
            model: None,
            cards: JsonObject::new(),
        };
        return Ok((empty, SkillCards::default()));
    };
    let invalid = |reason: String| {
        Error::invalid(format!(
            "Cannot read the skill cards in {}: {reason}",
            path.display()
        ))
    };
    let parsed = json::parse_as::<CardFile>(&strings::lossy(bytes));
    let mut file = parsed.map_err(|error| invalid(error.message))?;
    if file.schema_version != 1 {
        return Err(invalid(format!("unknown version {}", file.schema_version)));
    }
    file.model
        .validate("model")
        .map_err(|issue| invalid(issue.to_string()))?;
    let mut cards = HashMap::with_capacity(file.cards.len());
    for (revision, value) in &file.cards {
        let card = SkillCard::parse(Value::clone(value));
        cards.insert(
            revision.clone(),
            card.map_err(|issue| invalid(issue.to_string()))?,
        );
    }
    let cards = SkillCards {
        model: file.model.clone(),
        cards,
    };
    Ok((file, cards))
}

impl fl_ports::SkillCardStorage for SkillCardStore {
    fn read(&self) -> BoxFuture<'static, Result<fl_ports::SavedSkillCards>> {
        let saved = SkillCardStore::read(self);
        Box::pin(async move {
            let SkillCards { model, cards } = saved.await?;
            Ok(fl_ports::SavedSkillCards { model, cards })
        })
    }

    fn save_model(&self, model: ModelChoice) -> BoxFuture<'static, Result<()>> {
        SkillCardStore::save_model(self, model)
    }

    fn save_card(&self, revision: &str, card: SkillCard) -> BoxFuture<'static, Result<()>> {
        SkillCardStore::save_card(self, revision, card)
    }
}
