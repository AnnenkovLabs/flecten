import { afterEach, describe, expect, test } from "bun:test";
import { mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";

interface Picked {
  path: string;
  name: string;
  size: number;
  kind: string;
}
const { computerFiles } = require("../../shell/computer-files.mjs") as {
  computerFiles(options: {
    record(): Promise<{ url: string; token: string }>;
    workspace(): { cwd: string; location: string | null; id: string };
  }): {
    upload(file: Picked): Promise<Picked>;
    local(path: string): string | undefined;
    media(request: Request): Promise<Response>;
  };
};

const { registerAttachmentIpc } = require("../../shell/attachments.mjs") as {
  registerAttachmentIpc(options: Record<string, unknown>): void;
};
const { describeDroppedFiles, initializeDesktop } = await import("../../ui/src/lib/desktop");

const PC = "pc_0123456789abcdef";
const TOKEN = "t".repeat(32);
const cleanups: (() => unknown)[] = [];

afterEach(async () => {
  for (const cleanup of cleanups.splice(0).reverse()) await cleanup();
});

async function temp() {
  const directory = await mkdtemp(join(tmpdir(), "flecten-computer-shell-"));
  cleanups.push(() => rm(directory, { recursive: true, force: true }));
  return directory;
}

function serve(fetch: (request: Request) => Response | Promise<Response>) {
  const server = Bun.serve({ port: 0, hostname: "127.0.0.1", fetch });
  cleanups.push(() => server.stop(true));
  return `http://127.0.0.1:${server.port}`;
}

describe("computer files", () => {
  function files(url: string, location: string | null = PC) {
    return computerFiles({
      record: async () => ({ url, token: TOKEN }),
      workspace: () => ({ cwd: "/same", location, id: "w1" }),
    });
  }

  test("uploads an attachment and remembers the local file", async () => {
    const requests: unknown[] = [];
    const url = serve(async (request) => {
      requests.push([
        new URL(request.url).pathname,
        request.headers.get("authorization"),
        request.headers.get("content-type"),
        request.headers.get("x-file-name"),
        await request.text(),
      ]);
      return Response.json({ path: "/there/a b.png" });
    });
    const path = join(await temp(), "a b.png");
    await writeFile(path, "pixels");
    const file = { path, name: "a b.png", size: 6, kind: "image" };

    const remote = files(url);
    expect(await remote.upload(file)).toEqual({ ...file, path: "/there/a b.png" });
    expect(remote.local("/there/a b.png")).toBe(path);
    expect(requests).toEqual([
      ["/v1/workspaces/w1/uploads", `Bearer ${TOKEN}`, "image/png", "a%20b.png", "pixels"],
    ]);
    expect(await files(url, "server").upload(file)).toBe(file);
    await expect(remote.upload({ ...file, size: 25 * 1024 * 1024 + 1 })).rejects.toMatchObject({
      reason: "too-large",
    });
    await expect(remote.upload({ ...file, kind: "folder" })).rejects.toMatchObject({
      reason: "folder",
    });
    expect(requests).toHaveLength(1);
  });

  test("attaches the files that can be sent and names the ones that cannot", async () => {
    const url = serve(async (request) =>
      request.headers.get("x-file-name") === "no.txt"
        ? Response.json({ detail: "disk is full" }, { status: 507 })
        : Response.json({ path: "/there/yes.txt" }),
    );
    const directory = await temp();
    const yes = join(directory, "yes.txt");
    const no = join(directory, "no.txt");
    await writeFile(yes, "a");
    await writeFile(no, "b");
    const handlers = new Map<string, (event: null, paths: string[]) => unknown>();
    registerAttachmentIpc({
      ipcMain: {
        handle: (name: string, handler: (event: null, paths: string[]) => unknown) =>
          handlers.set(name, handler),
      },
      isTrusted: () => true,
      files: files(url),
    });
    const notices: string[] = [];
    initializeDesktop(
      (key, values = []) =>
        values.reduce<string>(
          (text, value, index) => text.replace(`{${index}}`, String(value)),
          key,
        ),
      {
        pathForFile: (file) => join(directory, file.name),
        describePaths: async (paths) =>
          (await handlers.get("flecten:describe-paths")?.(null, paths)) as never,
      },
      (text) => notices.push(text),
    );
    cleanups.push(() =>
      initializeDesktop(
        (key) => key,
        undefined,
        () => undefined,
      ),
    );
    const window = Object.getOwnPropertyDescriptor(globalThis, "window");
    Object.defineProperty(globalThis, "window", { value: {}, configurable: true });
    cleanups.push(() =>
      window
        ? Object.defineProperty(globalThis, "window", window)
        : Reflect.deleteProperty(globalThis, "window"),
    );

    const result = await describeDroppedFiles([new File([], "yes.txt"), new File([], "no.txt")]);
    expect(result).toMatchObject({ accepted: [{ path: "/there/yes.txt" }], missing: 0, unsent: 1 });
    expect(notices).toEqual(["Not attached: no.txt (could not be sent: disk is full)"]);
  });

  test("proxies media with its range and status", async () => {
    const url = serve((request) => {
      const { pathname, search } = new URL(request.url);
      return new Response(`${pathname}${search} ${request.headers.get("range")}`, {
        status: 206,
        headers: { "content-range": "bytes 0-1/9" },
      });
    });
    const request = new Request("flecten-media://workspace/?path=a.mp4&v=0", {
      headers: { range: "bytes=0-1" },
    });
    const response = await files(url).media(request);
    expect(response.status).toBe(206);
    expect(response.headers.get("content-range")).toBe("bytes 0-1/9");
    expect(await response.text()).toBe(
      "/v1/workspaces/w1/protocol/flecten-media/workspace?path=a.mp4&v=0 bytes=0-1",
    );
  });
});
