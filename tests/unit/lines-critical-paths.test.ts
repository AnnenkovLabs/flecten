import { afterAll, describe, expect, setSystemTime, test } from "bun:test";
import { chmod, mkdir, mkdtemp, realpath, rm, symlink } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import type { AccessMode } from "../../shared/access-mode";
import { selectProject } from "../../shared/project-index.cjs";
import { configWithAccessMode } from "../../src/app/access";
import { linesPolicy } from "../../src/app/lines-policy";
import { permissionRules } from "../../src/app/service-policy";
import { defaultConfig } from "../../src/config/defaults";
import { type CriticalPathInput, criticalPaths } from "../../src/security/critical-paths";
import { linesRefusal } from "../../src/security/lines-refusal";
import { runSandboxed } from "../../src/security/os-sandbox";
import { permissionPath } from "../../src/security/permission-request-key";
import { PermissionEngine } from "../../src/security/permissions";
import { sandboxProtection } from "../../src/security/sandbox-protection";
import type { PermissionRequest } from "../../src/security/types";
import { canonicalPath } from "../../src/util/canonical-path";

const roots: string[] = [];
afterAll(() => Promise.all(roots.map((root) => rm(root, { recursive: true, force: true }))));
const scratch = async (parent = process.platform === "win32" ? tmpdir() : "/var/tmp") => {
  const root = await realpath(await mkdtemp(join(parent, "flecten-lines-paths-")));
  roots.push(root);
  return root;
};

const MAC = { SHELL: "/bin/zsh", TMPDIR: "/private/var/folders/ab/T" };
const WINDOWS = {
  SystemRoot: "C:\\Windows",
  SystemDrive: "C:",
  ProgramData: "C:\\ProgramData",
  APPDATA: "C:\\Users\\u\\AppData\\Roaming",
  LOCALAPPDATA: "C:\\Users\\u\\AppData\\Local",
  ProgramFiles: "C:\\Program Files",
  TEMP: "C:\\Users\\u\\AppData\\Local\\Temp",
};

describe("critical paths per system", () => {
  const table: [
    string,
    CriticalPathInput,
    { closed: string[]; readOnly: string[]; writable: string[] },
  ][] = [
    [
      "linux",
      { platform: "linux", home: "/home/u", env: {}, profile: "/home/u/.flecten" },
      {
        closed: [
          "/root",
          "/etc/shadow",
          "/home/u/.ssh",
          "/home/u/.mozilla",
          "/home/u/.var/app/com.google.Chrome",
          "/home/u/.flecten/remote",
        ],
        readOnly: ["/etc", "/usr", "/var", "/home/u/.npmrc", "/home/u/.bashrc"],
        writable: ["/var/tmp"],
      },
    ],
    [
      "macos",
      { platform: "darwin", home: "/Users/u", env: MAC },
      {
        closed: [
          "/private/var/root",
          "/Library/Keychains",
          "/Users/u/.aws",
          "/Users/u/Library/Keychains",
          "/Users/u/Library/Application Support/Google/Chrome",
        ],
        readOnly: ["/System", "/Applications", "/private/var", "/Users/u/Library/LaunchAgents"],
        writable: ["/private/var/folders/ab/T", "/private/tmp"],
      },
    ],
    [
      "windows",
      { platform: "win32", home: "C:\\Users\\u", env: WINDOWS },
      {
        closed: [
          "C:\\Windows\\System32\\config",
          "C:\\Users\\u\\.ssh",
          "C:\\Users\\u\\AppData\\Roaming\\Microsoft\\Credentials",
          "C:\\Users\\u\\AppData\\Local\\Google\\Chrome",
        ],
        readOnly: [
          "C:\\Windows",
          "C:\\Program Files",
          "C:\\Users\\u\\Documents\\WindowsPowerShell",
        ],
        writable: ["C:\\Users\\u\\AppData\\Local\\Temp"],
      },
    ],
  ];
  for (const [name, input, expected] of table)
    test(name, () => {
      const paths = criticalPaths(input);
      expect(paths.closed).toEqual(expect.arrayContaining(expected.closed));
      expect(paths.readOnly).toEqual(expect.arrayContaining(expected.readOnly));
      expect(paths.writable).toEqual(expected.writable);
      expect(paths.closed.filter((path) => paths.readOnly.includes(path))).toEqual([]);
    });
});

