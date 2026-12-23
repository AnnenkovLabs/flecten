import type { Tool } from "../../tools/types";
import { atlasTools } from "./atlas";
import { cardTools } from "./cards";
import { chatTools } from "./chat";
import { connectorTools } from "./connector";
import type { AgentHost } from "./host";
import { monitorTools } from "./monitor";
import { peerTools } from "./peers";
import { planTools } from "./plan";
import { productTools } from "./product";
import { scheduleTools } from "./schedule";
import { storageTools } from "./storage";
import { terminalTools } from "./terminal";
import { viewTools } from "./view";
import { whoChangedFileTools } from "./who-changed-file";
import { worktreeTools } from "./worktree";

/** Tools that let an agent run Flecten itself. Each group lives in its own file. */
export function agentTools(host: AgentHost): Tool[] {
  const tools = [
    ...cardTools(host),
    ...scheduleTools(host),
    ...monitorTools(host),
    ...planTools(host),
    ...worktreeTools(host),
    ...viewTools(host),
    ...chatTools(host),
    ...peerTools(host),
    ...whoChangedFileTools(host),
    ...terminalTools(host),
    ...atlasTools(host),
    ...connectorTools(host),
    ...storageTools(host),
    ...productTools(host),
  ];
  return tools.map((tool) => ({ ...tool, app: true }));
}
