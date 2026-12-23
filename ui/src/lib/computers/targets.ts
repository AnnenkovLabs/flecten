import type { Computer } from "../../../../shared/computers";
import { t } from "../i18n.svelte";
import type { MoveFrom } from "./api";
import { score } from "./choice";
import { moves } from "./moves.svelte";
import { computers } from "./store.svelte";

export interface Folder {
  cwd: string;
  name: string;
}

/** A computer a chat could continue on. */
export interface Target {
  /** Absent for this computer. */
  location: string | undefined;
  name: string;
  state: "ready" | "connecting" | "offline" | "old";
  /** The folder the chat once left there, then those of the same repository. */
  folders: Folder[];
  computer: Computer | undefined;
}

function state(computer: Computer): Target["state"] {
  if (computer.status === "offline" || computer.status === "refused") return "offline";
  if (computer.status === "connecting") return "connecting";
  return computer.status === "online" && computer.features.includes("move") ? "ready" : "old";
}

/** Every computer but the one the chat is on. */
export function moveTargets(
  from: MoveFrom,
  sessionId: string,
  repository: string | null,
): Target[] {
  const folders = (location: string | undefined): Folder[] => {
    const projects = location
      ? (computers.known[location]?.projects ?? [])
      : computers.local().filter((project) => !project.location);
    const left = projects.filter(
      ({ path }) =>
        moves.mark({ cwd: path, ...(location ? { location } : {}) }, sessionId)?.state === "left",
    );
    const same = projects.filter(
      (project) => repository && project.repository === repository && !left.includes(project),
    );
    return [...left, ...same].map((project) => ({ cwd: project.path, name: project.name }));
  };
  const self: Target = {
    location: undefined,
    name: t("This computer"),
    state: "ready",
    folders: folders(undefined),
    computer: undefined,
  };
  return [
    ...(from.location ? [self] : []),
    ...computers.list
      .filter((computer) => computer.id !== from.location)
      .map((computer) => ({
        location: computer.id,
        name: computer.name,
        state: state(computer),
        folders: folders(computer.id),
        computer,
      })),
  ];
}

/** The one chosen beforehand: with the folder first, then the one with the most free power. */
export function bestTarget(targets: readonly Target[], model: string | null): Target | undefined {
  const rank = ({ computer, folders }: Target) => {
    const load = computer ? computer.load : computers.load;
    const weight = computer ? (computers.choice.weights[computer.id] ?? 1) : 1;
    const has = !computer || !model || Boolean(computer.models?.includes(model));
    return [folders.length ? 1 : 0, has ? 1 : 0, load ? score(load, weight) : 0];
  };
  return targets
    .filter((target) => target.state === "ready")
    .map((target) => ({ target, rank: rank(target) }))
    .sort((left, right) => {
      const at = left.rank.findIndex((value, index) => value !== right.rank[index]);
      return at < 0 ? 0 : (right.rank[at] as number) - (left.rank[at] as number);
    })[0]?.target;
}
