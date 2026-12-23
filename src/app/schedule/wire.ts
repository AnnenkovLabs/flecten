import { SchedulesEventSchema } from "../../../shared/schedule";
import { redact } from "../../util/redact";
import { parseAddress } from "../chats/report";
import type { AppService } from "../service-types";
import { validateModelChoice } from "../session-models";
import { ScheduleService } from "./service";

/** Gives a runtime with an open app its schedules; `start` begins to act on them. */
export function scheduleRuntime(
  cwd: string,
  app: AppService,
  broadcast: (message: unknown) => void,
): ScheduleService {
  const address = (model: string) => {
    const { config } = app.settings();
    const found = parseAddress(config, model);
    if (!found) throw new Error(`model needs the form provider/model: ${model}`);
    validateModelChoice(config, found);
    return found;
  };
  const service = new ScheduleService({
    cwd,
    pool: app.session,
    trusted: () => app.info().trustAccepted,
    checkModel: address,
    choose: (sessionId, model) => app.setModel({ sessionId, ...address(model) }),
    rename: (id, title) => app.renameSession(id, title),
    error: (error) =>
      broadcast({ type: "error", code: "schedule_failed", message: redact(String(error)) }),
  });
  service.subscribe((schedules) =>
    broadcast(SchedulesEventSchema.parse({ type: "schedules.changed", schedules })),
  );
  app.schedules = service;
  app.agentHost.monitors = service;
  return service;
}