describe("the permission engine for lines", () => {
  async function fixture(mode: AccessMode = "agent") {
    const root = await scratch();
    const home = join(root, "home");
    const project = join(root, "project");
    await mkdir(join(home, ".ssh"), { recursive: true });
    await mkdir(project, { recursive: true });
    const config = configWithAccessMode(defaultConfig(), mode);
    const policy = linesPolicy(config, (id) => id === "line", {
      platform: "linux",
      home,
      env: {},
      profile: join(home, ".flecten"),
    });
    const engine = new PermissionEngine({ rules: permissionRules(config), lines: policy });
    const check = (request: Partial<PermissionRequest>, sessionId = "line") =>
      engine.check({ action: "read", tool: "read", cwd: project, sessionId, ...request });
    return { root, home, project, check };
  }

  test("closed places refuse every kind of access, however they are reached", async () => {
    const { root, home, check } = await fixture();
    const key = join(home, ".ssh", "id_ed25519");
    for (const action of ["read", "write", "shell", "external_path"] as const)
      expect(check({ action, path: key })).toMatchObject({
        policy: "deny",
        reason: expect.stringContaining("This location is always closed to Lines."),
      });
    await symlink(join(home, ".ssh"), join(root, "innocent"), "junction");
    expect(check({ path: join(root, "innocent", "id_ed25519") }).policy).toBe("deny");
  });

  test("a place the system refuses to resolve stays closed and does not stop the policy", async () => {
    const root = await scratch();
    const locked = join(root, "locked");
    await mkdir(join(locked, "vault"), { recursive: true });
    await chmod(locked, 0);
    try {
      const refuse = linesRefusal(
        { closed: [join(locked, "vault")], readOnly: [], writable: [] },
        () => [],
      );
      const request = { action: "read", tool: "read", cwd: root } as const;
      if (process.platform !== "win32")
        expect(() => canonicalPath(join(locked, "vault"))).toThrow("EACCES");
      await chmod(locked, 0o700);
      expect(refuse(request, join(locked, "vault", "key"))?.policy).toBe("deny");
    } finally {
      await chmod(locked, 0o700);
    }
  });

  test("the critical places of this computer build the policy and the sandbox", async () => {
    const root = await scratch();
    const where = { platform: process.platform, home: root, env: process.env, profile: root };
    const paths = criticalPaths(where);
    expect(() => linesPolicy(defaultConfig(), () => true, where)).not.toThrow();
    const protection = sandboxProtection({ workspaceRoot: root, readDeniedPaths: paths.closed });
    expect(protection.readDenied).toEqual(
      expect.arrayContaining(paths.closed.map((path) => permissionPath(path, "/"))),
    );
  });

  test("read-only places can be read but not written, except the temporary folder", async () => {
    // Resolved here, because on Windows the temporary project can sit on another drive.
    const hosts = resolve("/etc/hosts");
    const { check } = await fixture();
    expect(check({ path: hosts }).policy).not.toBe("deny");
    expect(check({ action: "write", tool: "write", path: hosts })).toMatchObject({
      policy: "deny",
      reason: expect.stringContaining("System location: read only for Lines."),
    });
    expect(check({ action: "write", tool: "write", path: "/var/tmp/x" }).policy).not.toBe("deny");
  });

  test("any other folder is open to a line, and a regular session still asks", async () => {
    const { check } = await fixture();
    const outside = { action: "external_path" as const, tool: "write", path: "/srv/data" };
    expect(check(outside).policy).toBe("allow");
    expect(check(outside, "person").policy).toBe("ask");
  });

  test("full mode changes nothing about the closed places, confirm keeps asking", async () => {
    const full = await fixture("full");
    expect(full.check({ path: join(full.home, ".ssh", "key") }).policy).toBe("deny");
    expect(full.check({ action: "external_path", path: "/srv/data" }).policy).toBe("allow");
    const confirm = await fixture("confirm");
    expect(confirm.check({ action: "external_path", path: "/srv/data" }).policy).toBe("ask");
    expect(confirm.check({ path: join(confirm.home, ".ssh", "key") }).policy).toBe("deny");
  });
});

