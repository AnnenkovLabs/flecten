// Keeps the core built and running while the app is open in `bun run app:dev`.
import { watch } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
import { locateDaemon, restartDaemon } from "../shell/daemon-client.mjs";
import { preserveUserData } from "../shell/window-state.mjs";
import { buildCore } from "./build-agent";
import { buildJs } from "./build-js";

const SOURCES = ["crates", "js", "schemas"];

/** Builds the core now and after every edit of its sources. `ready` hears of each new agent. */
export function watchCore(ready) {
  const edited = new Set(SOURCES);
  let building = false;
  let timer;

  async function build() {
    if (building) return;
    building = true;
    while (edited.size > 0) {
      const parts = new Set(edited);
      edited.clear();
      const js = parts.delete("js");
      const [core, helper] = await Promise.all([
        parts.size > 0 ? buildCore({ dev: true }) : "unchanged",
        js ? buildJs() : true,
      ]);
      if (core === "failed" || !helper) {
        console.error("[dev] The build failed. The running agent stays as it is.");
      } else if (core === "built" || js || parts.has("schemas")) {
        // A debug build reads `schemas/` from disk, but a running agent has read them already.
        ready();
      }
    }
    building = false;
  }

  function edit(part) {
    edited.add(part);
    // One save makes several events.
    clearTimeout(timer);
    timer = setTimeout(build, 30);
  }

  for (const part of SOURCES) watch(part, { recursive: true }, () => edit(part));
  watch(".", (_event, name) => {
    if (name === "Cargo.toml") edit(name);
  });
  void build();
}

/** The profile that Electron gives the app. */
export function appProfile() {
  const { platform, env } = process;
  let appData = env.XDG_CONFIG_HOME || join(homedir(), ".config");
  if (platform === "darwin") appData = join(homedir(), "Library", "Application Support");
  if (platform === "win32") appData = env.APPDATA;
  let profile = join(appData, "Flecten");
  preserveUserData({
    setName() {},
    getPath: () => appData,
    setPath(_name, path) {
      profile = path;
    },
  });
  return profile;
}

/**
 * Returns a function that moves the daemon of the profile to the newest build. It uses the restart
 * of `Settings > About`, which keeps the window open and refuses while a task runs; then it asks
 * again until the task has ended.
 */
export function agentRestarter(profile, { retryMs = 1_000, log = console.error } = {}) {
  let built = 0;
  let active = false;
  let said = "";

  function say(text) {
    if (text !== said) log(`[dev] ${text}`);
    said = text;
  }

  async function isCurrent() {
    const daemon = await locateDaemon(profile);
    // The app has not started one yet, or starts the new build with its next command.
    if (!daemon) return false;
    const { record } = daemon;
    if (Date.parse(record.startedAt) >= built) return true;
    if (!record.owned) {
      say("The app uses a background service, which does not run this build.");
      return true;
    }
    const target = built;
    if ((await restartDaemon(profile, record)) === "busy") {
      say("The agent is busy. It restarts as soon as it is idle.");
      return false;
    }
    said = "";
    say("The agent runs the new build.");
    return target === built;
  }

  return async function restart() {
    built = Date.now();
    if (active) return;
    active = true;
    while (
      !(await isCurrent().catch((error) => {
        say(error instanceof Error ? error.message : String(error));
      }))
    )
      await sleep(retryMs);
    active = false;
  };
}
