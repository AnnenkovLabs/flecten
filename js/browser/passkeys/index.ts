import type { BrowserContext, Frame, Page, Request } from "playwright-core";
import { z } from "zod";
import pageScript from "./page-script.js" with { type: "text" };
import relayScript from "./relay-script.js" with { type: "text" };

/** A passkey request of a page, as it arrives outside the page. */
export interface PasskeyRequest {
  /** Read from the frame itself, so a page cannot claim another. */
  origin: string;
  /** WebAuthn options in their JSON form, as the vault takes them. */
  options: unknown;
  /** The page waits quietly (autofill): answer only once the person or the agent chose a login. */
  conditional: boolean;
  frame: Frame;
  page: Page;
  /** Aborted when the page gave up or left; the answer is no longer wanted. */
  signal: AbortSignal;
}

/**
 * Each answers with the credential in the JSON form of WebAuthn. To refuse, throw: the name of a
 * `DOMException` reaches the page, any other error reads as `NotAllowedError`.
 */
export interface PasskeyHandlers {
  create(request: PasskeyRequest): Promise<object>;
  get(request: PasskeyRequest): Promise<object>;
}

const MessageSchema = z.union([
  z.object({ abort: z.string().max(100) }),
  z.object({
    id: z.string().max(100),
    kind: z.enum(["create", "get"]),
    conditional: z.boolean(),
    options: z.unknown(),
  }),
]);

/** A script file is one commented arrow function; only the function goes into the page. */
const arrow = (file: string) => file.slice(file.indexOf("(name) =>"), file.lastIndexOf("}") + 1);

function originOf(frame: Frame): string | undefined {
  const url = frame.url();
  const origin = URL.canParse(url) ? new URL(url).origin : "null";
  return origin === "null" ? undefined : origin;
}

/** A frame of another site may ask only where the page around it allows that by name. */
async function delegated(frame: Frame, kind: "create" | "get"): Promise<boolean> {
  const feature = `publickey-credentials-${kind}`;
  for (let inner = frame; ; ) {
    const outer = inner.parentFrame();
    if (!outer) return true;
    if (originOf(inner) !== originOf(outer)) {
      const allow = await (await inner.frameElement()).getAttribute("allow");
      const named = allow?.split(";").some((part) => part.trim().split(" ")[0] === feature);
      if (!named) return false;
    }
    inner = outer;
  }
}

/** Calls `gone` when the document that asked is left. */
function watch(page: Page, frame: Frame, gone: () => void): () => void {
  const navigating = (request: Request) => {
    if (request.isNavigationRequest() && request.frame() === frame) gone();
  };
  const detached = (other: Frame) => {
    if (other === frame) gone();
  };
  page.on("request", navigating).on("framedetached", detached).on("close", gone);
  return () => {
    page.off("request", navigating).off("framedetached", detached).off("close", gone);
  };
}

/**
 * Puts the vault in the place of the authenticator, in every frame of every page to come.
 * Camoufox needs `allowMainWorld` in `CAMOU_CONFIG`, or the page script never reaches the page.
 */
export async function installPasskeys(
  context: BrowserContext,
  handlers: PasskeyHandlers,
): Promise<void> {
  const binding = `__passkey_${crypto.randomUUID().replaceAll("-", "")}`;
  const waiting = new Map<string, AbortController>();
  await context.exposeBinding(binding, async ({ frame, page }, input: unknown) => {
    const refused = { error: "NotAllowedError" };
    const message = MessageSchema.safeParse(input);
    if (!message.success) return refused;
    if ("abort" in message.data) {
      waiting.get(message.data.abort)?.abort();
      return refused;
    }
    const { id, kind, conditional, options } = message.data;
    const origin = originOf(frame);
    if (!origin || !(await delegated(frame, kind))) return refused;
    const controller = new AbortController();
    waiting.set(id, controller);
    const stop = watch(page, frame, () => controller.abort());
    try {
      const request = { origin, options, conditional, frame, page, signal: controller.signal };
      return { credential: await handlers[kind](request) };
    } catch (error) {
      return error instanceof DOMException ? { error: error.name } : refused;
    } finally {
      stop();
      waiting.delete(id);
    }
  });
  const argument = JSON.stringify(binding);
  await context.addInitScript({ content: `(${arrow(relayScript)})(${argument});` });
  // `mw:` is Camoufox's way into the page's world; to Chrome it is only a label.
  await context.addInitScript({ content: `mw:(${arrow(pageScript)})(${argument});` });
}
