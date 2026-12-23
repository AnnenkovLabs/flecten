import { dirname, join } from "node:path";
import bundledBase from "../../prompts/base.md" with { type: "text" };
import contextPagesPrompt from "../../prompts/context-pages.md" with { type: "text" };
import headlessBase from "../../prompts/headless-base.md" with { type: "text" };
import memoryPrompt from "../../prompts/memory.md" with { type: "text" };
import minimalBase from "../../prompts/minimal-base.md" with { type: "text" };
import projectlessPrompt from "../../prompts/projectless.md" with { type: "text" };
import responseSummary from "../../prompts/response-summary.md" with { type: "text" };
import talkerBase from "../../prompts/talker.md" with { type: "text" };
import timeEnvironment from "../../prompts/time/environment.md" with { type: "text" };
import workerBase from "../../prompts/worker.md" with { type: "text" };
import workerResponse from "../../prompts/worker-response.md" with { type: "text" };
import { productEnv } from "../../shared/environment.cjs";
import { prefixHash } from "../context/compactor";
import {
  type InstructionBundle,
  type InstructionLocations,
  loadInstructions,
} from "../context/instructions";
import {
  DEFAULT_PROMPT_BUDGET_TOKENS,
  type PromptBudgetPart,
  type PromptBudgetResult,
  type PromptTextPart,
  promptBudget,
  splitSystemParts,
} from "../context/prompt-budget";
import { HarnessError } from "../errors";
import { localDay, timeZoneLabel } from "../util/local-time";
import { collectGitSnapshot, formatGitSnapshot } from "./git-context";
import { startupRepoMap } from "./repo-map";
import type { HarnessArchetype } from "./session/model-profile";

const BATCH_EXEC_PROMPT = [
  "## Batching with `batch_exec`",
  "",
  "For 3+ file reads, search+filter, multi-file edits, or edit+test in one turn, use `batch_exec` (also exposes `grep`/`glob` when hidden at top level):",
  "```ts",
  'const hits = await grep("targetSymbol", "src");',
  "const files = await mapLimit(paths, 8, (p) => read(p));",
  'await edit("src/a.ts", "old", "next"); return (await bash("bun test")).output;',
  "```",
].join("\n");

export interface PromptSection {
  readonly id?: string;
  readonly text: string;
  readonly required?: boolean;
  /** Set on a section that is shortened when space runs out, and never left out. */
  readonly fit?: (chars: number) => string;
  /** An open chat keeps the text it started with. */
  readonly sessionFrozen?: boolean;
}

export type PromptSectionInput = string | PromptSection;

export interface BuildPromptOptions {
  /** Null explicitly disables project instruction discovery, independently of tool cwd. */
  readonly projectRoot?: string | null;
  readonly role?: "talker" | "worker";
  readonly readOnlyMemory?: boolean;
  readonly sections?: readonly PromptSectionInput[];
  readonly tools?: readonly {
    name: string;
    description?: string;
    parameters?: Record<string, unknown>;
  }[];
  /** Child roles return their declared schema without the user-facing HTML kit. */
  readonly responseFormat?: "summary" | "structured" | "plain";
  /** Headless CLI runs omit desktop UI/HTML directives and use a lean coding prompt. */
  readonly headless?: boolean;
  /** Benchmark preset enables archetype-minimal prompting with zero UI overhead. */
  readonly benchmark?: boolean;
  /** Model archetype selected by the profile compiler or calibration store. */
  readonly archetype?: HarnessArchetype;
  /** When true, includes a bounded startup workspace repo map in the cached prompt prefix. */
  readonly repoMap?: boolean;
  /** Reuses the last git snapshot of the workspace instead of running git again. */
  readonly reuseGit?: boolean;
  readonly maxPromptTokens?: number;
  readonly instructions?: InstructionLocations;
}

export interface BuiltPrompt {
  readonly system: string;
  /** Cache-stable static prefix of the system prompt (before dynamic environment/git blocks). */
  readonly systemStatic: string;
  /** Dynamic per-session suffix (cwd, date, git snapshot) placed after the static cache prefix. */
  readonly systemDynamic: string;
  readonly systemParts: readonly PromptTextPart[];
  /** Version of the whole system text; whitespace-only edits keep it. */
  readonly version: string;
  /** Version of the harness prompt alone: a hash of prompts/base.md, the same for every project. */
  readonly base: string;
  /** Hash of everything the model gets before the first message: system text and tool schemas. */
  readonly hash: string;
  readonly instructions: InstructionBundle;
  readonly budget: PromptBudgetResult;
}

