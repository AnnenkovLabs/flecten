import { afterEach, expect, test } from "bun:test";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { TwinDelegateInput } from "../../shared/twin";
import { projectTwin } from "../../src/app/twin";
import type { ModelProvider, ModelRequest } from "../../src/providers/types";

const cleanup: (() => Promise<void>)[] = [];
afterEach(async () => {
  for (const close of cleanup.splice(0)) await close();
});

async function fixture(secrets: readonly string[] = []) {
  const cwd = await mkdtemp(join(tmpdir(), "twin-delegation-redaction-"));
  const requests: ModelRequest[] = [];
  const provider: ModelProvider = {
    id: "test",
    model: "test",
    async *stream(request) {
      requests.push(request);
      yield {
        type: "text",
        delta: JSON.stringify({
          verdict: "pass",
          voice: "Checked the result.",
          instructions: "",
          entryIds: [],
          emotion: "calm",
        }),
      };
      yield { type: "done", reason: "end" };
    },
  };
  const twin = await projectTwin({
    cwd,
    home: cwd,
    secrets: () => secrets,
    target: () => ({ provider, providerId: "test", model: "test", price: () => undefined }),
  });
  cleanup.push(async () => {
    await twin.dispose();
    await rm(cwd, { recursive: true, force: true });
  });
  await twin.configure({ enabled: true });
  return { twin, requests };
}

function sentText(request: ModelRequest | undefined): string {
  const message = request?.messages[0];
  if (message?.role !== "user") throw new Error("Missing Twin request");
  return message.content;
}

const base: TwinDelegateInput = {
  phase: "final",
  userMessages: ["Review the result."],
  task: "Review",
  directive: "Preserve the requested behavior.",
};
const fields = ["userMessages", "task", "directive", "result"] as const;

test("Twin handles the credential escape that previously produced Invalid escape character ]", async () => {
  const f = await fixture();
  const text = String.raw`token=abcdefghijklmnop\"`;
  const result = await f.twin.delegate(
    { ...base, userMessages: [text] },
    new AbortController().signal,
  );
  expect(result.verdict).toBe("pass");
  expect(f.requests).toHaveLength(1);
  expect(sentText(f.requests[0])).toContain("[redacted:");
  expect(JSON.stringify(f.requests)).not.toContain("abcdefghijklmnop");
});

test.each(
  fields.flatMap(
    (field) =>
      [
        [field, true],
        [field, false],
      ] as const,
  ),
)(
  "Twin safely redacts quoted credentials in %s before inference (registered: %s)",
  async (field, registered) => {
    const secret = "abcdefghijklmnopqrstu";
    const f = await fixture(registered ? [secret] : []);
    const text = `Check this code: token="${secret}"; then keep the literal \\] and \\u1234.`;
    const input: TwinDelegateInput = {
      ...base,
      [field]: field === "userMessages" ? [text] : text,
    };
    const original = structuredClone(input);
    const result = await f.twin.delegate(input, new AbortController().signal);
    expect(result.verdict).toBe("pass");
    expect(f.requests).toHaveLength(1);
    expect(sentText(f.requests[0])).toContain(registered ? "[redacted]" : "[redacted:abcd…rstu]");
    expect(JSON.stringify(f.requests)).not.toContain(secret);
    expect(input).toEqual(original);
  },
);

test("Twin passes escape-heavy source text through unchanged and leaves its input alone", async () => {
  const f = await fixture();
  const text = String.raw`const path = "C:\\Users\\name"; const bracket = /\\]/; const unicode = "\\u1234";`;
  const input: TwinDelegateInput = { ...base, userMessages: [text], task: text, result: text };
  const original = structuredClone(input);
  await f.twin.delegate(input, new AbortController().signal);
  const sent = sentText(f.requests[0]);
  expect(sent.split(text)).toHaveLength(3);
  expect(sent).toContain(JSON.stringify([text]));
  expect(input).toEqual(original);
});

test("A message longer than any limit still reaches Twin instead of failing the whole look", async () => {
  const f = await fixture();
  const long = `${"x".repeat(15_990)} the end`;
  const result = await f.twin.delegate(
    { ...base, userMessages: [long, "short"], task: long },
    new AbortController().signal,
  );
  expect(result.verdict).toBe("pass");
  expect(sentText(f.requests[0])).toContain("short");
});
