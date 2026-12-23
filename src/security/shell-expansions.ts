/** Character classes and everything the shell lexer reads after `$` or a backtick. */

export interface ShellWord {
  /** Value after quote removal. Expansions stay literal: `$HOME` remains `$HOME`. */
  value: string;
  /** True when part of the word came from `$`, a glob or `~`, so the value is not final. */
  dynamic: boolean;
  /** True when the word holds `$`, `~` or a substitution: its value is known only at run time. */
  expands: boolean;
  /** True when the word holds an unquoted `*`, `?` or `[`. */
  glob: boolean;
}

export interface LexState {
  source: string;
  index: number;
  depth: number;
  nested: string[];
  /** False when the line was not understood for certain. */
  complete: boolean;
}

export const OPERATOR_CHARS = new Set([";", "&", "|", "(", ")", "\n"]);
export const REDIRECT_CHARS = new Set([">", "<"]);
export const BLANKS = new Set([" ", "\t", "\r"]);
/** `$@`, `$?` and the other one-character parameters that are not digits or names. */
const SPECIAL_PARAMETERS = new Set(["@", "*", "#", "?", "-", "$", "!"]);
/** What may follow the name in `${name...}` without evaluating or assigning anything. */
const PLAIN_OPERATORS = new Set(["}", "-", "+", "?", "#", "%", "/", "^", ","]);
const PLAIN_AFTER_COLON = new Set(["-", "+", "?"]);

export function isDigit(char: string | undefined): boolean {
  return char !== undefined && char >= "0" && char <= "9";
}

export function isNameStart(char: string): boolean {
  return (char >= "a" && char <= "z") || (char >= "A" && char <= "Z") || char === "_";
}

export function isNameChar(char: string): boolean {
  return isNameStart(char) || isDigit(char);
}

function endsWord(char: string): boolean {
  return BLANKS.has(char) || OPERATOR_CHARS.has(char) || REDIRECT_CHARS.has(char);
}

/**
 * Reads the content of `$( ... )`, `` `...` `` or `${ ...; }` up to its closer, honoring quotes,
 * comments and nesting. The content is lexed again by the caller.
 */
export function readSubstitution(state: LexState, closer: ")" | "`" | "}"): string {
  const opener = closer === ")" ? "(" : "{";
  let depth = 1;
  let parameters = 0;
  let text = "";
  let quote: "'" | '"' | "$'" | null = null;
  let wordStart = true;
  while (state.index < state.source.length) {
    const from = state.index;
    const char = state.source[from] ?? "";
    const next = state.source[from + 1] ?? "";
    state.index += 1;
    if (quote === "'") {
      if (char === "'") quote = null;
      text += char;
      continue;
    }
    if (char === "\\") {
      // Inside backticks bash drops these backslashes before it reads the command.
      text +=
        closer === "`" && (next === "$" || next === "`" || next === "\\") ? next : char + next;
      state.index += 1;
      wordStart = false;
      continue;
    }
    if (quote === "$'") {
      if (char === "'") quote = null;
      text += char;
      continue;
    }
    const substitutes = char === "`" || (quote === '"' && char === "$" && next === "(");
    if (closer !== "`" && substitutes) {
      // A nested substitution has quotes of its own: take it whole.
      if (char === "$") state.index += 1;
      readSubstitution(state, char === "`" ? "`" : ")");
      text += state.source.slice(from, state.index);
      wordStart = false;
      continue;
    }
    if (quote === '"') {
      if (char === '"') quote = null;
      text += char;
      continue;
    }
    if (char === "'" || char === '"') {
      quote = char;
      text += char;
      wordStart = false;
      continue;
    }
    if (closer === "`") {
      if (char === "`") return text;
      text += char;
      continue;
    }
    // `$$` is one parameter, so a quote after it is an ordinary one.
    if (char === "$" && (next === "'" || next === "$")) {
      if (next === "'") quote = "$'";
      text += char + next;
      state.index += 1;
      wordStart = false;
      continue;
    }
    // A comment may hold `)` and quotes that close nothing.
    if (char === "#" && wordStart && parameters === 0) {
      while (state.index < state.source.length && state.source[state.index] !== "\n")
        state.index += 1;
      continue;
    }
    if (char === "$" && next === "{") parameters += 1;
    else if (char === "}" && parameters > 0) parameters -= 1;
    else if (parameters === 0) {
      if (char === opener) depth += 1;
      if (char === closer) {
        depth -= 1;
        if (depth === 0) return text;
      }
    }
    // `case x in a)` closes nothing either; finding its `esac` is not worth the guess.
    if (
      wordStart &&
      state.source.startsWith("case", from) &&
      endsWord(state.source[from + 4] ?? "")
    )
      state.complete = false;
    wordStart = endsWord(char);
    text += char;
  }
  state.complete = false;
  return text;
}

