//! Pure text algorithms shared by the crates above.

mod ansi;
mod bm25;
mod dictionary;
mod dictionary_text;
mod diff;
mod diff_ops;
mod excerpt;
mod identifier;
mod js;
mod line_terms;
mod markdown;
mod output_fold;
mod patch;
mod repetition;
mod symbol;
mod tokenizer;
mod truncate;

pub use ansi::{AnsiStripper, strip_ansi};
pub use bm25::{Bm25Match, find_bm25_lines_in_file};
pub use dictionary::{DictionaryEntry, DictionaryHit, DictionaryIndex};
pub use diff::{DiffHunk, DiffLine, DiffLineKind, DiffResult, diff_text};
pub use excerpt::{Excerpt, smart_excerpt_command_output};
pub use identifier::{
    STOPWORDS, file_stem_tokens, is_stopword, split_identifier, tokenize_identifier_terms,
};
pub use markdown::{markdown_code, markdown_data, markdown_excerpt, markdown_value};
pub use output_fold::{fold_command_output, is_error_signal_line, is_passing_test_line};
pub use patch::{Hunk, HunkLine, HunkLineKind, PatchFile, PatchOp, parse_apply_patch};
pub use repetition::{
    Repetition, RepetitionChannel, RepetitionGuard, RepetitionKind, describe_repetition,
    detect_repetition,
};
pub use symbol::{LineSymbol, SymbolKind, detect_line_symbol, node_kind_boost};
pub use tokenizer::{TokenEstimate, estimate_tokens};
pub use truncate::{
    Truncation, cut_head, format_size, line_count, truncate_head, truncate_lines, truncate_middle,
};
