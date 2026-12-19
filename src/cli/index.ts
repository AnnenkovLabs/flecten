#!/usr/bin/env bun
import { resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { type AccessMode, AccessModeSchema } from "../../shared/access-mode";
import { DIFFICULTIES, type Difficulty, DifficultySchema } from "../../shared/difficulty";
import { lockProject } from "../app/project-lock";
import { createAppService } from "../app/service";
import type { HarnessArchetype } from "../core/session/model-profile";
import type { Event, RunResult } from "../core/types";
import { isReasoningEffort, type ReasoningEffort } from "../core/types/reasoning";
import { runHostCli } from "../daemon/cli";
import { runAcpBridge } from "./acp";
import { buildAtifTrajectory, type CollectedCliEvent } from "./atif";
import { runCalibrateCli } from "./calibrate";
import { prepareHeadlessRun } from "./headless";

export interface CliOptions {
  prompt?: string;
  cwd: string;
  sessionId?: string;
  provider?: string;
  model?: string;
  outputFormat: "text" | "json" | "stream-json" | "atif";
  mode: "headless" | "acp" | "rpc";
  plan: boolean;
  help: boolean;
  headless: boolean;
  benchmark: boolean;
  singleSession: boolean;
  accessMode?: AccessMode;
  noSandbox: boolean;
  noCheckpoints: boolean;
  noTelemetry: boolean;
  noMemory: boolean;
  noCritic: boolean;
  archetype?: HarnessArchetype;
  stateDir?: string;
  maxTurns?: number;
  maxCostUsd?: number;
  timeoutMs?: number;
  reasoning?: ReasoningEffort;
  difficulty?: Difficulty;
  baseUrl?: string;
  apiKey?: string;
}

const VALID_ARCHETYPES = new Set<string>(["frontier-minimal", "structured-open", "guided-small"]);

function nextValue(argv: readonly string[], index: number, flag: string): string {
  const value = argv[index + 1];
  if (value === undefined) throw new Error(`Missing value for ${flag}`);
  return value;
}

function positiveInt(raw: string, flag: string): number {
  const value = Number(raw);
  if (!Number.isInteger(value) || value <= 0) {
    throw new Error(`Invalid ${flag}: expected a positive integer, got "${raw}"`);
  }
  return value;
}

function positiveNumber(raw: string, flag: string): number {
  const value = Number(raw);
  if (!Number.isFinite(value) || value <= 0) {
    throw new Error(`Invalid ${flag}: expected a positive number, got "${raw}"`);
  }
  return value;
}

export function parseCliArgs(argv: readonly string[]): CliOptions {
  const opts: CliOptions = {
    cwd: process.cwd(),
    outputFormat: "text",
    mode: "headless",
    plan: false,
    help: false,
    headless: false,
    benchmark: false,
    singleSession: true,
    noSandbox: false,
    noCheckpoints: false,
    noTelemetry: false,
    noMemory: false,
    noCritic: false,
  };
  const positional: string[] = [];
  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i] ?? "";
    if (arg === "--") {
      positional.push(...argv.slice(i + 1));
      break;
    }
    if (arg === "-h" || arg === "--help") opts.help = true;
    else if (arg === "--plan") opts.plan = true;
    else if (arg === "--headless") opts.headless = true;
    else if (arg === "--single-session") opts.singleSession = true;
    else if (arg === "--conversation") opts.singleSession = false;
    else if (arg === "--no-sandbox") opts.noSandbox = true;
    else if (arg === "--no-checkpoints") opts.noCheckpoints = true;
    else if (arg === "--no-telemetry") opts.noTelemetry = true;
    else if (arg === "--no-memory") opts.noMemory = true;
    else if (arg === "--no-critic") opts.noCritic = true;
    else if (arg === "--benchmark") {
      opts.benchmark = true;
      opts.headless = true;
      opts.singleSession = true;
      opts.accessMode = "full";
      opts.noSandbox = true;
      opts.noCheckpoints = true;
      opts.noTelemetry = true;
      opts.noMemory = true;
    } else if (arg === "-p" || arg === "--prompt") {
      opts.prompt = nextValue(argv, i, arg);
      i += 1;
    } else if (arg === "--cwd") {
      opts.cwd = resolve(nextValue(argv, i, arg));
      i += 1;
    } else if (arg === "--session") {
      opts.sessionId = nextValue(argv, i, arg);
      i += 1;
    } else if (arg === "--provider") {
      opts.provider = nextValue(argv, i, arg);
      i += 1;
    } else if (arg === "--model") {
      const value = nextValue(argv, i, arg);
      const slash = value.indexOf("/");
      if (slash > 0 && !opts.provider) {
        opts.provider = value.slice(0, slash);
        opts.model = value.slice(slash + 1);
      } else {
        opts.model = value;
      }
      i += 1;
    } else if (arg === "--archetype") {
      const val = nextValue(argv, i, arg);
      if (val !== "auto") {
        if (!VALID_ARCHETYPES.has(val)) throw new Error(`Invalid --archetype: "${val}"`);
        opts.archetype = val as HarnessArchetype;
      }
      i += 1;
    } else if (arg === "--output-format") {
      const val = nextValue(argv, i, arg);
      if (val !== "text" && val !== "json" && val !== "stream-json" && val !== "atif") {
        throw new Error(`Invalid --output-format: "${val}"`);
      }
      opts.outputFormat = val;
      i += 1;
    } else if (arg === "--mode") {
      const val = nextValue(argv, i, arg);
      if (val !== "headless" && val !== "acp" && val !== "rpc") {
        throw new Error(`Invalid --mode: "${val}"`);
      }
      opts.mode = val;
      i += 1;
    } else if (arg === "--access-mode") {
      const val = nextValue(argv, i, arg);
      const parsed = AccessModeSchema.safeParse(val);
      if (!parsed.success) throw new Error(`Invalid --access-mode: "${val}"`);
      opts.accessMode = parsed.data;
      if (parsed.data === "full") opts.noSandbox = true;
      i += 1;
    } else if (arg === "--state-dir") {
      opts.stateDir = resolve(nextValue(argv, i, arg));
      i += 1;
    } else if (arg === "--max-turns") {
      opts.maxTurns = positiveInt(nextValue(argv, i, arg), arg);
      i += 1;
    } else if (arg === "--max-cost") {
      opts.maxCostUsd = positiveNumber(nextValue(argv, i, arg), arg);
      i += 1;
    } else if (arg === "--timeout") {
      opts.timeoutMs = positiveInt(nextValue(argv, i, arg), arg);
      i += 1;
    } else if (arg === "--reasoning") {
      const val = nextValue(argv, i, arg);
      if (!isReasoningEffort(val)) throw new Error(`Invalid --reasoning: "${val}"`);
      opts.reasoning = val;
      i += 1;
    } else if (arg === "--difficulty") {
      const val = DifficultySchema.safeParse(nextValue(argv, i, arg));
      if (!val.success) throw new Error(`Invalid --difficulty: "${argv[i + 1]}"`);
      opts.difficulty = val.data;
      i += 1;
    } else if (arg === "--base-url") {
      opts.baseUrl = nextValue(argv, i, arg);
      i += 1;
    } else if (arg === "--api-key") {
      opts.apiKey = nextValue(argv, i, arg);
      i += 1;
    } else if (arg.startsWith("-")) {
      throw new Error(`Unknown option: ${arg}`);
    } else {
      positional.push(arg);
    }
  }
  if (!opts.prompt && positional.length > 0) opts.prompt = positional.join(" ");
  return opts;
}

