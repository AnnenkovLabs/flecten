import type {
  Computer,
  ComputerErrorCode,
  ComputerLoad,
  ComputerRoute,
  ComputerStep,
} from "../../../../shared/computers";
import type { MoveErrorCode, MoveLook, MovePhaseSchema } from "../../../../shared/moves";
import { formatBytes } from "../composer/queue";
import { i18n, t } from "../i18n.svelte";

/** Every reason says what to do next. `name` is the computer or host, `detail` the core message. */
const ERRORS: Record<ComputerErrorCode, (name: string, detail: string) => string> = {
  bad_address: () =>
    t("That address does not look right. Paste the whole link from the other computer."),
  unreachable: () =>
    t(
      "That computer did not answer. Check that Flecten is open there and that both computers are in the same network, or use a Tailscale or Cloudflare link.",
    ),
  tls: () =>
    t(
      "This computer does not trust the certificate of that address. Use the link exactly as the other computer shows it.",
    ),
  bad_code: () =>
    t("The code was already used or has expired. Make a new link on the other computer."),
  version: () => t("Flecten on that computer is too old. Update it there, then try again."),
  refused: () => t("That computer refused the connection. Make a new link there and try again."),
  self: () => t("That link leads back to this computer. Copy it on the other one."),
  known: () => t("This computer is already in the list."),
  ssh_client: () => t("SSH is not installed on this computer."),
  ssh_unreachable: () =>
    t("SSH could not reach that computer. Check the name and that it is turned on."),
  ssh_login: () =>
    t(
      "That computer asks for a password or refused the key. Set up an SSH key for it, then try again.",
    ),
  ssh_host_key: () =>
    t(
      "The key of that computer is new or has changed. Connect once in a terminal to confirm it, then try again.",
    ),
  ssh_missing: (name) =>
    t(
      "Flecten is not on {0} yet. Install it in your home folder there? Administrator rights are not needed.",
      [name],
    ),
  ssh_unsupported: () =>
    t(
      "Flecten can be installed over SSH only on Linux. Install the app there and add it with a link.",
    ),
  ssh_install: (_, detail) => `${t("Flecten could not be installed there.")} ${detail}`.trim(),
  ssh_start: (_, detail) => `${t("Flecten could not start there.")} ${detail}`.trim(),
};

/** Without a named reason the plain core message is all there is. */
export function computerErrorText(
  code: ComputerErrorCode | undefined,
  name: string,
  detail: string,
): string {
  return code ? ERRORS[code](name, detail) : detail || t("Could not connect. Try again.");
}

const STEPS: Record<ComputerStep, () => string> = {
  connecting: () => t("Connecting"),
  checking: () => t("Looking for Flecten"),
  installing: () => t("Installing Flecten"),
  starting: () => t("Starting it"),
  pairing: () => t("Pairing"),
};
export const stepText = (step: ComputerStep) => STEPS[step]();

/** The one thing worth saying under a row, or nothing. `version` is that of this computer. */
export function computerHint(computer: Computer, version: string, seen: string): string {
  const { name, status } = computer;
  if (status === "offline") {
    const retrying = t("Not reachable. Flecten keeps trying.");
    return seen ? `${retrying} ${t("Last seen {0}", [seen])}` : retrying;
  }
  if (status === "refused")
    return t("{0} removed this computer. Remove it here and add it again.", [name]);
  if (status === "outdated")
    return t("Flecten there is too old for this. Update it to the version here.");
  if (status === "online" && computer.version && version && computer.version !== version)
    return t("Runs {0}, here is {1}. Update it when it is convenient.", [
      computer.version,
      version,
    ]);
  if (!computer.secure)
    return t("The connection is not encrypted. Use it only in a network you trust.");
  return "";
}

/** Updating goes over SSH, and only when the two computers disagree. */
export function canUpdate(computer: Computer, version: string): boolean {
  if (computer.route !== "ssh") return false;
  if (computer.status === "outdated") return true;
  return !!computer.version && !!version && computer.version !== version;
}

