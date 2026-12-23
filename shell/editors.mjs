import { spawn } from "node:child_process";
import { accessSync, constants, statSync } from "node:fs";
import { homedir } from "node:os";
import { delimiter, posix, win32 } from "node:path";

/** In the order they are tried. `commands` are launchers on PATH, `mac` and `windows` app files. */
const EDITORS = [
  {
    name: "VS Code",
    commands: ["code"],
    mac: "Visual Studio Code.app/Contents/Resources/app/bin/code",
    windows: "Microsoft VS Code/Code.exe",
  },
  {
    name: "Cursor",
    commands: ["cursor"],
    mac: "Cursor.app/Contents/Resources/app/bin/cursor",
    windows: "cursor/Cursor.exe",
  },
  {
    name: "Windsurf",
    commands: ["windsurf"],
    mac: "Windsurf.app/Contents/Resources/app/bin/windsurf",
    windows: "Windsurf/Windsurf.exe",
  },
  {
    name: "Zed",
    // Arch and Fedora install Zed as `zeditor`.
    commands: ["zed", "zeditor"],
    mac: "Zed.app/Contents/MacOS/cli",
    windows: "Zed/Zed.exe",
    zed: true,
  },
];

function runnable(file) {
  try {
    accessSync(file, constants.X_OK);
    return statSync(file).isFile();
  } catch {
    return false;
  }
}

/** Where each launcher of an editor could be. A `.cmd` needs a shell, so Windows takes the `.exe`. */
function candidates(editor, platform, env, home) {
  if (platform === "win32") {
    return [env.LOCALAPPDATA && win32.join(env.LOCALAPPDATA, "Programs"), env.ProgramFiles]
      .filter(Boolean)
      .map((root) => win32.join(root, editor.windows));
  }
  const onPath = (env.PATH ?? "")
    .split(delimiter)
    .filter(Boolean)
    .flatMap((dir) => editor.commands.map((command) => posix.join(dir, command)));
  if (platform !== "darwin") return onPath;
  // An app started from the Dock has a short PATH.
  return [...onPath, ...["/Applications", posix.join(home, "Applications")].map((dir) => posix.join(dir, editor.mac))];
}

export function findEditor({ platform = process.platform, env = process.env, home = homedir(), exists = runnable } = {}) {
  for (const editor of EDITORS) {
    const command = candidates(editor, platform, env, home).find(exists);
    if (command) return { ...editor, command };
  }
  return null;
}

export function editorArguments(editor, path, line) {
  if (line === undefined) return [path];
  return editor.zed ? [`${path}:${line}`] : ["-g", `${path}:${line}`];
}

/** Starts the editor with an argument array, never through a shell, and says which one. */
export async function openInEditor(path, line, { find = findEditor, start = spawn } = {}) {
  const editor = find();
  if (!editor) {
    throw new Error(`No editor was found. Install ${EDITORS.map((entry) => entry.name).join(", ")} or add its command to PATH.`);
  }
  const child = start(editor.command, editorArguments(editor, path, line), {
    detached: true,
    stdio: "ignore",
    shell: false,
  });
  await new Promise((resolve, reject) => {
    child.once("spawn", resolve);
    child.once("error", (error) => reject(new Error(`${editor.name} did not start: ${error.message}`)));
  });
  child.unref();
  return { editor: editor.name };
}
