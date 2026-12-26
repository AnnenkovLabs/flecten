//! Image chips inside composer text.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::check::{count, ensure, len, read};
use crate::{Issue, Validate};

pub const MAX_INLINE_IMAGES: usize = 100;

/// UTF-16 coordinates of an image chip in the verbatim composer source.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InlineImage {
    pub start: u64,
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Only on stored messages: the character right after the chip when no space follows it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub adjacent: Option<String>,
}

/// Whether `label` reads "Image 1" to "Image 999999".
pub fn is_image_label(label: &str) -> bool {
    label.strip_prefix("Image ").is_some_and(|n| {
        (1..=6).contains(&n.len()) && !n.starts_with('0') && n.bytes().all(|b| b.is_ascii_digit())
    })
}

impl Validate for InlineImage {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        ensure(
            self.start <= 200_000,
            path,
            "start",
            "Too big: expected at most 200000",
        )?;
        len(&self.path, 1, 4096, path, "path")?;
        let label = self.label.as_deref().is_none_or(is_image_label);
        ensure(label, path, "label", "Invalid string")?;
        let adjacent = self
            .adjacent
            .as_ref()
            .is_none_or(|text| text.chars().count() == 1);
        ensure(adjacent, path, "adjacent", "Expected one character")
    }
}

impl InlineImage {
    /// Reads one chip; `adjacent` belongs to queued messages only and is dropped.
    pub fn parse(value: Value) -> Result<Self, Issue> {
        let mut image: Self = read(value)?;
        image.adjacent = None;
        image.validate("")?;
        Ok(image)
    }

    /// Reads the chips of one message, at most `MAX_INLINE_IMAGES`.
    pub fn parse_list(value: Value) -> Result<Vec<Self>, Issue> {
        let mut images: Vec<Self> = read(value)?;
        count(images.len(), 0, MAX_INLINE_IMAGES, "", "")?;
        images.iter_mut().for_each(|image| image.adjacent = None);
        images.validate("")?;
        Ok(images)
    }
}

/// Keeps existing labels and leaves room for unclaimed labels in the incoming batch.
pub struct ImageLabelAllocator {
    assigned: HashSet<String>,
    preferred: HashSet<String>,
    index: u64,
}

impl ImageLabelAllocator {
    pub fn new(reserved: &[&str], incoming: &[&str]) -> Self {
        let set = |labels: &[&str]| labels.iter().map(|l| (*l).to_owned()).collect();
        Self {
            assigned: set(reserved),
            preferred: set(incoming),
            index: 1,
        }
    }

    /// Takes `label` if it is free, else the next free "Image N".
    pub fn allocate(&mut self, label: Option<&str>) -> String {
        let label = match label {
            Some(label) if !label.is_empty() && !self.assigned.contains(label) => label.to_owned(),
            _ => loop {
                let next = format!("Image {}", self.index);
                self.index += 1;
                if !self.assigned.contains(&next) && !self.preferred.contains(&next) {
                    break next;
                }
            },
        };
        self.assigned.insert(label.clone());
        label
    }
}
