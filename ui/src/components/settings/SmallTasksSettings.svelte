<script lang="ts">
  import { t } from "../../lib/i18n.svelte";
  import type { HarnessSettings, ProviderInfo } from "../../lib/types";
  import ModelDefaultRow from "./ModelDefaultRow.svelte";

  let { config }: { config: HarnessSettings } = $props();
  const providers = $derived<ProviderInfo[]>(Object.entries(config.providers).map(([id, provider]) => ({
    id, name: provider.name || id, protocol: provider.protocol, baseUrl: provider.baseUrl,
    apiKeySet: false, active: false,
    models: Object.fromEntries(Object.entries(provider.models).filter(([, model]) => !model.disabled)),
  })).filter((provider) => Object.keys(provider.models).length > 0));
</script>

<div class="st-group small-tasks-settings">
  <h3 class="st-group-title">{t("Small tasks")}</h3>
  <div class="st-card">
    <ModelDefaultRow title={t("Small tasks model")}
      description={t("Used for quick background tasks such as short command explanations and automatic session titles.")}
      {providers} choice={config.smallTasks?.model ? { ...config.smallTasks, provider: config.smallTasks.provider || config.provider } : undefined}
      inherit={t("Off")} reasoningDefault="none" onChange={(choice) => { config.smallTasks = choice ?? { provider: "", model: "" }; }} />
  </div>
</div>
