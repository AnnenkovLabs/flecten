import { expect, test } from "bun:test";
import { fixture, person, reply, tool } from "../helpers/lines";

test("an update keeps the fields it did not send, and a missing field is named", async () => {
  await fixture(
    [
      tool("threads", { operation: "upsert", thread: { id: "ship", status: "in_progress" } }),
      tool("threads", { operation: "upsert", thread: { id: "ship", waitingOn: null, due: "" } }),
      tool("threads", { operation: "close", id: "ship" }),
      tool("threads", { operation: "upsert", thread: { id: "new", title: "New" } }),
      reply(),
    ],
    async (app, _project, model) => {
      const line = app.lines?.first;
      if (!line) throw new Error("Missing line");
      await line.book.upsert(
        {
          id: "ship",
          title: "Ship",
          description: "Release",
          notes: "Ready",
          waitingOn: "person",
          status: "todo",
          due: "2030-01-01",
          wakeAt: "2030-01-02",
          source: { kind: "task", ref: "release", quote: "Ship" },
        },
        true,
      );
      await line.voice.person({ type: "run", prompt: "Update it" }, person);
      const thread = line.book.thread("ship");
      expect(thread).toMatchObject({
        title: "Ship",
        notes: "Ready",
        status: "in_progress",
        waitingOn: null,
        wakeAt: "2030-01-02",
      });
      expect(thread.due).toBeUndefined();
      const seen = model.requests.flatMap((r) => r.messages.map((m) => m.content)).join("\n");
      expect(seen).toContain("close needs status, reason.");
      expect(seen).toContain("A new thread needs description, status, waitingOn, source.");
    },
  );
});
