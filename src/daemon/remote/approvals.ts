import type { RemoteAnswer } from "../../../shared/remote";
import { DaemonError } from "../problem";
import type { WorkspaceRegistry } from "../workspaces";

const ANSWER_MS = 30_000;
const KEPT = 200;

export interface Asked {
  computer?: string | undefined;
  cwd: string;
  projectless: boolean;
  sessionId: string;
}

const keyOf = (computer: string | undefined, cwd: string, sessionId: string, id: string) =>
  JSON.stringify([computer ?? "", cwd, sessionId, id]);

/** The approvals a notification may answer by itself: allow once or deny, nothing else. */
export class Approvals {
  readonly #offered = new Map<string, Asked>();

  /** The id for the actions of the notification, or nothing when only the chat may answer. */
  offer(
    approval: { id: string; humanOnly?: boolean | undefined; risks?: unknown[] | undefined },
    asked: Asked,
  ) {
    if (approval.humanOnly || approval.risks?.length) return undefined;
    const { computer, cwd, sessionId } = asked;
    this.#offered.set(keyOf(computer, cwd, sessionId, approval.id), asked);
    // Forgotten ones only lose their buttons: the tap then opens the chat.
    if (this.#offered.size > KEPT) this.#offered.delete(this.#offered.keys().next().value ?? "");
    return approval.id;
  }

  /** Refuses what was never offered and what is no longer open. */
  async answer(registry: WorkspaceRegistry, input: RemoteAnswer) {
    const { computer, project, sessionId, approvalId, allow } = input;
    const key = keyOf(computer, project, sessionId, approvalId);
    const asked = this.#offered.get(key);
    const closed = () => new DaemonError(409, "command_refused", "This approval is not open.");
    if (!asked) throw closed();
    const workspace = registry.open({
      cwd: asked.cwd,
      projectless: asked.projectless,
      ...(asked.computer ? { location: asked.computer } : {}),
    });
    const line = await workspace.request(
      {
        type: "approval.respond",
        id: approvalId,
        sessionId,
        decision: allow ? "allow_once" : "deny",
      },
      ANSWER_MS,
    );
    const reply = JSON.parse(line) as { ok?: unknown; approval?: unknown };
    if (reply.ok !== true) throw new DaemonError(502, "runtime_exited", "The answer did not land.");
    this.#offered.delete(key);
    // The runtime answers an approval that is closed or expired without a decision.
    if (!reply.approval) throw closed();
  }
}
