use fl_text::*;

#[test]
fn bm25_finds_the_definition_line() {
    let lines = [
        "import { something } from './other';",
        "export function refreshExtensions(explicit: boolean) {",
        "  const promptStability = new PromptStability();",
        "  return promptStability;",
        "}",
        "// unrelated comment line",
        "const count = 42;",
    ];
    let terms = ["refresh", "extensions", "prompt", "stability"].map(String::from);
    let found = find_bm25_lines_in_file(&lines, &terms, Some("src/app/service.ts"));
    assert_eq!(found.iter().map(|m| m.index).collect::<Vec<_>>(), [1]);
    assert!(find_bm25_lines_in_file(&lines, &terms[..1], None).is_empty());
}

#[test]
fn identifiers_split_and_stop_words_are_searchable() {
    assert_eq!(
        split_identifier("HTTPServer"),
        ["httpserver", "http", "server"]
    );
    assert_eq!(
        tokenize_identifier_terms("a snake_case-x"),
        ["snake_case", "snake", "case"]
    );
    assert!(STOPWORDS.is_sorted() && is_stopword("with"));
}

#[test]
fn definitions_are_detected_by_leading_keywords() {
    let symbol = |line| detect_line_symbol(line).map(|s| (s.name, s.kind));
    assert_eq!(
        symbol("func (r *T) Serve() {"),
        Some(("Serve", SymbolKind::Function))
    );
    assert_eq!(
        symbol("export const run = async () => 1"),
        Some(("run", SymbolKind::Function))
    );
    assert_eq!(
        symbol("  render(x) {"),
        Some(("render", SymbolKind::Method))
    );
    assert_eq!(
        symbol("pub(crate) async fn open() {"),
        Some(("open", SymbolKind::Function))
    );
    assert_eq!(
        symbol("    pub(super) fn step(&self) {"),
        Some(("step", SymbolKind::Function))
    );
    assert_eq!(
        symbol("export enum Kind {"),
        Some(("Kind", SymbolKind::Type))
    );
    assert_eq!(symbol("  const local = 1;"), None);
    assert_eq!(symbol("  if (x) {"), None);
}
