import { describe, expect, test } from "bun:test";
import {
  accessModes,
  activeAccessMode,
  applyAccessMode,
  defaultSandboxEnabled,
} from "../../shared/access-mode";
import { sameProjectPath } from "../../shared/project-index.cjs";
import { baseName } from "../../ui/src/lib/agent";

const { buildSpawnSpec, resolveAgentLaunch, resolveWindowsExecutable } =
  require("../../shell/agent-process.mjs") as {
    resolveWindowsExecutable(
      command: string,
      options?: { env?: NodeJS.ProcessEnv; exists?: (path: string) => boolean },
    ): string;
    buildSpawnSpec(
      command: string,
      args?: string[],
      options?: {
        platform?: NodeJS.Platform;
        env?: NodeJS.ProcessEnv;
        exists?: (path: string) => boolean;
      },
    ): {
      command: string;
      args: string[];
      options: { windowsHide?: boolean; windowsVerbatimArguments?: boolean };
    };
    resolveAgentLaunch(options: {
      repoRoot: string;
      resourcesPath?: string | null;
      explicitBin?: string | null;
      args?: string[];
      platform?: NodeJS.Platform;
      env?: NodeJS.ProcessEnv;
      exists?: (path: string) => boolean;
    }): {
      executable: string;
      command: string;
      args: string[];
      options: { windowsHide?: boolean; windowsVerbatimArguments?: boolean };
    };
  };

describe("Windows sidecar process resolution", () => {
  test("resolves bun.cmd via PATH and wraps it through ComSpec with windowsHide", () => {
    const existing = new Set(["C:\\Users\\dev\\AppData\\Roaming\\npm\\bun.cmd"]);
    const launch = buildSpawnSpec("bun", ["C:\\work\\flecten\\scripts\\e2e-mock.mjs"], {
      platform: "win32",
      env: {
        Path: "C:\\Windows\\System32;C:\\Users\\dev\\AppData\\Roaming\\npm",
        PATHEXT: ".COM;.EXE;.BAT;.CMD",
        ComSpec: "C:\\Windows\\System32\\cmd.exe",
      },
      exists: (path) => existing.has(path),
    });

    expect(launch.command).toBe("C:\\Windows\\System32\\cmd.exe");
    expect(launch.args.slice(0, 3)).toEqual(["/d", "/s", "/c"]);
    expect(launch.args[3]).toContain("C:\\Users\\dev\\AppData\\Roaming\\npm\\bun.cmd");
    expect(launch.args[3]).toContain("e2e-mock.mjs");
    expect(launch.options).toEqual({ windowsHide: true, windowsVerbatimArguments: true });
  });

  test("prefers bun.exe over bun.cmd and falls back to USERPROFILE\\.bun\\bin\\bun.exe", () => {
    const fromProfile = resolveWindowsExecutable("bun", {
      env: { Path: "C:\\Windows\\System32", USERPROFILE: "C:\\Users\\alex" },
      exists: (path) => path === "C:\\Users\\alex\\.bun\\bin\\bun.exe",
    });
    expect(fromProfile).toBe("C:\\Users\\alex\\.bun\\bin\\bun.exe");

    const launch = buildSpawnSpec("bun", ["run", "C:\\work\\src\\app\\server.ts"], {
      platform: "win32",
      env: { Path: "C:\\Windows\\System32", USERPROFILE: "C:\\Users\\alex" },
      exists: (path) => path === "C:\\Users\\alex\\.bun\\bin\\bun.exe",
    });
    expect(launch).toEqual({
      command: "C:\\Users\\alex\\.bun\\bin\\bun.exe",
      args: ["run", "C:\\work\\src\\app\\server.ts"],
      options: { windowsHide: true },
    });
  });

  test("launches packaged flecten-agent.exe directly with windowsHide", () => {
    const packaged = "C:\\Program Files\\Flecten\\resources\\flecten-agent.exe";
    const launch = resolveAgentLaunch({
      repoRoot: "C:\\Program Files\\Flecten\\resources\\app.asar",
      resourcesPath: "C:\\Program Files\\Flecten\\resources",
      platform: "win32",
      env: { SystemRoot: "C:\\Windows" },
      exists: (path) => path === packaged,
    });
    expect(launch.executable).toBe(packaged);
    expect(launch.command).toBe(packaged);
    expect(launch.args).toEqual([]);
    expect(launch.options).toEqual({ windowsHide: true });
  });

  test("passes daemon arguments to the packaged agent as they are and quotes them for a cmd shim", () => {
    const args = ["host", "start", "--owned", "--profile", "C:\\Users\\dev\\App Data\\Flecten"];
    const packaged = "C:\\Program Files\\Flecten\\resources\\flecten-agent.exe";
    const direct = resolveAgentLaunch({
      repoRoot: "C:\\Program Files\\Flecten\\resources\\app.asar",
      resourcesPath: "C:\\Program Files\\Flecten\\resources",
      args,
      platform: "win32",
      env: { SystemRoot: "C:\\Windows" },
      exists: (path) => path === packaged,
    });
    expect([direct.command, direct.args]).toEqual([packaged, args]);

    const shim = "C:\\Users\\dev\\bin\\agent.cmd";
    const wrapped = resolveAgentLaunch({
      repoRoot: "C:\\work\\flecten",
      resourcesPath: null,
      explicitBin: shim,
      args,
      platform: "win32",
      env: { ComSpec: "C:\\Windows\\System32\\cmd.exe" },
      exists: (path) => path === shim,
    });
    expect(wrapped.command).toBe("C:\\Windows\\System32\\cmd.exe");
    const line = wrapped.args[3] ?? "";
    expect(line.indexOf("agent.cmd")).toBeLessThan(line.indexOf("host"));
    // cmd.exe reads the line: every quote and space of an argument is caret-escaped.
    expect(line).toContain('^"--profile^" ^"C:\\Users\\dev\\App^ Data\\Flecten^"');
    expect(wrapped.options).toEqual({ windowsHide: true, windowsVerbatimArguments: true });
  });

  test("rejects control line breaks in Windows batch arguments", () => {
    expect(() =>
      buildSpawnSpec("C:\\tools\\bun.cmd", ["ok\ncalc.exe"], {
        platform: "win32",
        env: { ComSpec: "C:\\Windows\\System32\\cmd.exe" },
        exists: () => true,
      }),
    ).toThrow("line breaks");
  });
});

