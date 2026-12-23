import { reviewService } from "./review/service";
import type { SessionStorage } from "./session-storage";
import { subagentChildRunner } from "./subagent-child";
import { appSubagents, subagentToolCatalog } from "./subagents";

/** Child agents of the project, and what is built on them: subagent types and code review. */
export function childRuntime(
  logs: Pick<SessionStorage, "list" | "read">,
  deps: Parameters<typeof subagentChildRunner>[0],
) {
  const runChild = subagentChildRunner(deps);
  const review = reviewService({
    cwd: deps.cwd,
    config: deps.config,
    runChild,
    sessions: { list: (options) => logs.list(options), read: (id) => logs.read(id) },
  });
  /** Rebuilt after the tool catalog, which it also tells the current subagent types. */
  const subagentsFor = () => {
    const tools = deps.tools();
    const subagents = appSubagents(
      deps.cwd,
      deps.trusted() && deps.projectRoot !== null,
      tools,
      runChild,
      deps.config().subagents?.dirs ?? [],
    );
    subagentToolCatalog(tools, subagents);
    return subagents;
  };
  return { review, subagentsFor };
}
