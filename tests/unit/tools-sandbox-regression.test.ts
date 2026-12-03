import { afterEach, describe, expect, test } from "bun:test";
import { mkdir, mkdtemp, readFile, realpath, rm, symlink, writeFile } from "node:fs/promises";
import { homedir, tmpdir } from "node:os";
import { join } from "node:path";
import { permissionRules } from "../../src/app/service-policy";
import { defaultConfig } from "../../src/config/defaults";
import { hiddenToolSpecs } from "../../src/core/session/available-tools";
import {
  buildBubblewrapArgs,
  buildSeatbeltProfile,
  detectSandbox,
  type RunSandboxOptions,
  runSandboxed,
} from "../../src/security/os-sandbox";
import { PermissionEngine } from "../../src/security/permissions";
import {
  CheckpointStore,
  ShellCheckpointService,
  WorkspaceSnapshots,
} from "../../src/store/checkpoints";
import { commandCompletion, commandWithCompletion } from "../../src/terminal/command-completion";
import { buildEnvironment } from "../../src/terminal/shell";
import { Vt100Screen } from "../../src/terminal/vt100";
import { runApplyPatch } from "../../src/tools/apply-patch/run";
import { type BashSandboxDeps, runBash } from "../../src/tools/bash/run";
import { builtinTools } from "../../src/tools/builtin";
import { findEditMatches } from "../../src/tools/edit/match";
import { runEdit } from "../../src/tools/edit/run";
import { runGrep } from "../../src/tools/grep/run";
import { jobsSpec } from "../../src/tools/jobs/schema";
import { runRead } from "../../src/tools/read/run";
import { ToolRegistry } from "../../src/tools/registry";
import type { ToolContext } from "../../src/tools/types";
import { detectEncoding, encodeFileText } from "../../src/tools/util/encoding";
import { resolveToolPath } from "../../src/tools/util/paths";
import { ReadTracker } from "../../src/tools/util/read-tracker";
import { runWrite } from "../../src/tools/write/run";

const dirs: string[] = [];
const limits = {
  maxOutputBytes: 50_000,
  maxOutputLines: 2000,
  bashTimeoutMs: 10_000,
  readLimitLines: 2000,
};

async function tempDir(prefix = "flecten-w3-"): Promise<string> {
  const dir = await realpath(await mkdtemp(join(tmpdir(), prefix)));
  dirs.push(dir);
  return dir;
}

function toolCtx(cwd: string, overrides: Partial<ToolContext> = {}): ToolContext {
  return {
    sessionId: "s_w3",
    cwd,
    signal: new AbortController().signal,
    logDir: join(cwd, ".flecten/logs"),
    limits,
    reads: new ReadTracker(),
    ...overrides,
  };
}

const rmOpts = { recursive: true, force: true, maxRetries: 10, retryDelay: 50 };
afterEach(() => Promise.all(dirs.splice(0).map((dir) => rm(dir, rmOpts))));

