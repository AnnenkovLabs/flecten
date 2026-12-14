/**
 * A stand-in for a workspace runtime: it speaks the sidecar JSONL protocol on its pipes with
 * scripted replies, so daemon tests exercise real processes without a model or a harness.
 * The `fake` and `delayMs` fields of a command pick the behavior; real commands never carry them.
 */
import { existsSync } from "node:fs";
import { join } from "node:path";
import { createInterface } from "node:readline";

const cwd = process.env.FLECTEN_CWD ?? process.cwd();

function write(message: unknown): void {
  process.stdout.write(`${JSON.stringify(message)}\n`);
}

function status(): Record<string, unknown> {
  return {
    type: "status",
    cwd,
    profile: process.env.FLECTEN_PROFILE,
    projectless: process.env.FLECTEN_PROJECTLESS === "1",
    pid: process.pid,
  };
}

if (existsSync(join(cwd, "locked.flag"))) {
  write({
    type: "error",
    code: "project_locked",
    message: "project is open in another Flecten process",
  });
  process.exit(1);
}

// A runtime that cannot come up at all: it dies before it says anything.
if (existsSync(join(cwd, "crash.flag"))) process.exit(4);

write(status());
if (existsSync(join(cwd, "flap.flag"))) process.exit(5);

for await (const line of createInterface({ input: process.stdin })) {
  const command = JSON.parse(line) as Record<string, unknown>;
  const requestId = typeof command.requestId === "string" ? command.requestId : undefined;
  const respond = (extra: Record<string, unknown> = {}): void => {
    if (requestId !== undefined) write({ type: "response", requestId, ok: true, ...extra });
  };
  if (command.type === "status" && command.forRestart === true) {
    respond({ restartable: !existsSync(join(cwd, "busy.flag")) });
    continue;
  }
  if (command.fake === "crash") process.exit(3);
  if (command.fake === "silent") continue;
  if (command.fake === "garbage") {
    process.stdout.write("this is not json\n");
    respond();
    continue;
  }
  if (command.fake === "events" && Array.isArray(command.events)) {
    for (const event of command.events) write(event);
    respond();
    continue;
  }
  if (command.fake === "emit") {
    const count = typeof command.count === "number" ? command.count : 1;
    for (let index = 0; index < count; index += 1) {
      write({ type: "message.delta", sessionId: "s_fake", text: `${command.text}-${index}` });
    }
    respond({ emitted: count });
    continue;
  }
  if (typeof command.delayMs === "number") await Bun.sleep(command.delayMs);
  if (command.type === "hello") write(status());
  respond({ echo: command.type, text: command.text });
}
process.exit(0);
