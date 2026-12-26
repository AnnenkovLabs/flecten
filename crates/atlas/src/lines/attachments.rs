//! What the person sends along with a message.

use std::path::Path;

use fl_base::{Error, Result, markdown, time};
use fl_proto::inline_images::InlineImage;
use fl_proto_services::lines::{LinesContext, LinesContextKind, LinesMessageOrigin};
use indexmap::IndexSet;
use serde::Deserialize;
use serde_json::Value;

use super::records::{Journal, check, typed};

/// The `lines.send` command.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Send {
    pub text: String,
    pub origin: LinesMessageOrigin,
    pub context: Vec<LinesContext>,
    #[serde(default)]
    pub attachments: Vec<String>,
    #[serde(default)]
    pub inline_images: Vec<InlineImage>,
}

impl Send {
    /// Reads and checks an untrusted command. The size of the context texts is left to the caller.
    pub fn parse(mut value: Value) -> Result<Self> {
        let images = value.get_mut("inlineImages").map(Value::take);
        let images = match images {
            Some(images) if !images.is_null() => InlineImage::parse_list(images)
                .map_err(|issue| Error::invalid(issue.to_string()))?,
            _ => Vec::new(),
        };
        if let Some(object) = value.as_object_mut() {
            object.shift_remove("inlineImages");
        }
        let mut send: Self = typed(value)?;
        send.inline_images = images;
        send.origin = check(send.origin)?;
        let titles = send
            .context
            .iter()
            .filter_map(|context| context.title.as_deref());
        if titles.map(fl_base::utf16::len).any(|len| len > 200) {
            return Err(Error::invalid("context.title is too long"));
        }
        let paths_ok = send.attachments.len() <= 100
            && send
                .attachments
                .iter()
                .all(|path| (1..=4096).contains(&fl_base::utf16::len(path)));
        if !paths_ok {
            return Err(Error::invalid("Invalid attachments"));
        }
        Ok(send)
    }
}

/// A piece of context as the model reads it.
pub fn attached(context: &LinesContext) -> String {
    let language = match context.kind {
        LinesContextKind::Page => "markdown",
        LinesContextKind::Chat => "",
        _ => context
            .path
            .as_deref()
            .and_then(|path| Path::new(path).extension()?.to_str())
            .unwrap_or(""),
    };
    let head = [
        context.project.as_deref(),
        context.path.as_deref().or(context.session_id.as_deref()),
        context.title.as_deref(),
    ];
    let head: Vec<_> = head
        .into_iter()
        .flatten()
        .filter(|part| !part.is_empty())
        .collect();
    format!(
        "## Attached: {}\n{}\n{}",
        context.kind.as_str(),
        head.join(" · "),
        markdown::markdown_code(&context.text, language)
    )
}

/// What a task brief carries of the person's own words.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PersonMessages {
    pub said: String,
    pub files: Vec<String>,
}

/// The named messages of the person, with the files sent along.
pub fn person_messages(journal: &[Journal], ids: &[String]) -> Result<PersonMessages> {
    let mut said = Vec::new();
    let mut files = IndexSet::new();
    for id in ids {
        let entry = journal
            .iter()
            .find(|entry| entry.id == *id && entry.origin.is_some())
            .ok_or_else(|| Error::invalid(format!("Unknown person message: {id}")))?;
        let at = time::parse_iso(&entry.at).unwrap_or_default();
        said.push(format!(
            "{}\n{}",
            time::local_date_time(at),
            entry.text.as_deref().unwrap_or_default()
        ));
        files.extend(entry.attachments.iter().flatten().cloned());
    }
    let said = match said.is_empty() {
        true => String::new(),
        false => format!("\n\n## Messages from the person\n\n{}", said.join("\n\n")),
    };
    Ok(PersonMessages {
        said,
        files: files.into_iter().collect(),
    })
}