const HELP_TEXT = [
  "Flecten Headless CLI",
  "",
  "Usage:",
  '  flecten -p "<prompt>" [options]',
  "  flecten calibrate <model> [options]",
  "  flecten host <start|status|restart|stop|send|tail|close> [options]",
  "  flecten --mode acp [--cwd <dir>]",
  "  flecten --mode rpc [--cwd <dir>]",
  "",
  "Options:",
  "  -p, --prompt <text>           Prompt to execute (or pipe via stdin)",
  "  --cwd <dir>                   Workspace directory (default: current directory)",
  "  --session <id>                Resume an existing session by id",
  "  --provider <id>               Override provider id",
  "  --model <model|provider/id>   Override model (or provider/model)",
  "  --archetype <type>            auto | frontier-minimal | structured-open | guided-small",
  "  --base-url <url>              Override active provider base URL",
  "  --api-key <key>               Override active provider API key",
  "  --reasoning <effort>          none | minimal | low | medium | high | xhigh | max",
  `  --difficulty <mode>           ${DIFFICULTIES.join(" | ")}`,
  "  --output-format <fmt>         text | json | stream-json | atif (default: text)",
  "  --mode <mode>                 headless | acp | rpc (default: headless)",
  "  --single-session              Run single autonomous session (default in headless)",
  "  --conversation                Opt in to Talker/Worker conversation mode",
  "  --headless                    Enable lean UX-free headless prompt and toolset",
  "  --benchmark                   Preset: kinetic minimal/structured benchmark mode",
  "  --no-critic                   Disable independent fresh-context diff critic",
  "  --access-mode <mode>          agent | confirm | full",
  "  --no-sandbox                  Disable OS sandbox for bash/terminal execution",
  "  --no-checkpoints              Disable shell shadow checkpoints",
  "  --no-telemetry                Disable telemetry and diagnostics upload",
  "  --no-memory                   Disable project memory injection and capture",
  "  --state-dir <path>            Store .flecten state outside cwd",
  "  --max-turns <n>               Maximum agent turns",
  "  --max-cost <usd>              Maximum cost budget in USD",
  "  --timeout <ms>                Maximum wall-clock runtime in ms",
  "  --plan                        Start in read-only Plan Mode",
  "  -h, --help                    Show this help",
].join("\n");

