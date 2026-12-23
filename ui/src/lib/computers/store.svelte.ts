import {
  type Computer,
  type ComputerActivity,
  type ComputerErrorCode,
  ComputerErrorCodeSchema,
  type ComputerLoad,
  type ComputerProjects,
  type ComputerStep,
  type ComputersState,
} from "../../../../shared/computers";
import { onAgentEvent } from "../desktop";
import { t } from "../i18n.svelte";
import type { ProjectSessions } from "../run/projects.svelte";
import { selectProjectAt } from "../server/open";
import { toast } from "../toast.svelte";
import { call } from "./api";
import { type Choice, readChoice, saveChoice, type Weight } from "./choice";

const message = (error: unknown) => (error instanceof Error ? error.message : String(error));
/** Coming back to the window asks an unreachable computer again, but not on every glance. */
const RETRY_PAUSE_MS = 10_000;
/** As long as the daemon keeps trying to reach a computer it woke. */
const WAKE_MS = 90_000;

/** The other computers of the person. Everything stays empty until one is added. */
class ComputersStore {
  self = $state("");
  version = $state("");
  list = $state.raw<Computer[]>([]);
  /** Folders and running chats by computer id. An offline computer keeps its last known folders. */
  known = $state.raw<Record<string, ComputerProjects>>({});
  step = $state<{ host: string; step: ComputerStep } | undefined>();
  /** Plain core message of the last failed command, and its reason when the core named one. */
  error = $state("");
  errorCode = $state<ComputerErrorCode | undefined>();
  any = $derived(this.list.length > 0);
  /** How busy this computer is. */
  load = $state.raw<ComputerLoad | null>(null);
  /** The automatic choice of a computer, kept on this device. */
  choice = $state.raw<Choice>(readChoice());
  /** Computers being woken. */
  waking = $state.raw<ReadonlySet<string>>(new Set());
  /** Set by the start screen: it may carry a new message to another computer before it is sent. */
  route: (<A extends unknown[], R>(args: A, send: (...args: A) => R) => R | boolean) | undefined;
  /** Folders in the list of this computer, those of its server included. */
  local: () => readonly Pick<
    ProjectSessions,
    "path" | "name" | "location" | "repository" | "projectRoot" | "sessions"
  >[] = () => [];
  /** The chat in front: it speaks for itself, so it raises no notice. */
  front: () => {
    location?: string | undefined;
    cwd?: string | undefined;
    sessionId: string | null;
    /** The editor holds unsaved files, so the folder must not change by itself. */
    dirty?: boolean;
    /** Reads the chat in front again. */
    reload?: () => void;
  } = () => ({ sessionId: null });
  #asked = false;
  #loading = false;
  #stale = false;
  #retried = 0;

