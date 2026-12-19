import { cp, rm, stat } from "node:fs/promises";
import { buildNativeAddon } from "./build-native";

export const AGENT_BINARY_PATH =
  process.platform === "win32" ? "dist/flecten-agent.exe" : "dist/flecten-agent";
// With Bun 1.4.4 bytecode, 0.2.9's modes, Twin and skill selection bring the Intel
// macOS agent to 110.1 MiB (115,437,024 bytes locally). Round up to the next MiB
// on this target only. Linux x64 still fits at 120.5 MiB.
export function agentSizeBudget(platform: NodeJS.Platform, arch: string = process.arch): number {
  if (platform === "win32") return 127 * 1024 * 1024;
  if (platform === "darwin") return (arch === "arm64" ? 102 : 111) * 1024 * 1024;
  return 121 * 1024 * 1024;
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
