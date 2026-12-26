import { spawn } from "node:child_process";
import { fileURLToPath } from "node:url";
import electron from "electron";
import { createServer } from "vite";
import { agentRestarter, appProfile, watchCore } from "./dev-agent.mjs";

const server = await createServer();
await server.listen();

const url = server.resolvedUrls?.local?.[0];
if (!url) {
  await server.close();
  throw new Error("Vite did not report a local URL");
}

const main = fileURLToPath(new URL("../shell/main.mjs", import.meta.url));
const env = { ...process.env, FLECTEN_DEV_URL: url };
delete env.ELECTRON_RUN_AS_NODE;

const restart = agentRestarter(appProfile());
let child;
let closing = false;

async function shutdown(code) {
  if (closing) return;
  closing = true;
  await server.close();
  process.exit(code);
}

// The first good build opens the window; every later one replaces the agent behind it.
watchCore(() => {
  if (child) return void restart();
  child = spawn(electron, [main], { stdio: "inherit", env });
  child.on("exit", (code) => {
    shutdown(code ?? 0);
  });
});

for (const signal of ["SIGINT", "SIGTERM"]) {
  process.on(signal, () => {
    child?.kill(signal);
    shutdown(0);
  });
}