  /** Starts listening. Returns the detach function. */
  connect() {
    const stop = onAgentEvent((event) => {
      if (event.type === "computers.changed") this.#apply(event);
      else if (event.type === "computers.step") this.step = { host: event.host, step: event.step };
      else if (event.type === "status" && !this.#asked) void this.refresh();
    });
    const back = () => {
      if (document.visibilityState !== "visible" || Date.now() - this.#retried < RETRY_PAUSE_MS)
        return;
      if (!this.list.some((computer) => computer.status === "offline")) return;
      this.#retried = Date.now();
      void this.retry();
    };
    window.addEventListener("online", back);
    window.addEventListener("focus", back);
    return () => {
      stop();
      window.removeEventListener("online", back);
      window.removeEventListener("focus", back);
    };
  }

  find(location: string | undefined): Computer | undefined {
    return location ? this.list.find((computer) => computer.id === location) : undefined;
  }

  activity(location: string | undefined): ComputerActivity[] {
    return (location && this.known[location]?.activity) || [];
  }

  /** The same repository on other computers, for starting a chat there instead. */
  elsewhere(repository: string | null | undefined, location: string | undefined) {
    if (!repository) return [];
    return this.list.flatMap((computer) => {
      const project = this.known[computer.id]?.projects.find(
        (entry) => entry.repository === repository,
      );
      return computer.id !== location && project ? [{ computer, project }] : [];
    });
  }

  #apply(state: ComputersState) {
    this.self = state.self.name;
    this.version = state.self.version;
    this.load = state.self.load;
    this.list = state.computers;
    const ids = new Set(state.computers.map((computer) => computer.id));
    if (Object.keys(this.known).some((id) => !ids.has(id)))
      this.known = Object.fromEntries(Object.entries(this.known).filter(([id]) => ids.has(id)));
    const changed = state.computers.some((item) => {
      const known = this.known[item.id];
      return known?.revision !== item.revision || known.activityRevision !== item.activityRevision;
    });
    if (changed) void this.#load();
  }

  async refresh() {
    this.#asked = true;
    try {
      this.#apply(await call("computers.list", {}));
    } catch {
      // Without a daemon there are no other computers; the interface stays as it is.
      this.#asked = false;
    }
  }

  /** One request at a time: changes that arrive meanwhile lead to exactly one more. */
  async #load() {
    this.#stale = true;
    if (this.#loading) return;
    this.#loading = true;
    try {
      while (this.#stale) {
        this.#stale = false;
        const known = Object.fromEntries(
          Object.values(this.known).map((item) => [item.id, item.revision]),
        );
        const { computers } = await call("computers.projects", { known });
        const before = this.known;
        const next = computers.map((item) => ({
          ...item,
          projects: item.projects ?? before[item.id]?.projects ?? [],
        }));
        this.known = Object.fromEntries(next.map((item) => [item.id, item]));
        for (const item of next) this.#notice(item, before[item.id]);
      }
    } catch {
      // The next change asks again.
    } finally {
      this.#loading = false;
    }
  }

  /** A chat elsewhere began to wait for the person or finished: say so once, with a way to it. */
  #notice(now: ComputerProjects, before: ComputerProjects | undefined) {
    const computer = this.find(now.id);
    if (!before || computer?.status !== "online") return;
    const front = this.front();
    const tell = (at: Pick<ComputerActivity, "cwd" | "sessionId">, text: string) => {
      if (front.location === now.id && front.sessionId === at.sessionId) return;
      const project = now.projects.find((entry) => entry.path === at.cwd);
      const where = project?.projectRoot ? `${project.name}, ${computer.name}` : computer.name;
      toast.show(`${where}: ${text}`, {
        label: t("Open"),
        run: () =>
          void selectProjectAt(
            { path: at.cwd, projectRoot: project?.projectRoot ?? null, location: now.id },
            at.sessionId,
          ),
      });
    };
    const was = (item: ComputerActivity) =>
      before.activity.find((other) => other.sessionId === item.sessionId && other.cwd === item.cwd);
    for (const item of now.activity) {
      if (item.approvals > (was(item)?.approvals ?? 0)) tell(item, t("Awaiting approval"));
      else if (item.questions > (was(item)?.questions ?? 0))
        tell(item, t("Waiting for your answer"));
    }
    for (const item of before.activity) {
      const still = now.activity.find(
        (other) => other.sessionId === item.sessionId && other.cwd === item.cwd,
      );
      if (item.running && !still) tell(item, t("Finished"));
    }
  }

  async #run<T>(action: () => Promise<T>): Promise<T | undefined> {
    this.error = "";
    this.errorCode = undefined;
    try {
      return await action();
    } catch (error) {
      this.error = message(error);
      const event = error instanceof Error ? error.cause : undefined;
      this.errorCode = ComputerErrorCodeSchema.safeParse(
        event && typeof event === "object" && "code" in event ? event.code : undefined,
      ).data;
      return undefined;
    } finally {
      this.step = undefined;
    }
  }

  /** Each of these resolves with undefined when it failed; `error` and `errorCode` say why. */
  pair(url: string, code: string) {
    return this.#run(async () => (await call("computers.pair", { url, code })).computer);
  }
  ssh(host: string, install = false) {
    return this.#run(async () => (await call("computers.ssh", { host, install })).computer);
  }
  update(id: string) {
    return this.#run(async () => (await call("computers.update", { id })).computer);
  }
  rename(id: string, name: string) {
    return this.#run(async () => (await call("computers.rename", { id, name })).computer);
  }
  remove(id: string) {
    return this.#run(() => call("computers.remove", { id }));
  }
  retry(id?: string) {
    return this.#run(() => call("computers.retry", id ? { id } : {}));
  }
  folders(id: string, path?: string) {
    return this.#run(() => call("computers.folders", path ? { id, path } : { id }));
  }
  addProject(id: string, path: string) {
    return this.#run(async () => (await call("computers.projects.add", { id, path })).project);
  }
  async wake(id: string): Promise<void> {
    const mark = (on: boolean) => {
      const next = new Set(this.waking);
      if (on) next.add(id);
      else next.delete(id);
      this.waking = next;
    };
    mark(true);
    // The button keeps its progress until the computer answers or the daemon gives up.
    setTimeout(() => mark(false), WAKE_MS);
    if ((await this.#run(() => call("computers.wake", { id }))) === undefined) {
      mark(false);
      toast.error(this.error);
    }
  }

  choose(change: Partial<Choice>): void {
    this.choice = { ...this.choice, ...change };
    saveChoice(this.choice);
  }

  weigh(id: string, weight: Weight): void {
    this.choose({ weights: { ...this.choice.weights, [id]: weight } });
  }

  async hosts() {
    return (await this.#run(() => call("computers.ssh.hosts", {})))?.hosts ?? [];
  }
}

export const computers = new ComputersStore();
