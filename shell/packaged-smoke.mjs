import { existsSync, realpathSync } from "node:fs";
import { join } from "node:path";

/** Runs inside the packaged renderer, exercising the actual preload bridge both ways. */
export async function probeRenderer() {
  const bridge = window.desktop?.agent;
  if (typeof bridge?.send !== "function" || typeof bridge?.onEvent !== "function") {
    throw new Error("packaged preload agent bridge is missing");
  }
  const waitFor = (read, description) => new Promise((resolve, reject) => {
    const observer = new MutationObserver(check);
    const timer = setTimeout(() => { observer.disconnect(); reject(new Error(`packaged ${description} did not become ready`)); }, 10_000);
    function check() {
      const value = read();
      if (!value) return;
      clearTimeout(timer); observer.disconnect(); resolve(value);
    }
    observer.observe(document.documentElement, { childList: true, subtree: true, attributes: true });
    check();
  });
  const status = await new Promise((resolve, reject) => {
    let started = false;
    let accepted = false;
    const timer = setTimeout(() => finish(new Error("packaged renderer did not receive status")), 150_000);
    function finish(error, value) {
      clearTimeout(timer); unsubscribe();
      if (error) reject(error);
      else resolve(value);
    }
    const unsubscribe = bridge.onEvent((event) => {
      if (event.type === "status") finish(undefined, event);
      else if (event.type === "error") finish(new Error(event.message));
      else if (event.type === "storage.migration") {
        if (event.migration.phase === "failed") finish(new Error(event.migration.error));
        else if (event.migration.phase === "required" && !started) {
          started = true;
          bridge.send({ type: "storage.migrate" });
        } else if (event.migration.phase === "complete" && !accepted) {
          accepted = true;
          bridge.send({ type: "storage.accept" });
        }
      }
    });
    bridge.send({ type: "hello" });
  });
  await waitFor(() => {
    const prompt = document.querySelector('#prompt[contenteditable="true"]');
    return prompt && prompt.getBoundingClientRect().width > 0;
  }, "composer");
  const model = await waitFor(() => {
    const title = document.querySelector(".model-button")?.getAttribute("data-tooltip");
    return title?.endsWith(` · ${status.model}`) ? title : null;
  }, "model");
  return { status, renderer: { ready: true, preload: true, composer: true, model } };
}

export function bundledAgent(command, resourcesPath, packaged, platform = process.platform) {
  if (!packaged) throw new Error("packaged smoke requires an installed package");
  const suffix = platform === "win32" ? ".exe" : "";
  const expected = join(resourcesPath, `flecten-agent${suffix}`);
  const actualPath = realpathSync(command);
  const expectedPath = realpathSync(expected);
  const same =
    platform === "win32"
      ? actualPath.toLowerCase() === expectedPath.toLowerCase()
      : actualPath === expectedPath;
  if (!same) {
    throw new Error("packaged smoke must run the bundled agent executable");
  }
  if (!existsSync(join(resourcesPath, `flecten-js${suffix}`))) {
    throw new Error("the package has no flecten-js beside the agent");
  }
  return { command: actualPath, expected: expectedPath, packaged: true };
}

export function smokeRenderer(win) {
  return win.webContents.executeJavaScript(`(${probeRenderer.toString()})()`);
}
