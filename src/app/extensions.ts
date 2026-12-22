import { acceptsImages } from "../../shared/vision";
import type { Atlas } from "../atlas/atlas";
import type { HarnessConfig } from "../config/schema";
import type { PromptSection } from "../core/prompt";
import { renderMcpInstructions } from "../mcp/prompt";
import { connectMcpServers, type McpRuntime, type McpSessionOptions } from "../mcp/session";
import { renderSkillCatalog } from "../skills/catalog";
import { discoverSkills, type SkillDiscovery } from "../skills/discover";
import { skillToolPolicy } from "../skills/policy";
import { createSkillTool, type SkillActivations, type SkillFinder } from "../skills/tool";
import { builtinTools } from "../tools/builtin";
import { generateImageTool } from "../tools/image/run";
import { ToolRegistry } from "../tools/registry";
import type { Tool } from "../tools/types";
import { inputModalities } from "./service-policy";

/** State that outlives a rebuilt catalog. */
interface SkillAccess {
  skillActivations?: SkillActivations;
  /** Lets a running agent describe a need instead of naming a skill. */
  findSkills?: SkillFinder;
}

export interface AppExtensions extends SkillAccess {
  tools: Tool[];
  /** Optional prompt sections; the prompt budget trims them before anything required. */
  sections: PromptSection[];
  skills: SkillDiscovery;
  mcp: McpRuntime;
  dispose(): Promise<void>;
}

export function discoverAppSkills(
  cwd: string,
  config: HarnessConfig,
  projectRoot?: string | null,
): Promise<SkillDiscovery> {
  return discoverSkills(cwd, {
    ...(projectRoot === undefined ? {} : { projectRoot }),
    sources: config.skills?.sources,
    builtin: config.skills?.builtin ?? true,
    ...(config.skills?.trust ? { trust: config.skills.trust } : {}),
  });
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
    sections: promptSections({
      skills: active ? renderSkillCatalog(skills.skills) : undefined,
      mcp: renderMcpInstructions(extensions.mcp.instructions),
    }),
    skills,
  };
}

function promptSections(texts: Record<string, string | undefined>): PromptSection[] {
  return Object.entries(texts).flatMap(([id, text]) => (text === undefined ? [] : [{ id, text }]));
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
): ToolRegistry {
  const imageTool = generateImageTool(config);
  return new ToolRegistry(
    [
      ...builtinTools(!acceptsImages(inputModalities(config)), atlas),
      ...(imageTool ? [imageTool] : []),
      ...extensions().tools,
      ...(moduleTool ? [moduleTool] : []),
    ],
    {
      limits: config.tools,
      deferredMcp: true,
      authorize: skillToolPolicy(extensions().skillActivations, () => extensions().skills),
    },
  );
}
