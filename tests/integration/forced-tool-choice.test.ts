import { afterEach, describe, expect, test } from "bun:test";
import { formatSubagentReport } from "../../src/app/subagent-report";
import { translationOptions } from "../../src/app/translation";
import { type HarnessConfig, HarnessConfigSchema } from "../../src/config/schema";
import { reviewPermission } from "../../src/core/loop/permission-review";
import { reviewSubagent } from "../../src/core/subagents/builtin";
import { createProvider } from "../../src/providers/registry";
import type { ToolContext } from "../../src/tools/types";
import {
  type ClaudeLimits,
  chatEndpoint,
  claudeEndpoint,
  type MockEndpoint,
} from "../helpers/forced-tool-provider";

const endpoints: MockEndpoint[] = [];
afterEach(() => {
  for (const endpoint of endpoints.splice(0)) endpoint.stop();
});
function started(endpoint: MockEndpoint): MockEndpoint {
  endpoints.push(endpoint);
  return endpoint;
}

/** Limits from the thinking table and the forced tool use list in the Claude docs. */
const CLAUDE: Record<string, ClaudeLimits> = {
  "claude-opus-5-5": { forcedTools: false, thinkingTypes: ["adaptive"] },
  "claude-opus-5-6": { forcedTools: false, thinkingTypes: ["adaptive"] },
  "claude-sonnet-5-6": { forcedTools: false, thinkingTypes: ["adaptive"] },
  "claude-fable-5-2": { forcedTools: false, thinkingTypes: ["adaptive"] },
  "claude-sonnet-5-5": { forcedTools: false, thinkingTypes: ["adaptive", "between_tools"] },
  "claude-opus-5": { forcedTools: true, thinkingTypes: ["adaptive", "disabled"] },
};
const limitsOf = (model: string): ClaudeLimits => {
  const limits = CLAUDE[model];
  if (!limits) throw new Error(`No documented limits for ${model}`);
  return limits;
};
const REJECTING = Object.keys(CLAUDE).filter((id) => !limitsOf(id).forcedTools);

const TRANSLATION = { sourceLanguage: "ru", allEnglish: false, texts: ["Fix it."] };
const VERDICT = { verdict: "allow", reason: "Routine read inside the workspace." };
const REPORT = {
  verdict: "pass",
  findings: [{ severity: "low", message: "Minor naming issue" }],
  evidence: ["bun test passed"],
};

function configFor(url: string, model: string, provider: Record<string, unknown> = {}) {
  return HarnessConfigSchema.parse({
    useDefaults: false,
    provider: "test",
    model,
    maxOutputTokens: 0,
    providers: {
      test: {
        protocol: "anthropic-messages",
        baseUrl: url,
        transport: { retries: 0 },
        models: { [model]: { tools: true } },
        ...provider,
      },
    },
    translation: { enabled: true, provider: "test", model },
  });
}

async function translate(config: HarnessConfig): Promise<string> {
  const language = translationOptions()(config);
  if (!language) throw new Error("Missing translator");
  const signal = new AbortController().signal;
  return (await language.client.translate("Почини.", "en", signal, () => {})).text;
}

function review(config: HarnessConfig) {
  const context = {
    cwd: "/workspace",
    signal: new AbortController().signal,
    secrets: [],
  } as unknown as ToolContext;
  return reviewPermission(
    { action: "read", tool: "read", cwd: "/workspace", args: { path: "a.ts" } },
    { provider: createProvider(config).provider, userSource: "Read a.ts." },
    context,
    () => {},
  );
}

function report(config: HarnessConfig, reasoning?: "high") {
  return formatSubagentReport({
    request: {
      spec: reviewSubagent,
      systemPrompt: "Review",
      messages: [{ role: "user", content: "Review the change." }],
      allowedTools: [],
      permissions: [],
      budget: {},
      signal: new AbortController().signal,
    },
    result: { text: "Looks good.", usage: { input: 1, output: 1, cached: 0 }, turns: 1 },
    provider: createProvider(config).provider,
    model: config.model,
    ...(reasoning ? { reasoning } : {}),
    history: [{ role: "user", content: "Review the change." }],
    maxTokens: 8192,
    price: () => undefined,
  });
}

describe("models that reject forced tool use", () => {
  for (const model of REJECTING) {
    test(`${model} translates, reviews and reports without a forced call`, async () => {
      const translator = started(claudeEndpoint(limitsOf(model), TRANSLATION));
      expect(await translate(configFor(translator.url, model))).toBe("Fix it.");
      const reviewer = started(claudeEndpoint(limitsOf(model), VERDICT));
      expect(await review(configFor(reviewer.url, model))).toMatchObject({
        status: "reviewed",
        verdict: "allow",
      });
      const reporter = started(claudeEndpoint(limitsOf(model), REPORT));
      const result = await report(configFor(reporter.url, model), "high");
      expect(result.error).toBeUndefined();
      expect(JSON.parse(result.text)).toEqual(REPORT);

      // The limit is known up front, so nothing is spent on a rejected attempt.
      for (const endpoint of [translator, reviewer, reporter]) {
        expect(endpoint.statuses).toEqual([200]);
        expect(endpoint.bodies[0]).toMatchObject({
          tool_choice: { type: "auto" },
          tools: [{ strict: true }],
        });
      }
    });
  }
});

