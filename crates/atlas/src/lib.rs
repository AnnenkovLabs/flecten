//! Atlas (pages, boards, canvases of a project and of the person) and the stored state of Lines.

mod access;
mod atlas;
mod boards;
mod card;
mod catalog;
mod excerpt;
mod files;
mod frontmatter;
mod images;
mod kanban;
pub mod lines;
mod links;
mod proposals;
mod relink;
mod scan;
mod space;
mod space_move;
mod space_write;
mod trash;
mod watch;
pub mod yaml;

pub use atlas::{Atlas, ImportedBoard};
pub use boards::{CardLocation, board_path, card_location, card_path};
pub use card::{AgentCard, CardInput, SavedCard};
pub use catalog::Catalog;
pub use files::{
    AtlasCode, DocumentKind, atlas_code, atlas_error, checked_path, document_kind, revision,
    segment, valid_path,
};
pub use frontmatter::{FilePage, PageEdits, SplitPage, file_page, split_page, write_page};
pub use links::wiki_links;
pub use proposals::{NewProposal, Proposals};
pub use space::Space;
pub use space_write::WriteResult;
pub use watch::Emit;
