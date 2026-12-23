import { z } from "zod";
import installDescription from "../../../../prompts/agent-tools/module_install_folder.md" with {
  type: "text",
};
import searchDescription from "../../../../prompts/agent-tools/module_search.md" with {
  type: "text",
};
import suggestDescription from "../../../../prompts/agent-tools/module_suggest.md" with {
  type: "text",
};
import type { AgentCard, ModuleCardItem } from "../../../../shared/agent-cards";
import { MarketplaceStateSchema } from "../../../../shared/module-marketplace";
import { ModuleIdSchema, ModuleStateSchema } from "../../../../shared/modules";
import { readModule } from "../../../modules/package";
import { defineTool, type Tool, ToolFailure } from "../../../tools/types";
import { resolveToolPath } from "../../../tools/util/paths";
import { redact } from "../../../util/redact";
import type { AgentHost } from "../host";

const RESULTS = 20;
const NO_CATALOG =
  "No module is installed and no catalog lists one. The bundled catalog is empty. The user adds a catalog in Settings > Modules > Marketplace > Catalog sources (an HTTPS URL).";

type Listed = ModuleCardItem & { installed: boolean; enabled: boolean };

/** Catalog entries and installed modules under one id; the first catalog that lists an id wins. */
async function listModules(host: AgentHost) {
  const reply = await host.command("modules.marketplace", { action: "list" });
  const market = MarketplaceStateSchema.parse(reply?.moduleMarketplace);
  const state = ModuleStateSchema.parse(reply?.moduleState);
  const modules = new Map<string, Listed>();
  for (const { name, title, publisher, description, category, source } of market.entries)
    if (!modules.has(name))
      modules.set(name, {
        name,
        title,
        publisher,
        description,
        category,
        source,
        installed: false,
        enabled: false,
      });
  for (const { name, description, enabled } of state.modules)
    modules.set(name, {
      ...(modules.get(name) ?? { name, title: name, publisher: "", description }),
      installed: true,
      enabled,
    });
  return { modules, errors: market.errors };
}

function describe(module: Listed): string {
  return [
    `- id: ${module.name}`,
    `  title: ${module.title}`,
    ...(module.publisher ? [`  publisher: ${module.publisher}`] : []),
    `  description: ${module.description.replaceAll("\n", " ")}`,
    `  installed: ${module.installed}`,
    `  enabled: ${module.enabled}`,
  ].join("\n");
}

function cardItem({ installed: _installed, enabled: _enabled, ...item }: Listed): ModuleCardItem {
  return item;
}

export function moduleTools(host: AgentHost): Tool[] {
  return [
    defineTool({
      name: "module_search",
      description: searchDescription.trim(),
      group: "cards",
      loading: "large",
      roles: ["talker", "worker"],
      schema: z
        .object({
          query: z
            .string()
            .max(200)
            .describe("Words about the task or module; empty lists everything"),
        })
        .strict(),
      permission: () => null,
      timeoutMs: () => 60_000,
      execute: async ({ query }) => {
        const { modules, errors } = await listModules(host);
        const words = query.toLowerCase().split(" ").filter(Boolean);
        const found = [...modules.values()]
          .map((module) => {
            const text =
              `${module.name} ${module.title} ${module.publisher} ${module.description}`.toLowerCase();
            return { module, hits: words.filter((word) => text.includes(word)).length };
          })
          .filter((entry) => words.length === 0 || entry.hits > 0)
          .sort((a, b) => b.hits - a.hits)
          .slice(0, RESULTS);
        const output = [
          found.length
            ? found.map((entry) => describe(entry.module)).join("\n")
            : modules.size
              ? "No module matches. Search with other words, or with an empty query to list all."
              : NO_CATALOG,
          ...errors.map((error) => `Catalog ${error.source} did not load: ${error.message}`),
        ].join("\n");
        return {
          ok: true,
          output: redact(output),
          provenance: { source: "web", ref: "module catalog" },
        };
      },
    }),
    defineTool({
      name: "module_suggest",
      description: suggestDescription.trim(),
      group: "cards",
      loading: "large",
      roles: ["talker", "worker"],
      schema: z
        .object({
          modules: z.array(ModuleIdSchema).min(1).max(4).describe("Ids from module_search"),
          reason: z
            .string()
            .trim()
            .min(1)
            .max(300)
            .describe("One sentence for the user: why this fits the task at hand"),
        })
        .strict(),
      permission: () => null,
      timeoutMs: () => 60_000,
      execute: async ({ modules: ids, reason }) => {
        const { modules } = await listModules(host);
        const unknown = ids.filter((id) => !modules.has(id));
        if (unknown.length)
          throw new ToolFailure(
            "validation",
            `Unknown module id: ${unknown.join(", ")}. Call module_search and use its ids.`,
          );
        const chosen = [...new Set(ids)].flatMap((id) => modules.get(id) ?? []);
        const data: AgentCard = {
          kind: "module_cards",
          reason: redact(reason),
          modules: chosen.map(cardItem),
        };
        return {
          ok: true,
          output: `The user now sees a card for ${chosen.map((module) => module.name).join(", ")}. Continue the task.`,
          data,
        };
      },
    }),
    defineTool({
      name: "module_install_folder",
      description: installDescription.trim(),
      group: "cards",
      loading: "rare",
      roles: ["worker", "talker"],
      mutating: true,
      schema: z
        .object({ path: z.string().min(1).describe("Folder that holds the module manifest") })
        .strict(),
      permission: () => "write",
      risk: ({ path }) => ({ label: "Install module", detail: path }),
      timeoutMs: () => 60_000,
      execute: async (args, context) => {
        const path = resolveToolPath(context.cwd, args.path);
        // Validates the folder before anything is copied and names the module.
        const { manifest } = await readModule(path);
        const reply = await host.command("modules.change", { operation: "install", path });
        const installed = ModuleStateSchema.parse(reply?.moduleState).modules.find(
          (module) => module.name === manifest.name,
        );
        if (!installed)
          throw new Error(`Module ${manifest.name} was copied but did not load. Check its files.`);
        const data: AgentCard = {
          kind: "module_cards",
          modules: [
            {
              name: installed.name,
              title: installed.name,
              publisher: "",
              description: installed.description,
            },
          ],
        };
        return {
          ok: true,
          output: `Installed ${installed.name} ${installed.version}. It is off until the user trusts and turns it on in Settings > Modules; the card opens it.`,
          data,
        };
      },
    }),
  ];
}