test("a plain text answer never becomes a verdict, a translation or a report", async () => {
  const model = "claude-opus-5-5";
  const endpoint = started(claudeEndpoint(limitsOf(model), JSON.stringify(VERDICT)));
  const config = configFor(endpoint.url, model);
  expect(await review(config)).toMatchObject({ status: "failed", verdict: "ask" });
  await expect(translate(config)).rejects.toThrow("Translation was incomplete");
  expect((await report(config)).error).toContain("Report formatting failed");
});

test("a variant output limit also caps the larger limit of an unforced call", async () => {
  const model = "claude-opus-5-5";
  const endpoint = started(claudeEndpoint(limitsOf(model), VERDICT));
  const config = configFor(endpoint.url, model, {
    models: { [model]: { tools: true, variants: { short: { maxOutputTokens: 600 } } } },
  });
  const events = createProvider(config).provider.stream(
    {
      model,
      variant: "short",
      system: "Review",
      messages: [{ role: "user", content: "Review." }],
      tools: [{ name: "verdict", description: "Verdict", parameters: { type: "object" } }],
      toolChoice: "required",
      maxTokens: 512,
      unforcedMaxTokens: 2048,
    },
    new AbortController().signal,
  );
  for await (const event of events) if (event.type === "done") break;
  expect(endpoint.bodies[0]?.max_tokens).toBe(600);
});

test("a call that breaks the schema still fails closed", async () => {
  const model = "claude-opus-5-5";
  const endpoint = started(claudeEndpoint(limitsOf(model), { verdict: "allow", reason: "" }));
  expect(await review(configFor(endpoint.url, model))).toMatchObject({
    status: "failed",
    verdict: "ask",
  });
});

describe("models that accept forced tool use", () => {
  test("the Claude requests keep the forced call, limits and thinking fields", async () => {
    const model = "claude-opus-5";
    const answers = [TRANSLATION, VERDICT, REPORT];
    const [translator, reviewer, reporter] = answers.map((answer) =>
      started(claudeEndpoint(limitsOf(model), answer)),
    );
    if (!translator || !reviewer || !reporter) throw new Error("Missing endpoint");
    expect(await translate(configFor(translator.url, model))).toBe("Fix it.");
    expect((await review(configFor(reviewer.url, model))).status).toBe("reviewed");
    expect((await report(configFor(reporter.url, model), "high")).error).toBeUndefined();
    for (const endpoint of [translator, reviewer, reporter]) {
      expect(endpoint.bodies).toHaveLength(1);
      expect(endpoint.bodies[0]?.tool_choice).toEqual({ type: "any" });
      expect(JSON.stringify(endpoint.bodies[0]?.tools)).not.toContain('"strict"');
    }
    expect(translator.bodies[0]).toMatchObject({
      max_tokens: 1024,
      thinking: { type: "disabled" },
    });
    expect(reviewer.bodies[0]?.max_tokens).toBe(512);
  });
});

describe("an endpoint that rejects forced tool use while the model thinks", () => {
  const thinks = (body: Record<string, unknown>) => {
    const thinking = body.thinking as { type?: string } | undefined;
    return body.tool_choice === "required" && thinking?.type !== "disabled"
      ? "tool_choice is not supported in thinking mode"
      : undefined;
  };
  const provider = {
    protocol: "openai-chat",
    thinkingParam: "thinking",
    forcedToolChoice: "thinking_off",
  };

  test("forces the translation, which turns thinking off, and asks for the rest", async () => {
    const translator = started(chatEndpoint(thinks, TRANSLATION));
    expect(await translate(configFor(translator.url, "reasoner", provider))).toBe("Fix it.");
    expect(translator.bodies[0]).toMatchObject({
      tool_choice: "required",
      max_tokens: 1024,
      thinking: { type: "disabled" },
    });

    const reviewer = started(chatEndpoint(thinks, VERDICT));
    expect((await review(configFor(reviewer.url, "reasoner", provider))).verdict).toBe("allow");
    expect(reviewer.bodies[0]).toMatchObject({ tool_choice: "auto", max_tokens: 2048 });

    const reporter = started(chatEndpoint(thinks, REPORT));
    const result = await report(configFor(reporter.url, "reasoner", provider), "high");
    expect(result.error).toBeUndefined();
    expect(reporter.bodies[0]).toMatchObject({ tool_choice: "auto", max_tokens: 8192 });
  });
});
