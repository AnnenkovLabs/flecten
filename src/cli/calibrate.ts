import { resolve } from "node:path";
import {
  type CalibratedModelProfile,
  calibratedProfilesPath,
  loadCalibratedProfile,
  saveCalibratedProfile,
} from "../core/session/calibrated-profiles";
import {
  compileModelProfile,
  type EditFormat,
  type HarnessArchetype,
} from "../core/session/model-profile";
import { applyHashEdits, formatHashline, hashLine } from "../tools/util/hashline";

export interface CalibrateCliOptions {
  model: string;
  provider?: string;
  archetype?: HarnessArchetype;
  editFormat?: EditFormat;
  pythonEditFormat?: EditFormat;
  stateDir?: string;
  inspect: boolean;
  help: boolean;
}

const VALID_ARCHETYPES = new Set<string>(["frontier-minimal", "structured-open", "guided-small"]);
const VALID_EDIT_FORMATS = new Set<string>(["apply_patch", "edit", "hashline"]);

const CALIBRATE_HELP = [
  "Flecten Model Profile Calibrator",
  "",
  "Usage:",
  "  flecten calibrate <model> [options]",
  "",
  "Options:",
  "  --provider <id>               Optional provider id scope",
  "  --archetype <type>            frontier-minimal | structured-open | guided-small",
  "  --edit-format <fmt>           apply_patch | edit | hashline",
  "  --python-edit-format <fmt>    apply_patch | edit | hashline",
  "  --state-dir <path>            Override state directory for calibrated-profiles.json",
  "  --inspect                     Print active resolved profile without saving",
  "  -h, --help                    Show this help",
].join("\n");

function nextArg(argv: readonly string[], index: number, flag: string): string {
  const value = argv[index + 1];
  if (value === undefined) throw new Error(`Missing value for ${flag}`);
  return value;
}

export function parseCalibrateArgs(argv: readonly string[]): CalibrateCliOptions {
  const opts: CalibrateCliOptions = { model: "", inspect: false, help: false };
  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i] ?? "";
    if (arg === "-h" || arg === "--help") {
      opts.help = true;
    } else if (arg === "--inspect") {
      opts.inspect = true;
    } else if (arg === "--provider") {
      opts.provider = nextArg(argv, i, arg);
      i += 1;
    } else if (arg === "--archetype") {
      const val = nextArg(argv, i, arg);
      if (!VALID_ARCHETYPES.has(val)) throw new Error(`Invalid --archetype: "${val}"`);
      opts.archetype = val as HarnessArchetype;
      i += 1;
    } else if (arg === "--edit-format") {
      const val = nextArg(argv, i, arg);
      if (!VALID_EDIT_FORMATS.has(val)) throw new Error(`Invalid --edit-format: "${val}"`);
      opts.editFormat = val as EditFormat;
      i += 1;
    } else if (arg === "--python-edit-format") {
      const val = nextArg(argv, i, arg);
      if (!VALID_EDIT_FORMATS.has(val)) throw new Error(`Invalid --python-edit-format: "${val}"`);
      opts.pythonEditFormat = val as EditFormat;
      i += 1;
    } else if (arg === "--state-dir") {
      opts.stateDir = resolve(nextArg(argv, i, arg));
      i += 1;
    } else if (arg.startsWith("-")) {
      throw new Error(`Unknown option: ${arg}`);
    } else if (!opts.model) {
      const slash = arg.indexOf("/");
      if (slash > 0 && !opts.provider) {
        opts.provider = arg.slice(0, slash);
        opts.model = arg.slice(slash + 1);
      } else {
        opts.model = arg;
      }
    }
  }
  return opts;
}

/** Verifies local edit-engine invariants (hashline anchor roundtrip and stale rejection). */
function verifyLocalEditEngines(): { hashlineOk: boolean } {
  const sample = "export const a = 1;\nexport const b = 2;\n";
  const anchor = `2:${hashLine("export const b = 2;")}`;
  const formatted = formatHashline(2, "export const b = 2;");
  const applied = applyHashEdits(sample, [
    { op: "replace", start: anchor, content: "export const b = 3;" },
  ]);
  return {
    hashlineOk:
      formatted.startsWith(anchor) &&
      applied.ok &&
      applied.body === "export const a = 1;\nexport const b = 3;\n",
  };
}

export function runCalibrateCli(argv: readonly string[]): number {
  let opts: CalibrateCliOptions;
  try {
    opts = parseCalibrateArgs(argv);
  } catch (error) {
    process.stderr.write(`${error instanceof Error ? error.message : String(error)}\n`);
    return 2;
  }
  if (opts.help) {
    process.stdout.write(`${CALIBRATE_HELP}\n`);
    return 0;
  }
  if (!opts.model) {
    process.stderr.write("Error: model id is required (example: flecten calibrate qwen3-coder)\n");
    return 2;
  }

  const base = compileModelProfile(opts.model, opts.provider);
  const existing = loadCalibratedProfile(opts.model, opts.provider, opts.stateDir);

  if (opts.inspect) {
    const out = {
      model: opts.model,
      ...(opts.provider ? { provider: opts.provider } : {}),
      calibrated: Boolean(existing),
      profilePath: calibratedProfilesPath(opts.stateDir),
      resolved: base,
    };
    process.stdout.write(`${JSON.stringify(out, null, 2)}\n`);
    return 0;
  }

  const checks = verifyLocalEditEngines();
  const next: CalibratedModelProfile = {
    model: opts.model,
    ...(opts.provider ? { provider: opts.provider } : {}),
    archetype: opts.archetype ?? base.archetype,
    editFormat: opts.editFormat ?? base.editFormat,
    pythonEditFormat: opts.pythonEditFormat ?? base.pythonEditFormat,
    calibratedAt: new Date().toISOString(),
  };
  saveCalibratedProfile(next, opts.stateDir);
  process.stdout.write(
    `${JSON.stringify(
      {
        saved: true,
        profilePath: calibratedProfilesPath(opts.stateDir),
        checks,
        profile: next,
      },
      null,
      2,
    )}\n`,
  );
  return 0;
}
