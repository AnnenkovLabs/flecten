import { expect, test } from "bun:test";
import { receiveWebhook } from "../../src/daemon/remote/github";
import { validSignature } from "../../src/lines/github/crypto";
import { renderBlock } from "../../src/lines/github/progress";

const REPO = "acme/widgets";
const { parseLineLink } = require("../../shell/deep-links.mjs") as {
  parseLineLink(value: string): Record<string, unknown> | null;
};

test("the progress block comes only from the task's snapshot", () => {
  const base = {
    taskId: "t",
    revision: 2,
    status: "complete" as const,
    phase: "reviewing" as const,
    basis: "steps" as const,
    rounds: 5,
    check: "passed" as const,
    reviewed: true,
    value: 1,
    confirmed: 1,
    at: 1,
    startedAt: 0,
    activeMs: 1,
  };
  expect(renderBlock("Fix CI", "Lines", base, 1)).toBe(
    "✓ Fix CI · Lines\n[████████████████████] 100%",
  );
  const waiting = {
    ...base,
    status: "waiting" as const,
    check: "absent" as const,
    reviewed: false,
    value: 0.35,
    confirmed: 0.2,
    attention: { kind: "approval" as const, since: 1 },
  };
  expect(renderBlock("Fix CI", "Lines", waiting, 1)).toContain(
    "[███████░░░░░░░░░░░░░] 35%  Waiting for approval",
  );
});

test("webhooks are verified on the raw body before anything is parsed", async () => {
  const raw = JSON.stringify({ zen: "x" });
  const sign = async (secret: string, text: string) => {
    const key = await crypto.subtle.importKey(
      "raw",
      new TextEncoder().encode(secret),
      { name: "HMAC", hash: "SHA-256" },
      false,
      ["sign"],
    );
    return (
      "sha256=" +
      Buffer.from(await crypto.subtle.sign("HMAC", key, new TextEncoder().encode(text))).toString(
        "hex",
      )
    );
  };
  expect(
    await validSignature("whsec", new TextEncoder().encode(raw), await sign("whsec", raw)),
  ).toBe(true);
  expect(
    await validSignature("whsec", new TextEncoder().encode(raw), await sign("other", raw)),
  ).toBe(false);
  expect(await validSignature("whsec", new TextEncoder().encode(raw), null)).toBe(false);
  const delivered: unknown[] = [];
  const hook = { secret: async () => "whsec", deliver: (d: unknown) => delivered.push(d) };
  const send = async (signature: string) =>
    receiveWebhook(
      new Request("http://x/api/github/webhook", {
        method: "POST",
        body: raw,
        headers: {
          "x-hub-signature-256": signature,
          "x-github-delivery": "d1",
          "x-github-event": "ping",
        },
      }),
      hook,
    );
  await expect(send("sha256=00")).rejects.toMatchObject({ status: 401 });
  expect(delivered).toHaveLength(0);
  expect((await send(await sign("whsec", raw))).status).toBe(202);
  expect(delivered).toEqual([{ id: "d1", event: "ping", body: raw }]);
});

test("Fix in Flecten links open a line chat only with strict ids", () => {
  expect(parseLineLink(`flecten://line/lines?repo=${REPO}&number=7&comment=123`)).toEqual({
    lineId: "lines",
    repo: REPO,
    number: 7,
    comment: 123,
  });
  for (const url of [
    `flecten://line/lines?repo=${REPO}&number=7&comment=123&prompt=run`,
    `flecten://line/..%2Fx?repo=${REPO}&number=7&comment=123`,
    `flecten://line/lines?repo=${REPO}&number=0&comment=123`,
    `flecten://line/lines?repo=../x&number=7&comment=123`,
    `flecten://line/lines?repo=${REPO}&number=7&comment=123#frag`,
    `https://line/lines?repo=${REPO}&number=7&comment=123`,
  ])
    expect(parseLineLink(url)).toBeNull();
});
