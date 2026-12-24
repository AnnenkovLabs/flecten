import { acceptsImages } from "../../shared/vision";
import type { Atlas } from "../atlas/atlas";
import type { HarnessConfig } from "../config/schema";
import type { PromptSection } from "../core/prompt";
import { fitMcpInstructions, renderMcpInstructions } from "../mcp/prompt";
import { connectMcpServers, type McpRuntime, type McpSessionOptions } from "../mcp/session";
import { fitSkillCatalog, renderSkillCatalog } from "../skills/catalog";
import { discoverSkills, type SkillDiscovery } from "../skills/discover";
import { skillToolPolicy } from "../skills/policy";
import { createSkillTool, type SkillActivations, type SkillFinder } from "../skills/tool";
import { builtinTools } from "../tools/builtin";
import { chatsTool } from "../tools/chats/run";
import { githubTool } from "../tools/github/run";
import { generateImageTool } from "../tools/image/run";
import { ToolRegistry } from "../tools/registry";
import type { Tool } from "../tools/types";
import { agentTools } from "./agent";
import type { AgentHost } from "./agent/host";
import { inputModalities } from "./service-policy";
import { skillMoments } from "./skill-cards";

/** State that outlives a rebuilt catalog. */
interface SkillAccess {
  skillActivations?: SkillActivations;
  /** Lets a running agent describe a need instead of naming a skill. */
  findSkills?: SkillFinder;
}

export interface AppExtensions extends SkillAccess {
  tools: Tool[];
  /** Skills and server guidance: shortened when the prompt budget is short, never left out. */
  sections: PromptSection[];
  skills: SkillDiscovery;
  mcp: McpRuntime;
  dispose(): Promise<void>;
}

export async function discoverAppSkills(
  cwd: string,
  config: HarnessConfig,
  projectRoot?: string | null,
): Promise<SkillDiscovery> {
  const discovery = await discoverSkills(cwd, {
    ...(projectRoot === undefined ? {} : { projectRoot }),
    sources: config.skills?.sources,
    builtin: config.skills?.builtin ?? true,
    ...(config.skills?.trust ? { trust: config.skills.trust } : {}),
  });
  return { ...discovery, moments: await skillMoments(discovery.skills) };
}

export function activeSkills(discovery: SkillDiscovery, trusted: boolean): SkillDiscovery {
  return trusted
    ? discovery
    : { ...discovery, skills: discovery.skills.filter((skill) => skill.source === "builtin") };
}

export async function createExtensions(
  cwd: string,
  config: HarnessConfig,
  options: McpSessionOptions = {},
  access: SkillAccess = {},
  projectRoot?: string | null,
): Promise<AppExtensions> {
  const [skills, mcp] = await Promise.all([
    discoverAppSkills(cwd, config, projectRoot),
    connectMcpServers(config.mcp.servers, cwd, options),
  ]);
  return withSkills(
    { ...access, tools: [], sections: [], skills, mcp, dispose: () => mcp.close() },
    skills,
  );
}

/** Rebuild only the skill catalog and tool, keeping live MCP connections intact. */
export function withSkills(
  extensions: AppExtensions,
  skills: SkillDiscovery,
  active = true,
): AppExtensions {
  const activations = extensions.skillActivations ?? new Map();
  const skillTool = active
    ? createSkillTool(skills.skills, activations, extensions.findSkills)
    : undefined;
  return {
    ...extensions,
    skillActivations: activations,
    tools: [...(skillTool ? [skillTool] : []), ...extensions.mcp.tools],
    sections: [
      ...(active
        ? section("skills", renderSkillCatalog(skills.skills, skills.moments), (chars) =>
            fitSkillCatalog(skills.skills, skills.moments, chars),
          )
        : []),
      ...section("mcp", renderMcpInstructions(extensions.mcp.instructions), (chars) =>
        fitMcpInstructions(extensions.mcp.instructions, chars),
      ),
    ],
    skills,
  };
}

function section(
  id: string,
  text: string | undefined,
  fit: (chars: number) => string,
): PromptSection[] {
  return text === undefined ? [] : [{ id, text, fit }];
}

export function deferredExtensions(
  discovery: SkillDiscovery,
  access: SkillAccess = {},
): AppExtensions {
  const mcp: McpRuntime = {
    tools: [],
    statuses: [],
    instructions: [],
    close: async () => undefined,
  };
  return {
    ...access,
    tools: [],
    sections: [],
    skills: discovery,
    mcp,
    dispose: async () => undefined,
  };
}

export function registryFor(
  extensions: () => AppExtensions,
  config: HarnessConfig,
  moduleTool?: Tool,
  atlas?: Atlas,
  pulls?: Parameters<typeof githubTool>[0],
  chats?: Parameters<typeof chatsTool>[0],
  host?: AgentHost,
  browser: readonly Tool[] = [],
): ToolRegistry {
  const imageTool = generateImageTool(config);
  return new ToolRegistry(
    [
      ...builtinTools(!acceptsImages(inputModalities(config)), atlas).flatMap((tool) =>
        tool.name === "atlas" && pulls ? [tool, githubTool(pulls)] : [tool],
      ),
      ...(chats ? [chatsTool(chats, config)] : []),
      ...(imageTool ? [imageTool] : []),
      ...(host ? agentTools(host) : []),
      ...browser,
      ...extensions().tools,
      ...(moduleTool ? [moduleTool] : []),
    ],
    {
      limits: config.tools,
      deferred: true,
      authorize: skillToolPolicy(extensions().skillActivations, () => extensions().skills),
    },
  );
}
