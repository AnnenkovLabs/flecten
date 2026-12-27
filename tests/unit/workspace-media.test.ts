import { describe, expect, test } from "bun:test";
import { mkdir, mkdtemp, rm, symlink, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { handleWorkspaceMedia } from "../../shell/workspace-media.mjs";

async function withWorkspace(fn: (cwd: string) => Promise<void>): Promise<void> {
  const cwd = await mkdtemp(join(tmpdir(), "flecten-media-"));
  try {
    await fn(cwd);
  } finally {
    await rm(cwd, { recursive: true, force: true });
  }
}

describe("handleWorkspaceMedia", () => {
  test("serves only the pictures of the personal Atlas from beyond the workspace", async () => {
    await withWorkspace(async (cwd) => {
      await withWorkspace(async (atlas) => {
        await writeFile(join(atlas, "a.png"), new Uint8Array([0x89, 0x50, 0x4e, 0x47]));
        await writeFile(join(atlas, "a.pdf"), "%PDF-1.7");
        const get = (name: string, personal?: string) =>
          handleWorkspaceMedia(
            new Request(`flecten-media://workspace?path=${encodeURIComponent(join(atlas, name))}`),
            cwd,
            personal,
          );
        expect((await get("a.png", atlas)).status).toBe(200);
        expect((await get("a.pdf", atlas)).status).toBe(415);
        expect((await get("a.png")).status).toBe(403);
      });
    });
  });

  test("serves images, PDFs, sandboxed SVGs, and byte-range video streams", async () => {
    await withWorkspace(async (cwd) => {
      await writeFile(join(cwd, "photo.png"), new Uint8Array([0x89, 0x50, 0x4e, 0x47, 1, 2, 3, 4]));
      await writeFile(join(cwd, "icon.svg"), '<svg xmlns="http://www.w3.org/2000/svg"></svg>');
      await writeFile(join(cwd, "doc.pdf"), "%PDF-1.7\nhello");
      await writeFile(join(cwd, "clip.mp4"), new Uint8Array([0, 1, 2, 3, 4, 5, 6, 7, 8, 9]));

      const png = await handleWorkspaceMedia(
        new Request("flecten-media://workspace?path=photo.png"),
        cwd,
      );
      expect(png.status).toBe(200);
      expect(png.headers.get("content-type")).toBe("image/png");
      expect(png.headers.get("accept-ranges")).toBe("bytes");
      expect(new Uint8Array(await png.arrayBuffer())).toEqual(
        new Uint8Array([0x89, 0x50, 0x4e, 0x47, 1, 2, 3, 4]),
      );

      const svg = await handleWorkspaceMedia(
        new Request("flecten-media://workspace?path=icon.svg"),
        cwd,
      );
      expect(svg.status).toBe(200);
      expect(svg.headers.get("content-type")).toBe("image/svg+xml");
      expect(svg.headers.get("content-security-policy")).toBe("sandbox");

      const pdf = await handleWorkspaceMedia(
        new Request("flecten-media://workspace?path=doc.pdf"),
        cwd,
      );
      expect(pdf.status).toBe(200);
      expect(pdf.headers.get("content-type")).toBe("application/pdf");

      const partial = await handleWorkspaceMedia(
        new Request("flecten-media://workspace?path=clip.mp4", {
          headers: { range: "bytes=2-5" },
        }),
        cwd,
      );
      expect(partial.status).toBe(206);
      expect(partial.headers.get("content-type")).toBe("video/mp4");
      expect(partial.headers.get("content-range")).toBe("bytes 2-5/10");
      expect(new Uint8Array(await partial.arrayBuffer())).toEqual(new Uint8Array([2, 3, 4, 5]));
    });
  });

  test("rejects non-media files, protected roots, and workspace escapes", async () => {
    await withWorkspace(async (cwd) => {
      const outside = await mkdtemp(join(tmpdir(), "flecten-media-out-"));
      try {
        await writeFile(join(cwd, ".env"), "SECRET=123");
        await mkdir(join(cwd, ".flecten"));
        await writeFile(join(cwd, ".flecten/secret.png"), new Uint8Array([0x89, 0x50, 0x4e, 0x47]));
        await writeFile(join(outside, "ext.png"), new Uint8Array([0x89, 0x50, 0x4e, 0x47]));
        await symlink(join(outside, "ext.png"), join(cwd, "escape.png"));

        const envRes = await handleWorkspaceMedia(
          new Request("flecten-media://workspace?path=.env"),
          cwd,
        );
        expect(envRes.status).toBe(415);

        const protectedRes = await handleWorkspaceMedia(
          new Request("flecten-media://workspace?path=.flecten/secret.png"),
          cwd,
        );
        expect(protectedRes.status).toBe(403);

        const escapeRes = await handleWorkspaceMedia(
          new Request("flecten-media://workspace?path=escape.png"),
          cwd,
        );
        expect(escapeRes.status).toBe(403);
      } finally {
        await rm(outside, { recursive: true, force: true });
      }
    });
  });

  test("serves validated session image attachments and rejects invalid ids, symlinks, and non-images", async () => {
    await withWorkspace(async (cwd) => {
      const attDir = join(cwd, ".flecten", "sessions", "s_test-1", "attachments");
      await mkdir(attDir, { recursive: true });
      const pngId = "a".repeat(64);
      const pdfId = "b".repeat(64);
      const linkId = "c".repeat(64);
      const pngBytes = new Uint8Array([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
      await writeFile(join(attDir, `${pngId}.bin`), pngBytes);
      await writeFile(join(attDir, `${pdfId}.bin`), "%PDF-1.7\nnot an image");
      await symlink(join(attDir, `${pngId}.bin`), join(attDir, `${linkId}.bin`));

      const ok = await handleWorkspaceMedia(
        new Request(`flecten-media://session?sessionId=s_test-1&id=${pngId}`),
        cwd,
      );
      expect(ok.status).toBe(200);
      expect(ok.headers.get("content-type")).toBe("image/png");
      expect(ok.headers.get("access-control-allow-origin")).toBe("*");
      expect(new Uint8Array(await ok.arrayBuffer())).toEqual(pngBytes);

      const nonImage = await handleWorkspaceMedia(
        new Request(`flecten-media://session?sessionId=s_test-1&id=${pdfId}`),
        cwd,
      );
      expect(nonImage.status).toBe(415);

      const sym = await handleWorkspaceMedia(
        new Request(`flecten-media://session?sessionId=s_test-1&id=${linkId}`),
        cwd,
      );
      expect(sym.status).toBe(404);

      const badSession = await handleWorkspaceMedia(
        new Request(`flecten-media://session?sessionId=../escape&id=${pngId}`),
        cwd,
      );
      expect(badSession.status).toBe(400);

      const badId = await handleWorkspaceMedia(
        new Request("flecten-media://session?sessionId=s_test-1&id=not-a-sha256"),
        cwd,
      );
      expect(badId.status).toBe(400);
    });
  });
});
