import { required } from "../server-input";
import type { Handler } from "../server-session-handlers";
import type { AppService } from "../service-types";

export const SCHEDULE_COMMANDS = [
  "schedules.delete",
  "schedules.list",
  "schedules.run",
  "schedules.save",
] as const;
export type ScheduleCommandType = (typeof SCHEDULE_COMMANDS)[number];

export function scheduleHandlers(app: AppService): Record<ScheduleCommandType, Handler> {
  const service = () => {
    if (!app.schedules) throw new Error("Schedules are unavailable in this runtime.");
    return app.schedules;
  };
  return {
    "schedules.list": async () => ({ schedules: await service().list() }),
    "schedules.save": async (command) => ({ schedule: await service().save(command) }),
    "schedules.delete": async (command) => {
      await service().delete(required(command, "id"));
      return {};
    },
    "schedules.run": async (command) => {
      await service().run(required(command, "id"));
      return {};
    },
  };
}
