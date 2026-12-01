import { describe, expect, test } from "bun:test";
import { mkdir, mkdtemp, rm, symlink, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { PREVIEW_BYTES, previewFile } from "../../src/app/file-preview";

async function withProject(run: (cwd: string, outside: string) => Promise<void>): Promise<void> {
  const cwd = await mkdtemp(join(tmpdir(), "flecten-preview-"));
  const outside = await mkdtemp(join(tmpdir(), "flecten-outside-"));
  try {
    await run(cwd, outside);
  } finally {
    await rm(cwd, { recursive: true, force: true });
    await rm(outside, { recursive: true, force: true });
  }
}

describe("file preview", () => {
  test("shows a project file and a tool log with secrets masked", async () => {
    await withProject(async (cwd) => {
      await mkdir(join(cwd, ".flecten/sessions/s1/logs"), { recursive: true });
      const log = join(cwd, ".flecten/sessions/s1/logs/bash-1.log");
      await writeFile(log, "token ghp_abcdefghijklmnopqrstuvwxyz0123456789\nok\n");
      const file = await previewFile(cwd, log);
      expect(file.path).toBe(".flecten/sessions/s1/logs/bash-1.log");
      expect(file.text).not.toContain("ghp_abcdefghijklmnopqrstuvwxyz0123456789");
      expect(file.text).toContain("ok");
      expect(file.truncated).toBe(false);

      await writeFile(join(cwd, "a.ts"), "\uFEFFexport const a = 1;\n");
      const source = await previewFile(cwd, "a.ts");
      expect(source.text).toBe("export const a = 1;\n");
    });
  });

  test("refuses paths and links that lead outside the project", async () => {
    await withProject(async (cwd, outside) => {
      await writeFile(join(outside, "secret.txt"), "nope\n");
      await symlink(join(outside, "secret.txt"), join(cwd, "link.txt"));
      await expect(previewFile(cwd, join(outside, "secret.txt"))).rejects.toThrow("outside");
      await expect(previewFile(cwd, "../secret.txt")).rejects.toThrow();
      await expect(previewFile(cwd, "link.txt")).rejects.toThrow("outside");
      await expect(previewFile(cwd, "missing.txt")).rejects.toThrow("not found");
      await mkdir(join(cwd, "dir"));
      await expect(previewFile(cwd, "dir")).rejects.toThrow("not a regular file");
    });
  });

  test("cuts a large file on a line break and flags binary files", async () => {
    await withProject(async (cwd) => {
      const line = `${"x".repeat(99)}\n`;
      await writeFile(join(cwd, "big.log"), line.repeat(Math.ceil((PREVIEW_BYTES * 2) / 100)));
      const big = await previewFile(cwd, "big.log");
      expect(big.truncated).toBe(true);
      expect(big.text.length).toBeLessThanOrEqual(PREVIEW_BYTES);
      expect(big.text.endsWith("\n")).toBe(true);

      await writeFile(join(cwd, "image.png"), new Uint8Array([0x89, 0x50, 0x4e, 0x47, 0, 0, 1]));
      const image = await previewFile(cwd, "image.png");
      expect(image.binary).toBe(true);
      expect(image.kind).toBe("image");
      expect(image.mime).toBe("image/png");
      expect(image.text).toBe("");
    });
  });

  test("identifies PDF, SQLite, video, audio, SVG, and CSV viewer kinds", async () => {
    await withProject(async (cwd) => {
      await writeFile(join(cwd, "manual.pdf"), "%PDF-1.7\n1 0 obj\n");
      const pdf = await previewFile(cwd, "manual.pdf");
      expect(pdf.binary).toBe(true);
      expect(pdf.kind).toBe("pdf");
      expect(pdf.mime).toBe("application/pdf");

      await writeFile(join(cwd, "store.bin"), "SQLite format 3\0rest");
      const db = await previewFile(cwd, "store.bin");
      expect(db.binary).toBe(true);
      expect(db.kind).toBe("sqlite");

      await writeFile(join(cwd, "demo.mp4"), new Uint8Array([0, 0, 0, 24, 0x66, 0x74, 0x79, 0x70]));
      const video = await previewFile(cwd, "demo.mp4");
      expect(video.kind).toBe("video");
      expect(video.mime).toBe("video/mp4");

      await writeFile(join(cwd, "logo.svg"), '<svg xmlns="http://www.w3.org/2000/svg"></svg>\n');
      const svg = await previewFile(cwd, "logo.svg");
      expect(svg.binary).toBe(false);
      expect(svg.kind).toBe("svg");
      expect(svg.hash).toBeTruthy();

      await writeFile(join(cwd, "rows.csv"), "a,b\n1,2\n");
      const csv = await previewFile(cwd, "rows.csv");
      expect(csv.binary).toBe(false);
      expect(csv.kind).toBe("csv");
      expect(csv.hash).toBeTruthy();
    });
  });

  test("blocks internal secret and migration state files from IDE preview", async () => {
    await withProject(async (cwd) => {
      await mkdir(join(cwd, ".flecten"), { recursive: true });
      await mkdir(join(cwd, ".flecten-migration/v1"), { recursive: true });
      await writeFile(join(cwd, ".flecten/secrets.json"), '{"openai":"sk-secret"}');
      await writeFile(join(cwd, ".flecten-migration/v1/state.json"), '{"token":"secret"}');

      await expect(previewFile(cwd, ".flecten/secrets.json")).rejects.toThrow(
        "protected file cannot be previewed",
      );
      await expect(previewFile(cwd, ".flecten-migration/v1/state.json")).rejects.toThrow(
        "protected file cannot be previewed",
      );
    });
  });
});
