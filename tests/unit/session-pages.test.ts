import { expect, test } from "bun:test";
import { createHandlers } from "../../src/app/server-handlers";
import type { AppService } from "../../src/app/service-types";
import { MAX_IPC_LINE_BYTES } from "../../src/app/sidecar-broker";

const id = "s_large";

function fixture() {
  const events = Array.from({ length: 12 }, (_, i) => ({
    type: "message.finished",
    sessionId: id,
    text: "я".repeat(430_000),
    toolCalls: [],
    reasoning: "",
    timestamp: i,
  }));
  let reads = 0;
  const handlers = createHandlers(
    {
      info: () => ({ cwd: "/nowhere" }),
      async readMessageHistory() {
        reads++;
        return { events: [...events], messageVersions: [] };
      },
      async editMessage() {
        return { events: [...events], messageVersions: [] };
      },
      async selectMessageBranch() {
        return { events: [...events], messageVersions: [] };
      },
      session: {
        replay() {
          reads++;
          return { sessionId: id, events: [...events], running: true, seq: 12 };
        },
      },
    } as unknown as AppService,
    () => {},
  );
  return { handlers, reads: () => reads };
}

for (const type of ["sessions.get", "events.replay"] as const) {
  test(`${type} transfers one consistent snapshot in bounded responses`, async () => {
    const { handlers, reads } = fixture();
    const load = async (pageToken?: string, session = id) => {
      const response = await handlers[type]({
        type,
        id: session,
        sessionId: session,
        paged: true,
        pageToken,
      });
      expect(Buffer.byteLength(JSON.stringify(response))).toBeLessThan(MAX_IPC_LINE_BYTES);
      return (type === "sessions.get" ? response : response?.replay) as {
        events: { timestamp: number }[];
        nextPage?: string;
        seq?: number;
      };
    };

    let page = await load();
    const firstToken = page.nextPage;
    expect(firstToken).toBeString();
    await expect(load(firstToken, "s_wrong")).rejects.toThrow();

    const seen: number[] = [];
    for (;;) {
      if (type === "events.replay") expect(page.seq).toBe(12);
      seen.push(...page.events.map((event) => event.timestamp));
      if (!page.nextPage) break;
      page = await load(page.nextPage);
    }
    expect(seen).toEqual(Array.from({ length: 12 }, (_, i) => i));
    expect(reads()).toBe(1);
    await expect(load(firstToken)).rejects.toThrow();
  });
}

test("refreshing message versions and acknowledging branch mutations omit event payloads", async () => {
  const { handlers } = fixture();
  expect(
    Object.keys(
      (await handlers["sessions.get"]({ type: "sessions.get", id, versionsOnly: true })) ?? {},
    ),
  ).toEqual(["messageVersions"]);
  expect(
    await handlers["sessions.edit"]({
      type: "sessions.edit",
      id,
      messageId: "m1",
      text: "updated",
      acknowledgeOnly: true,
    }),
  ).toEqual({});
  expect(
    await handlers["sessions.branch"]({
      type: "sessions.branch",
      id,
      messageId: "m1",
      variantId: "v1",
      acknowledgeOnly: true,
    }),
  ).toEqual({});
});
