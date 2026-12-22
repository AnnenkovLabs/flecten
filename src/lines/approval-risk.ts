import type { LinesTask } from "../../shared/lines";
import { DEFAULT_DESTRUCTIVE_RULES } from "../security/destructive";
import { pendingOf, Status } from "./task-status";

export interface ApprovalFacts {
  action?: string | undefined;
  humanOnly?: boolean | undefined;
  risks?: readonly { id: string }[] | undefined;
}

/**
 * An approval of a task a line started is critical, so only the person may answer it, when the
 * data is missing, the permission engine demands a human, the access mode of the project is not
 * `agent` or `full`, or a destructive risk is not undoable: any risk outside a sandbox, and a
 * risk that reaches beyond the workspace (remotes, history, publishing) even inside one.
 * What is left is routine: a path outside the project, or a destructive command that stays inside
 * the sandbox. Any other question comes from a rule the person wrote, so it is theirs.
 */
export function critical(
  approval: ApprovalFacts | undefined,
  sandboxed: boolean,
  accessMode: string | undefined,
): boolean {
  if (!approval || (accessMode !== "agent" && accessMode !== "full")) return true;
  if (approval.humanOnly) return true;
  const risks = approval.risks ?? [];
  if (!risks.length) return approval.action !== "external_path";
  return risks.some(
    (risk) =>
      !sandboxed ||
      DEFAULT_DESTRUCTIVE_RULES.find((rule) => rule.id === risk.id)?.reach !== "workspace",
  );
}

/** The live approval of a task and whether only the person may answer it. Unknown data is critical. */
export async function inspectApproval(
  send: (type: string, args?: Record<string, unknown>) => Promise<unknown>,
  sessionId: string,
  approvalId: string,
  task: LinesTask | undefined,
) {
  const status = Status.safeParse(await send("status", { sessionId }).catch(() => undefined));
  const approval = status.success
    ? pendingOf(status.data)
        .flatMap((p) => ("approval" in p ? [p.approval] : []))
        .find((a) => a.id === approvalId)
    : undefined;
  return {
    approval,
    critical: critical(
      approval,
      task?.sandboxId !== undefined,
      status.success ? status.data.info?.accessMode : undefined,
    ),
  };
}
