import { afterEach, beforeEach, expect, test } from "bun:test";
import { mkdir, mkdtemp, rm } from "node:fs/promises";
import { homedir, tmpdir } from "node:os";
import { join } from "node:path";
import { installedBrowser } from "../../src/browser/installed";
import {
  buildIsolatedBubblewrapArgs,
  isolatedDeniedPaths,
} from "../../src/security/isolated-sandbox";
import { buildSeatbeltProfile } from "../../src/security/os-sandbox";
import { buildTwinToolkit } from "../../src/twin/tools";
import { twinWorkspace } from "../../src/twin/workspace";
import { canonicalPath } from "../../src/util/canonical-path";

let root = "";
beforeEach(async () => {
  root = await mkdtemp(join(tmpdir(), "twin-workspace-"));
  await Bun.write(join(root, "project/app.ts"), "export const answer = 42;\n");
  await Bun.write(join(root, "project/.env"), "TOKEN=private\n");
  await Bun.write(join(root, "outside.txt"), "not for Twin\n");
  await mkdir(join(root, "project/.flecten"), { recursive: true });
});
afterEach(() => rm(root, { recursive: true, force: true }));

const place = (detection?: { kind: "none"; reason: string }) =>
  twinWorkspace({
    cwd: join(root, "project"),
    desk: join(root, "project/.flecten/twin/chat"),
    network: false,
    ...(detection ? { detection } : {}),
  });
const runner = (workspace: ReturnType<typeof place>) => {
  const toolkit = buildTwinToolkit({ workspace });
  return (name: string, args: object) =>
    toolkit.run({ id: "1", name, args }, new AbortController().signal);
};

test("Twin has a shell and read, and no tool made for a single action", () => {
  const workspace = place();
  const names = buildTwinToolkit({ workspace }).specs.map((tool) => tool.name);
  expect(names).toEqual(workspace.sandbox ? ["bash", "read"] : ["read", "grep", "glob"]);
  const bare = place({ kind: "none", reason: "unsupported" });
  expect(buildTwinToolkit({ workspace: bare }).specs.map((tool) => tool.name)).toEqual([
    "read",
    "grep",
    "glob",
  ]);
});

test("File reads stop at the project, protected files and Twin's own folder", async () => {
  const run = runner(place());
  expect((await run("read", { path: "app.ts" })).output).toContain("42");
  expect((await run("read", { path: ".env" })).ok).toBe(false);
  expect((await run("read", { path: join(root, "outside.txt") })).ok).toBe(false);
});

test.if(process.platform === "linux" && Bun.which("bwrap") !== null)(
  "The shell can look at the project but only writes to Twin's folder",
  async () => {
    const run = runner(place());
    const shell = async (command: string) => (await run("bash", { command })).output;
    expect(await shell("cat app.ts")).toContain("42");
    expect(await shell("echo changed > app.ts; cat app.ts")).toContain("42");
    expect(await Bun.file(join(root, "project/app.ts")).text()).toContain("42");
    expect(await shell("cat .env 2>&1")).not.toContain("private");
    expect(await shell('echo seen > "$TWIN_DESK/notes.md"; cat "$TWIN_DESK/notes.md"')).toContain(
      "seen",
    );
    // A process of the host is neither visible nor reachable.
    expect(await shell(`kill -0 ${process.pid} 2>&1 || echo unreachable`)).toContain("unreachable");
  },
);

test("The isolated view hides home, keeps roots read-only and binds the writable folder last", () => {
  const project = canonicalPath(join(root, "project"));
  const args = buildIsolatedBubblewrapArgs({
    workspaceRoot: join(project, ".flecten"),
    cwd: project,
    allowNetwork: false,
    readOnlyPaths: [project],
    command: "bash",
    args: ["-lc", "true"],
  });
  const at = (...part: string[]) =>
    args.findIndex((_, index) => part.every((value, offset) => args[index + offset] === value));
  expect(at("--tmpfs", canonicalPath(homedir()))).toBeGreaterThan(-1);
  expect(args).toContain("--unshare-net");
  expect(args).toContain("--unshare-pid");
  expect(at("--ro-bind", project)).toBeGreaterThan(-1);
  expect(at("--ro-bind", project)).toBeLessThan(at("--bind", join(project, ".flecten")));
  expect(isolatedDeniedPaths({ readOnlyPaths: ["/p"], home: "/h" })).toEqual(
    expect.arrayContaining([join("/p", ".env"), join("/h", ".ssh")]),
  );
});

test("The macOS profile opens the same roots and denies the same protected files", () => {
  const project = canonicalPath(join(root, "project"));
  const profile = buildSeatbeltProfile({
    workspaceRoot: join(project, ".flecten"),
    cwd: project,
    allowNetwork: false,
    isolated: true,
    readOnlyPaths: [project],
  });
  const section = (head: string) => profile.split(head)[1]?.split("\n)\n")[0] ?? "";
  expect(section("(allow file-read*")).toContain(JSON.stringify(project));
  expect(section("(allow file-read*")).not.toContain(JSON.stringify(homedir()));
  // A later deny on the project would also close the desk inside it.
  expect(profile).not.toContain("(deny file-write*");
  expect(section("(allow file-write*")).toContain(JSON.stringify(join(project, ".flecten")));
  expect(section("(allow file-write*")).not.toContain(`(subpath ${JSON.stringify(project)})`);
  expect(section("(deny file-read*")).toContain(JSON.stringify(join(project, ".env")));
  expect(profile).toContain("(deny network*)");
});

test("The browser is one the machine already has", () => {
  expect(
    installedBrowser({
      platform: "linux",
      which: (name) => (name === "chromium" ? "/usr/bin/chromium" : null),
    }),
  ).toBe("/usr/bin/chromium");
  expect(
    installedBrowser({ platform: "darwin", which: () => null, exists: (p) => p.includes("Edge") }),
  ).toContain("Microsoft Edge");
  expect(
    installedBrowser({
      platform: "win32",
      which: () => null,
      env: { ProgramFiles: "C:\\Program Files" },
      exists: (p) => p.includes("Program Files") && p.endsWith("chrome.exe"),
    }),
  ).toBe("C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe");
  expect(installedBrowser({ platform: "linux", which: () => null })).toBeUndefined();
});