/** What a session stores about its system prompt, so a run can be traced to the exact prompt. */
export interface PromptStamp {
  version: string;
  base: string;
  hash: string;
  tokens: number;
  maxTokens: number;
  overBudget: boolean;
  parts: Array<{ id: string; tokens: number; trimmed: boolean; omitted: boolean }>;
  instructions?: {
    sources: Array<{ kind: InstructionBundle["sources"][number]["kind"]; path: string }>;
    conflicts: InstructionBundle["conflicts"];
  };
}

export function promptStamp(prompt: BuiltPrompt, maxTokens: number): PromptStamp {
  return {
    version: prompt.version,
    base: prompt.base,
    hash: prompt.hash,
    tokens: prompt.budget.tokens,
    maxTokens,
    overBudget: prompt.budget.overBudget,
    parts: prompt.budget.parts.map((part) => ({
      id: part.id,
      tokens: part.tokens,
      trimmed: part.trimmed,
      omitted: part.omitted,
    })),
    instructions: {
      sources: prompt.instructions.sources.map(({ kind, path }) => ({ kind, path })),
      conflicts: prompt.instructions.conflicts,
    },
  };
}

function promptCandidates(): string[] {
  const candidates: string[] = [];
  const env = productEnv("PROMPTS_DIR")?.trim();
  if (env) candidates.push(join(env, "base.md"));
  candidates.push(join(dirname(process.execPath), "prompts", "base.md"));
  candidates.push(join(import.meta.dir, "../../prompts/base.md"));
  candidates.push(join(process.cwd(), "prompts", "base.md"));
  return candidates;
}

async function readBasePrompt(): Promise<string> {
  for (const path of promptCandidates()) {
    const file = Bun.file(path);
    if (await file.exists()) return file.text();
  }
  throw new HarnessError(
    "invalid_input",
    `prompts/base.md not found; looked in ${promptCandidates().join(", ")}`,
  );
}

function environment(cwd: string, gitSummary?: string): string {
  return [
    "# Environment",
    "",
    `Working directory: ${cwd}`,
    `Platform: ${process.platform}`,
    timeEnvironment.trim().replace("{{date}}", localDay()).replace("{{zone}}", timeZoneLabel()),
    ...(gitSummary ? ["", gitSummary] : []),
  ].join("\n");
}

export function configuredBudget(): number {
  const raw = productEnv("PROMPT_BUDGET_TOKENS");
  if (raw === undefined || raw.trim().length === 0) return DEFAULT_PROMPT_BUDGET_TOKENS;
  const parsed = Number.parseInt(raw, 10);
  return Number.isFinite(parsed) && parsed > 0 ? parsed : DEFAULT_PROMPT_BUDGET_TOKENS;
}

/** The characters String.prototype.trim removes, tested by code unit. */
function isWhitespaceCode(code: number): boolean {
  if (code > 32 && code < 0xa0) return false;
  return (
    code === 32 ||
    (code >= 9 && code <= 13) ||
    code === 0xa0 ||
    code === 0x1680 ||
    (code >= 0x2000 && code <= 0x200a) ||
    code === 0x2028 ||
    code === 0x2029 ||
    code === 0x202f ||
    code === 0x205f ||
    code === 0x3000 ||
    code === 0xfeff
  );
}

/** Text with every run of whitespace turned into one space, trimmed at both ends. */
function collapsedWhitespace(text: string): string {
  const words: string[] = [];
  let start = -1;
  for (let index = 0; index <= text.length; index += 1) {
    if (index < text.length && !isWhitespaceCode(text.charCodeAt(index))) {
      if (start < 0) start = index;
    } else if (start >= 0) {
      words.push(text.slice(start, index));
      start = -1;
    }
  }
  return words.join(" ");
}

const MAX_REMEMBERED_VERSIONS = 16;
const versionHashes = new Map<string, string>();

/** Every refresh versions the same few prompts, so their hashes are remembered by text. */
function whitespaceBlindHash(text: string): string {
  const known = versionHashes.get(text);
  if (known !== undefined) return known;
  const hash = prefixHash(collapsedWhitespace(text), "");
  if (versionHashes.size >= MAX_REMEMBERED_VERSIONS) {
    const oldest = versionHashes.keys().next().value;
    if (oldest !== undefined) versionHashes.delete(oldest);
  }
  versionHashes.set(text, hash);
  return hash;
}

export function promptVersion(system: string): string {
  return `v1-${whitespaceBlindHash(system).slice(0, 16)}`;
}

function baseVersion(base: string): string {
  return `base-${whitespaceBlindHash(base).slice(0, 12)}`;
}

function sectionPart(section: PromptSectionInput, index: number): PromptBudgetPart {
  if (typeof section === "string") {
    return { id: `section-${index + 1}`, text: section };
  }
  return {
    id: section.id ?? `section-${index + 1}`,
    text: section.text,
    ...(section.required === undefined ? {} : { required: section.required }),
    ...(section.fit ? { fit: section.fit } : {}),
    ...(section.sessionFrozen ? { sessionFrozen: true } : {}),
  };
}

