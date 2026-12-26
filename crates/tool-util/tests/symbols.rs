use fl_text::SymbolKind;
use fl_tool_util::{
    enclosing_symbol_for_line, extract_code_symbols, extract_code_symbols_for_file,
    syntax_errors_for_js_ts,
};

#[test]
fn script_symbols_carry_export_and_signature() {
    let source = "export function add(a: number): number {\n  return a;\n}\nconst skipped = 1;\nexport const LIMIT: number = 5;\nclass Box {\n  open(): void {}\n}\nexport type Id = string;\nconst run = async () => {};\ndeclare const hidden: number;\n";
    let lines: Vec<&str> = source.split('\n').collect();
    let symbols = extract_code_symbols_for_file("a.ts", &lines);
    let found: Vec<_> = symbols
        .iter()
        .map(|symbol| {
            (
                symbol.name.as_str(),
                symbol.start_line,
                symbol.end_line,
                symbol.exported,
                symbol.signature.as_deref().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        found,
        [
            ("add", 1, 3, true, "export function add(a: number): number"),
            ("LIMIT", 5, 5, true, "export const LIMIT: number"),
            ("Box", 6, 8, false, "class Box"),
            ("open", 7, 7, false, "open(): void"),
            ("Id", 9, 9, true, "export type Id"),
            ("run", 10, 10, false, "const run = async ()"),
        ]
    );
    assert_eq!(enclosing_symbol_for_line(&symbols, 7).unwrap().name, "open");
}

#[test]
fn other_languages_are_read_by_keywords() {
    let lines = [
        "#[test]",
        "pub fn one() {",
        "    two(\"}\");",
        "}",
        "def three():",
        "    pass",
        "",
        "x = 1",
    ];
    let symbols = extract_code_symbols(&lines);
    assert_eq!((symbols[0].start_line, symbols[0].end_line), (1, 4));
    assert_eq!((symbols[1].start_line, symbols[1].end_line), (5, 6));
    assert_eq!(symbols[0].kind, SymbolKind::Function);
}

#[test]
fn lifetimes_and_escapes_do_not_hide_braces() {
    for head in [
        "fn get(&'a self) -> u8 {",
        "fn both<'a, 'b>(x: &'a u8, y: &'b u8) {",
        "fn run(f: Box<dyn Fn() + 'static>) {",
        "fn quote(c: char) -> bool { c == '\\\\' ||",
    ] {
        let lines = [head, "    one();", "    two();", "}"];
        assert_eq!(extract_code_symbols(&lines)[0].end_line, 4, "{head}");
    }
    let quoted = ["function open() {", "  log('a {', \"b {\");", "}", "x"];
    assert_eq!(extract_code_symbols(&quoted)[0].end_line, 3);
}

#[test]
fn syntax_errors_have_a_place() {
    assert!(syntax_errors_for_js_ts("const a: number = 1;\n", "a.ts").is_empty());
    assert!(syntax_errors_for_js_ts("return 1;\n", "a.js").is_empty());
    let errors = syntax_errors_for_js_ts("const a = 1;\nconst = ;\n", "a.ts");
    assert_eq!(errors[0].line, 2);
}
