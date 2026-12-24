import { cp, rm, stat } from "node:fs/promises";
import { buildNativeAddon } from "./build-native";

export const AGENT_BINARY_PATH =
  process.platform === "win32" ? "dist/flecten-agent.exe" : "dist/flecten-agent";
// CI measured 0.2.9 at 120.5 (Linux), 126.4 (Windows), 110.1 (macOS Intel) and 101.6 MiB
// (macOS ARM). Lines, Atlas, remote control and image generation in 0.2.10 add 2.05 MiB
// (2,150,400 bytes, same Bun before and after), so every target gets 2 MiB more.
// The agent browser brings playwright-core, 16.6 MiB, so every target gets 17 MiB more.
export function agentSizeBudget(platform: NodeJS.Platform, arch: string = process.arch): number {
  if (platform === "win32") return 146 * 1024 * 1024;
  if (platform === "darwin") return (arch === "arm64" ? 121 : 130) * 1024 * 1024;
  return 140 * 1024 * 1024;
}
export const AGENT_SIZE_BUDGET_BYTES = agentSizeBudget(process.platform);

export function bunBuildTarget(platform: NodeJS.Platform, arch: string): string | undefined {
  const os = platform === "win32" ? "windows" : platform === "darwin" ? "darwin" : "linux";
  if (arch === "x64" || arch === "arm64") return `bun-${os}-${arch}`;
  return undefined;
}

export interface AgentSizeCheck {
  ok: boolean;
  message: string;
}

function mib(bytes: number): string {
  return (bytes / (1024 * 1024)).toFixed(1);
}

export function checkAgentSize(
  sizeBytes: number,
  budgetBytes = AGENT_SIZE_BUDGET_BYTES,
): AgentSizeCheck {
  const size = mib(sizeBytes);
  const budget = mib(budgetBytes);
  if (sizeBytes > budgetBytes) {
    return {
      ok: false,
      message: `agent binary is ${size} MiB, over the ${budget} MiB budget. Remove build inputs or justify raising AGENT_SIZE_BUDGET_BYTES in scripts/build-agent.ts.`,
    };
  }
  return { ok: true, message: `agent binary ${size} MiB within the ${budget} MiB budget` };
}

if (import.meta.main) {
  const targetArch = process.env.FLECTEN_TARGET_ARCH?.trim() || process.arch;
  const crossTarget =
    targetArch !== process.arch ? bunBuildTarget(process.platform, targetArch) : undefined;
  const buildEnv = {
    ...process.env,
    FLECTEN_BUILD_POSTHOG_API_KEY: (
      process.env.FLECTEN_POSTHOG_API_KEY ??
      process.env.POSTHOG_API_KEY ??
      ""
    ).trim(),
    FLECTEN_BUILD_POSTHOG_HOST: (
      process.env.FLECTEN_POSTHOG_HOST ??
      process.env.POSTHOG_HOST ??
      "https://eu.i.posthog.com"
    ).trim(),
    FLECTEN_BUILD_COMMIT: (process.env.FLECTEN_COMMIT ?? process.env.GITHUB_SHA ?? "")
      .trim()
      .slice(0, 12),
  };
  const build = Bun.spawnSync({
    cmd: [
      "bun",
      "build",
      "--compile",
      "--minify",
      "--bytecode",
      // Leaves out the bundler, test runner and package manager of the bun command, about 70 MiB.
      "--trim",
      // playwright-core asks for it only for a protocol Flecten never uses.
      "--external",
      "chromium-bidi/*",
      ...(crossTarget ? [`--target=${crossTarget}`] : []),
      "--env=FLECTEN_BUILD_*",
      "src/app/server.ts",
      "--outfile",
      AGENT_BINARY_PATH,
    ],
    env: buildEnv,
    stdout: "inherit",
    stderr: "inherit",
  });

  if (!build.success) {
    process.exit(build.exitCode ?? 1);
  }

  await rm("dist/prompts", { recursive: true, force: true });
  await cp("prompts", "dist/prompts", { recursive: true });
  await rm("dist/module-marketplace", { recursive: true, force: true });
  await buildNativeAddon({ optional: true, targetArch });
  console.log(`built ${AGENT_BINARY_PATH} with dist/prompts`);

  const size = (await stat(AGENT_BINARY_PATH)).size;
  const check = checkAgentSize(size, agentSizeBudget(process.platform, targetArch));
  console.log(check.message);
  if (!check.ok) {
    process.exitCode = 1;
  }
}