export async function buildPrompt(
  cwd: string,
  options: BuildPromptOptions = {},
): Promise<BuiltPrompt> {
  const plain = options.headless === true || options.responseFormat === "plain";
  const useMinimal =
    options.benchmark === true && options.archetype === "frontier-minimal" && !options.role;
  const [base, instructions, git, repoMap] = await Promise.all([
    options.role === "talker"
      ? Promise.resolve(talkerBase)
      : options.role === "worker"
        ? Promise.resolve(workerBase)
        : useMinimal
          ? Promise.resolve(minimalBase)
          : plain
            ? Promise.resolve(headlessBase)
            : readBasePrompt(),
    loadInstructions(options.projectRoot ?? cwd, {
      ...options.instructions,
      ...(options.projectRoot === null ? { project: [], local: [], nested: false } : {}),
    }),
    options.projectRoot === null
      ? Promise.resolve(undefined)
      : collectGitSnapshot(cwd, options.reuseGit === true),
    options.repoMap === true && options.projectRoot !== null
      ? startupRepoMap(cwd)
      : Promise.resolve(undefined),
  ]);
  const parts: PromptBudgetPart[] = [
    {
      id: "base",
      text: base.trim(),
      required: true,
      ...(options.role || base === bundledBase || plain ? { workingLanguage: "en" as const } : {}),
    },
    ...(options.responseFormat === "structured" || plain
      ? []
      : [
          {
            id: "response-format",
            text: (options.role === "worker" ? workerResponse : responseSummary).trim(),
            required: true,
            workingLanguage: "en" as const,
          },
        ]),
    ...(plain && options.archetype === "guided-small"
      ? [
          {
            id: "guided-plan",
            text: "Before your first file edit, write a concise 3-line plan: target files, root cause, and verification command.",
            required: true,
            workingLanguage: "en" as const,
          },
        ]
      : []),
    ...(options.projectRoot === null
      ? [
          {
            id: "projectless",
            text: projectlessPrompt.trim(),
            required: true,
            workingLanguage: "en" as const,
          },
        ]
      : []),
  ];
  if (options.tools?.some((tool) => tool.name === "batch_exec")) {
    parts.push({
      id: "batch-exec",
      text: BATCH_EXEC_PROMPT,
      required: true,
      workingLanguage: "en",
    });
  }
  if (!options.readOnlyMemory && options.tools?.some((tool) => tool.name === "memory")) {
    parts.push({ id: "memory", text: memoryPrompt.trim(), required: true, workingLanguage: "en" });
  }
  if (options.tools?.some((tool) => tool.name === "context")) {
    parts.push({
      id: "context-pages",
      text: contextPagesPrompt.trim(),
      required: true,
      workingLanguage: "en",
    });
  }
  (options.sections ?? []).forEach((section, index) => {
    const part = sectionPart(section, index);
    if (part.text.trim().length > 0) parts.push(part);
  });
  if (instructions.text.length > 0) {
    parts.push({
      id: "instructions",
      text: `# Instructions\n\n${instructions.text}`,
      required: true,
      ...(instructions.sources.length === 0 ? { workingLanguage: "en" as const } : {}),
    });
  }
  if (repoMap) {
    parts.push({
      id: "repo-map",
      text: repoMap,
      workingLanguage: "en",
      sessionFrozen: true,
    });
  }
  parts.push({
    id: "environment",
    text: environment(cwd, git ? formatGitSnapshot(git) : undefined),
    required: true,
    workingLanguage: "en",
    dynamic: true,
  });
  if (options.tools !== undefined && options.tools.length > 0) {
    parts.push({
      id: "tool-schemas",
      text: JSON.stringify(options.tools),
      required: true,
      external: true,
    });
  }

  const budget = promptBudget({
    parts,
    maxTokens: options.maxPromptTokens ?? configuredBudget(),
  });
  const split = splitSystemParts(budget.text, budget.blocks);
  const schemas = options.tools === undefined ? "" : JSON.stringify(options.tools);
  return {
    system: budget.text,
    systemStatic: split.staticText,
    systemDynamic: split.dynamicText,
    systemParts: budget.blocks,
    version: promptVersion(budget.text),
    base: baseVersion(base),
    hash: prefixHash(budget.text, schemas),
    instructions,
    budget,
  };
}

export async function buildSystemPrompt(
  cwd: string,
  sections: readonly PromptSectionInput[] = [],
  options: Omit<BuildPromptOptions, "sections"> = {},
): Promise<string> {
  return (await buildPrompt(cwd, { ...options, sections })).system;
}
