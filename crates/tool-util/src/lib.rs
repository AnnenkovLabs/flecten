//! What the file tools share: paths, encodings, line references, read tracking, symbols of source
//! files and the repair of tool arguments.

mod ast_signature;
mod ast_symbols;
mod changed_by;
mod code_symbols;
mod encoding;
mod hashline;
mod mutation_path;
mod paths;
mod read_permission;
mod read_tracker;
mod repair;
mod scoped_instructions;
mod scratch;
mod text_normalize;

pub use ast_symbols::{
    SyntaxErrorAt, extract_js_ts_symbols, first_syntax_error, is_js_ts_file,
    syntax_errors_for_js_ts,
};
pub use changed_by::changed_by;
pub use code_symbols::{
    CodeSymbol, enclosing_symbol_for_line, extract_code_symbols, extract_code_symbols_for_file,
};
pub use encoding::{
    Decoded, Detected, Encoding, SAMPLE_BYTES, decode_file_bytes, detect_encoding,
    encode_file_text, sample_file,
};
pub use hashline::{
    HashApplied, HashEditOp, HashOp, HashRef, apply_hash_edits, format_hashline, hash_line,
    parse_hash_ref, strip_hashline_prefix,
};
pub use mutation_path::{link_target, mutation_path};
pub use paths::{
    display_path, ensure_inside, is_inside, outside_why, resolve_tool_path,
    windows_reserved_path_error,
};
pub use read_permission::{SearchContext, can_read_search_path};
pub use read_tracker::ReadTracker;
pub use repair::{RepairedInput, repair_tool_input, resolve_tool_alias};
pub use scoped_instructions::{ScopedInstructionNotice, discover_scoped_instructions_for_file};
pub use scratch::{prepare_scratch, scratch_environment};
pub use text_normalize::{normalize_unicode_punctuation, split_indent};

pub use fl_ports::format_diagnostic_delta;