/**
 * Bash reads an arithmetic body as if it were double quoted: a single quote protects nothing,
 * a backslash does. A name or an expansion is evaluated again, and `x[$(cmd)]` in its value
 * runs, so only an arithmetic of plain numbers is certain.
 */
function readArithmetic(state: LexState, body: string): void {
  for (const char of body)
    if (isNameStart(char) || char === "$" || char === "`") state.complete = false;
  const inner: LexState = { ...state, source: body, index: 0 };
  const unused: ShellWord = { value: "", dynamic: false, expands: false, glob: false };
  while (inner.index < body.length) {
    const char = body[inner.index];
    if (char === "\\") inner.index += 2;
    else if (char === "$") readDollar(inner, unused);
    else {
      inner.index += 1;
      if (char === "`") inner.nested.push(readSubstitution(inner, "`"));
    }
  }
}

/** `${name}` and its default and pattern forms. Subscripts, offsets, `=`, `!` and `@` run code. */
function isPlainParameter(source: string, at: number): boolean {
  let index = source[at] === "#" && source[at + 1] !== "}" ? at + 1 : at;
  if (isNameChar(source[index] ?? "")) while (isNameChar(source[index] ?? "")) index += 1;
  else if (SPECIAL_PARAMETERS.has(source[index] ?? "")) index += 1;
  else return false;
  const operator = source[index] ?? "";
  const colon = operator === ":" && PLAIN_AFTER_COLON.has(source[index + 1] ?? "");
  if (!colon && !PLAIN_OPERATORS.has(operator)) return false;
  // Quotes inside the braces follow rules of their own: do not guess.
  for (let depth = 1; index < source.length; index += 1) {
    const char = source[index];
    if (char === "'" || char === '"') return false;
    if (char === "{") depth += 1;
    if (char === "}") depth -= 1;
    if (depth === 0) return true;
  }
  return false;
}

export function readDollar(state: LexState, word: ShellWord): void {
  word.expands = true;
  word.dynamic = true;
  const next = state.source[state.index + 1] ?? "";
  if (next === "(" && state.source[state.index + 2] === "(") {
    const start = state.index;
    state.index += 3;
    const body = readSubstitution(state, ")");
    // Arithmetic only when both closing parentheses touch; otherwise bash runs `$( (...) )`.
    if (state.source[state.index] === ")") {
      state.index += 1;
      word.value += `$((${body})`;
      readArithmetic(state, body);
      return;
    }
    state.index = start;
  }
  if (next === "(") {
    state.index += 2;
    state.nested.push(readSubstitution(state, ")"));
    word.value += "$(...)";
    return;
  }
  if (next === "$") {
    state.index += 2;
    word.value += "$$";
    return;
  }
  if (next === "{") {
    const first = state.source[state.index + 2] ?? "";
    // Bash 5.3 runs `${ cmd; }` and `${| cmd; }`.
    if (BLANKS.has(first) || first === "\n" || first === "|") {
      state.index += 3;
      state.nested.push(readSubstitution(state, "}"));
      state.complete = false;
      word.value += "${...}";
      return;
    }
    if (!isPlainParameter(state.source, state.index + 2)) state.complete = false;
  }
  // `$[...]` is the old arithmetic form.
  if (next === "[") state.complete = false;
  state.index += 1;
  word.value += "$";
}
