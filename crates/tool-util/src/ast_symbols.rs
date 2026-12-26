//! Declarations and syntax errors of JavaScript and TypeScript from their syntax tree.

use std::path::Path;

use fl_base::utf16;
use fl_text::SymbolKind;
use oxc_allocator::Allocator;
use oxc_ast::ast::{
    BindingPattern, Class, ClassElement, Declaration, ExportDefaultDeclarationKind, Expression,
    Function, PropertyKey, Statement, VariableDeclaration,
};
use oxc_parser::{ParseOptions, Parser, ParserReturn};
use oxc_span::{GetSpan, SourceType, Span};

use crate::ast_signature::header_signature;
use crate::code_symbols::{CodeSymbol, extract_code_symbols};

/// Where the parser gave up, counted from 1 in lines and UTF-16 units.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SyntaxErrorAt {
    pub line: usize,
    pub column: usize,
}

fn extension(file_path: &str) -> String {
    Path::new(file_path)
        .extension()
        .map(|extension| extension.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

pub fn is_js_ts_file(file_path: &str) -> bool {
    matches!(
        extension(file_path).as_str(),
        "ts" | "tsx" | "mts" | "cts" | "js" | "jsx" | "mjs" | "cjs"
    )
}

fn parse<'a>(allocator: &'a Allocator, source: &'a str, file_path: &str) -> ParserReturn<'a> {
    let kind = match extension(file_path).as_str() {
        "tsx" => SourceType::tsx(),
        "ts" | "mts" | "cts" => SourceType::ts(),
        "mjs" => SourceType::mjs().with_jsx(true),
        "cjs" => SourceType::cjs().with_jsx(true),
        _ => SourceType::unambiguous().with_jsx(true),
    };
    let options = ParseOptions {
        allow_return_outside_function: true,
        ..ParseOptions::default()
    };
    Parser::new(allocator, source, kind)
        .with_options(options)
        .parse()
}

struct Lines<'a> {
    source: &'a str,
    starts: Vec<usize>,
}

impl<'a> Lines<'a> {
    fn new(source: &'a str) -> Self {
        let breaks = source.match_indices('\n').map(|(index, _)| index + 1);
        Self {
            source,
            starts: std::iter::once(0).chain(breaks).collect(),
        }
    }

    fn line(&self, offset: usize) -> usize {
        self.starts.partition_point(|&start| start <= offset)
    }
}

struct Collector<'a> {
    lines: Lines<'a>,
    symbols: Vec<CodeSymbol>,
}