async function readPipedStdin(): Promise<string> {
  if (process.stdin.isTTY) return "";
  try {
    return (await new Response(Bun.stdin.stream()).text()).trim();
  } catch {
    return "";
  }
}

export async function runCli(argv: readonly string[]): Promise<number> {
  if (argv[0] === "calibrate") {
    return runCalibrateCli(argv.slice(1));
  }
  if (argv[0] === "host") {
    return runHostCli(argv.slice(1));
  }
  let opts: CliOptions;
  try {
    opts = parseCliArgs(argv);
  } catch (error) {
    process.stderr.write(`${error instanceof Error ? error.message : String(error)}\n`);
    return 2;
  }
  if (opts.help) {
    process.stdout.write(`${HELP_TEXT}\n`);
    return 0;
  }
  if (opts.mode === "rpc") {
    const serverPath = fileURLToPath(new URL("../app/server.ts", import.meta.url));
    const proc = Bun.spawn([process.execPath, serverPath], {
      cwd: opts.cwd,
      stdin: "inherit",
      stdout: "inherit",
      stderr: "inherit",
      env: {
        ...process.env,
        FLECTEN_CWD: opts.cwd,
        ...(opts.stateDir ? { FLECTEN_STATE_DIR: opts.stateDir } : {}),
      },
    });
    return await proc.exited;
  }

  let promptText = "";
  if (opts.mode === "headless") {
    promptText = opts.prompt?.trim() || (await readPipedStdin());
    if (!promptText) {
      process.stderr.write('Error: prompt is required (pass -p "..." or pipe stdin).\n');
      return 2;
    }
  }

  const headlessRun = await prepareHeadlessRun(opts);
  const lock = await lockProject(opts.cwd);
  let service: Awaited<ReturnType<typeof createAppService>> | undefined;
  try {
    service = await createAppService(opts.cwd);
    if (opts.mode === "acp") {
      await runAcpBridge(service, opts.cwd);
      return 0;
    }

    const finalPrompt = opts.plan
      ? `Design a complete implementation plan before making any edits. Do not modify files or run mutating commands in this pass.\n\n${promptText}`
      : promptText;

    const sessionId = opts.sessionId ?? `s_${crypto.randomUUID()}`;
    const info = service.info(sessionId);
    if (
      (opts.provider && opts.provider !== info.provider) ||
      (opts.model && opts.model !== info.model)
    ) {
      await service.setModel({
        sessionId,
        provider: opts.provider ?? info.provider,
        model: opts.model ?? info.model,
      });
    }

    let streamedText = false;
    const collectedEvents: CollectedCliEvent[] = [];
    const unsubscribe = service.session.subscribe((event: Event) => {
      if (event.sessionId && event.sessionId !== sessionId) return;
      if (opts.outputFormat === "atif") {
        collectedEvents.push({ event, ts: new Date().toISOString() });
        return;
      }
      if (opts.outputFormat === "stream-json") {
        process.stdout.write(`${JSON.stringify(event)}\n`);
        return;
      }
      if (opts.outputFormat === "text" && event.type === "message.delta") {
        streamedText = true;
        process.stdout.write(event.text);
      }
    });

    try {
      const raw = (await service.session.send({
        type: "run",
        sessionId,
        prompt: finalPrompt,
        ...(opts.reasoning ? { reasoning: opts.reasoning } : {}),
        ...(opts.difficulty ? { difficulty: opts.difficulty } : {}),
      })) as RunResult;
      if (opts.outputFormat === "atif") {
        const atif = buildAtifTrajectory({
          sessionId,
          provider: opts.provider ?? info.provider,
          model: opts.model ?? info.model,
          prompt: finalPrompt,
          events: collectedEvents,
          result: raw,
        });
        process.stdout.write(`${JSON.stringify(atif, null, 2)}\n`);
      } else if (opts.outputFormat === "json") {
        process.stdout.write(`${JSON.stringify(raw, null, 2)}\n`);
      } else if (opts.outputFormat === "text") {
        if (!streamedText && raw.summary) process.stdout.write(raw.summary);
        process.stdout.write("\n");
      }
      return raw.stopReason === "done" || raw.stopReason === "end" ? 0 : 1;
    } finally {
      unsubscribe();
    }
  } finally {
    await service?.dispose();
    lock.release();
    await headlessRun.cleanup();
  }
}

if (import.meta.main) {
  runCli(process.argv.slice(2))
    .then((code) => process.exit(code))
    .catch((error) => {
      process.stderr.write(`${error instanceof Error ? error.message : String(error)}\n`);
      process.exit(1);
    });
}
