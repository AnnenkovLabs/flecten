import { afterEach, describe, expect, test } from "bun:test";
import { mkdtemp, realpath, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { hiddenToolSpecs } from "../../src/core/session/available-tools";
import { detectSandbox, type SandboxCommandOptions } from "../../src/security/os-sandbox";
import { PermissionEngine } from "../../src/security/permissions";
import { SandboxPolicy } from "../../src/security/sandbox";
import { runBatchExec } from "../../src/tools/batch-exec/run";
import {
  type BatchExecSandboxDeps,
  prepareBatchExecSpawn,
} from "../../src/tools/batch-exec/sandbox";
import { builtinTools } from "../../src/tools/builtin";
import { ToolRegistry } from "../../src/tools/registry";
import type { ToolContext } from "../../src/tools/types";
import { ReadTracker } from "../../src/tools/util/read-tracker";

const dirs: string[] = [];
const limits = {
  maxOutputBytes: 50_000,
  maxOutputLines: 2_000,
  bashTimeoutMs: 10_000,
  readLimitLines: 2_000,
};

async function tempDir(prefix = "flecten-batch-exec-"): Promise<string> {
  const dir = await realpath(await mkdtemp(join(tmpdir(), prefix)));
  dirs.push(dir);
  return dir;
}

function makeCtx(cwd: string, overrides: Partial<ToolContext> = {}): ToolContext {
  return {
    sessionId: "s_batch_sandbox",
    cwd,
    signal: new AbortController().signal,
    logDir: join(cwd, ".flecten", "logs"),
    scratchDir: join(cwd, ".flecten-scratch", "s_batch_sandbox"),
    limits,
    reads: new ReadTracker(),
    ...overrides,
  };
}

afterEach(async () => {
  await Promise.all(dirs.splice(0).map((dir) => rm(dir, { recursive: true, force: true })));
});

describe("batch_exec environment isolation and OS sandbox wrapping", () => {
  test("does not leak host process.env secrets to runner or scratch tools while preserving FLECTEN_TOOL_ARGS", async () => {
    const cwd = await tempDir();
    const secretKey = "FLECTEN_BATCH_EXEC_TEST_SECRET";
    const allowedKey = "FLECTEN_BATCH_EXEC_ALLOWED_VAR";
    const prevSecret = process.env[secretKey];
    const prevAllowed = process.env[allowedKey];
    process.env[secretKey] = "super-secret-token";
    process.env[allowedKey] = "allowed-value";

    try {
      const res = await runBatchExec(
        {
          code: `
            await saveScratchTool("env-probe", [
              "const out = {",
              "  secret: process.env.${secretKey} ?? null,",
              "  allowed: process.env.${allowedKey} ?? null,",
              "  toolArgs: process.env.FLECTEN_TOOL_ARGS ?? null,",
              "};",
              "console.log(JSON.stringify(out));",
            ].join("\\n"));
            const toolRes = await runScratchTool("env-probe", { ping: 42 });
            return {
              runnerSecret: process.env.${secretKey} ?? null,
              runnerAllowed: process.env.${allowedKey} ?? null,
              scratchExit: toolRes.exitCode,
              scratchOut: JSON.parse(toolRes.stdout.trim()),
            };
          `,
        },
        makeCtx(cwd, {
          sandbox: new SandboxPolicy({
            workspaceRoot: cwd,
            envAllowlist: ["PATH", allowedKey],
          }),
        }),
      );

      expect(res.ok).toBe(true);
      const value = (res.data as { value: Record<string, unknown> }).value;
      expect(value).toEqual({
        runnerSecret: null,
        runnerAllowed: "allowed-value",
        scratchExit: 0,
        scratchOut: {
          secret: null,
          allowed: "allowed-value",
          toolArgs: JSON.stringify({ ping: 42 }),
        },
      });
    } finally {
      if (prevSecret === undefined) delete process.env[secretKey];
      else process.env[secretKey] = prevSecret;
      if (prevAllowed === undefined) delete process.env[allowedKey];
      else process.env[allowedKey] = prevAllowed;
    }
  });

  test("does not leak host secrets when context.env is explicitly provided or when no sandbox is configured", async () => {
    const cwd = await tempDir();
    const secretKey = "FLECTEN_BATCH_EXEC_UNSANDBOXED_SECRET";
    const prevSecret = process.env[secretKey];
    process.env[secretKey] = "must-not-leak";

    try {
      const withExplicitEnv = await runBatchExec(
        {
          code: `return { secret: process.env.${secretKey} ?? null, custom: process.env.CUSTOM_ONLY ?? null };`,
        },
        makeCtx(cwd, { env: { CUSTOM_ONLY: "yes" } }),
      );
      expect(withExplicitEnv.ok).toBe(true);
      expect((withExplicitEnv.data as { value: unknown }).value).toEqual({
        secret: null,
        custom: "yes",
      });

      const withDefaultAllowlist = await runBatchExec(
        {
          code: `return { secret: process.env.${secretKey} ?? null, hasPwd: Boolean(process.env.PWD) };`,
        },
        makeCtx(cwd),
      );
      expect(withDefaultAllowlist.ok).toBe(true);
      expect((withDefaultAllowlist.data as { value: unknown }).value).toEqual({
        secret: null,
        hasPwd: true,
      });
    } finally {
      if (prevSecret === undefined) delete process.env[secretKey];
      else process.env[secretKey] = prevSecret;
    }
  });

  test("wraps both runner and scratch tool commands through osSandbox and passes required readOnlyPaths", async () => {
    const cwd = await tempDir();
    const captured: SandboxCommandOptions[] = [];
    const deps: BatchExecSandboxDeps = {
      detect: () => ({ kind: "bubblewrap", command: "/mock/bwrap", reason: "mock" }),
      wrap: (options) => {
        captured.push(options);
        return [options.command, ...options.args];
      },
    };

    const res = await runBatchExec(
      {
        code: `
          await saveScratchTool("echo-args", "console.log(process.env.FLECTEN_TOOL_ARGS);");
          const out = await runScratchTool("echo-args", { ok: true });
          return out.stdout.trim();
        `,
      },
      makeCtx(cwd, {
        osSandbox: {
          enabled: true,
          workspaceRoot: cwd,
          allowNetwork: false,
          envAllowlist: ["PATH"],
          readDeniedPaths: ["secrets"],
        },
      }),
      deps,
    );

    expect(res.ok).toBe(true);
    expect((res.data as { value: unknown }).value).toBe('{"ok":true}');
    expect(captured).toHaveLength(2);

    const [runnerOpts, scratchOpts] = captured;
    expect(runnerOpts?.workspaceRoot).toBe(cwd);
    expect(runnerOpts?.allowNetwork).toBe(false);
    expect(runnerOpts?.readDeniedPaths).toEqual(["secrets"]);
    expect(runnerOpts?.readOnlyPaths).toContain(dirname(process.execPath));
    expect(runnerOpts?.readOnlyPaths).toContain(
      join(cwd, ".flecten-scratch", "s_batch_sandbox", "batch-exec"),
    );

    expect(scratchOpts?.workspaceRoot).toBe(cwd);
    expect(scratchOpts?.allowNetwork).toBe(false);
    expect(scratchOpts?.readOnlyPaths).toContain(dirname(process.execPath));
    expect(scratchOpts?.readOnlyPaths).toContain(
      join(cwd, ".flecten-scratch", "s_batch_sandbox", "tools"),
    );
  });

  test("prepareBatchExecSpawn produces bubblewrap args, seatbelt profile, and fails closed when unavailable", async () => {
    const cwd = await tempDir();
    const scriptDir = join(cwd, "runner");
    const baseCtx = makeCtx(cwd, {
      osSandbox: {
        enabled: true,
        workspaceRoot: cwd,
        allowNetwork: false,
        envAllowlist: ["PATH"],
      },
    });

    const unavailable = prepareBatchExecSpawn(
      [process.execPath, "run", join(scriptDir, "a.ts")],
      scriptDir,
      baseCtx,
      undefined,
      { detect: () => ({ kind: "none", reason: "bwrap missing" }) },
    );
    expect(unavailable).toEqual({ ok: false, error: "OS sandbox unavailable: bwrap missing" });

    const bwrap = prepareBatchExecSpawn(
      [process.execPath, "run", join(scriptDir, "a.ts")],
      scriptDir,
      baseCtx,
      undefined,
      { detect: () => ({ kind: "bubblewrap", command: "/usr/bin/bwrap", reason: "mock" }) },
    );
    expect(bwrap.ok).toBe(true);
    if (bwrap.ok) {
      expect(bwrap.cmd[0]).toBe("/usr/bin/bwrap");
      expect(bwrap.cmd).toContain("--unshare-net");
      expect(bwrap.cmd).toContain("--die-with-parent");
      expect(bwrap.cmd).toContain(process.execPath);
    }

    const seatbelt = prepareBatchExecSpawn(
      [process.execPath, "run", join(scriptDir, "a.ts")],
      scriptDir,
      baseCtx,
      { FLECTEN_TOOL_ARGS: '{"x":1}' },
      { detect: () => ({ kind: "seatbelt", command: "/usr/bin/sandbox-exec", reason: "mock" }) },
    );
    expect(seatbelt.ok).toBe(true);
    if (seatbelt.ok) {
      expect(seatbelt.cmd[0]).toBe("/usr/bin/sandbox-exec");
      expect(seatbelt.cmd[1]).toBe("-p");
      const normalize = (value: string) =>
        value.replace(/\\\\/g, "/").replace(/\\/g, "/").toLowerCase();
      const profile = normalize(seatbelt.cmd[2] ?? "");
      expect(profile).toContain(normalize(dirname(process.execPath)));
      expect(profile).toContain(normalize(scriptDir));
      expect(seatbelt.cmd[2]).toContain("(deny network*)");
      expect(seatbelt.env.FLECTEN_TOOL_ARGS).toBe('{"x":1}');
    }
  });

  test.skipIf(detectSandbox().kind === "none")(
    "real OS sandbox runs batch_exec and scratch tools without leaking host secrets",
    async () => {
      const cwd = await tempDir();
      const secretKey = "FLECTEN_REAL_SANDBOX_BATCH_SECRET";
      const prevSecret = process.env[secretKey];
      process.env[secretKey] = "real-sandbox-secret";

      try {
        const res = await runBatchExec(
          {
            code: `
              await saveScratchTool("probe", "console.log(JSON.stringify({ secret: process.env.${secretKey} ?? null, args: JSON.parse(process.env.FLECTEN_TOOL_ARGS || '{}') }));");
              const out = await runScratchTool("probe", { n: 7 });
              return {
                runnerSecret: process.env.${secretKey} ?? null,
                scratchExit: out.exitCode,
                scratch: JSON.parse(out.stdout.trim()),
              };
            `,
          },
          makeCtx(cwd, {
            osSandbox: {
              enabled: true,
              workspaceRoot: cwd,
              allowNetwork: false,
              envAllowlist: ["PATH"],
            },
          }),
        );
        expect(res.ok).toBe(true);
        expect((res.data as { value: unknown }).value).toEqual({
          runnerSecret: null,
          scratchExit: 0,
          scratch: { secret: null, args: { n: 7 } },
        });
      } finally {
        if (prevSecret === undefined) delete process.env[secretKey];
        else process.env[secretKey] = prevSecret;
      }
    },
  );
});

describe("available-tools batch_exec shell permission mapping", () => {
  test("hides batch_exec from tool specs when shell action is unconditionally denied", () => {
    const tools = new ToolRegistry(builtinTools(), { limits });
    const deniedShell = new PermissionEngine({
      rules: [{ action: "shell", policy: "deny" }],
    });
    const hidden = hiddenToolSpecs(tools, { cwd: "/tmp", permissions: deniedShell });
    expect(hidden.has("bash")).toBe(true);
    expect(hidden.has("batch_exec")).toBe(true);

    const allowedShell = new PermissionEngine({
      rules: [{ action: "shell", policy: "allow" }],
    });
    const visibleHidden = hiddenToolSpecs(tools, { cwd: "/tmp", permissions: allowedShell });
    expect(visibleHidden.has("batch_exec")).toBe(false);
  });
});

test("the batch LSP shorthand forwards the requested 1-based column", async () => {
  const cwd = await tempDir();
  let input: unknown;
  const result = await runBatchExec(
    { code: 'return await lsp("hover", "a.ts", 2, 17)' },
    makeCtx(cwd, {
      invokeTool: async (_tool, args) => {
        input = args;
        return { ok: true, output: "ok" };
      },
    }),
  );
  expect(result.ok).toBe(true);
  expect(input).toEqual({ op: "hover", path: "a.ts", line: 2, column: 17 });
});
