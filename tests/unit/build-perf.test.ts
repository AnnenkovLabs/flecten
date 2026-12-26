import { afterEach, describe, expect, test } from "bun:test";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { bunBuildTarget } from "../../scripts/build-agent";
import { checkGlibc, newestGlibc, zigEnv } from "../../scripts/glibc";
import { type RustCrate, rustNotices } from "../../scripts/rust-crates";
import { rustTargetTriple } from "../../scripts/rust-target";
import { AGENT_SIZE_BUDGET_BYTES, checkSize, jsSizeBudget } from "../../scripts/size-budget";

const require = createRequire(import.meta.url);
const { checkArtifactSize, INSTALLER_BUDGET_BYTES } =
  require("../../scripts/artifact-budget.mjs") as {
    checkArtifactSize(name: string, bytes: number): void;
    INSTALLER_BUDGET_BYTES: number;
  };

test("release installer budget rejects oversized packages before publishing checksums", () => {
  for (const name of ["Flecten.AppImage", "Flecten.dmg", "Flecten.zip", "Flecten.exe"]) {
    expect(() => checkArtifactSize(name, INSTALLER_BUDGET_BYTES)).not.toThrow();
    expect(() => checkArtifactSize(name, INSTALLER_BUDGET_BYTES + 1)).toThrow("installer budget");
  }
  expect(() => checkArtifactSize("sbom.json", INSTALLER_BUDGET_BYTES + 1)).not.toThrow();
});

interface StartupSummary {
  p50Ms: number;
  p95Ms: number;
  budgetMs: number;
  ok: boolean;
}

interface StartupResult extends StartupSummary {
  samples: number[];
}

const startup = require("../../scripts/measure-startup.mjs") as {
  measureStartup: (
    binary: string,
    options?: { iterations?: number; budgetMs?: number; args?: string[] },
  ) => Promise<StartupResult>;
  summarizeStartup: (samples: number[], budgetMs?: number) => StartupSummary;
  formatStartupReport: (samples: number[], budgetMs?: number) => string;
  parseStartupReport: (text: string) => StartupSummary;
};

const dirs: string[] = [];

afterEach(() => {
  while (dirs.length > 0) {
    const dir = dirs.pop();
    if (dir) rmSync(dir, { recursive: true, force: true });
  }
});

describe("cross-compilation target helpers", () => {
  test("maps darwin x64 targets for Bun and Cargo", () => {
    expect(bunBuildTarget("darwin", "x64")).toBe("bun-darwin-x64");
    expect(bunBuildTarget("darwin", "arm64")).toBe("bun-darwin-arm64");
    expect(bunBuildTarget("linux", "x64")).toBe("bun-linux-x64");
    expect(bunBuildTarget("win32", "x64")).toBe("bun-windows-x64");
    expect(bunBuildTarget("darwin", "ia32")).toBeUndefined();
    expect(rustTargetTriple("darwin", "x64")).toBe("x86_64-apple-darwin");
    expect(rustTargetTriple("darwin", "arm64")).toBe("aarch64-apple-darwin");
    expect(rustTargetTriple("linux", "x64")).toBe("x86_64-unknown-linux-gnu");
    expect(rustTargetTriple("win32", "x64")).toBe("x86_64-pc-windows-msvc");
    expect(rustTargetTriple("darwin", "ia32")).toBeUndefined();
  });
});

describe("glibc of a Linux release", () => {
  const needs = (...versions: string[]) =>
    `required from libc.so.6:\n${versions.map((version) => `    0x0 0x00 19 GLIBC_${version}`).join("\n")}\n    0x0 0x00 20 GLIBC_PRIVATE\n`;

  test("compares versions as numbers", () => {
    expect(newestGlibc(needs("2.2.5", "2.17", "2.9"))).toBe("2.17");
    expect(newestGlibc("static program")).toBeUndefined();
  });

  test("refuses to package an agent that needs a newer one", () => {
    expect(checkGlibc("dist/flecten-agent", needs("2.2.5", "2.28"))).toBe("2.28");
    expect(() => checkGlibc("dist/flecten-agent", needs("2.17", "2.34"))).toThrow(
      "dist/flecten-agent needs glibc 2.34",
    );
  });

  test("hands zig to cargo as compiler and linker of the target", () => {
    const env = zigEnv("arm64");
    expect(env.FLECTEN_ZIG_TARGET).toBe("aarch64-linux-gnu.2.28");
    expect(env.CC_aarch64_unknown_linux_gnu).toEndWith("zig-cc.sh");
    expect(env.CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER).toEndWith("zig-cc.sh");
  });
});

