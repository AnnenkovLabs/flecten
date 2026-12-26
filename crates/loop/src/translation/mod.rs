//! Lets the model work in English while the user reads and writes another language.

mod client;
mod document;
mod html;
mod html_tag;
mod pieces;
mod prefix;
mod run;
mod stream;
mod tag;

pub use client::TranslationClient;
pub use run::{LanguageRun, start_language};
pub(crate) use stream::TranslationStream;
pub(crate) use tag::is_english;
