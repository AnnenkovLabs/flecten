//! The declarations of a source file, as the repository map lists them.

use std::path::Path;

/// One declaration of a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileSymbol {
    pub name: String,
    /// A member of a type, which the map leaves out.
    pub method: bool,
    pub exported: bool,
}

/// Reads the declarations of a source file; implemented where the parsers are.
pub trait CodeSymbols: Send + Sync {
    /// The declarations of `text` in file order; `path` picks the language.
    fn file_symbols(&self, path: &Path, text: &str) -> Vec<FileSymbol>;
}
