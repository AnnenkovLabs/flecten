import { z } from "zod";
import packageJson from "../../../../package.json";
import statusDescription from "../../../../prompts/agent-tools/flecten_status.md" with {
  type: "text",
};
import modelsDescription from "../../../../prompts/agent-tools/models_list.md" with {
  type: "text",
};
import testDescription from "../../../../prompts/agent-tools/provider_test.md" with {
  type: "text",
};
import type { ModelChoice } from "../../../../shared/model-choice";
import type { ModuleState } from "../../../../shared/modules";
import { hasVision } from "../../../../shared/vision";
import { reasoningLevels, reasoningMode } from "../../../providers/thinking";
import { defineTool, type Tool } from "../../../tools/types";
import { redact } from "../../../util/redact";
import type { AppInfo, SettingsPayload } from "../../service-types";
import type { AgentHost } from "../host";
import { chatOf, flecten, ok, reads, reply, settingsOf } from "./shared";

const MODEL_LIMIT = 60;

const usable = (provider: AppInfo["providers"][number]) =>
  provider.active || provider.apiKeySet || provider.authCommandSet || !provider.apiKeyEnv;

const modelsOf = (providers: AppInfo["providers"]) =>
  providers.flatMap((provider) =>
    Object.entries(provider.models).flatMap(([model, definition]) =>
      definition.disabled
        ? []
        : [{ provider, model, definition, address: `${provider.id}/${model}` }],
    ),
  );

const address = (choice?: Partial<ModelChoice>) =>
  choice?.model ? [choice.provider, choice.model].filter(Boolean).join("/") : undefined;

function statusText(
  { config, info }: SettingsPayload,
  chatInfo: AppInfo,
  modules: ModuleState | undefined,
) {
  const problems: string[] = [];
  const problem = (text: string, page: string) =>
    problems.push(`- ${text} Fix it in Settings, page "${page}".`);
  if (info.configError)
    problem(`The settings file is invalid: ${redact(info.configError)}.`, "general");
  if (info.trustRequired && !info.trustAccepted)
    problems.push(
      "- The project is not trusted yet, so its hooks, MCP servers and modules are off. The user accepts trust in the window.",
    );
  if (info.sandbox.warning) problem(`${info.sandbox.warning}.`, "permissions");
  if (info.shellCheckpoints.state === "unavailable")
    problem(
      `Command snapshots are unavailable: ${info.shellCheckpoints.reason ?? "unknown reason"}.`,
      "history",
    );
  const active = info.providers.find((provider) => provider.active);
  if (info.onboardingRequired || !active) problem("No model provider is set up.", "providers");
  else if (!usable({ ...active, active: false }))
    problem(`Provider ${active.id} has no API key.`, "providers");
  for (const server of info.mcp.servers)
    if (server.state === "failed" || server.state === "degraded")
      problem(
        `Connector ${server.id} is ${server.state}: ${redact(server.error ?? server.lastError ?? "no detail")}.`,
        "mcp",
      );
  for (const error of modules?.errors ?? [])
    problem(`A module failed to load: ${redact(error.message)}.`, "modules");
  for (const module of modules?.modules ?? [])
    if (module.enabled && !module.trusted)
      problem(`Module ${module.name} waits for the user to trust this version.`, "modules");
  for (const diagnostic of info.skills.diagnostics.slice(0, 5))
    problem(`Skill problem: ${redact(diagnostic.message)}.`, "skills");

  const conversation = config.conversation;
  const roles = [
    `- this chat: ${chatInfo.provider}/${chatInfo.model}${chatInfo.reasoning ? `, reasoning ${chatInfo.reasoning}` : ""}`,
    `- default for new chats: ${config.provider}/${config.model}`,
    conversation?.enabled === false
      ? "- Talker and Worker split: off, one agent does everything"
      : `- Talker and Worker split: on, Talker ${address(conversation?.talker) ?? "follows the chat model"}, Worker ${address(conversation?.worker) ?? "follows the chat model"}`,
    ...Object.entries(config.subagents?.models ?? {}).map(
      ([role, choice]) => `- subagent ${role}: ${address(choice)}`,
    ),
    ...(address(config.twin?.model) ? [`- Twin: ${address(config.twin?.model)}`] : []),
    ...(address(config.vision) ? [`- image understanding: ${address(config.vision)}`] : []),
    ...(config.translation?.enabled ? [`- translation: ${address(config.translation)}`] : []),
    ...(address(config.smallTasks) ? [`- small tasks: ${address(config.smallTasks)}`] : []),
  ];
  const providers = info.providers
    .filter(usable)
    .map(
      (provider) =>
        `- ${provider.id} (${provider.name}): key source ${provider.keySource}, ${Object.keys(provider.models).length} models`,
    );
  const budgets = Object.entries(config.budgets ?? {}).map(([name, value]) => `${name} ${value}`);
  return [
    `# Flecten ${packageJson.version} on ${process.platform}`,
    "## Project",
    info.projectRoot
      ? `- ${info.projectRoot}${info.branch ? `, branch ${info.branch}` : ""}, ${info.trustAccepted ? "trusted" : "not trusted"}`
      : "- no project: this chat has no folder",
    "## Access",
    `- mode: ${info.accessMode}`,
    `- sandbox: ${!info.sandbox.enabled ? "off" : info.sandbox.available ? `on (${info.sandbox.kind})` : "unavailable"}, network in sandbox ${config.sandbox?.allowNetwork === false ? "blocked" : "allowed"}`,
    "## Models",
    ...roles,
    "## Connected providers",
    ...(providers.length ? providers : ["- none"]),
    "## Connectors (MCP)",
    ...(info.mcp.servers.length
      ? info.mcp.servers.map((server) => `- ${server.id}: ${server.state}, ${server.tools} tools`)
      : ["- none"]),
    "## Modules",
    ...(modules?.modules.length
      ? modules.modules.map(
          (module) =>
            `- ${module.name}: ${module.enabled ? "on" : "off"}, ${module.trusted ? "trusted" : "not trusted"}`,
        )
      : ["- none"]),
    "## Limits",
    `- context window ${chatInfo.contextWindow}, reply limit ${chatInfo.maxOutputTokens} tokens`,
    `- chats running at once: ${config.sessions?.maxConcurrent ?? 4}`,
    `- command timeout ${config.tools?.bashTimeoutMs ?? 120_000} ms`,
    `- budgets: ${budgets.join(", ") || "none set"}`,
    "## Needs attention",
    ...(problems.length ? problems : ["Nothing is misconfigured."]),
  ].join("\n");
}