/** Why a chat cannot move, and what to do about it. `name` is the other computer. */
const MOVE_ERRORS: Record<MoveErrorCode, (name: string) => string> = {
  busy: () => t("The chat is still busy. Stop it or answer what it asks, then try again."),
  fixed: () => t("Lines chats and chats that already moved stay where they are."),
  no_git: () => t("Git is missing on one of the two computers. Install it there, then try again."),
  merge: () =>
    t("A merge or rebase is under way in the folder. Finish or cancel it, then try again."),
  submodule: () =>
    t("A submodule has changes that exist only here. Commit and push them, then try again."),
  lfs: () =>
    t("Some changed files are kept by Git LFS and exist only here. Push them, then try again."),
  folder: () =>
    t(
      "The folder has links, special files or too many files. Make it a Git repository, then try again.",
    ),
  too_large: () =>
    t("There is more than 2 GB to send. Commit and push the large files, then try again."),
  no_space: (name) =>
    t("{0} does not have enough free space. Free some there, then try again.", [name]),
  changed: () => t("Files changed while they were packed. Wait until they settle, then try again."),
  offline: (name) => t("{0} is offline. Try again when it is back.", [name]),
  outdated: (name) => t("Flecten on {0} is too old for this. Update it there.", [name]),
  closed: (name) => t("{0} already refused this move. Start it again.", [name]),
  failed: () => t("The move did not work. Try again."),
};
export const moveErrorText = (code: MoveErrorCode, name: string) => MOVE_ERRORS[code](name);

const PHASES: Record<(typeof MovePhaseSchema.options)[number], () => string> = {
  packing: () => t("Packing the chat and its files"),
  sending: () => t("Sending"),
  landing: () => t("Unpacking there"),
  finishing: () => t("Finishing"),
};
/** What is being done now; the size only while there is something on the way. */
export function phaseText(move: {
  phase: keyof typeof PHASES;
  bytes: number;
  total: number;
}): string {
  const phase = PHASES[move.phase]();
  if (move.phase !== "sending" || !move.total) return phase;
  return `${phase}: ${formatBytes(move.bytes)} / ${formatBytes(move.total)}`;
}

/** What goes along with the chat, only the parts there are. */
export function travelText(look: Pick<MoveLook, "branch" | "changed" | "queued">): string {
  const { branch, changed, queued } = look;
  const parts = [
    branch ? t("branch {0}", [branch]) : "",
    changed ? (changed === 1 ? t("1 changed file") : t("{0} changed files", [changed])) : "",
    queued ? (queued === 1 ? t("1 queued message") : t("{0} queued messages", [queued])) : "",
  ].filter(Boolean);
  return parts.length
    ? t("The chat moves with {0}.", [new Intl.ListFormat(i18n.locale).format(parts)])
    : t("The chat and its history move there.");
}

const KINDS: Record<ComputerRoute["kind"], { name: () => string; via: () => string }> = {
  local: { name: () => t("This computer"), via: () => t("on this computer") },
  lan: { name: () => t("Local network"), via: () => t("via the local network") },
  tailscale: { name: () => "Tailscale", via: () => t("via Tailscale") },
  ssh: { name: () => "SSH", via: () => t("via SSH") },
  internet: { name: () => t("Internet"), via: () => t("via the internet") },
};
export const routeName = (route: ComputerRoute) => KINDS[route.kind].name();

/** The way in use and how long it takes, or nothing while there is none. */
export function viaText(computer: Computer): string {
  if (computer.status !== "online") return "";
  const active = computer.routes.find((route) => route.active);
  return [
    active ? KINDS[active.kind].via() : "",
    computer.latencyMs === null ? "" : t("{0} ms", [computer.latencyMs]),
  ]
    .filter(Boolean)
    .join(", ");
}

export function loadText({ running, cores, cpu }: ComputerLoad): string {
  const agents =
    running === 0
      ? t("No agents at work")
      : running === 1
        ? t("1 agent at work")
        : t("{0} agents at work", [running]);
  return `${agents}, ${t("{0} of {1} cores free", [Math.round(cores * (1 - cpu)), cores])}`;
}

export const freeText = (name: string, free: number) =>
  free === 1 ? t("{0}, 1 free core", [name]) : t("{0}, {1} free cores", [name, free]);
