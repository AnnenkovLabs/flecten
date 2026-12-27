<script lang="ts">
  import type { ModelChoice } from "../../../../shared/model-choice";
  import type { WebSearchProviderId } from "../../../../shared/web-search";
  import { t } from "../../lib/i18n.svelte";
  import Icon from "../Icon.svelte";
  import { settings } from "../../lib/settings.svelte";
  import { agentModelProviders, subagentModelRoles } from "../../lib/settings/model-defaults";
  import ImageModelsSettings from "./ImageModelsSettings.svelte";
  import ModelDefaultRow from "./ModelDefaultRow.svelte";
  import SmallTasksSettings from "./SmallTasksSettings.svelte";
  import TranslationSettings from "./TranslationSettings.svelte";
  import VisionSettings from "./VisionSettings.svelte";
  import WebSearchDefaultSettings from "./WebSearchDefaultSettings.svelte";

  let { onOpenSearchProvider }: { onOpenSearchProvider?: (id: WebSearchProviderId) => void } = $props();

  const config = $derived(settings.settings);
  const providers = $derived(config ? agentModelProviders(config) : []);
  const enabled = $derived(config?.conversation?.enabled ?? true);
  const roles = $derived(subagentModelRoles(settings.subagentRoles));
  const main = $derived<ModelChoice | undefined>(config ? {
    provider: config.provider, model: config.model,
    ...(config.reasoning ? { reasoning: config.reasoning } : {}),
    ...(config.variant ? { variant: config.variant } : {}),
  } : undefined);
  const talkerFallback = $derived.by(() => {
    const choice = config?.conversation?.worker ?? main;
    if (!choice) return undefined;
    const { provider, model, reasoning, variant } = choice;
    return {
      provider,
      model,
      ...(reasoning ? { reasoning } : {}),
      ...(variant ? { variant } : {}),
    };
  });

  function setMain(choice: ModelChoice | undefined): void {
    if (!config || !choice) return;
    config.provider = choice.provider;
    config.model = choice.model;
    if (choice.reasoning) config.reasoning = choice.reasoning;
    else delete config.reasoning;
    if (choice.variant) config.variant = choice.variant;
    else delete config.variant;
  }

  function setConversation(role: "talker" | "worker", choice: ModelChoice | undefined): void {
    if (!config) return;
    config.conversation ??= { enabled: true };
    if (choice) config.conversation[role] = choice;
    else delete config.conversation[role];
  }

  function setSubagent(role: string, choice: ModelChoice | undefined): void {
    if (!config) return;
    config.subagents ??= { dirs: [] };
    config.subagents.models ??= {};
    if (choice) config.subagents.models[role] = choice;
    else delete config.subagents.models[role];
  }

  function setTwin(choice: ModelChoice | undefined): void {
    if (!config) return;
    if (choice) config.twin = { ...config.twin, model: choice };
    else if (config.twin) {
      delete config.twin.model;
      if (Object.keys(config.twin).length === 0) delete config.twin;
    }
  }
</script>

{#if config}
  <section class="settings-section models-settings" aria-labelledby="settings-models">
    <h2 id="settings-models">{t("Models")}</h2>
    <p class="st-section-description">{t("Defaults apply to new chats. You can still choose a model in the message box.")}</p>
    <div class="st-group">
      <h3 class="st-group-title">{t("Main model")}</h3>
      <div class="st-card">
        <ModelDefaultRow title={t("Default main model")}
          description={t("Used when Talker and Worker is off, and as the fallback for role defaults.")}
          {providers} choice={main} onChange={setMain} />
      </div>
    </div>
    <div class="st-group">
      <h3 class="st-group-title">{t("Talker and Worker")}</h3>
      <div class="st-card">
        <label class="st-switch st-row">
          <span class="st-switch-copy"><strong>{t("Separate conversation from execution")}</strong><span>{t("Talker handles your conversation. Worker carries out tasks with tools, for any kind of work.")}</span></span>
          <input type="checkbox" checked={enabled} onchange={(event) => { config.conversation = { ...config.conversation, enabled: event.currentTarget.checked }; }} />
          <span class="st-switch-track" aria-hidden="true"></span>
        </label>
        <ModelDefaultRow title={t("Talker model")}
          description={t("Understands requests, asks questions, and explains progress and results.")}
          {providers} choice={config.conversation?.talker} fallback={talkerFallback}
          inherit={t("Use chat model")} disabled={!enabled}
          onChange={(choice) => setConversation("talker", choice)} />
        <ModelDefaultRow title={t("Worker model")}
          description={t("Executes tasks. A model selected in the message box overrides this default for that chat.")}
          {providers} choice={config.conversation?.worker} fallback={main} inherit={t("Use main model")} disabled={!enabled}
          onChange={(choice) => setConversation("worker", choice)} />
      </div>
    </div>
    <div class="st-group">
      <div class="st-group-head">
        <h3 class="st-group-title">{t("Subagent models")}</h3>
        <p class="st-group-note">{t("Choose a default for each role. Unset roles inherit the model of the agent that starts them.")}</p>
      </div>
      <div class="st-card">
        {#each roles as role (role.id)}
          <ModelDefaultRow title={role.name} description={role.description} {providers}
            choice={config.subagents?.models?.[role.id]} inherit={t("Use parent model")}
            onChange={(choice) => setSubagent(role.id, choice)} />
        {/each}
      </div>
      {#if settings.subagentRoleIssues.length > 0}
        <details class="st-details">
          <summary>{t("Role issues: {0}", [settings.subagentRoleIssues.length])}<Icon name="chevron-down" size={14} class="st-chevron" /></summary>
          <div class="st-details-body">
            <div class="st-card">
              {#each settings.subagentRoleIssues as issue (issue.source)}
                <div class="diagnostic is-error">
                  <span class="diagnostic-source">{issue.source}</span>
                  <span>{issue.message}</span>
                </div>
              {/each}
            </div>
          </div>
        </details>
      {/if}
    </div>
    <div class="st-group">
      <h3 class="st-group-title">Twin</h3>
      <div class="st-card">
        <ModelDefaultRow title={t("Twin model")}
          description={t("Reviews work, answers the Worker, and observes your preferences. Also used as the default for Twin training.")}
          {providers} choice={config.twin?.model} fallback={main} inherit={t("Use main model")}
          onChange={setTwin} />
      </div>
    </div>
    <SmallTasksSettings {config} />
    <VisionSettings {config} />
    <WebSearchDefaultSettings {config} onConfigure={onOpenSearchProvider} />
    <ImageModelsSettings {config} />
    {#if !enabled}<TranslationSettings {config} />{/if}
  </section>
{/if}

<style>
  .models-settings > .st-section-description {
    margin-top: -12px;
  }
  .st-group-head {
    display: grid;
    gap: 4px;
  }
  .st-group-head .st-group-note {
    margin: 0;
  }
</style>
