import { type Actor, isHuman } from "../../../shared/actor";
import type { QueueItem } from "../queue/types";
import type { Command } from "../types";
import type { SessionOptions } from "./options";

/** Delegates retain a run's original human authority, which later human steering can revoke. */
export class SessionPermissionIntent {
  #revoke = () => {};
  #read: () => string | undefined = () => undefined;

  forRun(
    options: SessionOptions,
    prompt: string,
    extras: { internal?: boolean; actor?: Actor; continuation?: boolean } = {},
  ) {
    const { internal = false, actor, continuation = false } = extras;
    const human = !internal && !continuation && isHuman(actor) && options.role !== "worker";
    let source = human ? prompt : undefined;
    if (human) {
      this.#revoke();
      this.#revoke = () => {
        source = undefined;
      };
      this.#read = () => source;
    } else if (actor === "agent") {
      // Another agent's task is not covered by what the person asked here before.
      this.#revoke();
    }
    const inheritedSource = options.role === "worker" ? options.permissionIntent?.() : undefined;
    return {
      input: human
        ? { userSource: prompt, allowUserMemory: true }
        : continuation && !internal && isHuman(actor) && options.role !== "worker"
          ? { allowUserMemory: true }
          : inheritedSource
            ? { userSource: inheritedSource, allowUserMemory: true }
            : {},
      read: options.permissionIntent ?? (options.role === "worker" ? () => undefined : this.#read),
    };
  }

  beforeCommand(command: Command, role: SessionOptions["role"], items: readonly QueueItem[]) {
    if (role === "worker") return;
    if (
      (command.type === "queue.add" && command.mode === "steer" && command.actor !== "twin") ||
      (command.type === "queue.edit" &&
        items.some((item) => item.id === command.id && item.mode === "steer")) ||
      (command.type === "queue.send" &&
        items.some((item) => item.id === command.id && item.actor !== "twin"))
    )
      this.#revoke();
  }
}
