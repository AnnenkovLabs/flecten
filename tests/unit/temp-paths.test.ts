import { afterEach, describe, expect, test } from "bun:test";
import { mkdir, mkdtemp, readFile, realpath, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { permissionRules } from "../../src/app/service-policy";
import { defaultConfig } from "../../src/config/defaults";
import { executeCalls, type ToolExecutionOptions } from "../../src/core/loop/tools";
import { ApprovalWaiters } from "../../src/core/session/approvals";
import type { Event, ToolResult } from "../../src/core/types";
import { buildBubblewrapArgs } from "../../src/security/os-sandbox";
import { PermissionEngine } from "../../src/security/permissions";
import { SandboxPolicy } from "../../src/security/sandbox";
import { defaultTempPaths, defaultTempPermissionRules } from "../../src/security/temp-paths";
import { builtinTools } from "../../src/tools/builtin";
import { ToolRegistry } from "../../src/tools/registry";
import type { ToolContext } from "../../src/tools/types";
import { ReadTracker } from "../../src/tools/util/read-tracker";

const dirs: string[] = [];
afterEach(async () => {
  await Promise.all(dirs.splice(0).map((path) => rm(path, { force: true, recursive: true })));
});

describe("defaultTempPaths", () => {
  test("includes /tmp and TMPDIR on Linux", () => {
    expect(
      defaultTempPaths({
        platform: "linux",
        env: { TMPDIR: "/var/tmp/custom/" },
        tmpdir: () => "/tmp",
        canonical: (path) => path,
      }),
    ).toEqual(["/tmp", "/var/tmp/custom"]);
  });

  test("includes /tmp, /private/tmp and TMPDIR on macOS", () => {
    expect(
      defaultTempPaths({
        platform: "darwin",
        env: { TMPDIR: "/var/folders/aa/bb/T/" },
        tmpdir: () => "/var/folders/aa/bb/T",
        canonical: (path) =>
          path === "/tmp" ? "/private/tmp" : path.startsWith("/var/") ? `/private${path}` : path,
      }),
    ).toEqual(["/var/folders/aa/bb/T", "/private/var/folders/aa/bb/T", "/tmp", "/private/tmp"]);
  });

  test("includes os.tmpdir(), TEMP and TMP deduplicated case-insensitively on Windows", () => {
    expect(
      defaultTempPaths({
        platform: "win32",
        env: {
          TEMP: "C:\\Users\\Alice\\AppData\\Local\\Temp\\",
          TMP: "c:\\users\\alice\\appdata\\local\\temp",
        },
        tmpdir: () => "C:\\Users\\Alice\\AppData\\Local\\Temp",
      }),
    ).toEqual(["C:\\Users\\Alice\\AppData\\Local\\Temp"]);
  });

  test("preserves distinct TEMP and TMP folders on Windows", () => {
    expect(
      defaultTempPaths({
        platform: "win32",
        env: { TEMP: "D:\\Temp\\", TMP: "C:\\Windows\\Temp" },
        tmpdir: () => "D:\\Temp",
      }),
    ).toEqual(["D:\\Temp", "C:\\Windows\\Temp"]);
  });
});

describe("default temporary directory access", () => {
  test("allows read and write in the OS temp folder without prompting in agent mode", async () => {
    const project = await realpath(await mkdtemp(join(tmpdir(), "flecten-tmp-project-")));
    const scratch = await realpath(await mkdtemp(join(tmpdir(), "flecten-tmp-target-")));
    dirs.push(project, scratch);
    const targetFile = join(scratch, "note.txt");

    const permissions = new PermissionEngine({ rules: permissionRules(defaultConfig()) });
    const events: Event[] = [];
    const approvals = new ApprovalWaiters({
      permissions: () => permissions,
      timeoutMs: () => 1000,
      emit: (event) => events.push(event),
    });
    const context: ToolContext = {
      cwd: project,
      sessionId: "chat",
      logDir: join(project, ".flecten/logs"),
      signal: new AbortController().signal,
      reads: new ReadTracker(),
      limits: {
        maxOutputBytes: 5000,
        maxOutputLines: 100,
        bashTimeoutMs: 1000,
        readLimitLines: 100,
      },
      sandbox: new SandboxPolicy({ workspaceRoot: project }),
      permissions,
      approvals: approvals.gate("chat"),
    };
    const options: ToolExecutionOptions = {
      tools: new ToolRegistry(builtinTools(), { limits: context.limits }),
      toolContext: context,
      signal: context.signal,
      parallelTools: false,
    };

    const results: ToolResult[] = [];
    await executeCalls(
      [
        { id: "w1", name: "write", args: { path: targetFile, content: "from-tmp" } },
        { id: "r1", name: "read", args: { path: targetFile } },
      ],
      options,
      () => {},
      results,
    );
    expect(results.map((result) => result.ok)).toEqual([true, true]);
    expect(await readFile(targetFile, "utf8")).toBe("from-tmp");
    expect(events.filter((event) => event.type === "approval.requested")).toHaveLength(0);
  });

  test("omits default temp rules when externalPath is deny and respects explicit deny rules", async () => {
    const deniedAll = defaultConfig();
    if (!deniedAll.permissions) throw new Error("Expected default permissions");
    deniedAll.permissions.externalPath = "deny";
    const deniedEngine = new PermissionEngine({ rules: permissionRules(deniedAll) });
    expect(deniedEngine.externalRoots("chat", "/project")).toEqual([]);

    const deniedTmp = defaultConfig();
    if (!deniedTmp.permissions) throw new Error("Expected default permissions");
    const hostTmp = defaultTempPaths()[0] ?? tmpdir();
    deniedTmp.permissions.rules = [
      { action: "external_path", pathPrefix: hostTmp, policy: "deny" },
    ];
    const tmpDeniedEngine = new PermissionEngine({ rules: permissionRules(deniedTmp) });
    expect(
      tmpDeniedEngine.check({
        action: "external_path",
        tool: "read",
        cwd: "/project",
        path: join(hostTmp, "file.txt"),
        safety: "bounded",
      }).policy,
    ).toBe("deny");

    // Protected files inside tmp remain blocked by SandboxPolicy.
    const project = await realpath(await mkdtemp(join(tmpdir(), "flecten-tmp-protected-")));
    const dir = join(project, "sub");
    await mkdir(dir);
    await writeFile(join(project, ".env"), "SECRET=1");
    dirs.push(project);
    const sandbox = new SandboxPolicy({ workspaceRoot: dir, externalPaths: [project] });
    expect((await sandbox.checkRead(join(project, ".env"))).allowed).toBe(false);
    expect(defaultTempPermissionRules().every((rule) => rule.action === "external_path")).toBe(
      true,
    );
  });

  test("bubblewrap binds host /tmp when /tmp is an allowed writable root", () => {
    const args = buildBubblewrapArgs({
      workspaceRoot: "/work/project",
      cwd: "/work/project",
      allowNetwork: false,
      temporaryDirectory: "/work/project/.flecten-scratch/chat",
      writablePaths: ["/tmp"],
      command: "bash",
      args: ["-lc", "true"],
    });
    expect(args.slice(0, 6)).toEqual(["--ro-bind", "/", "/", "--bind", "/tmp", "/tmp"]);
  });
});
