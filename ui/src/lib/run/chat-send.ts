import type { InlineImage } from "../../../../shared/inline-images";
import type { LinesMessageOrigin } from "../../../../shared/lines";
import type { ContextReference } from "../composer/context-types";
import { takeHandedDraft } from "../composer/drafts.svelte";
import { promptAttachments } from "../composer/images";
import type { SendMode } from "../composer/types";
import { requestAgent, sendAgent } from "../desktop";
import { t } from "../i18n.svelte";
import { errorMessage } from "../run-errors";
import { uniqueId } from "../run-helpers";
import { toast } from "../toast.svelte";
import type { RunModels } from "./model";
import type { TaskView } from "./view.svelte";

/** One message as a composer hands it over. */
export interface Outgoing {
  text: string;
  attachments: string[];
  contexts: ContextReference[];
  inlineImages: InlineImage[];
  origin?: LinesMessageOrigin | undefined;
  voiceShare?: number | undefined;
}

/** Steers or queues a message into the run at work. */
export function followUp(
  view: TaskView,
  sessionId: () => string | null,
  mode: SendMode,
  message: Outgoing,
): void {
  const id = sessionId();
  if (!id) return;
  const generation = view.generation;
  const type = mode === "steer" ? "steer" : "queue.add";
  const { text, attachments, contexts, inlineImages, origin, voiceShare } = message;
  const extra = promptAttachments(attachments, contexts, inlineImages);
  const giveBack = takeHandedDraft(id);
  if (origin && type === "steer") Object.assign(extra, { origin });
  if (voiceShare) Object.assign(extra, { voiceShare });
  requestAgent({ type, sessionId: id, id: uniqueId("q"), text, ...extra }, 10_000)
    .then((response) => {
      if (sessionId() === id && view.generation === generation) view.attach(response.state);
    })
    .catch((error: unknown) => {
      giveBack?.();
      toast.error(t("Message was not queued: {0}", [errorMessage(error)]));
    });
}

interface RunRequest extends Outgoing {
  view: TaskView;
  models: RunModels;
  sessionId: string;
  /** False once the project the message was written in is gone. */
  current(): boolean;
  continuation: boolean;
  /** A side chat: the run does not take the core's focus from the chat in front. */
  background?: boolean;
}

/** Shows the message and asks the core to run it, after a pending model choice has landed. */
export function dispatchRun(request: RunRequest): boolean {
  const { view, models, sessionId, text, continuation, origin, voiceShare } = request;
  const giveBack = takeHandedDraft(sessionId);
  // A refusal before the composer has cleared leaves the draft where it is.
  let cleared = false;
  const refused = giveBack && (() => cleared && giveBack());
  const clientId = continuation
    ? view.beginContinuation()
    : view.begin(text, request.inlineImages, refused);
  const dispatch = (): boolean => {
    if (!request.current()) {
      giveBack?.();
      return false;
    }
    const sent = sendAgent({
      type: "run",
      prompt: text,
      ...(origin ? { origin } : {}),
      ...(voiceShare ? { voiceShare } : {}),
      sessionId,
      clientId,
      requestId: clientId,
      ...(continuation ? { continuation: true } : {}),
      ...(request.background ? { background: true } : {}),
      ...models.runOptions(sessionId),
      ...promptAttachments(request.attachments, request.contexts, request.inlineImages),
    });
    if (!sent)
      view.failed(
        t("The core is only available in the app. Open the Electron window."),
        "bridge",
        clientId,
      );
    return sent;
  };
  if (!models.pending(sessionId)) {
    const sent = dispatch();
    cleared = true;
    return sent;
  }
  cleared = true;
  void models.ready(sessionId).then(dispatch);
  return true;
}
