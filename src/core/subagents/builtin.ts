import { z } from "zod";
import explorePrompt from "../../../prompts/subagents/explore.md" with { type: "text" };
import implementPrompt from "../../../prompts/subagents/implement.md" with { type: "text" };
import reviewPrompt from "../../../prompts/subagents/review.md" with { type: "text" };
import type { SubagentSpec } from "./types";

const exploreResult = z
  .object({
    summary: z.string().min(1),
    files: z.array(z.string()),
    findings: z.array(z.string()),
    openQuestions: z.array(z.string()),
  })
  .strict();

const implementResult = z
  .object({
    summary: z.string().min(1),
    filesChanged: z.array(z.string()),
    testsRun: z.array(z.string()),
    blockers: z.array(z.string()),
  })
  .strict();

const reviewResult = z
  .object({
    verdict: z.enum(["pass", "fail"]),
    findings: z.array(
      z
        .object({
          severity: z.enum(["low", "medium", "high"]),
          message: z.string().min(1),
          file: z.string().optional(),
          line: z.number().int().positive().optional(),
        })
        .strict(),
    ),
    evidence: z.array(z.string()),
  })
  .strict();

/** Reads sites without the person's saved logins. A runtime without a browser has none of these. */
const READING_BROWSER = [
  "browser_open",
  "browser_go",
  "browser_look",
  "browser_read",
  "browser_act",
  "browser_tabs",
  "browser_shot",
  "browser_close",
];

/** The built-in roles with the tools this runtime has. */
export function builtinSpecsFor(known: ReadonlySet<string> | undefined): readonly SubagentSpec[] {
  if (!known || READING_BROWSER.every((name) => known.has(name))) return builtinSubagentSpecs;
  return builtinSubagentSpecs.map((spec) => ({
    ...spec,
    allowedTools: spec.allowedTools.filter((name) => !READING_BROWSER.includes(name)),
  }));
}

export const exploreSubagent: SubagentSpec = {
  id: "explore",
  name: "Explore",
  description: "Read-only investigation of questions, sources and existing work, including code.",
  systemPrompt: explorePrompt.trim(),
  allowedTools: ["read", "grep", "glob", "lsp", "web_fetch", ...READING_BROWSER],
  permissions: [
    { action: "read", policy: "allow" },
    { action: "network", policy: "allow", note: "web_fetch and the browser only" },
    { action: "write", policy: "deny" },
    { action: "shell", policy: "deny" },
  ],
  budget: {},
  resultSchema: exploreResult,
};

export const implementSubagent: SubagentSpec = {
  id: "implement",
  name: "Implement",
  description:
    "Executes research, writing, analysis, artifact or coding tasks and verifies the outcome.",
  systemPrompt: implementPrompt.trim(),
  allowedTools: [
    "read",
    "grep",
    "glob",
    "lsp",
    "write",
    "edit",
    "apply_patch",
    "bash",
    "terminal",
    "jobs",
    "todo",
  ],
  permissions: [
    { action: "read", policy: "allow" },
    { action: "write", policy: "allow" },
    { action: "shell", policy: "allow" },
    { action: "network", policy: "deny" },
  ],
  budget: {},
  resultSchema: implementResult,
};

export const reviewSubagent: SubagentSpec = {
  id: "review",
  name: "Review",
  description:
    "Read-only review of a result, artifact or change against its requirements and evidence.",
  systemPrompt: reviewPrompt.trim(),
  allowedTools: ["read", "grep", "glob", "lsp"],
  permissions: [
    { action: "read", policy: "allow" },
    { action: "shell", policy: "deny" },
    { action: "write", policy: "deny" },
  ],
  budget: {},
  resultSchema: reviewResult,
};

export const builtinSubagentSpecs: readonly SubagentSpec[] = [
  exploreSubagent,
  implementSubagent,
  reviewSubagent,
];
