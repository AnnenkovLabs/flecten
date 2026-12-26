import { resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { runBrowserHost } from "./browser/host";
import { runModuleHost } from "./module-host";
import { runPlatformHost } from "./platform/host";
import { redact } from "./redact";
import { runVoiceHost } from "./voice-host";

const USAGE =
  "Usage: flecten-js --script-host <file> | --module-host <entry> | --platform-host | --browser-host | --voice-host <engine folder> [model [language]]";

/** Runs a script, a module server, the services of a module, the browsers or speech recognition. */
async function main(mode: string | undefined, path: string | undefined): Promise<void> {
  if (mode === "--platform-host") return runPlatformHost();
  if (mode === "--browser-host") return runBrowserHost();
  if (mode === "--voice-host") return runVoiceHost(process.argv.slice(3));
  if (!path) throw new Error(USAGE);
  if (mode === "--module-host") return runModuleHost(resolve(path));
  if (mode !== "--script-host") throw new Error(USAGE);
  await import(pathToFileURL(resolve(path)).href);
}

/** A script that does not parse can have several errors, and each names its place. */
function describe(error: unknown): string {
  if (error instanceof AggregateError) return error.errors.map(describe).join("\n");
  const message = error instanceof Error ? error.message : String(error);
  const place = error instanceof BuildMessage ? error.position : null;
  return place ? `${message}\n    at ${place.file}:${place.line}:${place.column}` : message;
}

// Compiled to bytecode, the entry cannot wait at its top level.
main(process.argv[2], process.argv[3]).catch((error: unknown) => {
  process.stderr.write(`${redact(describe(error))}\n`);
  process.exitCode = 1;
});