describe("C1 & C12: sandboxed bash timeoutMs, NON_INTERACTIVE_ENV, abort-before-spawn, PWD & schemas", () => {
  test("passes timeoutMs to runSandboxed, propagates timedOut, and preserves explicit non-interactive env", async () => {
    const cwd = await tempDir();
    let seen: RunSandboxOptions | undefined;
    const deps: BashSandboxDeps = {
      detect: () => ({ kind: "bubblewrap", command: "/usr/bin/bwrap", reason: "mock" }),
      run: async (options) => {
        seen = options;
        return { supported: true, exitCode: 124, timedOut: true, output: "partial" };
      },
    };
    const res = await runBash(
      { command: "echo hi", timeoutMs: 250_000 },
      toolCtx(cwd, {
        osSandbox: {
          enabled: true,
          workspaceRoot: cwd,
          allowNetwork: false,
          envAllowlist: ["PATH"],
        },
      }),
      deps,
    );
    expect(seen?.timeoutMs).toBe(250_000);
    expect(seen?.environment?.GIT_PAGER).toBe("cat");
    expect(seen?.environment?.PAGER).toBe("cat");
    expect(seen?.environment?.GIT_TERMINAL_PROMPT).toBe("0");
    expect(res.ok).toBe(false);
    expect(res.data).toMatchObject({ timedOut: true, exitCode: 124 });
  });

  test.skipIf(detectSandbox().kind === "none")(
    "real sandbox preserves caller NON_INTERACTIVE_ENV and PWD without leaking host secrets",
    async () => {
      const cwd = await tempDir();
      const prevSecret = process.env.FLECTEN_HOST_SECRET_W3;
      process.env.FLECTEN_HOST_SECRET_W3 = "top-secret-value";
      try {
        const res = await runSandboxed({
          workspaceRoot: cwd,
          cwd,
          allowNetwork: false,
          envAllowlist: ["PATH"],
          environment: { GIT_PAGER: "cat", GIT_TERMINAL_PROMPT: "0", CUSTOM_CALLER: "ok" },
          command: "/bin/sh",
          args: [
            "-c",
            'printf "%s|%s|%s|%s|%s" "$GIT_PAGER" "$GIT_TERMINAL_PROMPT" "$CUSTOM_CALLER" "$PWD" "$FLECTEN_HOST_SECRET_W3"',
          ],
          timeoutMs: 10_000,
        });
        expect(res.exitCode).toBe(0);
        expect(res.output).toBe(`cat|0|ok|${cwd}|`);
      } finally {
        if (prevSecret === undefined) delete process.env.FLECTEN_HOST_SECRET_W3;
        else process.env.FLECTEN_HOST_SECRET_W3 = prevSecret;
      }
    },
  );

  test("unsandboxed runBash returns aborted immediately without spawning when signal is already aborted", async () => {
    const cwd = await tempDir();
    const controller = new AbortController();
    controller.abort();
    const marker = join(cwd, "should-not-exist");
    const res = await runBash(
      { command: `printf ran > ${JSON.stringify(marker)}` },
      toolCtx(cwd, { signal: controller.signal }),
    );
    expect(res.ok).toBe(false);
    expect(res.data).toMatchObject({ aborted: true, exitCode: 130 });
    expect(await Bun.file(marker).exists()).toBe(false);
  });

  test("jobsParametersSchema enforces positive bounded timeoutMs", () => {
    expect(
      jobsSpec.parametersSchema.safeParse({ op: "wait", id: "job-1", timeoutMs: 0 }).success,
    ).toBe(false);
    expect(
      jobsSpec.parametersSchema.safeParse({ op: "wait", id: "job-1", timeoutMs: 2_000_000 })
        .success,
    ).toBe(false);
    expect(
      jobsSpec.parametersSchema.safeParse({ op: "wait", id: "job-1", timeoutMs: 5000 }).success,
    ).toBe(true);
  });
});

describe("C2: fish/nu framing, PTY pager env, and VT100 OSC cap", () => {
  test("frames fish and nu commands without false-matching echoed text", () => {
    const marker = "__FLECTEN_DONE_abc__";
    const fishCmd = commandWithCompletion("echo hi", "/usr/bin/fish", marker);
    expect(fishCmd).toContain("$status");
    expect(commandCompletion(fishCmd, marker)).toBeNull();
    expect(commandCompletion(`${fishCmd}\n${marker}7\n`, marker)?.exitCode).toBe(7);

    const nuCmd = commandWithCompletion("echo hi", "/usr/bin/nu", marker);
    expect(nuCmd).toContain("LAST_EXIT_CODE");
    expect(commandCompletion(nuCmd, marker)).toBeNull();
    expect(commandCompletion(`${nuCmd}\n${marker}0\n`, marker)?.exitCode).toBe(0);
  });

  test("injects non-interactive pager defaults into PTY env unless explicitly overridden", () => {
    const defaults = buildEnvironment("/tmp", "/bin/bash", undefined, ["PATH"]);
    expect(defaults.PAGER).toBe("cat");
    expect(defaults.GIT_PAGER).toBe("cat");
    expect(defaults.GIT_TERMINAL_PROMPT).toBe("0");

    const custom = buildEnvironment("/tmp", "/bin/bash", { PAGER: "less" }, ["PATH"]);
    expect(custom.PAGER).toBe("less");
    expect(custom.GIT_PAGER).toBe("cat");
  });

  test("Vt100Screen recovers from unclosed OSC sequence instead of permanently blanking output", () => {
    const screen = new Vt100Screen(80, 10);
    screen.write(`\x1b]0;${"x".repeat(4100)}VISIBLE_AFTER_OSC`);
    expect(screen.render()).toContain("VISIBLE_AFTER_OSC");
  });
});

