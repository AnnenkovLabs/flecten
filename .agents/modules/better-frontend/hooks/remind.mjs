// Reminds once per context window when interface files are written with no guide loaded.
import { mkdir, readFile, rm, writeFile } from "node:fs/promises";
import { homedir } from "node:os";
import { extname, join } from "node:path";

const UI_FILES = new Set([
  ".html", ".css", ".scss", ".sass", ".less", ".svelte", ".vue", ".astro", ".tsx", ".jsx",
]);
const PATCH_HEADERS = ["*** Add File: ", "*** Update File: "];
const REMINDER = `Better Frontend: an interface file was written and no guide is in the context. Call the module tool \`guides\` with the work and step that match before the next interface change. Check this file now: does each control show its possible values with the labels covered, and is monospace used only for code, paths, identifiers and logs?`;

let input = "";
for await (const chunk of process.stdin) input += chunk;
const { event, sessionId, toolName, toolArgs = {}, toolOk } = JSON.parse(input);

const folder = join(process.env.XDG_CACHE_HOME || join(homedir(), ".cache"), "better-frontend");
const marker = join(folder, encodeURIComponent(sessionId));
const written = () => {
  if (typeof toolArgs.path === "string") return [toolArgs.path];
  if (typeof toolArgs.patch !== "string") return [];
  return toolArgs.patch.split("\n").flatMap((line) => {
    const header = PATCH_HEADERS.find((item) => line.startsWith(item));
    return header ? [line.slice(header.length).trim()] : [];
  });
};
const settle = async () => {
  await mkdir(folder, { recursive: true });
  await writeFile(marker, "");
};

if (event === "postCompact") await rm(marker, { force: true });
else if (toolOk && toolName === "mcp_module_better-frontend__runtime_guides") await settle();
else if (toolOk && written().some((path) => UI_FILES.has(extname(path).toLowerCase()))) {
  const settled = await readFile(marker).then(() => true, () => false);
  if (!settled) {
    await settle();
    process.stdout.write(JSON.stringify({ additionalContext: REMINDER }));
  }
}