export function statusTools(host: AgentHost): Tool[] {
  return [
    defineTool({
      ...reads,
      roles: ["talker", "worker"],
      name: "flecten_status",
      description: statusDescription.trim(),
      schema: z.strictObject({}),
      async execute(_args, context) {
        const settings = await settingsOf(host);
        // A chat that is not loaded has no state of its own; the app's defaults stand in.
        const [chatInfo, modules] = await Promise.all([
          reply<{ info?: AppInfo }>(host, "status", { sessionId: chatOf(context) })
            .then((status) => status.info)
            .catch(() => undefined),
          reply<{ moduleState: ModuleState }>(host, "modules.list")
            .then((list) => list.moduleState)
            .catch(() => undefined),
        ]);
        return ok(statusText(settings, chatInfo ?? settings.info, modules));
      },
    }),
    defineTool({
      ...reads,
      name: "models_list",
      description: modelsDescription.trim(),
      schema: z.strictObject({
        query: z.string().min(1).optional().describe("Part of a provider or model name."),
      }),
      async execute({ query }) {
        const { info } = await settingsOf(host);
        const needle = query?.toLowerCase();
        const found = modelsOf(info.providers.filter(usable)).filter(
          (entry) => !needle || entry.address.toLowerCase().includes(needle),
        );
        const lines = found.slice(0, MODEL_LIMIT).map(({ address: name, definition }) => {
          const levels = reasoningMode(definition) === "effort" ? reasoningLevels(definition) : [];
          const { cost } = definition;
          return `- ${name}: context ${definition.context ?? "unknown"}, price ${cost ? `$${cost.input} in, $${cost.output} out per million tokens` : "unknown"}, pictures ${hasVision(definition) ? "yes" : "no"}${levels.length ? `, effort ${levels.join(", ")}` : ""}`;
        });
        return ok(
          [
            `# Connected models (${found.length})`,
            ...lines,
            ...(found.length > MODEL_LIMIT
              ? [`And ${found.length - MODEL_LIMIT} more. Narrow the list with query.`]
              : []),
            "Notes on which model suits which work are in the description of the chats tool.",
          ].join("\n"),
        );
      },
    }),
    defineTool({
      ...flecten,
      permission: () => "network",
      name: "provider_test",
      description: testDescription.trim(),
      timeoutMs: () => 60_000,
      schema: z.strictObject({
        model: z.string().min(1).describe("provider/model as models_list writes it."),
      }),
      async execute({ model }) {
        const { info } = await settingsOf(host);
        const all = modelsOf(info.providers);
        const named = all.filter((entry) => entry.address === model);
        const matches = named.length ? named : all.filter((entry) => entry.model === model);
        const [match] = matches;
        if (!match || matches.length > 1)
          throw new Error(
            matches.length > 1
              ? `Several providers have ${model}. Name it as one of: ${matches.map((entry) => entry.address).join(", ")}.`
              : `No configured model is called ${model}. Call models_list for the names.`,
          );
        const { result } = await reply<{
          result: Awaited<ReturnType<import("../../service-types").AppService["test"]>>;
        }>(host, "provider.test", { providerId: match.provider.id, model: match.model });
        if (result.ok) return ok(`${match.address} answered in ${result.latencyMs} ms.`);
        return ok(
          `${match.address} did not answer. ${reason(result)} Provider message: ${redact(result.message)}`,
        );
      },
    }),
  ];
}

function reason({ errorKind, status }: { errorKind?: string; status?: number }) {
  if (errorKind === "missing_api_key")
    return 'There is no API key for this provider. The user adds it in Settings, page "providers".';
  if (status === 401 || status === 403)
    return 'The provider refused the key or the account. Check it in Settings, page "providers".';
  if (status === 404) return "The provider does not know this model or address.";
  if (status === 429 || errorKind === "provider_limit")
    return "The account hit a rate or usage limit. It works again when the limit resets.";
  if (status !== undefined && status >= 500)
    return "The provider has trouble on its side. Try later.";
  if (errorKind?.startsWith("transport_"))
    return "The provider could not be reached. Check the network and the base URL.";
  return "The request failed.";
}