describe("C3 & C11: UTF-8 BOM in apply_patch/write, binary detection, and read long-line tracking", () => {
  test("apply_patch and write preserve UTF-8 BOM and keep ReadTracker consistent", async () => {
    const cwd = await tempDir();
    const file = join(cwd, "bom.ts");
    await writeFile(file, "\uFEFFconst a = 1;\nconst b = 2;\n");
    const reads = new ReadTracker();
    const ctx = toolCtx(cwd, { reads });
    expect((await runRead({ path: "bom.ts" }, ctx)).ok).toBe(true);

    const patch = [
      "*** Begin Patch",
      "*** Update File: bom.ts",
      "@@",
      "-const a = 1;",
      "+const a = 10;",
      " const b = 2;",
      "*** End Patch",
    ].join("\n");
    expect((await runApplyPatch({ patch }, ctx)).ok).toBe(true);
    let raw = await readFile(file);
    expect([...raw.subarray(0, 3)]).toEqual([0xef, 0xbb, 0xbf]);
    expect(raw.subarray(3).toString("utf8")).toBe("const a = 10;\nconst b = 2;\n");

    expect((await runWrite({ path: "bom.ts", content: "const a = 20;\n" }, ctx)).ok).toBe(true);
    raw = await readFile(file);
    expect([...raw.subarray(0, 3)]).toEqual([0xef, 0xbb, 0xbf]);
    expect(raw.subarray(3).toString("utf8")).toBe("const a = 20;\n");

    // Second write succeeds because ReadTracker recorded BOM-prefixed text matching decodeFileBytes.
    expect((await runWrite({ path: "bom.ts", content: "const a = 30;\n" }, ctx)).ok).toBe(true);
    expect(encodeFileText("hi", "utf-8", 3)).toBe("\uFEFFhi");
  });

  test("detectEncoding catches invalid UTF-8 and high control-char ratio without false positives", () => {
    expect(detectEncoding(new Uint8Array([0xff, 0xfe, 65, 0])).binary).toBe(false);
    expect(detectEncoding(new Uint8Array([0xff, 0xfa])).binary).toBe(true);
    expect(detectEncoding(new Uint8Array(Array(100).fill(0x01))).binary).toBe(true);
    expect(detectEncoding(Buffer.from("Привет мир\n\t\x1b[32mok\x1b[0m\n", "utf8")).binary).toBe(
      false,
    );
  });

  test("read tracks full line length and omits stale hashLine when streaming clips a line", async () => {
    const cwd = await tempDir();
    const longLine = "a".repeat(3000);
    await writeFile(join(cwd, "big.txt"), `${longLine}\nshort\n`);
    const res = await runRead(
      { path: "big.txt", limit: 2 },
      {
        cwd,
        signal: new AbortController().signal,
        hashline: true,
        limits: { readLimitLines: 100, maxOutputBytes: 2500 },
        reads: new ReadTracker(),
      },
    );
    expect(res.ok).toBe(true);
    expect(res.output).toContain("3000 chars");
    // Line 1 was clipped by streamLines (maxOutputBytes=2500 < 3000), so no stale hash prefix `1:HH|`
    expect(res.output.split("\n")[0]).toStartWith("1: ");
  });
});

describe("C4: grep huge file safety & max-columns", () => {
  test("finds matches in a single-line file >1MB without unbounded header read", async () => {
    const cwd = await tempDir();
    const huge = `${"x".repeat(1_200_000)}TARGET_TOKEN${"y".repeat(100_000)}\n`;
    await writeFile(join(cwd, "minified.js"), huge);
    const res = await runGrep(
      { pattern: "TARGET_TOKEN", literal: true },
      { cwd, signal: new AbortController().signal },
    );
    expect(res.ok).toBe(true);
    expect(res.output).toContain(Bun.which("rg") ? "minified.js" : "larger than 1MB");
  });
});

describe("C5: edit ambiguity & unequal blockAnchor protection", () => {
  test("reports ambiguity on multiple whitespace/indent/unicode matches instead of falling through", async () => {
    const cwd = await tempDir();
    const file = join(cwd, "dup.ts");
    const source = [
      "function a() {",
      "  const x  =  1;",
      "  return x;",
      "}",
      "function b() {",
      "  const x   =   1;",
      "  return x;",
      "}",
      "",
    ].join("\n");
    await writeFile(file, source);
    const reads = new ReadTracker();
    reads.record(file, source);

    const res = await runEdit(
      { path: "dup.ts", oldString: "const x = 1;\n  return x;", newString: "return 0;" },
      toolCtx(cwd, { reads }),
    );
    expect(res.ok).toBe(false);
    expect(res.error).toContain("matches 2 places");
    expect(await readFile(file, "utf8")).toBe(source);
  });

  test("blockAnchor rejects unequal block sizes and reports ambiguity on multiple similar blocks", () => {
    const largerFile = [
      "if (ready) {",
      "  stepOne();",
      "  stepTwo();",
      "  stepThree();",
      "  criticalStepFour();",
      "}",
      "",
    ].join("\n");
    const unequal = findEditMatches(
      largerFile,
      "if (ready) {\n  stepOne();\n}",
      "if (ready) {\n  done();\n}",
      false,
    );
    expect(unequal.matches).toHaveLength(0);

    const twoBlocks = [
      "if (flag) {",
      "  runWorkerAlpha();",
      "}",
      "if (flag) {",
      "  runWorkerAlphas();",
      "}",
      "",
    ].join("\n");
    const multi = findEditMatches(
      twoBlocks,
      "if (flag) {\n  runWorkerAlph();\n}",
      "REPLACED",
      false,
    );
    expect(multi.matches.length).toBeGreaterThan(1);
  });
});

