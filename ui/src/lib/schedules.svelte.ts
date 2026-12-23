import { z } from "zod";
import {
  SchedulesEventSchema,
  type ScheduleView,
  ScheduleViewSchema,
} from "../../../shared/schedule";
import { onAgentEvent, requestAgent } from "./desktop";
import { toast } from "./toast.svelte";

export type ScheduleCommand =
  | { type: "schedules.list"; requestId: string }
  | { type: "schedules.save"; requestId: string; id: string; enabled: boolean }
  | { type: "schedules.delete" | "schedules.run"; requestId: string; id: string };

const listed = z.object({ schedules: z.array(ScheduleViewSchema) });
const message = (error: unknown) => (error instanceof Error ? error.message : String(error));

/** What the runtime of this project has planned. */
class Schedules {
  list = $state<ScheduleView[]>([]);
  error = $state("");

  /** Keeps the list current until the returned function is called. */
  follow(): () => void {
    const stop = onAgentEvent((event) => {
      if (event.type === "project.changed") {
        this.list = [];
        void this.load();
        return;
      }
      const parsed = SchedulesEventSchema.safeParse(event);
      if (parsed.success) this.list = parsed.data.schedules;
    });
    void this.load();
    return stop;
  }

  async load(): Promise<void> {
    try {
      this.list = listed.parse(await requestAgent({ type: "schedules.list" })).schedules;
      this.error = "";
    } catch (error) {
      this.error = message(error);
    }
  }

  /** The wake-up a chat is waiting for. */
  wakeOf(chat: string): ScheduleView | undefined {
    return this.list.find((entry) => entry.wake && entry.chat === chat && entry.nextRun);
  }

  setEnabled(id: string, enabled: boolean) {
    return this.#act(() => requestAgent({ type: "schedules.save", id, enabled }));
  }

  run(id: string) {
    return this.#act(() => requestAgent({ type: "schedules.run", id }));
  }

  remove(id: string) {
    return this.#act(() => requestAgent({ type: "schedules.delete", id }));
  }

  async #act(command: () => Promise<unknown>) {
    try {
      await command();
    } catch (error) {
      toast.error(message(error));
      // A refused switch goes back to what the runtime holds.
      await this.load();
    }
  }
}

export const schedules = new Schedules();
