#!/usr/bin/env bun
import { createInterface } from "node:readline";
import {
  FlamewakeAskSchema,
  FlamewakeDaemonAskSchema,
  type FlamewakeTell,
} from "../../shared/flamewake";

function tell(message: FlamewakeTell) {
  process.stdout.write(JSON.stringify(message) + "\n");
}

let projects: string[] = [];
let text = "";
const calls: { name: string; args: string }[] = [];
for await (const line of createInterface({ input: process.stdin })) {
  const ask = FlamewakeAskSchema.or(FlamewakeDaemonAskSchema).parse(JSON.parse(line));
  switch (ask.type) {
    case "ready":
      tell({
        type: "hello",
        system: "linux",
        version: String(process.pid),
        mics: [],
        needs: [],
        settings: {
          key: !!process.env.FIREWORKS_API_KEY,
          model: null,
          lang: "en",
          usd_per_hour: 1,
          private: [],
          terms: [],
          talk_key: "Space",
          mic: null,
          calm: false,
          met: true,
        },
      });
      tell({ type: "state", state: "listening", text: "" });
      break;
    case "say":
      tell({ type: "said", id: 1, text: ask.text, kind: "typed", at: Date.now() });
      if (ask.text === "think") {
        text = "";
        calls.length = 0;
        tell({
          type: "think",
          id: "t",
          provider: "test",
          model: "seer",
          messages: [
            { role: "system", content: "Rules" },
            {
              role: "user",
              content: [
                { type: "text", text: "past" },
                { type: "image_url", image_url: { url: "data:image/jpeg;base64,AAAA" } },
                { type: "text", text: "now" },
              ],
            },
          ],
          tools: [
            {
              function: {
                name: "hand",
                description: "Use a hand.",
                parameters: { type: "object", properties: {} },
              },
            },
          ],
          effort: "low",
          max_tokens: 100,
        });
        break;
      }
      tell({ type: "level", value: 0.5 });
      tell({ type: "answer", said: 1, text: "Received." });
      break;
    case "thought": {
      text += ask.text ?? "";
      if (ask.call) {
        const { index, name, args } = ask.call;
        const call = calls[index] ?? { name: "", args: "" };
        calls[index] = call;
        if (name !== undefined) call.name = name;
        call.args += args;
      }
      break;
    }
    case "thought_end":
      tell({
        type: "answer",
        said: 1,
        text: JSON.stringify({ text, calls, error: ask.error, prompt_tokens: ask.prompt_tokens }),
      });
      break;
    case "set":
      process.stderr.write(String(ask.value) + "\n");
      tell({ type: "state", state: "needs", text: String(ask.value) });
      break;
    case "flecten":
      projects = ask.projects;
      break;
    case "study":
      tell({ type: "pass", id: "p", to: projects[0] ?? "", text: "Read the changes." });
      break;
    case "passed":
      tell({ type: "answer", said: 1, text: ask.ok ? "Accepted." : ask.text });
      break;
    case "told":
      tell({ type: "answer", said: 1, text: ask.from + ": " + ask.text });
      break;
    case "task":
      tell({ type: "finished", task: ask.id, ok: true, text: "Desktop result for " + ask.text });
      break;
    case "stop":
      process.exit(1);
      break;
    case "quit":
      process.exit(0);
      break;
  }
}
