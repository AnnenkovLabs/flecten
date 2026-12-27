import type { FlamewakeAsk, FlamewakeStatus, FlamewakeTell } from "../../../../shared/flamewake";
import { onAgentEvent, openExternal } from "../desktop";
import { t } from "../i18n.svelte";
import { ask, changed, pageMessage, state, told } from "./api";

const KEY_PAGE = "https://app.fireworks.ai/settings/users/api-keys";
const message = (error: unknown) => (error instanceof Error ? error.message : String(error));

/** What only Flecten knows and the page cannot: the phone, the language, the background service. */
export interface FlamewakeHost {
  phone: boolean;
  locale: string;
  background: boolean;
}

class FlamewakeStore {
  open = $state(false);
  status = $state<FlamewakeStatus["status"]>("missing");
  error = $state("");
  /** The state of the fire for the dot in the sidebar. */
  state = $state<Extract<FlamewakeTell, { type: "state" }>["state"]>("off");
  fire = $derived(this.status === "on" ? this.state : "off");
  active = $derived(
    this.fire === "thinking" || this.fire === "working" || this.fire === "listening",
  );
  #asked = false;
  #frame: HTMLIFrameElement | null = null;
  #host: FlamewakeHost = { phone: false, locale: "en", background: false };
  #openNotes = () => {};
  /** While the past talk is on its way, live tells are not passed on: the daemon took that snapshot before them, so it holds them already. */
  #loading = false;

  connect() {
    window.addEventListener("message", this.#page);
    const detach = onAgentEvent((event) => {
      switch (event.type) {
        case "agent.exit":
        case "project.changed":
          this.#asked = false;
          break;
        case "status":
          if (!this.#asked) void this.refresh();
          break;
        case "flamewake.changed": {
          const result = changed.safeParse(event);
          if (result.success) this.#status(result.data);
          else this.error = t("The core returned an invalid response.");
          break;
        }
        case "flamewake.tell": {
          // The voice level comes up to 30 times a second: it is only passed on.
          if (event.tell?.type === "level" && typeof event.tell.value === "number")
            return this.#post({ type: "tell", tell: event.tell });
          const result = told.safeParse(event);
          if (result.success) this.#tell(result.data.tell);
          else this.error = t("The core returned an invalid response.");
        }
      }
    });
    return () => {
      window.removeEventListener("message", this.#page);
      detach();
    };
  }

  /** The iframe of the open screen, or none when it closes. */
  attach(frame: HTMLIFrameElement | null, openNotes?: () => void) {
    this.#frame = frame;
    if (openNotes) this.#openNotes = openNotes;
  }

  host(next: FlamewakeHost) {
    this.#host = next;
    this.#hostNews();
  }

  #post(data: unknown) {
    this.#frame?.contentWindow?.postMessage(data, location.origin);
  }

  #hostNews() {
    const status = this.status === "missing" ? "off" : this.status;
    this.#post({ type: "host", host: { status, error: this.error, ...this.#host } });
  }

  #status({ status, error }: FlamewakeStatus) {
    this.status = status;
    this.error = error ?? "";
    if (status === "missing") this.open = false;
    if (status !== "on") this.state = "off";
    this.#hostNews();
  }

  #tell(tell: FlamewakeTell) {
    if (tell.type === "show") this.open = true;
    if (tell.type === "state") this.state = tell.state;
    if (!this.#loading) this.#post({ type: "tell", tell });
  }

  async refresh(on?: boolean) {
    this.#asked = true;
    try {
      const snapshot = await state(on);
      this.#status(snapshot);
      for (const tell of snapshot.history) if (tell.type === "state") this.state = tell.state;
    } catch (error) {
      this.error = message(error);
      if (on) this.status = "failed";
      this.#hostNews();
    }
  }

  /** The page says it is there: the host's news first, then the whole past talk in order. */
  async #ready() {
    this.#loading = true;
    try {
      const snapshot = await state();
      this.#status(snapshot);
      for (const tell of snapshot.history) this.#post({ type: "tell", tell });
    } catch (error) {
      this.error = message(error);
      this.#hostNews();
    }
    this.#loading = false;
  }

  async send(input: FlamewakeAsk) {
    if (input.type !== "home") this.error = "";
    try {
      await ask(input);
      return true;
    } catch (error) {
      this.error = message(error);
      return false;
    }
  }

  // Only the window of the open screen, on the same origin, is believed.
  #page = (event: MessageEvent) => {
    if (
      !this.#frame ||
      event.source !== this.#frame.contentWindow ||
      event.origin !== location.origin
    )
      return;
    const result = pageMessage.safeParse(event.data);
    if (!result.success) return;
    const data = result.data;
    if (data.type === "key") {
      // The shortcut of Flecten that works in Lines too: the sidebar. Nothing else leaves the page.
      if (data.key.toLowerCase() === "b" && (data.ctrlKey || data.metaKey))
        window.dispatchEvent(
          new KeyboardEvent("keydown", { ...data, bubbles: true, cancelable: true }),
        );
      return;
    }
    const page = data.ask;
    switch (page.type) {
      case "ready":
        void this.#ready();
        break;
      case "enable":
        void this.refresh(page.on);
        break;
      case "open":
        if (page.what === "notes") this.#openNotes();
        else void openExternal(KEY_PAGE).catch((error) => (this.error = message(error)));
        break;
      case "leave":
        this.open = false;
        break;
      default:
        void this.send(page).then((taken) => {
          // The page has already cleared its field: without this the words would be gone.
          if (!taken && page.type === "say") this.#post({ type: "refused", text: page.text });
        });
    }
  };

  escape() {
    if (this.fire === "thinking" || this.fire === "working") void this.send({ type: "stop" });
    else this.open = false;
  }
}

export const flamewake = new FlamewakeStore();
