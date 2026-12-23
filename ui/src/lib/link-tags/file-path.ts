import type { LinkMark } from "./marks";

/**
 * Which written words name a file. The rules follow `inlineCodeFilePathCandidate` of T3 Code's
 * `packages/shared/src/markdownLinks.ts` (MIT, see THIRD_PARTY_NOTICES.md).
 */

const BARE_NAMES = new Set(
  "makefile gnumakefile dockerfile containerfile justfile rakefile gemfile procfile brewfile caddyfile vagrantfile jenkinsfile podfile fastfile pipfile tiltfile earthfile build workspace license licence copying notice authors contributors changelog readme codeowners".split(
    " ",
  ),
);
const SITE_ENDINGS = new Set(
  "com net org io dev app ai co edu gov mil info biz xyz me tv gg chat cloud site online tech store link".split(
    " ",
  ),
);
/** Never a part of a path in an answer: these make it a command, a pattern or code. */
const FOREIGN = new Set(`<>"'\`|*?#%{}=,;&!\\^`);

/** Checks the form of a file name only; whether the file exists is the viewer's business. */
const EXTENSION = /^[a-z0-9_-]*[a-z][a-z0-9_-]*$/i;
const LINES = /^\d+(?:[:-]\d+)?$/;
const HASH_LINES = /^L(\d+)(?:C\d+)?(?:-L?(\d+)(?:C\d+)?)?$/i;

export interface FileTag {
  /** What the built-in viewer opens. */
  path: string;
  /** `12`, `12:3` or `12-20`, empty without a position. */
  lines: string;
  label: string;
}

/** `path:12`, `path:12-20` or `path#L12-L20` taken apart. */
function splitLines(text: string): { path: string; lines: string } {
  const hash = text.lastIndexOf("#");
  const found = hash > 0 ? HASH_LINES.exec(text.slice(hash + 1)) : null;
  if (found)
    return { path: text.slice(0, hash), lines: [found[1], found[2]].filter(Boolean).join("-") };
  for (let colon = text.indexOf(":", 1); colon > 0; colon = text.indexOf(":", colon + 1)) {
    const lines = text.slice(colon + 1);
    if (LINES.test(lines)) return { path: text.slice(0, colon), lines };
  }
  return { path: text, lines: "" };
}

function namesFile(name: string): boolean {
  const dot = name.lastIndexOf(".");
  if (dot < 0) return BARE_NAMES.has(name.toLowerCase());
  return EXTENSION.test(name.slice(dot + 1));
}

function isSite(segment: string): boolean {
  const dot = segment.lastIndexOf(".");
  return dot > 0 && SITE_ENDINGS.has(segment.slice(dot + 1).toLowerCase());
}

/** A file written as code, such as `src/app/server.ts:40`, or null for any other code. */
export function fileTag(text: string): FileTag | null {
  const { path, lines } = splitLines(text.trim());
  if (!path || path.length > 1_024 || (!lines && !path.includes("/"))) return null;
  if (path.includes("//") || path.includes(":")) return null;
  if ([...path].some((char) => !char.trim() || FOREIGN.has(char))) return null;
  const segments = path.split("/");
  const name = segments.at(-1) ?? "";
  if (!namesFile(name) || segments.some((part) => part === "…" || part === "...")) return null;
  if (isSite(segments[0] ?? "")) return null;
  return { path, lines, label: lines ? `${name}:${lines}` : name };
}

/** The file a Markdown link leads to. A bare name is enough: the link says it leads somewhere. */
export function linkedFile(href: string): FileTag | null {
  let written: string;
  try {
    written = decodeURIComponent(href);
  } catch {
    return null;
  }
  const file = fileTag(written);
  if (file || written.startsWith("#") || URL.canParse(written) || isSite(written)) return file;
  const near = fileTag(`./${written}`);
  return near && { ...near, path: near.path.slice(2) };
}

/** Where absolute paths start in running text; a lone slash is far more often a word. */
const ROOTS = ["/home/", "/Users/", "/tmp/", "/var/", "/etc/", "/opt/", "/usr/", "/mnt/", "~/"];

/** The next absolute file path in a text, or null. */
export function nextRoot(text: string): number | undefined {
  const starts = ROOTS.flatMap((root) => {
    for (let at = text.indexOf(root); at >= 0; at = text.indexOf(root, at + 1)) {
      const before = text[at - 1];
      if (before === undefined || !before.trim() || before === "(") return [at];
    }
    return [];
  });
  return starts.length ? Math.min(...starts) : undefined;
}

const SENTENCE_END = new Set([".", ",", ":", ";", "!", "?", ")", "]", "…"]);

/** The absolute file path a text starts with, without the punctuation of its sentence. */
export function leadingFile(text: string): string | null {
  if (nextRoot(text) !== 0) return null;
  let end = 0;
  while (end < text.length && (text[end] ?? "").trim()) end += 1;
  while (end > 0 && SENTENCE_END.has(text[end - 1] ?? "")) end -= 1;
  const path = text.slice(0, end);
  return fileTag(path) ? path : null;
}

/** An address the viewer's own parser reads back to the same file and line. */
export function fileHref({ path, lines }: FileTag): string {
  return `${encodeURI(path)}${lines ? `:${lines}` : ""}`;
}

const MARKS: Readonly<Record<string, LinkMark>> = {
  ts: "typescript",
  mts: "typescript",
  cts: "typescript",
  js: "javascript",
  mjs: "javascript",
  cjs: "javascript",
  tsx: "react",
  jsx: "react",
  css: "css",
  scss: "css",
  less: "css",
  html: "html",
  htm: "html",
  py: "python",
  java: "java",
  php: "php",
  c: "cpp",
  h: "cpp",
  cc: "cpp",
  cpp: "cpp",
  hpp: "cpp",
  sql: "sql",
  json: "json",
  jsonc: "json",
  sh: "command",
  bash: "command",
  zsh: "command",
  ps1: "command",
  png: "image",
  jpg: "image",
  jpeg: "image",
  gif: "image",
  webp: "image",
  avif: "image",
  svg: "image",
  mp4: "video",
  webm: "video",
  mov: "video",
  svelte: "code",
  vue: "code",
  rs: "code",
  go: "code",
  rb: "code",
  kt: "code",
  swift: "code",
  toml: "code",
  yml: "yaml",
  yaml: "yaml",
  md: "markdown",
  mdx: "markdown",
};

/** The icon of a file by its extension. */
export function fileMark(path: string): LinkMark {
  const extension = path.slice(path.lastIndexOf(".") + 1).toLowerCase();
  return Object.hasOwn(MARKS, extension) ? (MARKS[extension] ?? "file") : "file";
}
