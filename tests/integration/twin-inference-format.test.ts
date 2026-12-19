import { expect, test } from "bun:test";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { ModelProvider } from "../../src/providers/types";
import { type InferenceTarget, learn } from "../../src/twin/inference";
import { TwinInferenceError } from "../../src/twin/inference-error";
import type { SourceMessage } from "../../src/twin/sources";
import { twinWorkspace } from "../../src/twin/workspace";
import { learned, twinLook } from "../helpers/twin";

const decision = {
  verdict: "pass",
  voice: "Keep `checkout` on one screen, including the literal ``` in the example.",
  instructions: "",
  entryIds: [],
  emotion: "calm",
};
const json = JSON.stringify(decision);
const usage = { input: 50, output: 30, cached: 2, costUsd: 0.001 };

function fixture(response: string) {
  let requests = 0;
  const provider: ModelProvider = {
    id: "test",
    model: "test",
    async *stream() {
      requests++;
      yield { type: "usage", input: usage.input, output: usage.output, cached: usage.cached };
      // The response boundary must work when fences and JSON arrive in separate chunks.
      for (let offset = 0; offset < response.length; offset += 7)
        yield { type: "text", delta: response.slice(offset, offset + 7) };
      yield { type: "done", reason: "end" };
    },
  };
  const target: InferenceTarget = {
    provider,
    providerId: "test",
    model: "test",
    price: () => usage.costUsd,
  };
  return { target, requests: () => requests };
}

test.each([
  ["raw JSON", json],
  ["JSON fence", `\u0060\u0060\u0060json\n${json}\n\u0060\u0060\u0060`],
  ["unlabelled fence", `\u0060\u0060\u0060\n${json}\n\u0060\u0060\u0060`],
  ["CommonMark tilde fence", `~~~json\n${json}\n~~~`],
  ["CRLF and whitespace", ` \r\n\u0060\u0060\u0060json\r\n${json}\r\n\u0060\u0060\u0060\r\n `],
  ["BOM and whitespace", `\ufeff \n${json}\n`],
])("Twin accepts %s without changing the user's voice", async (_name, response) => {
  const f = fixture(response);
  const result = await twinLook(f.target, "One screen", new AbortController().signal);
  expect(result).toMatchObject({
    ...decision,
    usage: { costUsd: usage.costUsd, input: usage.input },
  });
  expect(f.requests()).toBe(1);
});

test.each([
  ["truncated JSON", `\u0060\u0060\u0060json\n{"verdict":`],
  ["multiple objects", `${json}\n${json}`],
  ["ambiguous code blocks", `~~~json\n${json}\n~~~\n~~~json\n${json}\n~~~`],
  ["prose around code", `I changed my mind.\n~~~json\n${json}\n~~~`],
  ["another language", `~~~javascript\n${json}\n~~~`],
  ["schema mismatch", '{"verdict":"pass"}'],
  ["invalid bracket escape", json.replace("checkout", String.raw`\]`)],
  ["invalid letter escape", json.replace("checkout", String.raw`\q`)],
  ["incomplete Unicode escape", json.replace("checkout", String.raw`\u12`)],
  ["literal newline in a string", json.replace("checkout", "check\nout")],
  ["unescaped inner quote", json.replace("checkout", '"checkout"')],
])("Twin rejects %s while retaining billed usage", async (_name, response) => {
  const f = fixture(response);
  const error = await twinLook(f.target, "One screen", new AbortController().signal).catch(
    (cause: unknown) => cause,
  );
  expect(error).toBeInstanceOf(TwinInferenceError);
  // One request to repair the shape, then it gives up. Both were billed.
  expect(f.requests()).toBe(2);
  expect((error as TwinInferenceError).usage).toMatchObject({ input: 100, output: 60 });
});

test("An already cancelled Twin request never opens a provider stream", async () => {
  const f = fixture(json);
  const signal = AbortSignal.abort(new Error("Cancelled"));
  await expect(twinLook(f.target, "One screen", signal)).rejects.toThrow("Cancelled");
  expect(f.requests()).toBe(0);
});

test("The learner opens the original session itself with the same tools as any agent", async () => {
  const desk = await mkdtemp(join(tmpdir(), "twin-learner-"));
  const history = join(desk, "history");
  await Bun.write(join(history, "events.jsonl"), "step 30: added a modal window\n");
  const workspace = twinWorkspace({
    cwd: desk,
    desk: join(desk, "desk"),
    roots: [history],
    network: false,
  });
  const toolOutputs: string[] = [];
  let turn = 0;
  const provider: ModelProvider = {
    id: "test",
    model: "test",
    async *stream(req) {
      turn += 1;
      yield { type: "usage", input: 40, output: 12, cached: 0 };
      if (turn === 1) {
        // No tool made for one action: a shell where the system can confine it, files elsewhere.
        expect(req.tools.map((tool) => tool.name)).toEqual(
          workspace.sandbox ? ["bash", "read"] : ["read", "grep", "glob"],
        );
        yield {
          type: "tool_call",
          id: "tc-1",
          name: "read",
          args: { path: join(history, "events.jsonl") },
        };
        yield { type: "done", reason: "tool_use" };
        return;
      }
      const toolMsg = req.messages.find((m) => m.role === "tool");
      if (toolMsg && "content" in toolMsg) toolOutputs.push(String(toolMsg.content));
      yield {
        type: "text",
        delta: JSON.stringify({
          candidates: [
            learned({
              type: "Web design",
              subtype: "Forms",
              reaction: "anger",
              strength: 3,
              voice: "Никаких модалок, только инлайн!",
              evidence: [{ sourceMessageId: "msg-30", quote: "Никаких модалок, только инлайн!" }],
            }),
          ],
        }),
      };
      yield { type: "done", reason: "end" };
    },
  };
  const messages: SourceMessage[] = [
    {
      id: "msg-30",
      sourceId: "flecten",
      sessionId: "ses-1",
      reference: `${join(history, "events.jsonl")}:1`,
      text: "Никаких модалок, только инлайн!",
      digest: "dig-30",
    },
  ];
  try {
    const result = await learn(
      { provider, providerId: "test", model: "test", price: () => 0.002 },
      messages,
      [],
      [],
      new AbortController().signal,
      { workspace },
    );
    expect(toolOutputs[0]).toContain("added a modal window");
    expect(result.candidates).toHaveLength(1);
    expect(result.candidates[0]).toMatchObject({
      layer: "case",
      area: { type: "web design", subtype: "forms" },
      voice: "Никаких модалок, только инлайн!",
    });
    expect(result.usage.input).toBe(80);
  } finally {
    await rm(desk, { recursive: true, force: true });
  }
});
