/**
 * A stand-in for the runtime side of moving a chat: the `chat.move.*` commands of shared/moves.ts
 * with small package files, and a log of what was asked. `<profile>/silent-land` makes `land`
 * succeed without an answer, as when the network goes right after it.
 */
import { createHash, randomBytes } from "node:crypto";
import { appendFileSync, existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { createInterface } from "node:readline";

const cwd = process.env.FLECTEN_CWD ?? process.cwd();
const profile = process.env.FLECTEN_PROFILE ?? cwd;
const write = (message: unknown) => process.stdout.write(`${JSON.stringify(message)}\n`);
const receipt = (id: string) => join(profile, `receipt-${id}.json`);
const read = (path: string) =>
  existsSync(path) ? JSON.parse(readFileSync(path, "utf8")) : undefined;
const size = () => Number(read(join(profile, "package-size")) ?? 1000);

write({ type: "status", cwd });

for await (const line of createInterface({ input: process.stdin })) {
  const command = JSON.parse(line);
  const { requestId, type, moveId, manifest } = command;
  const respond = (extra: Record<string, unknown> = {}) => {
    if (requestId !== undefined) write({ type: "response", requestId, ok: true, ...extra });
  };
  if (type.startsWith("chat.move."))
    appendFileSync(join(profile, "asked.log"), `${JSON.stringify({ ...command, cwd })}\n`);
  switch (type) {
    case "chat.move.look":
      respond({
        look: {
          problems: [],
          title: "A chat",
          branch: null,
          changed: 0,
          repository: null,
          ignored: [],
          queued: 0,
          model: null,
        },
      });
      break;
    case "chat.move.commits":
      respond({ commits: [] });
      break;
    case "chat.move.known":
      respond({ known: [] });
      break;
    case "chat.move.pack": {
      const dir = join(profile, "moves", moveId);
      mkdirSync(dir, { recursive: true });
      const files = ["chat.bundle", "code.bundle"].map((name) => {
        const bytes = randomBytes(name === "code.bundle" ? size() : 100);
        writeFileSync(join(dir, name), bytes);
        const sha256 = createHash("sha256").update(bytes).digest("hex");
        return { name, bytes: bytes.length, sha256 };
      });
      respond({
        manifest: {
          version: 1,
          id: moveId,
          sessionId: command.sessionId,
          title: "A chat",
          from: { name: "there", cwd },
          files,
          git: null,
        },
      });
      break;
    }
    case "chat.move.land": {
      const known = read(receipt(manifest.id));
      if (known?.closed) {
        write({ type: "response", requestId, ok: false, error: "Closed.", code: "closed" });
        break;
      }
      const whole = manifest.files.every(
        (file: { name: string; sha256: string }) =>
          createHash("sha256")
            .update(readFileSync(join(profile, "moves", manifest.id, file.name)))
            .digest("hex") === file.sha256,
      );
      if (!whole) {
        write({ type: "response", requestId, ok: false, error: "Damaged.", code: "failed" });
        break;
      }
      const landed = known ?? {
        id: manifest.id,
        sessionId: manifest.sessionId,
        cwd,
        folder: cwd,
        branch: null,
        place: "folder",
        at: new Date().toISOString(),
      };
      writeFileSync(receipt(manifest.id), JSON.stringify(landed));
      if (!existsSync(join(profile, "silent-land"))) respond({ landed });
      break;
    }
    case "chat.move.landed": {
      const known = read(receipt(moveId));
      if (!known && command.close) writeFileSync(receipt(moveId), '{"closed":true}');
      respond({ landed: known && !known.closed ? known : null });
      break;
    }
    default:
      respond();
  }
}