test("the notices name every crate and hold each licence text once", () => {
  const root = mkdtempSync(join(tmpdir(), "flecten-notices-"));
  dirs.push(root);
  const crate = (name: string, license: string, files: Record<string, string> = {}): RustCrate => {
    const dir = join(root, name);
    mkdirSync(dir);
    for (const [file, text] of Object.entries(files)) writeFileSync(join(dir, file), text);
    return {
      name,
      version: "1.0.0",
      license,
      authors: ["Ann"],
      repository: `https://x/${name}`,
      dir,
    };
  };
  const own = crate("own", "MIT", { "LICENSE-MIT": "Copyright Own\nterms" });
  const part = { ...crate("own-part", "MIT"), repository: own.repository };
  const same = crate("same", "MIT", { LICENCE: "Copyright  Own\r\nterms\n" });
  const notices = rustNotices([own, part, same, crate("bare", "Apache-2.0 OR MIT")]);
  expect(notices).toContain("- own-part 1.0.0: MIT, https://x/own");
  expect(notices).toContain("### own 1.0.0, own-part 1.0.0, same 1.0.0");
  expect(notices.split("Copyright Own").length).toBe(2);
  expect(notices).toContain("Copyright (c) Ann");
  expect(() => rustNotices([crate("strange", "Zlib")])).toThrow("strange 1.0.0");
});

describe("size budgets", () => {
  test("a larger Bun runtime does not raise the limit on smaller targets", () => {
    const linux = jsSizeBudget("linux", "x64");
    expect(jsSizeBudget("win32", "x64")).toBeGreaterThan(linux);
    expect(jsSizeBudget("darwin", "x64")).toBeLessThan(linux);
    expect(jsSizeBudget("darwin", "arm64")).toBeLessThan(jsSizeBudget("darwin", "x64"));
  });

  test("a program at the budget is accepted and one byte more is not", () => {
    const budget = `the ${(AGENT_SIZE_BUDGET_BYTES / 1024 / 1024).toFixed(1)} MiB budget`;
    const fits = checkSize("flecten-agent", AGENT_SIZE_BUDGET_BYTES, AGENT_SIZE_BUDGET_BYTES);
    expect(fits.ok).toBe(true);
    expect(fits.message).toContain(`within ${budget}`);
    const over = checkSize("flecten-agent", AGENT_SIZE_BUDGET_BYTES + 1, AGENT_SIZE_BUDGET_BYTES);
    expect(over.ok).toBe(false);
    expect(over.message).toContain(`over ${budget}`);
    expect(over.message).toContain("Remove build inputs");
  });
});

describe("startup measurement output", () => {
  test("round-trips the formatted report", () => {
    const report = startup.formatStartupReport([900, 700, 610], 1_000);
    expect(report).toContain("startup run 1: 900ms");
    expect(startup.parseStartupReport(report)).toEqual({
      p50Ms: 700,
      p95Ms: 900,
      budgetMs: 1_000,
      ok: true,
    });
  });

  test("reports a p95 budget miss", () => {
    const report = startup.formatStartupReport([500, 700, 900], 800);
    expect(report).toContain("status=fail");
    expect(startup.parseStartupReport(report).ok).toBe(false);
    expect(startup.summarizeStartup([500, 700, 900], 800)).toEqual({
      p50Ms: 700,
      p95Ms: 900,
      budgetMs: 800,
      ok: false,
    });
  });

  test("rejects output without a summary", () => {
    expect(() => startup.parseStartupReport("startup run 1: 900ms")).toThrow(
      "cold start summary line missing",
    );
    expect(() =>
      startup.parseStartupReport("cold start p50=1ms p95=nope budget=2ms status=ok"),
    ).toThrow("invalid p95");
  });
});

describe("startup measurement", () => {
  test("measures a fake sidecar and enforces the budget", async () => {
    const dir = mkdtempSync(join(tmpdir(), "flecten-startup-fake-"));
    dirs.push(dir);
    const fake = join(dir, "fake-sidecar.mjs");
    writeFileSync(
      fake,
      [
        'import { realpathSync } from "node:fs";',
        'import { join } from "node:path";',
        'const config = join(process.cwd(), "flecten.config.json");',
        "const selected = process.env.FLECTEN_CONFIG;",
        'if (!selected || realpathSync.native(selected) !== realpathSync.native(config)) throw new Error("startup config is not isolated");',
        'setTimeout(() => process.stdout.write(\'{"type":"status"}\\n\'), 25);',
      ].join("\n"),
    );

    const result = await startup.measureStartup(process.execPath, {
      args: [fake],
      iterations: 2,
      budgetMs: 60_000,
    });

    expect(result.samples).toHaveLength(2);
    for (const ms of result.samples) expect(ms).toBeGreaterThanOrEqual(20);
    expect(result.ok).toBe(true);
    expect(startup.summarizeStartup(result.samples, 1).ok).toBe(false);
  });

  test("reports bootstrap failures instead of waiting for the startup timeout", async () => {
    const dir = mkdtempSync(join(tmpdir(), "flecten-startup-failure-"));
    dirs.push(dir);
    const fake = join(dir, "fake-sidecar.mjs");
    writeFileSync(
      fake,
      [
        'console.log(JSON.stringify({ type: "storage.migration", migration: { phase: "failed", error: "fixture storage denied" } }));',
        "setInterval(() => {}, 1000);",
      ].join("\n"),
    );
    await expect(
      startup.measureStartup(process.execPath, { args: [fake], iterations: 1 }),
    ).rejects.toThrow("fixture storage denied");
  });
});
