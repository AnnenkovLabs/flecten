import { afterEach, describe, expect, test } from "bun:test";
import { isType, type Message } from "./helpers/agent-process";
import { cleanupModelAgents, modelAgent } from "./helpers/model-agent";

afterEach(cleanupModelAgents);

/** One answer of the model ends the run, whatever it says. */
const config = { loop: { continuations: 0 } };

describe("agent session", () => {
  test("streams text and finishes", async () => {
    const { model, of, run } = await modelAgent({ config });
    model.script.push({ text: "Hello world" });
    expect(await run("hi")).toMatchObject({
      pass: false,
      stopReason: "end",
      summary: "Hello world",
    });
    expect(of("session.started")[0]?.prompt).toBe("hi");
    expect(
      of("message.delta")
        .map((event) => event.text)
        .join(""),
    ).toBe("Hello world");
  });

  test("repairs a tool call silently and ends with the summary", async () => {
    const { model, of, run } = await modelAgent({
      config,
      files: { "a.ts": "export const value = 1;\n" },
    });
    model.script.push(
      { calls: [["read_file", { file_path: "a.ts" }]] },
      { text: "<summary>Read the file.</summary>" },
    );
    expect(await run("read a.ts")).toMatchObject({ pass: true, stopReason: "done", turns: 2 });
    const results = of("tool.finished").map((event) => event.result as Message);
    expect(results).toHaveLength(1);
    expect(results[0]).toMatchObject({ ok: true, repaired: true });
    expect(results[0]?.output).toContain("value");
    // The model sees the call as if it had been right.
    const messages = model.requests.at(-1)?.body.messages as Message[];
    const [call] = (messages.find((message) => message.tool_calls)?.tool_calls ?? []) as Message[];
    expect(call?.function).toEqual({ name: "read", arguments: JSON.stringify({ path: "a.ts" }) });
    expect(messages.find((message) => message.role === "tool")).toMatchObject({
      tool_call_id: call?.id,
      content: expect.stringContaining(String(results[0]?.output)),
    });
  });

  test("passes a per-run reasoning effort to the provider", async () => {
    const { model, run } = await modelAgent({ config });
    model.script.push({ text: "ok" });
    await run("hi", { reasoning: "high" });
    expect(model.requests[0]?.body.reasoning_effort).toBe("high");
  });

  test("stops a running session", async () => {
    const { core, model } = await modelAgent({ config });
    model.script.push({ text: "partial", hang: true });
    await core.send("run", { sessionId: "s_main", prompt: "slow" });
    await core.next(isType("message.delta"));
    expect(await core.send("stop", { sessionId: "s_main" })).toMatchObject({
      result: { stopped: true },
    });
    const { result } = await core.next(isType("session.finished"));
    expect(result).toMatchObject({ stopReason: "stopped" });
  });

  test("refuses a second run while the first one goes on", async () => {
    const { core, model, of } = await modelAgent({ config });
    model.script.push({ text: "first", delayMs: 500 });
    const send = (prompt: string) => core.send("run", { sessionId: "s_main", prompt });
    await send("one");
    await core.next(isType("session.started"));
    await send("two");
    await core.next(isType("session.finished"));
    expect(of("session.started").map((event) => event.prompt)).toEqual(["one"]);
    expect(of("error")).toEqual([
      {
        type: "error",
        code: "run_failed",
        message: "a run is already active",
        sessionId: "s_main",
      },
    ]);
  });
});
