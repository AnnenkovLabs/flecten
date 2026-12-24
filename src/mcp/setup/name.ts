import { isIP } from "node:net";
import { basename } from "node:path";

const PREFIX_LABELS = new Set(["mcp", "api", "www", "docs"]);
/** Labels that belong to the public suffix before a country code, as in `co.uk`. */
const SECOND_LEVEL = new Set(["co", "com", "net", "org"]);
const PACKAGE_RUNNERS = new Set(["npx", "bunx", "uvx", "pipx", "pnpx"]);
const DOCKER_VALUE_FLAGS = new Set([
  ..."-e --env -v --volume -p --publish --name --network --mount -w --workdir -u --user".split(" "),
  ..."--entrypoint --platform --env-file -l --label --add-host -m --memory --cpus --pull".split(
    " ",
  ),
  ..."--restart -h --hostname --cap-add --cap-drop --security-opt --device --tmpfs".split(" "),
  ..."--ulimit --log-driver --gpus --shm-size --runtime --ipc --pid --dns".split(" "),
]);

const capital = (word: string) => word.charAt(0).toUpperCase() + word.slice(1);

export function remoteName(url: string): string {
  let host: string;
  try {
    host = new URL(url).hostname;
  } catch {
    return "server";
  }
  if (!host.includes(".") || host.startsWith("[") || isIP(host)) return host || "server";
  const labels = host.split(".");
  const top = labels.pop() ?? "";
  if (labels.length > 1 && top.length === 2 && SECOND_LEVEL.has(labels.at(-1) ?? "")) labels.pop();
  while (labels.length > 1 && PREFIX_LABELS.has(labels[0] ?? "")) labels.shift();
  return capital(labels.at(-1) ?? host);
}

/** The image of a `docker run` line and the variables it forwards by name. */
export function dockerRun(args: readonly string[]): { image?: string; forwarded: string[] } {
  const forwarded: string[] = [];
  if (args[0] !== "run") return { forwarded };
  for (let index = 1; index < args.length; index += 1) {
    const arg = args[index] ?? "";
    if (!arg.startsWith("-")) return { image: arg, forwarded };
    if (!DOCKER_VALUE_FLAGS.has(arg)) continue;
    index += 1;
    const value = args[index];
    if ((arg === "-e" || arg === "--env") && value && !value.includes("=")) forwarded.push(value);
  }
  return { forwarded };
}

function packageName(runner: string, args: readonly string[]): string | undefined {
  for (let index = 0; index < args.length; index += 1) {
    const arg = args[index] ?? "";
    if (arg === "-p" || arg === "--package" || arg === "--from") index += 1;
    else if (!arg.startsWith("-") && !(runner === "pipx" && arg === "run")) return arg;
  }
  return undefined;
}

export function localName(command: string, args: readonly string[]): string {
  const program = basename(command);
  if (PACKAGE_RUNNERS.has(program)) {
    const full = packageName(program, args);
    if (full) {
      const slash = full.startsWith("@") ? full.indexOf("/") : -1;
      const scope = slash > 0 ? full.slice(1, slash) : "";
      const [rest = ""] = full.slice(slash + 1).split("@");
      const [bare = ""] = rest.split("==");
      const words = bare.split("-").filter((word) => word && word !== "mcp" && word !== "server");
      return capital(words.join(" ") || scope || full);
    }
  }
  if (program === "docker" || program === "podman") {
    const { image } = dockerRun(args);
    const [untagged = ""] = (image?.split("/").at(-1) ?? "").split("@");
    const [name] = untagged.split(":");
    if (name) return name;
  }
  return program || "server";
}
