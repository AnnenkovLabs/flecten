// The largest size of each program of a release. Release builds fail above it.

const MIB = 1024 * 1024;

/** Measured at 51.4 MiB on Linux x64 and 67.7 MiB on Windows. */
export function agentSizeBudget(platform: NodeJS.Platform): number {
  return (platform === "win32" ? 76 : 60) * MIB;
}

/**
 * Measured in CI at 103.2 MiB on Linux x64, 108.2 on Windows, 87.0 on macOS arm64 and 93.5 on macOS
 * x64. The rest differs by the size of the Bun runtime. Playwright and its bytecode take 16 MiB;
 * without bytecode every script would start in 117 ms, not 22.
 */
export function jsSizeBudget(platform: NodeJS.Platform, arch: string = process.arch): number {
  if (platform === "win32") return 112 * MIB;
  if (platform === "darwin") return (arch === "arm64" ? 90 : 96) * MIB;
  return 106 * MIB;
}

export interface SizeCheck {
  ok: boolean;
  message: string;
}

export function checkSize(name: string, sizeBytes: number, budgetBytes: number): SizeCheck {
  const [size, budget] = [sizeBytes, budgetBytes].map((bytes) => (bytes / MIB).toFixed(1));
  if (sizeBytes <= budgetBytes)
    return { ok: true, message: `${name} ${size} MiB within the ${budget} MiB budget` };
  return {
    ok: false,
    message: `${name} is ${size} MiB, over the ${budget} MiB budget. Remove build inputs or justify raising the limit in scripts/size-budget.ts.`,
  };
}
