import { validSignature } from "../../lines/github/crypto";
import { MAX_COMMAND_BYTES } from "../command-check";
import { allow } from "../http";
import { DaemonError, json } from "../problem";

/** Where a verified GitHub delivery goes, and the secret that verifies it. */
export interface GitHubHook {
  secret(): Promise<string>;
  deliver(delivery: { id: string; event: string; body: string }): void;
}

/**
 * `POST /api/github/webhook`: no device cookie. The signature of the raw body is checked before
 * anything is parsed; the answer is 202 at once and the Lines runtime handles the delivery.
 */
export async function receiveWebhook(request: Request, hook: GitHubHook) {
  allow(request, "POST");
  if (Number(request.headers.get("content-length")) > MAX_COMMAND_BYTES)
    throw new DaemonError(413, "too_large", "request exceeds size limit");
  const raw = new Uint8Array(await request.arrayBuffer());
  if (!(await validSignature(await hook.secret(), raw, request.headers.get("x-hub-signature-256"))))
    throw new DaemonError(401, "unauthenticated", "invalid signature");
  const id = request.headers.get("x-github-delivery");
  const event = request.headers.get("x-github-event");
  if (!id || !event) throw new DaemonError(400, "invalid_remote", "missing delivery headers");
  hook.deliver({ id, event, body: new TextDecoder().decode(raw) });
  return json({ accepted: true }, 202);
}