describe("Windows environment, shell, shadow git and voice resolution", () => {
  test("compares project paths and names files the way Windows does", () => {
    expect(sameProjectPath("C:\\Users\\Alex\\Repo\\", "c:/users/alex/repo", "win32")).toBe(true);
    expect(sameProjectPath("/work/Repo", "/work/repo", "linux")).toBe(false);
    expect(baseName("C:\\Users\\alex\\project\\src\\index.ts")).toBe("index.ts");
    expect(baseName("C:\\Users\\alex\\project\\")).toBe("project");
  });

  test("disables OS sandbox by default on Windows across access modes while keeping Linux/macOS isolated", () => {
    expect(defaultSandboxEnabled("win32")).toBe(false);
    expect(defaultSandboxEnabled("linux")).toBe(true);
    expect(defaultSandboxEnabled("darwin")).toBe(true);

    const winModes = accessModes("win32");
    expect(winModes.agent.sandbox.enabled).toBe(false);
    expect(winModes.confirm.sandbox.enabled).toBe(false);
    expect(winModes.full.sandbox.enabled).toBe(false);

    const config = {
      permissions: { ...winModes.agent.permissions },
      sandbox: { ...winModes.agent.sandbox },
    };
    expect(activeAccessMode(config, "win32")).toBe("agent");
    applyAccessMode(config, "confirm", "win32");
    expect(config.permissions.shell).toBe("ask");
    expect(config.sandbox.enabled).toBe(false);
    expect(activeAccessMode(config, "win32")).toBe("confirm");
  });
});