describe("C6 & C10: home tilde expansion and macOS case-insensitive ReadTracker", () => {
  test("resolveToolPath expands ~ and ~/...", () => {
    expect(resolveToolPath("/work", "~")).toBe(homedir());
    expect(resolveToolPath("/work", "~/docs/a.txt")).toBe(join(homedir(), "docs", "a.txt"));
    expect(resolveToolPath("/work", "~\\docs\\a.txt")).toBe(join(homedir(), "docs", "a.txt"));
  });

  test("ReadTracker treats paths case-insensitively on darwin", () => {
    const tracker = new ReadTracker("darwin");
    tracker.record("/Users/Dev/App.ts", "hello");
    expect(tracker.wasRead("/users/dev/app.ts")).toBe(true);
    expect(tracker.verify("/USERS/DEV/APP.TS", "hello")).toBe("ok");
  });
});

describe("C7: orphan background child holding bash pipes does not hang runBash", () => {
  test.skipIf(process.platform === "win32")(
    "returns promptly after main shell exits even if a child forks in background",
    async () => {
      const cwd = await tempDir();
      const started = performance.now();
      const res = await runBash(
        { command: "(sleep 30 &) >/dev/null 2>&1; printf done", timeoutMs: 10_000 },
        toolCtx(cwd),
      );
      expect(res.ok).toBe(true);
      expect(res.output).toContain("done");
      expect(performance.now() - started).toBeLessThan(3_000);
    },
  );
});

describe("C8: baseline permission defaults vs narrower rules and hiddenToolSpecs", () => {
  test("baseline write:deny allows explicit narrower pathPrefix rule while explicit deny still wins", () => {
    const config = defaultConfig();
    if (!config.permissions) throw new Error("Missing permissions");
    config.permissions.write = "deny";
    config.permissions.shell = "deny";
    config.permissions.read = "allow";
    config.permissions.rules = [
      { action: "write", pathPrefix: "docs", policy: "allow" },
      { action: "write", pathPrefix: "docs/locked", policy: "deny" },
    ];
    const engine = new PermissionEngine({ rules: permissionRules(config) });

    expect(
      engine.check({ action: "write", tool: "edit", cwd: "/work", path: "docs/guide.md" }).policy,
    ).toBe("allow");
    expect(
      engine.check({ action: "write", tool: "edit", cwd: "/work", path: "src/app.ts" }).policy,
    ).toBe("deny");
    expect(
      engine.check({ action: "write", tool: "edit", cwd: "/work", path: "docs/locked/a.md" })
        .policy,
    ).toBe("deny");

    const registry = new ToolRegistry(builtinTools(), { limits });
    const hidden = hiddenToolSpecs(registry, { cwd: "/work", permissions: engine });
    // edit/write/apply_patch stay visible because docs/ is writable.
    expect(hidden.has("edit")).toBe(false);
    expect(hidden.has("write")).toBe(false);
    // bash is hidden because shell is denied, but jobs and terminal remain visible for read ops!
    expect(hidden.has("bash")).toBe(true);
    expect(hidden.has("jobs")).toBe(false);
    expect(hidden.has("terminal")).toBe(false);

    // Explicit non-baseline deny rule still overrides narrower allow.
    const strict = new PermissionEngine({
      rules: [
        { action: "write", policy: "deny" },
        { action: "write", pathPrefix: "docs", policy: "allow" },
      ],
    });
    expect(
      strict.check({ action: "write", tool: "edit", cwd: "/work", path: "docs/guide.md" }).policy,
    ).toBe("deny");
    expect(hiddenToolSpecs(registry, { cwd: "/work", permissions: strict }).has("edit")).toBe(true);
  });
});

