import { parseShell, programName, type SimpleCommand } from "./shell-lexer";

/** Programs that only print what they read. */
const READERS = new Set([
  "basename",
  "cat",
  "cd",
  "cmp",
  "cut",
  "date",
  "df",
  "diff",
  "dirname",
  "du",
  "echo",
  "egrep",
  "false",
  "fgrep",
  "grep",
  "head",
  "jq",
  "ls",
  "nl",
  "printf",
  "pwd",
  "readlink",
  "realpath",
  "stat",
  "tail",
  "test",
  "tr",
  "true",
  "type",
  "uname",
  "wc",
  "which",
]);

/** Programs that read unless one of these options is given. */
const UNLESS: ReadonlyMap<string, readonly string[]> = new Map([
  [
    "find",
    ["-delete", "-exec", "-execdir", "-ok", "-okdir", "-fprint", "-fprint0", "-fprintf", "-fls"],
  ],
  ["file", ["-C", "--compile"]],
  ["rg", ["--pre", "--hostname-bin"]],
  ["sort", ["-o", "--output", "--compress-program"]],
  ["tree", ["-o", "-R"]],
]);

const GIT_READERS = new Set([
  "blame",
  "cat-file",
  "describe",
  "diff",
  "grep",
  "log",
  "ls-files",
  "ls-tree",
  "merge-base",
  "rev-list",
  "rev-parse",
  "shortlog",
  "show",
  "status",
]);
const GIT_WRITING_OPTIONS = ["--output", "--ext-diff", "-O", "--open-files-in-pager"];
const BRANCH_LISTING = new Set(["-a", "-r", "-v", "-vv", "--all", "--list", "--show-current"]);

/** Also catches clusters (`-uo out`) and the abbreviated long options that getopt and git accept. */
function uses(words: readonly string[], options: readonly string[]): boolean {
  return words.some((word) => {
    const name = word.split("=")[0] ?? word;
    return options.some((option) => {
      if (option.startsWith("--")) return name.length > 2 && option.startsWith(name);
      if (option.length > 2) return word === option;
      return word.startsWith("-") && !word.startsWith("--") && word.includes(option.slice(1));
    });
  });
}

function gitReads(words: readonly string[]): boolean {
  let index = 0;
  // Only these may precede the subcommand: `-c` could name a program for git to run.
  while (words[index] === "-C" || words[index] === "--no-pager") {
    index += words[index] === "-C" ? 2 : 1;
  }
  const subcommand = words[index];
  const rest = words.slice(index + 1);
  if (subcommand === "branch") return rest.every((word) => BRANCH_LISTING.has(word));
  if (subcommand === "remote") return rest.every((word) => word === "-v");
  if (subcommand === "worktree" || subcommand === "stash") return rest[0] === "list";
  if (!subcommand || !GIT_READERS.has(subcommand)) return false;
  return !uses(rest, GIT_WRITING_OPTIONS);
}

function commandReads(command: SimpleCommand): boolean {
  if (command.assignments.length > 0) return false;
  for (const redirect of command.redirects) {
    const harmless =
      redirect.op === "<" ||
      redirect.op === "<<<" ||
      redirect.target === "/dev/null" ||
      (redirect.op === ">&" && (redirect.target === "1" || redirect.target === "2"));
    if (!harmless) return false;
  }
  const [first, ...args] = command.argv;
  if (!first) return true;
  if (first.expands || first.glob) return false;
  const program = programName(first.value);
  // A path could name any script that happens to be called `ls`.
  if (first.value.includes("/") || first.value.includes("\\")) return false;
  const words = args.map((word) => word.value);
  // A variable could expand to the very option that writes.
  const known = !args.some((word) => word.expands);
  // `-v name[$(cmd)]` runs cmd while bash reads the subscript.
  if (program === "test" || program === "printf") {
    if (words.some((word) => word.startsWith("-v"))) return false;
    if (!known && words.some((word) => word.includes("["))) return false;
  }
  if (program === "git") return known && gitReads(words);
  const forbidden = UNLESS.get(program);
  if (forbidden) return known && !uses(words, forbidden);
  return READERS.has(program);
}

/**
 * True when every command a shell line would run only reads. Anything it cannot be sure of,
 * such as an unknown program or an unfinished quote, counts as a change.
 */
export function isReadOnlyCommand(line: string): boolean {
  // Bash does not take a lone CR for a blank, and a continuation can join `$` to `(`.
  if (line.split("\r\n").join("\n").includes("\r")) return false;
  const continued = line.split("\\\n").slice(0, -1);
  if (continued.some((part) => !part.endsWith(" ") && !part.endsWith("\t"))) return false;
  const parsed = parseShell(line);
  return parsed.complete && parsed.commands.length > 0 && parsed.commands.every(commandReads);
}
