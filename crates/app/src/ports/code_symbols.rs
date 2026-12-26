//! Names of the definitions in a source file, for the map of the repository.

use std::path::Path;

use fl_ports::{CodeSymbols, FileSymbol};
use fl_text::SymbolKind;
use fl_tool_util::extract_code_symbols_for_file;

pub(crate) struct SourceSymbols;

impl CodeSymbols for SourceSymbols {
    fn file_symbols(&self, path: &Path, text: &str) -> Vec<FileSymbol> {
        let lines: Vec<&str> = text.split('\n').collect();
        extract_code_symbols_for_file(&path.to_string_lossy(), &lines)
            .into_iter()
            .map(|symbol| FileSymbol {
                method: symbol.kind == SymbolKind::Method,
                exported: symbol.exported,
                name: symbol.name,
            })
            .collect()
    }
}
