import { afterEach, describe, expect, test } from "bun:test";
import { mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { scaleRequestImages } from "../../src/providers/image-scale";
import { cleanTerminalStreamText } from "../../src/terminal/report";
import { runBash } from "../../src/tools/bash/run";
import { isNoisySearchFile } from "../../src/tools/grep/noise";
import { runGrep } from "../../src/tools/grep/run";
import { runRead } from "../../src/tools/read/run";
import { ReadTracker } from "../../src/tools/util/read-tracker";
import { runWrite } from "../../src/tools/write/run";

const dirs: string[] = [];

afterEach(async () => {
  await Promise.all(dirs.splice(0).map((dir) => rm(dir, { recursive: true, force: true })));
});

async function workspace(): Promise<string> {
  const cwd = await mkdtemp(join(tmpdir(), "flecten-polish-"));
  dirs.push(cwd);
  return cwd;
}

describe("harness polish pack", () => {
  test("bash injects non-interactive defaults (GIT_PAGER, PAGER, NO_COLOR, GIT_TERMINAL_PROMPT)", async () => {
    const cwd = await workspace();
    const res = await runBash(
      {
        command: `"${process.execPath}" -e "console.log([process.env.GIT_PAGER,process.env.PAGER,process.env.NO_COLOR,process.env.GIT_TERMINAL_PROMPT].join('|'))"`,
      },
      { cwd, signal: new AbortController().signal, limits: { bashTimeoutMs: 5000 } },
    );
    expect(res.ok).toBe(true);
    expect(res.output.trim()).toBe("cat|cat|1|0");
  });

  test("terminal report guards against binary output and collapses repeated lines", () => {
    const binary = cleanTerminalStreamText("PNG\x00\x01\x02binary-payload", 0);
    expect(binary).toContain("[binary output:");
    expect(binary).toContain("bytes omitted]");

    const noisy = [
      "start",
      "warn: duplicate",
      "warn: duplicate",
      "warn: duplicate",
      "warn: duplicate",
      "done",
    ].join("\n");
    expect(cleanTerminalStreamText(noisy, 0)).toBe(
      "start\nwarn: duplicate\n... [repeated 3 more times] ...\ndone",
    );
  });

  test("write preserves CRLF line endings when overwriting an existing CRLF file", async () => {
    const cwd = await workspace();
    const file = join(cwd, "win.txt");
    await writeFile(file, "first\r\nsecond\r\n");
    const reads = new ReadTracker();
    reads.record(file, "first\r\nsecond\r\n");

    const res = await runWrite({ path: "win.txt", content: "alpha\nbeta\n" }, { cwd, reads });
    expect(res.ok).toBe(true);
    expect(await readFile(file, "utf8")).toBe("alpha\r\nbeta\r\n");
    expect(reads.verify(file, "alpha\r\nbeta\r\n")).toBe("ok");
  });

  test("read deduplicates unchanged repeat reads and resets on edit or compaction", async () => {
    const cwd = await workspace();
    const file = join(cwd, "sample.ts");
    await writeFile(file, "export const a = 1;\nexport const b = 2;\n");
    const reads = new ReadTracker();
    const ctx = {
      cwd,
      signal: new AbortController().signal,
      limits: { readLimitLines: 200, maxOutputBytes: 64_000 },
      reads,
    };

    const first = await runRead({ path: "sample.ts" }, ctx);
    expect(first.ok).toBe(true);
    expect(first.output).toContain("export const a = 1;");

    const second = await runRead({ path: "sample.ts" }, ctx);
    expect(second.ok).toBe(true);
    expect(second.output).toContain("unchanged since earlier read");

    // Compaction clears shown ranges so the model can re-read fresh contents.
    reads.clearShownRanges();
    const afterCompact = await runRead({ path: "sample.ts" }, ctx);
    expect(afterCompact.ok).toBe(true);
    expect(afterCompact.output).toContain("export const a = 1;");

    // Modifying the file also invalidates the cached range.
    await writeFile(file, "export const a = 2;\nexport const b = 2;\n");
    const afterEdit = await runRead({ path: "sample.ts" }, ctx);
    expect(afterEdit.ok).toBe(true);
    expect(afterEdit.output).toContain("export const a = 2;");
  });

  test("clearShownRanges resets tracked AST symbols so grep re-expands evicted symbol bodies", () => {
    const reads = new ReadTracker();
    const path = "/repo/src/example.ts";
    const body = "export function hello() {\n  return 42;\n}";

    expect(reads.markSymbolShown(path, 1, 3, body)).toBe(false);
    expect(reads.markSymbolShown(path, 1, 3, body)).toBe(true);

    reads.clearShownRanges();

    expect(reads.markSymbolShown(path, 1, 3, body)).toBe(false);
    expect(reads.markSymbolShown(path, 1, 3, body)).toBe(true);
  });

  test("grep skips lockfiles and minified files by default unless targeted explicitly", async () => {
    expect(isNoisySearchFile("bun.lock")).toBe(true);
    expect(isNoisySearchFile("dist/app.min.js")).toBe(true);
    expect(isNoisySearchFile("src/app.ts")).toBe(false);

    const cwd = await workspace();
    await writeFile(join(cwd, "src.ts"), "const needleToken = 42;\n");
    await writeFile(join(cwd, "package-lock.json"), '{"name": "needleToken"}\n');
    await writeFile(join(cwd, "bundle.min.js"), "var needleToken=42;\n");
    const ctx = { cwd, signal: new AbortController().signal };

    const broad = await runGrep({ pattern: "needleToken" }, ctx);
    expect(broad.ok).toBe(true);
    expect(broad.output).toContain("src.ts");
    expect(broad.output).not.toContain("package-lock.json");
    expect(broad.output).not.toContain("bundle.min.js");

    // Explicit glob still searches lockfiles when requested.
    const explicit = await runGrep({ pattern: "needleToken", glob: "package-lock.json" }, ctx);
    expect(explicit.ok).toBe(true);
    expect(explicit.output).toContain("package-lock.json");
  });

  test("scaleRequestImages caps inline image count and replaces oldest with readable notes", () => {
    const tinyPng =
      "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";
    const messages = Array.from({ length: 5 }, (_, index) => ({
      role: "user" as const,
      content: `turn ${index + 1}`,
      images: [
        {
          mediaType: "image/png",
          data: tinyPng,
          name: `shot-${index + 1}.png`,
          path: `/tmp/shot-${index + 1}.png`,
        },
      ],
    }));

    const capped = scaleRequestImages(
      { model: "claude-sonnet-4-6", system: "test", messages, tools: [], maxTokens: 64 },
      "anthropic-messages",
      2,
    );

    const remainingImages = capped.messages.flatMap((msg) =>
      msg.role === "user" ? (msg.images ?? []) : [],
    );
    expect(remainingImages.map((img) => img.name)).toEqual(["shot-4.png", "shot-5.png"]);
    expect(capped.messages[0]?.role === "user" && capped.messages[0].content).toContain(
      'Earlier image "shot-1.png" omitted',
    );
    expect(capped.messages[0]?.role === "user" && capped.messages[0].content).toContain(
      "/tmp/shot-1.png",
    );
  });
});
