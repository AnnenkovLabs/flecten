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
      tell({ type: "level", value: 0.5 });
      tell({ type: "answer", said: 1, text: "Received." });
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