impl Collector<'_> {
    /// `header` is where the statement starts, the export keyword included.
    fn push(&mut self, name: &str, kind: SymbolKind, header: u32, span: Span, exported: bool) {
        let (from, to) = (header as usize, span.end as usize);
        let last = to.saturating_sub(1).max(span.start as usize);
        let stop_at_equals = matches!(kind, SymbolKind::Type | SymbolKind::Const);
        self.symbols.push(CodeSymbol {
            name: name.to_owned(),
            kind,
            start_line: self.lines.line(from),
            end_line: self.lines.line(last),
            exported,
            signature: Some(header_signature(
                self.lines.source,
                from,
                to,
                stop_at_equals,
            )),
        });
    }

    fn function(&mut self, function: &Function<'_>, header: u32, exported: bool) {
        if let Some(id) = function.id.as_ref().filter(|_| !function.declare) {
            let kind = SymbolKind::Function;
            self.push(&id.name, kind, header, function.span, exported);
        }
    }

    fn class(&mut self, class: &Class<'_>, header: u32, exported: bool) {
        if class.declare {
            return;
        }
        if let Some(id) = &class.id {
            self.push(&id.name, SymbolKind::Class, header, class.span, exported);
        }
        for element in &class.body.body {
            if let ClassElement::MethodDefinition(method) = element
                && let PropertyKey::StaticIdentifier(key) = &method.key
            {
                let header = method.span.start;
                self.push(&key.name, SymbolKind::Method, header, method.span, false);
            }
        }
    }

    fn variables(&mut self, declaration: &VariableDeclaration<'_>, header: u32, exported: bool) {
        if declaration.declare {
            return;
        }
        let name = declaration
            .declarations
            .iter()
            .find_map(|item| match &item.id {
                BindingPattern::BindingIdentifier(id) => Some(id.name.as_str()),
                _ => None,
            });
        let is_function = declaration.declarations.iter().any(|item| {
            matches!(
                item.init,
                Some(Expression::ArrowFunctionExpression(_) | Expression::FunctionExpression(_))
            )
        });
        let Some(name) = name.filter(|_| is_function || exported) else {
            return;
        };
        let kind = if is_function {
            SymbolKind::Function
        } else {
            SymbolKind::Const
        };
        self.push(name, kind, header, declaration.span, exported);
    }

    fn declaration(&mut self, declaration: &Declaration<'_>, header: u32, exported: bool) {
        match declaration {
            Declaration::FunctionDeclaration(it) => self.function(it, header, exported),
            Declaration::ClassDeclaration(it) => self.class(it, header, exported),
            Declaration::VariableDeclaration(it) => self.variables(it, header, exported),
            Declaration::TSInterfaceDeclaration(it) if !it.declare => {
                let kind = SymbolKind::Interface;
                self.push(&it.id.name, kind, header, it.span, exported);
            }
            Declaration::TSTypeAliasDeclaration(it) if !it.declare => {
                self.push(&it.id.name, SymbolKind::Type, header, it.span, exported);
            }
            Declaration::TSEnumDeclaration(it) if !it.declare => {
                self.push(&it.id.name, SymbolKind::Type, header, it.span, exported);
            }
            _ => {}
        }
    }

    fn statement(&mut self, statement: &Statement<'_>) {
        match statement {
            Statement::ExportDeclaration(export) => {
                self.declaration(&export.declaration, export.span.start, true);
            }
            Statement::ExportDefaultDeclaration(export) => {
                let header = export.span.start;
                match &export.declaration {
                    ExportDefaultDeclarationKind::FunctionDeclaration(it) => {
                        self.function(it, header, true);
                    }
                    ExportDefaultDeclarationKind::ClassDeclaration(it) => {
                        self.class(it, header, true);
                    }
                    ExportDefaultDeclarationKind::TSInterfaceDeclaration(it) => {
                        let kind = SymbolKind::Interface;
                        self.push(&it.id.name, kind, header, it.span, true);
                    }
                    _ => {}
                }
            }
            other => {
                if let Some(declaration) = other.as_declaration() {
                    self.declaration(declaration, other.span().start, false);
                }
            }
        }
    }
}

/// Top-level declarations and class methods with export flags and signatures. A file too broken to
/// parse is read by its keywords instead.
pub fn extract_js_ts_symbols(source: &str, file_path: &str) -> Vec<CodeSymbol> {
    let allocator = Allocator::default();
    let parsed = parse(&allocator, source, file_path);
    if parsed.fatal_error {
        let lines: Vec<&str> = source.split('\n').collect();
        let mut symbols = extract_code_symbols(&lines);
        for symbol in &mut symbols {
            symbol.exported = lines
                .get(symbol.start_line - 1)
                .is_some_and(|line| line.starts_with("export "));
        }
        return symbols;
    }
    let mut collector = Collector {
        lines: Lines::new(source),
        symbols: Vec::new(),
    };
    for statement in &parsed.program.body {
        collector.statement(statement);
    }
    collector.symbols
}

/// The first syntax error of the file, with what the parser says about it.
pub fn first_syntax_error(source: &str, file_path: &str) -> Option<(SyntaxErrorAt, String)> {
    let allocator = Allocator::default();
    let parsed = parse(&allocator, source, file_path);
    let message = parsed.diagnostics.first()?.message.to_string();
    let at = syntax_errors_for_js_ts(source, file_path)
        .into_iter()
        .next()?;
    Some((at, message))
}

/// Up to 20 places of syntax errors: a check without a language server.
pub fn syntax_errors_for_js_ts(source: &str, file_path: &str) -> Vec<SyntaxErrorAt> {
    let allocator = Allocator::default();
    let parsed = parse(&allocator, source, file_path);
    let lines = Lines::new(source);
    let mut offsets: Vec<usize> = parsed
        .diagnostics
        .iter()
        .map(|diagnostic| {
            let label = diagnostic.labels.first();
            label
                .map_or(0, |label| label.offset() as usize)
                .min(source.len())
        })
        .collect();
    offsets.sort_unstable();
    offsets.dedup();
    offsets
        .into_iter()
        .take(20)
        .map(|offset| {
            let line = lines.line(offset);
            let start = lines.starts[line - 1];
            SyntaxErrorAt {
                line,
                column: utf16::len(&source[start..source.floor_char_boundary(offset)]) + 1,
            }
        })
        .collect()
}
