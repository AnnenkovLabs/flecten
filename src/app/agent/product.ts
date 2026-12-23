import type { Tool } from "../../tools/types";
import type { AgentHost } from "./host";
import { otherTools } from "./product/other";
import { reviewTools } from "./product/review";
import { statusTools } from "./product/status";
import { twinTools } from "./product/twin";

/** What the agent knows and does about Flecten itself. */
export function productTools(host: AgentHost): Tool[] {
  return [...statusTools(host), ...reviewTools(host), ...twinTools(host), ...otherTools(host)];
}