describe("C9: Seatbelt Homebrew & worktree readable paths", () => {
  test("includes /opt/homebrew, /usr/local, and git worktree commondir in Seatbelt profile", async () => {
    const root = await tempDir();
    const mainGit = join(root, "main", ".git");
    const wtGitDir = join(mainGit, "worktrees", "wt1");
    const worktree = join(root, "wt1");
    await mkdir(wtGitDir, { recursive: true });
    await mkdir(worktree, { recursive: true });
    await writeFile(join(wtGitDir, "commondir"), "../..\n");
    await writeFile(join(worktree, ".git"), `gitdir: ${wtGitDir}\n`);

    const profile = buildSeatbeltProfile({
      workspaceRoot: worktree,
      cwd: worktree,
      allowNetwork: false,
    });
    expect(profile).toContain('(subpath "/opt/homebrew")');
    expect(profile).toContain('(subpath "/usr/local")');
    expect(profile).toContain(`(subpath ${JSON.stringify(wtGitDir)})`);
    expect(profile).toContain(`(subpath ${JSON.stringify(mainGit)})`);
  });

  test("bwrap omits missing optional paths and protects symlinked .env target cleanly", async () => {
    if (process.platform === "win32") return;
    const cwd = await tempDir();
    await writeFile(join(cwd, "real-secret.txt"), "top-secret");
    await symlink(join(cwd, "real-secret.txt"), join(cwd, ".env"));
    const args = buildBubblewrapArgs({
      workspaceRoot: cwd,
      cwd,
      allowNetwork: false,
      readOnlyPaths: [join(cwd, "does-not-exist")],
      command: "/bin/sh",
      args: ["-c", "true"],
    });
    expect(args).not.toContain(join(cwd, "does-not-exist"));
    expect(args).toContain("/dev/null");
  });
});

describe("C13: shell shadow rollback cache invalidation and oversized ignored dir isolation", () => {
  test("external edit within 2.5s is not folded into the next shell checkpoint /undo", async () => {
    const cwd = await tempDir("flecten-cp-w3-");
    const runGit = async (...args: string[]) => {
      const p = Bun.spawn(["git", ...args], { cwd, stdout: "pipe", stderr: "pipe" });
      await p.exited;
    };
    await runGit("init", "-q");
    await runGit("config", "user.email", "test@example.com");
    await runGit("config", "user.name", "Test");
    await writeFile(join(cwd, ".gitignore"), "big-ignored/\n.flecten/\n");
    await writeFile(join(cwd, "a.txt"), "v1\n");
    await writeFile(join(cwd, "b.txt"), "b1\n");
    await runGit("add", ".");
    await runGit("commit", "-q", "-m", "init");

    const store = new CheckpointStore({ cwd });
    await store.init();
    const snapshots = new WorkspaceSnapshots(cwd, join(cwd, ".flecten", "shadow"), {
      maxCaptureBytes: 512,
    });
    const shell = new ShellCheckpointService(snapshots, store);
    expect(await shell.ready()).toBeUndefined();
    const h1 = await shell.begin({ tool: "bash", label: "c1", command: "c1", sessionId: "s" });
    await writeFile(join(cwd, "b.txt"), "b2\n");
    await h1.finish();
    await writeFile(join(cwd, "a.txt"), "user-ide-edit\n");
    const h2 = await shell.begin({ tool: "bash", label: "c2", command: "c2", sessionId: "s" });
    await writeFile(join(cwd, "b.txt"), "b3\n");
    const s2 = await h2.finish();
    expect(s2.id).toBeDefined();
    await store.restore(s2.id ?? "", "before");
    expect(await readFile(join(cwd, "b.txt"), "utf8")).toBe("b2\n");
    expect(await readFile(join(cwd, "a.txt"), "utf8")).toBe("user-ide-edit\n");
    await mkdir(join(cwd, "big-ignored"), { recursive: true });
    await writeFile(join(cwd, "big-ignored", "huge.bin"), "x".repeat(1024));
    const h3 = await shell.begin({
      tool: "bash",
      label: "c3",
      command: "c3",
      sessionId: "s",
      include: ["big-ignored"],
    });
    await writeFile(join(cwd, "b.txt"), "b4\n");
    const s3 = await h3.finish();
    expect(s3.unavailable).toBeUndefined();
    expect(s3.id).toBeDefined();
    await store.restore(s3.id ?? "", "before");
    expect(await readFile(join(cwd, "b.txt"), "utf8")).toBe("b2\n");
  });
});
