import { z } from "zod";
import changeDescription from "../../../../prompts/agent-tools/settings_change.md" with {
  type: "text",
};
import readDescription from "../../../../prompts/agent-tools/settings_read.md" with {
  type: "text",
};
import type { HarnessConfig } from "../../../config/schema";
import { defineTool, type Tool } from "../../../tools/types";
import { redact } from "../../../util/redact";
import type { AgentHost } from "../host";
import {
  allowed,
  changed,
  current,
  requested,
  SETTABLE,
  SETTING_SECTIONS,
  type SettingSection,
} from "./settable";

const ROLES = ["talker", "worker"] as const;
const PROTECTED =
  "Only the person changes these, in Settings: access mode and permissions and sandbox and trust (page permissions), hooks (page hooks), MCP servers (page mcp), modules (page modules), provider keys and addresses (page providers).";

/** A number or flag sent as such means the same as its text. */
const asText = <T extends { value?: string | number | boolean | undefined }>(change: T) => ({
  ...change,
  value: change.value === undefined ? undefined : String(change.value),
});

function text(config: HarnessConfig, section: SettingSection): string {
  const lines = [...SETTABLE]
    .filter(([, setting]) => setting.section === section)
    .map(
      ([key, setting]) =>
        `- ${key}: ${current(config, setting)} (${setting.about}; allowed: ${allowed(setting)})`,
    );
  if (section === "models") {
    lines.push("", "Configured models:");
    for (const [id, provider] of Object.entries(config.providers)) {
      const models = Object.entries(provider.models)
        .filter(([, model]) => !model.disabled)
        .map(([model]) => model);
      lines.push(`- ${id}: ${models.join(", ") || "no models listed"}`);
    }
  }
  return [`## ${section}`, ...lines].join("\n");
}

export function settingsTools(host: AgentHost): Tool[] {
  async function config(): Promise<HarnessConfig> {
    const reply = await host.command("settings.get");
    const payload = reply?.settings as { config: HarnessConfig } | undefined;
    if (!payload) throw new Error("Flecten returned no settings.");
    return payload.config;
  }
  return [
    defineTool({
      name: "settings_read",
      description: readDescription,
      group: "settings",
      loading: "rare",
      roles: ROLES,
      permission: () => "read",
      schema: z.strictObject({ section: z.enum(SETTING_SECTIONS).optional() }),
      execute: async ({ section }) => {
        const values = await config();
        const sections = section ? [section] : SETTING_SECTIONS;
        return {
          ok: true,
          output: redact([...sections.map((s) => text(values, s)), PROTECTED].join("\n\n")),
        };
      },
    }),
    defineTool({
      name: "settings_change",
      description: changeDescription,
      group: "settings",
      loading: "rare",
      roles: ROLES,
      mutating: true,
      permission: () => "write",
      risk: ({ setting, currentValue, ...change }) => {
        const entry = SETTABLE.get(setting);
        const next = entry ? requested(entry, asText(change)) : "";
        return {
          label: `Change the setting ${setting}`,
          detail: `${setting}: from ${currentValue} to ${next}`,
        };
      },
      schema: z.strictObject({
        setting: z.enum([...SETTABLE.keys()] as [string, ...string[]]),
        currentValue: z.string().max(300).describe("The value settings_read shows now."),
        value: z
          .union([z.string().max(100), z.number(), z.boolean()])
          .optional()
          .describe("New value. Leave out for a model setting; default resets where allowed."),
        provider: z.string().max(200).optional().describe("Provider id, for a model setting."),
        model: z.string().max(200).optional().describe("Model id, for a model setting."),
      }),
      execute: async ({ setting, currentValue, ...change }) => {
        const entry = SETTABLE.get(setting);
        if (!entry) throw new Error(`${setting} cannot be set here. ${PROTECTED}`);
        const before = await config();
        const actual = current(before, entry);
        // The confirmation the person saw named the old value, so it has to be true.
        if (actual !== currentValue)
          throw new Error(`${setting} is ${actual}, not ${currentValue}. Call again with that.`);
        await host.command("settings.save", {
          config: changed(before, setting, asText(change)),
          baseline: before,
        });
        const after = current(await config(), entry);
        return { ok: true, output: `${setting} changed from ${actual} to ${after}.` };
      },
    }),
  ];
}