describe.skipIf(!Bun.which("bwrap"))("the OS sandbox for lines", () => {
  test("a command writes in an ordinary folder, cannot read a closed file and cannot change a system place", async () => {
    const root = await scratch();
    const home = join(root, "home");
    const project = join(root, "project");
    const outside = join(root, "outside");
    await Promise.all([
      mkdir(join(home, ".ssh"), { recursive: true }),
      mkdir(project, { recursive: true }),
      mkdir(outside, { recursive: true }),
    ]);
    await Bun.write(join(home, ".ssh", "id_ed25519"), "secret");
    const result = await runSandboxed({
      workspaceRoot: project,
      cwd: project,
      allowNetwork: false,
      envAllowlist: ["PATH"],
      writablePaths: ["/", "/var/tmp"],
      // The fake home sits in /var/tmp, inside a read-only /var that keeps /var/tmp writable.
      readOnlyPaths: ["/var", "/etc"],
      readDeniedPaths: [join(home, ".ssh"), join(home, ".missing")],
      command: "sh",
      args: [
        "-c",
        `echo ok > ${outside}/made; cat ${home}/.ssh/id_ed25519 2>/dev/null; echo "code $?"; ` +
          `touch /etc/lines-test 2>/dev/null; echo "etc $?"`,
      ],
    });
    expect(result.supported).toBe(true);
    expect(await Bun.file(join(outside, "made")).text()).toBe("ok\n");
    expect(result.output).not.toContain("secret");
    expect(result.output).toContain("etc 1");
  });
});

describe("other projects of the line", () => {
  /** A profile that knows two projects, as the saved project list does. */
  async function twoProjects() {
    const root = await scratch();
    const profile = join(root, "profile");
    const [current, other] = [join(root, "current"), join(root, "other")];
    await Promise.all([
      mkdir(profile),
      mkdir(join(current, ".git"), { recursive: true }),
      mkdir(join(other, ".git"), { recursive: true }),
    ]);
    await Bun.write(join(other, ".env"), "TOKEN=1");
    await Bun.write(join(other, "notes.txt"), "plain");
    selectProject(profile, current);
    selectProject(profile, other);
    const before = process.env.FLECTEN_PROFILE;
    process.env.FLECTEN_PROFILE = profile;
    const policy = linesPolicy(defaultConfig(), (id) => id === "line", {
      platform: "linux",
      home: join(root, "home"),
      env: {},
      profile,
    });
    if (before === undefined) delete process.env.FLECTEN_PROFILE;
    else process.env.FLECTEN_PROFILE = before;
    return { root, current, other, policy };
  }

  test("file tools refuse secret files by name anywhere and protected files of saved projects", async () => {
    const { other, policy } = await twoProjects();
    const engine = new PermissionEngine({ rules: [], lines: policy });
    const check = (action: "read" | "write", path: string, sessionId = "line") =>
      engine.check({ action, tool: action, path, cwd: "/", sessionId }).policy;
    expect(check("read", join(other, ".env"))).toBe("deny");
    expect(check("write", "/srv/anywhere/secrets.json")).toBe("deny");
    expect(check("read", join(other, ".git", "config"))).not.toBe("deny");
    expect(check("write", join(other, ".git", "config"))).toBe("deny");
    expect(check("write", join(other, "notes.txt"))).not.toBe("deny");
    expect(check("read", join(other, ".env"), "person")).not.toBe("deny");
  });

  test("an unreadable project index keeps the last list, and refuses when none was read", async () => {
    const { root, other, policy } = await twoProjects();
    const before = process.env.FLECTEN_PROFILE;
    process.env.FLECTEN_PROFILE = join(root, "profile");
    const unread = linesPolicy(defaultConfig(), (id) => id === "line");
    if (before === undefined) delete process.env.FLECTEN_PROFILE;
    else process.env.FLECTEN_PROFILE = before;
    const known = policy.projects();
    expect(known).toContain(other);
    await Bun.write(join(root, "profile", "projects.json"), "{");
    setSystemTime(Date.now() + 5000);
    try {
      expect(policy.projects()).toEqual(known);
      expect(() => unread.projects()).toThrow("Cannot read the project index");
    } finally {
      setSystemTime();
    }
  });

  test.skipIf(!Bun.which("bwrap"))(
    "a shell cannot read another project's .env but writes next to it",
    async () => {
      const { current, other, policy } = await twoProjects();
      const result = await runSandboxed({
        workspaceRoot: current,
        cwd: current,
        allowNetwork: false,
        envAllowlist: ["PATH"],
        writablePaths: ["/", ...policy.projects()],
        readOnlyPaths: policy.readOnly,
        readDeniedPaths: policy.closed,
        command: "sh",
        args: [
          "-c",
          `cat ${other}/.env 2>/dev/null; echo "env $?"; echo hi > ${other}/new.txt; echo "new $?"; ` +
            `touch ${other}/.git/x 2>/dev/null; echo "git $?"`,
        ],
      });
      expect(result.output).not.toContain("TOKEN");
      expect(result.output).toContain("new 0");
      expect(result.output).toContain("git 1");
      expect(await Bun.file(join(other, "new.txt")).text()).toBe("hi\n");
    },
  );
});
